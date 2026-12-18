//! Allocation counting and tracing for the benchmark.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Counts the bytes that are allocated, so the benchmark can report the memory
/// of a parse.
struct CountingAllocator;

pub(super) static CURRENT: AtomicUsize = AtomicUsize::new(0);
pub(super) static PEAK: AtomicUsize = AtomicUsize::new(0);
pub(super) static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// Set when any trace point is active.
pub(super) static TRACE_ON: AtomicUsize = AtomicUsize::new(0);

/// Set while a trace is taken, so the trace of a trace does not recurse.
static TRACING: AtomicUsize = AtomicUsize::new(0);

/// The allocation numbers to trace, from `BENCH_ALLOC_TRACE`. Zero is off.
pub(super) static TRACE_POINTS: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];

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

// SAFETY: every method delegates to the system allocator with the same layout,
// and updates the atomic counters. The counters stay correct on any thread.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller gives a valid layout, and the system allocator
        // owns the memory this returns.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            count_allocation(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the pointer and layout come from a previous allocation of
        // this allocator.
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller gives a valid pointer and layout, and `new_size`
        // is the new size of the block.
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
