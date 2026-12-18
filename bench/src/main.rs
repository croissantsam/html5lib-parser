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

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

mod allocator;
mod memory;
mod report;
mod tree;
mod tree_bench;
mod workloads;

// The case reader of the WPT test, so the bench reads the same files the same
// way as `tests/wpt.rs`.
#[path = "../../tests/support/dat.rs"]
mod dat;

use allocator::{TRACE_ON, TRACE_POINTS};
use memory::{report_allocations, report_memory, report_suite_memory, report_tree_cost};
use report::report;
use workloads::{
    Workload, adoption_agency, article, corpus_directory, nested, read_corpus, table, wpt_cases,
};

/// How long one parser runs on one workload, in seconds.
const RUN_SECONDS: f64 = 2.0;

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
