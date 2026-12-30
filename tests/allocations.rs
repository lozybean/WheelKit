//! Regression guard for the platform-independent event path only.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    hint::black_box,
};
use wheelkit::{Gesture, ScrollFilter, Settings, WheelEvent};

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: allocation and deallocation are forwarded to the same allocator,
// with the original layout. The thread-local counter needs no heap storage.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT.with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

struct Wheel(i64, f64, i64);

impl WheelEvent for Wheel {
    fn is_discrete(&self) -> bool {
        true
    }
    fn lines(&self) -> i64 {
        self.0
    }
    fn precise(&self) -> f64 {
        self.1
    }
    fn points(&self) -> i64 {
        self.2
    }
    fn set_vertical(&mut self, y: i64, precise: f64, points: i64) {
        *self = Self(y, precise, points);
    }
}

#[test]
fn no_heap_allocations_while_filtering_and_classifying() {
    let processor = ScrollFilter::new(Settings::default());
    let mut gesture = Gesture::Idle;
    let before = COUNT.with(Cell::get);
    for i in 0..100_000 {
        let config = Settings {
            fixed: i % 2 == 0,
            ..Settings::default()
        };
        let mut wheel = black_box(Wheel(i % 4, 0.25, 3));
        if i == 50_000 {
            processor.start_sample();
        }
        processor.update(config);
        processor.apply(&mut wheel);
        black_box(wheel);
        black_box(gesture.down(20., 10., 0, true));
        black_box(gesture.drag((i % 64) as f64, 12.));
        black_box(gesture.up(20., 10.));
    }
    let sample = processor.stop_sample();
    assert_eq!(sample.count, 50_000);
    assert_eq!(COUNT.with(Cell::get) - before, 0);
}
