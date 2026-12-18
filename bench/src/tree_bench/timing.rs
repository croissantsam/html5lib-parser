//! Timing helpers of the tree benchmark.

use std::hint::black_box;
use std::time::Instant;

/// How long one batch of an operation runs, in seconds.
const BATCH_SECONDS: f64 = 0.05;

/// How many batches one measurement takes. The median of them is reported.
const BATCHES: usize = 5;

/// Runs `op` for one batch and returns its seconds and its round count.
pub(super) fn time_batch(mut op: impl FnMut() -> usize) -> (f64, usize) {
    let mut rounds = 0;
    let mut sum = 0_usize;
    let start = Instant::now();
    loop {
        sum = sum.wrapping_add(op());
        rounds += 1;
        if start.elapsed().as_secs_f64() >= BATCH_SECONDS {
            break;
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    black_box(sum);
    (seconds, rounds)
}

/// Runs `op` `rounds` times and returns its seconds.
pub(super) fn run_rounds(rounds: usize, mut op: impl FnMut() -> usize) -> f64 {
    let start = Instant::now();
    let mut sum = 0_usize;
    for _ in 0..rounds {
        sum = sum.wrapping_add(op());
    }
    let seconds = start.elapsed().as_secs_f64();
    black_box(sum);
    seconds
}

/// Returns the median of the samples.
pub(super) fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(|left, right| left.total_cmp(right));
    samples[samples.len() / 2]
}

/// Runs `op` over `targets` items and returns the median nanoseconds per item.
///
/// One batch is short, so a single run is too noisy: the median of five
/// batches of 50 milliseconds is stable to a few percent.
pub(super) fn nanos_per_item(targets: usize, mut op: impl FnMut() -> usize) -> f64 {
    let items = targets.max(1) as f64;
    let samples = (0..BATCHES)
        .map(|_| {
            let (seconds, rounds) = time_batch(&mut op);
            seconds / (rounds as f64 * items)
        })
        .collect();
    median(samples) * 1e9
}

/// Times an insert pass and a remove pass that alternate, and returns the
/// nanoseconds per item of each.
pub(super) fn nanos_for_insert_remove(
    targets: usize,
    mut insert: impl FnMut() -> usize,
    mut remove: impl FnMut() -> usize,
) -> (f64, f64) {
    let items = targets.max(1) as f64;
    let mut inserts = Vec::with_capacity(BATCHES);
    let mut removes = Vec::with_capacity(BATCHES);
    for _ in 0..BATCHES {
        // The remove pass runs as many rounds as the insert pass, so every
        // node that went in comes out and the tree ends each batch as it
        // started.
        let (seconds, rounds) = time_batch(&mut insert);
        inserts.push(seconds / (rounds as f64 * items));
        let seconds = run_rounds(rounds, &mut remove);
        removes.push(seconds / (rounds as f64 * items));
    }
    (median(inserts) * 1e9, median(removes) * 1e9)
}
