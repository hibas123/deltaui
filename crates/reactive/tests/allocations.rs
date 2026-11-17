//! Running effects again allocates nothing once they have run (PERF-09): marking reuses its
//! work list, the source sets are emptied in place and refilled, the queue keeps its room.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use deltaui_reactive::{batch, create_root, effect, memo, signal};

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn effects_run_again_without_allocating() {
    let ((a, b, runs), _owner) = create_root(|| {
        let a = signal(0u32);
        let b = signal(0u32);
        let sum = memo(move || a.get() + b.get());
        let runs = Rc::new(Cell::new(0u32));
        for _ in 0..1000 {
            let runs = runs.clone();
            effect(move || {
                // Two sources, one through a memo.
                let _ = sum.get() + a.get();
                runs.set(runs.get() + 1);
            });
        }
        (a, b, runs)
    });
    // Warm up: the buffers grow to their size once.
    a.set(1);
    b.set(1);
    let before = ALLOCS.load(Relaxed);
    let runs_before = runs.get();
    for i in 2..12 {
        a.set(i);
        batch(|| {
            a.set(i + 100);
            b.set(i);
        });
    }
    let allocs = ALLOCS.load(Relaxed) - before;
    assert_eq!(
        runs.get() - runs_before,
        20 * 1000,
        "every write ran every effect"
    );
    assert_eq!(allocs, 0, "{allocs} allocations for 20,000 effect runs");
}
