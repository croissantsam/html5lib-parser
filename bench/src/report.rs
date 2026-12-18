//! Throughput report of the benchmark parsers.

use std::hint::black_box;
use std::time::Instant;

use html5ever::tendril::TendrilSink;
use html5ever::{ParseOpts, parse_document};
use html5lib_parser::{ParseOptions, parse_into};
use markup5ever_rcdom::RcDom;

use super::RUN_SECONDS;
use super::workloads::Workload;
use crate::tree::Tree;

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

    rows
}

pub(super) fn report(workload: &Workload) {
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
