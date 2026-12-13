//! Benchmark of `html5lib-parser` against other Rust HTML parsers.
//!
//! Every parser reads the same input and builds its own tree, or runs its own
//! tokenizer when it has no tree. The report gives the throughput of each
//! parser in megabytes of input per second.
//!
//! Run it with:
//!
//! ```sh
//! cargo run --release
//! ```

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

mod tree;
mod tree_bench;

// The case reader of the WPT test, so the bench reads the same files the same
// way as `tests/wpt.rs`.
#[path = "../../tests/support/dat.rs"]
mod dat;

use html5ever::tendril::TendrilSink;
use html5ever::{parse_document, ParseOpts};
use html5lib_parser::{parse_into, ParseOptions};
use markup5ever_rcdom::RcDom;
use tree::Tree;

/// How long one parser runs on one workload, in seconds.
const RUN_SECONDS: f64 = 2.0;

/// Counts the bytes that are allocated, so the benchmark can report the memory
/// of a parse.
struct CountingAllocator;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// Set when any trace point is active.
static TRACE_ON: AtomicUsize = AtomicUsize::new(0);

/// Set while a trace is taken, so the trace of a trace does not recurse.
static TRACING: AtomicUsize = AtomicUsize::new(0);

/// The allocation numbers to trace, from `BENCH_ALLOC_TRACE`. Zero is off.
static TRACE_POINTS: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];

/// Whether each trace point has fired.
static TRACED: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];

/// Whether a trace point is set, so the normal path is one relaxed load.
fn trace_wanted() -> bool {
    TRACE_ON.load(Ordering::Relaxed) != 0
}

/// Takes a backtrace when the allocation count reaches one of the trace points.
fn trace_allocation(count: usize, size: usize) {
    for (point, traced) in TRACE_POINTS.iter().zip(&TRACED) {
        let at = point.load(Ordering::Relaxed);
        if at == count && traced.swap(1, Ordering::Relaxed) == 0 {
            if TRACING.swap(1, Ordering::Relaxed) != 0 {
                return;
            }
            eprintln!("--- allocation {count} of {size} bytes ---");
            let trace = std::backtrace::Backtrace::force_capture();
            eprintln!("{trace}");
            TRACING.store(0, Ordering::Relaxed);
        }
    }
}

fn count_allocation(size: usize) {
    let count = ALLOCATIONS.fetch_add(1, Ordering::Relaxed) + 1;
    if trace_wanted() {
        trace_allocation(count, size);
    }
    let current = CURRENT.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(current, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            count_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_pointer = unsafe { System.realloc(pointer, layout, new_size) };
        if !new_pointer.is_null() {
            if new_size >= layout.size() {
                count_allocation(new_size - layout.size());
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        new_pointer
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// One input of the benchmark.
struct Workload {
    name: String,
    inputs: Vec<String>,
}

impl Workload {
    fn bytes(&self) -> usize {
        self.inputs.iter().map(String::len).sum()
    }
}

/// One row of the report.
struct Row {
    parser: &'static str,
    speed: Speed,
}

/// The speed of one parser on one workload.
struct Speed {
    megabytes_per_second: f64,
    micros_per_input: f64,
}

/// Runs `parse` over every input of `workload` and returns the throughput.
fn measure(workload: &Workload, mut parse: impl FnMut(&str)) -> Speed {
    // One pass, to warm the caches and to size the iteration count.
    let start = Instant::now();
    for input in &workload.inputs {
        parse(black_box(input.as_str()));
    }
    let first = start.elapsed().as_secs_f64().max(1e-6);
    let iterations = (RUN_SECONDS / first).ceil().max(1.0) as usize;

    // The machine changes its clock speed while a run goes on, so the fastest
    // pass is the one least disturbed: report it, not the mean of all of them.
    let mut seconds = f64::MAX;
    for _ in 0..iterations {
        let start = Instant::now();
        for input in &workload.inputs {
            parse(black_box(input.as_str()));
        }
        seconds = seconds.min(start.elapsed().as_secs_f64());
    }
    let inputs = workload.inputs.len() as f64;
    let bytes = workload.bytes() as f64;
    Speed {
        megabytes_per_second: bytes / seconds / 1_000_000.0,
        micros_per_input: seconds / inputs * 1e6,
    }
}

fn benchmark(workload: &Workload) -> Vec<Row> {
    // `BENCH_PARSER=html5lib-parser` runs one parser only, which makes a
    // profiler sample easy to read.
    let only = std::env::var("BENCH_PARSER").ok();
    let keep = |name: &str| only.as_ref().is_none_or(|only| only == name);
    let mut rows = Vec::new();

    if keep("html5lib-parser") {
        rows.push(Row {
            parser: "html5lib-parser",
            speed: measure(workload, |input| {
                let tree = parse_into(Tree::new(), input, ParseOptions::default());
                black_box(&tree);
            }),
        });
    }
    if keep("html5ever + rcdom") {
        rows.push(Row {
            parser: "html5ever + rcdom",
            speed: measure(workload, |input| {
                let options = ParseOpts::default();
                let document = parse_document(RcDom::default(), options).one(input);
                black_box(&document);
            }),
        });
    }
    if keep("scraper") {
        rows.push(Row {
            parser: "scraper",
            speed: measure(workload, |input| {
                let document = scraper::Html::parse_document(input);
                black_box(&document);
            }),
        });
    }
    // html5gum is a tokenizer only: it builds no tree, so it is a reference and
    // not a like-for-like competitor.
    if keep("html5gum (tokens)") {
        rows.push(Row {
            parser: "html5gum (tokens)",
            speed: measure(workload, |input| {
                let tokenizer = html5gum::Tokenizer::new(input);
                let mut count = 0_usize;
                for token in tokenizer {
                    if token.is_ok() {
                        count += 1;
                    }
                }
                black_box(count);
            }),
        });
    }

    rows
}

fn report(workload: &Workload) {
    let rows = benchmark(workload);
    let baseline = rows
        .iter()
        .find(|row| row.parser == "html5lib-parser")
        .map(|row| row.speed.megabytes_per_second);
    println!("\n## {}", workload.name);
    println!(
        "{} inputs, {:.1} KiB",
        workload.inputs.len(),
        workload.bytes() as f64 / 1024.0
    );
    println!();
    println!("| Parser | MB/s | us/input | vs html5lib-parser |");
    println!("|---|---:|---:|---:|");
    for row in &rows {
        // Without the crate in the run there is nothing to compare against.
        let ratio = match baseline {
            Some(baseline) => format!("{:.2}x", row.speed.megabytes_per_second / baseline),
            None => "-".to_owned(),
        };
        println!(
            "| {} | {:.1} | {:.2} | {ratio} |",
            row.parser, row.speed.megabytes_per_second, row.speed.micros_per_input
        );
    }
}

/// Reads every case of the WPT html5lib tree construction suite.
///
/// The inputs are the `#data` of the cases. A fragment case is parsed as a
/// document here: the context element would change the tree, not the work, and
/// every parser of the bench gets the same text.
fn wpt_cases() -> Vec<String> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/tree-construction");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("warning: cannot read {}: {error}", directory.display());
            return Vec::new();
        }
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "dat"))
        .collect();
    paths.sort();
    let mut inputs = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for case in dat::parse_dat(&text) {
            inputs.push(case.data);
        }
    }
    inputs
}

/// Reads every `.html` file below `dir` into memory.
fn read_corpus(dir: &Path) -> Vec<String> {
    let mut inputs = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if !text.is_empty() {
                        inputs.push(text);
                    }
                }
            }
        }
    }
    inputs.sort();
    inputs
}

/// A page shaped like a news article: text, links, lists, images, tables.
fn article() -> String {
    let mut html = String::from("<!DOCTYPE html>\n<html><head><meta charset=utf-8>");
    html.push_str("<title>A long article</title></head><body><div class=page>");
    for section in 0..40 {
        html.push_str(&format!(
            "<section id=s{section}><h2>Section {section}</h2><p>"
        ));
        for sentence in 0..12 {
            html.push_str(&format!(
                "Text {sentence} with <a href=\"/p/{section}/{sentence}\">a link</a>, \
                 <em>emphasis</em>, <strong>weight</strong> and <code>code</code>. "
            ));
        }
        html.push_str("</p><ul>");
        for item in 0..10 {
            html.push_str(&format!("<li>Item {item} with <b>bold</b> text</li>"));
        }
        html.push_str("</ul></section>");
    }
    html.push_str("</div></body></html>\n");
    html
}

/// Misnested formatting elements: the adoption agency runs on every close.
fn adoption_agency() -> String {
    let mut html = String::from("<div>");
    for _ in 0..2000 {
        html.push_str("<b><i><u><s>text</b></i></u></s>");
    }
    html.push_str("</div>");
    html
}

/// A table with many rows and cells.
fn table() -> String {
    let mut html = String::from("<table><tbody>");
    for row in 0..2000 {
        html.push_str("<tr>");
        for cell in 0..10 {
            html.push_str(&format!("<td>r{row}c{cell}</td>"));
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html
}

/// Deeply nested elements. The depth comes from `BENCH_DEPTH`, so the scaling
/// of the parser can be measured.
fn nested() -> String {
    let depth: usize = std::env::var("BENCH_DEPTH")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(500);
    let mut html = String::new();
    for _ in 0..depth {
        html.push_str("<div><span><em>");
    }
    html.push_str("deep");
    for _ in 0..depth {
        html.push_str("</em></span></div>");
    }
    html
}

/// One parser of the memory report: its name and its measuring function.
type MemoryParser = (&'static str, fn(&str) -> (usize, usize));

/// Runs one parse and returns the bytes it kept, and the peak it reached.
fn memory_of<R>(input: &str, mut parse: impl FnMut(&str) -> R) -> (usize, usize) {
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let result = parse(black_box(input));
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    let kept = CURRENT.load(Ordering::Relaxed).saturating_sub(before);
    black_box(&result);
    drop(result);
    (kept, peak)
}

fn report_memory(workload: &Workload) {
    if workload.inputs.len() != 1 {
        return;
    }
    let input = &workload.inputs[0];
    println!("\n## {} ({} KiB)", workload.name, input.len() / 1024);
    println!();
    println!("| Parser | kept | peak |");
    println!("|---|---:|---:|");

    let parsers: [MemoryParser; 3] = [
        ("html5lib-parser", |input| {
            memory_of(input, |input| {
                parse_into(Tree::new(), input, ParseOptions::default())
            })
        }),
        ("html5ever + rcdom", |input| {
            memory_of(input, |input| {
                parse_document(RcDom::default(), ParseOpts::default()).one(input)
            })
        }),
        ("scraper", |input| {
            memory_of(input, scraper::Html::parse_document)
        }),
    ];
    for (name, measure) in parsers {
        let (kept, peak) = measure(input);
        println!(
            "| {name} | {:.1} KiB | {:.1} KiB |",
            kept as f64 / 1024.0,
            peak as f64 / 1024.0
        );
    }
}

/// One parser of the suite memory report.
type SuiteMemoryParser = (&'static str, fn(&[String]) -> (usize, usize));

/// Parses every input and keeps the trees alive, which is the memory that a
/// suite of cases costs.
fn memory_of_suite<R>(inputs: &[String], mut parse: impl FnMut(&str) -> R) -> (usize, usize) {
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let results: Vec<R> = inputs
        .iter()
        .map(|input| parse(black_box(input.as_str())))
        .collect();
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    let kept = CURRENT.load(Ordering::Relaxed).saturating_sub(before);
    black_box(&results);
    drop(results);
    (kept, peak)
}

fn suite_memory_ours(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, |input| {
        parse_into(Tree::new(), input, ParseOptions::default())
    })
}

fn suite_memory_html5ever(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, |input| {
        parse_document(RcDom::default(), ParseOpts::default()).one(input)
    })
}

fn suite_memory_scraper(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, scraper::Html::parse_document)
}

/// Reports the memory of a whole suite: every tree stays alive at the same time.
fn report_suite_memory(workload: &Workload) {
    if workload.inputs.is_empty() {
        return;
    }
    let cases = workload.inputs.len();
    println!("\n## {} memory ({cases} cases)", workload.name);
    println!();
    println!("| Parser | kept | peak | kept per case |");
    println!("|---|---:|---:|---:|");
    let parsers: [SuiteMemoryParser; 3] = [
        ("html5lib-parser", suite_memory_ours),
        ("html5ever + rcdom", suite_memory_html5ever),
        ("scraper", suite_memory_scraper),
    ];
    for (name, measure) in parsers {
        let (kept, peak) = measure(&workload.inputs);
        println!(
            "| {name} | {:.1} KiB | {:.1} KiB | {:.2} KiB |",
            kept as f64 / 1024.0,
            peak as f64 / 1024.0,
            kept as f64 / 1024.0 / cases as f64
        );
    }
}

/// Reports the cost of each tree on the cases: nodes, bytes and four
/// operations.
fn report_tree_cost(workload: &Workload) {
    if workload.inputs.is_empty() {
        return;
    }
    let cases = &workload.inputs;
    let reports = tree_bench::run(cases);
    // The bytes that each tree keeps for the whole suite come from the memory
    // report, so the two numbers agree.
    let kept = [
        suite_memory_ours(cases).0,
        suite_memory_html5ever(cases).0,
        suite_memory_scraper(cases).0,
    ];
    println!("\n## {} tree cost ({} cases)", workload.name, cases.len());
    println!();
    println!(
        "| Tree | nodes | bytes per node | attribute ns | children ns | insert ns | remove ns |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|");
    for (report, kept) in reports.iter().zip(kept) {
        println!(
            "| {} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {:.1} |",
            report.parser,
            report.nodes,
            kept as f64 / report.nodes as f64,
            report.attribute,
            report.children,
            report.insert,
            report.remove
        );
    }
}

/// Returns the directory of real pages for the corpus workload.
///
/// `BENCH_CORPUS` wins. Otherwise the checkout of the engine project, which
/// keeps WPT below `tests/wpt/dom`, is tried.
/// Reports how many allocations one parse of each input makes, for each parser.
///
/// The count is of allocator calls, so a `String` that grows counts twice: the
/// number says how much the parse asks of the allocator, not how much memory it
/// keeps.
fn report_allocations(workloads: &[Workload]) {
    println!("## Allocations per input");
    println!();
    println!("| Workload | html5lib-parser | html5ever + rcdom | scraper |");
    println!("|---|---:|---:|---:|");
    for workload in workloads {
        let ours = allocations_per_input(workload, |input| {
            let tree = parse_into(Tree::new(), input, ParseOptions::default());
            black_box(&tree);
        });
        let html5ever = allocations_per_input(workload, |input| {
            let dom = parse_document(RcDom::default(), ParseOpts::default())
                .from_utf8()
                .read_from(&mut input.as_bytes())
                .expect("in-memory HTML is UTF-8");
            black_box(&dom);
        });
        let scraper = allocations_per_input(workload, |input| {
            let document = scraper::Html::parse_document(input);
            black_box(&document);
        });
        println!(
            "| {} | {ours:.1} | {html5ever:.1} | {scraper:.1} |",
            workload.name
        );
    }
}

/// Returns the mean allocator calls one `parse` makes over the inputs of
/// `workload`, measured on the second pass so the first one warms the caches.
fn allocations_per_input(workload: &Workload, mut parse: impl FnMut(&str)) -> f64 {
    for input in &workload.inputs {
        parse(black_box(input.as_str()));
    }
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for input in &workload.inputs {
        parse(black_box(input.as_str()));
    }
    let after = ALLOCATIONS.load(Ordering::Relaxed);
    (after - before) as f64 / workload.inputs.len() as f64
}

fn corpus_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("BENCH_CORPUS") {
        return PathBuf::from(directory);
    }
    let candidates = [
        "../../../../tests/wpt/dom",
        "../../../tests/wpt/dom",
        "../../tests/wpt/dom",
    ];
    candidates
        .iter()
        .map(PathBuf::from)
        .find(|directory| directory.is_dir())
        .unwrap_or_else(|| PathBuf::from("tests/wpt/dom"))
}

fn main() {
    let mut corpus = read_corpus(&corpus_directory());
    if corpus.is_empty() {
        eprintln!("warning: no WPT files found; set BENCH_CORPUS to a directory of .html files");
    }
    // Keep the run short: a sample of the corpus is enough for a throughput
    // number, and the files are parsed one by one.
    corpus.truncate(200);

    println!("# HTML parser benchmark");
    println!();
    println!(
        "One thread, release build, {RUN_SECONDS} seconds per parser and workload, \
         best effort on a quiet machine."
    );
    println!("Throughput is megabytes of input text per second. Higher is better.");
    println!("`html5gum` is a tokenizer only: it builds no tree.");

    let workloads = [
        Workload {
            name: "WPT tree construction cases".to_owned(),
            inputs: wpt_cases(),
        },
        Workload {
            name: "WPT dom corpus (200 files)".to_owned(),
            inputs: corpus,
        },
        Workload {
            name: "article".to_owned(),
            inputs: vec![article()],
        },
        Workload {
            name: "adoption agency".to_owned(),
            inputs: vec![adoption_agency()],
        },
        Workload {
            name: "table".to_owned(),
            inputs: vec![table()],
        },
        Workload {
            name: "nested".to_owned(),
            inputs: vec![nested()],
        },
    ];

    if let Ok(points) = std::env::var("BENCH_ALLOC_TRACE") {
        for (point, text) in TRACE_POINTS.iter().zip(points.split(',')) {
            if let Ok(number) = text.trim().parse::<usize>() {
                point.store(number, Ordering::Relaxed);
                TRACE_ON.store(1, Ordering::Relaxed);
            }
        }
    }
    let only = std::env::args().nth(1);
    if only.as_deref() == Some("tree") {
        // The first workload is the WPT suite; the tree report is about it.
        report_tree_cost(&workloads[0]);
        return;
    }
    if only.as_deref() == Some("allocs") {
        report_allocations(&workloads);
        return;
    }
    if only.as_deref() == Some("mem") {
        for workload in &workloads {
            report_memory(workload);
        }
        // The first workload is the WPT suite; its memory is the whole run.
        report_suite_memory(&workloads[0]);
        return;
    }
    let start = Instant::now();
    for workload in &workloads {
        if only
            .as_ref()
            .is_some_and(|name| !workload.name.contains(name.as_str()))
        {
            continue;
        }
        report(workload);
    }
    let total: Duration = start.elapsed();
    println!("\nTotal run: {:.1} s", total.as_secs_f64());
}
