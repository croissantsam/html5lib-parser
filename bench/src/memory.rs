//! Memory and allocation reports of the benchmark.

use std::hint::black_box;
use std::sync::atomic::Ordering;

use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use html5lib_parser::{ParseOptions, parse_into};
use markup5ever_rcdom::RcDom;

use super::allocator::{ALLOCATIONS, CURRENT, PEAK};
use super::tree_bench;
use super::workloads::Workload;
use crate::tree::Tree;

/// One parser of the memory report: its name and its measuring function.
type MemoryParser = (&'static str, fn(&str) -> (usize, usize));

/// Runs one parse and returns the bytes it kept, and the peak it reached.
pub(super) fn memory_of<R>(input: &str, mut parse: impl FnMut(&str) -> R) -> (usize, usize) {
    let before = CURRENT.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let result = parse(black_box(input));
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(before);
    let kept = CURRENT.load(Ordering::Relaxed).saturating_sub(before);
    black_box(&result);
    drop(result);
    (kept, peak)
}

pub(super) fn report_memory(workload: &Workload) {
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
pub(super) fn memory_of_suite<R>(
    inputs: &[String],
    mut parse: impl FnMut(&str) -> R,
) -> (usize, usize) {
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

pub(super) fn suite_memory_ours(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, |input| {
        parse_into(Tree::new(), input, ParseOptions::default())
    })
}

pub(super) fn suite_memory_html5ever(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, |input| {
        parse_document(RcDom::default(), ParseOpts::default()).one(input)
    })
}

pub(super) fn suite_memory_scraper(inputs: &[String]) -> (usize, usize) {
    memory_of_suite(inputs, scraper::Html::parse_document)
}

/// Reports the memory of a whole suite: every tree stays alive at the same time.
pub(super) fn report_suite_memory(workload: &Workload) {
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
pub(super) fn report_tree_cost(workload: &Workload) {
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
pub(super) fn report_allocations(workloads: &[Workload]) {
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
pub(super) fn allocations_per_input(workload: &Workload, mut parse: impl FnMut(&str)) -> f64 {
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
