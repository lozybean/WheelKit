//! Offline CPU benchmark. No display, synthetic OS input or timing per event.
use std::{hint::black_box, time::Instant};
use wheelkit::{Gesture, ScrollFilter, Settings, WheelEvent};

#[derive(Clone, Copy)]
struct Packet(bool, i64, f64, i64);
impl WheelEvent for Packet {
    fn is_discrete(&self) -> bool {
        self.0
    }
    fn lines(&self) -> i64 {
        self.1
    }
    fn precise(&self) -> f64 {
        self.2
    }
    fn points(&self) -> i64 {
        self.3
    }
    fn set_vertical(&mut self, y: i64, precise: f64, points: i64) {
        (self.1, self.2, self.3) = (y, precise, points);
    }
}

fn bench(name: &str, mut one: impl FnMut(usize)) {
    const N: usize = 1_000_000;
    for i in 0..100_000 {
        one(i);
    }
    let mut samples = [0.; 21];
    for sample in &mut samples {
        let start = Instant::now();
        for i in 0..N {
            one(i);
        }
        *sample = start.elapsed().as_nanos() as f64 / N as f64;
    }
    samples.sort_by(f64::total_cmp);
    println!("{name:22} {:6.2} ns/op (median of 21 batches)", samples[10]);
}

fn main() {
    let defaults = Settings::default();
    for (name, discrete, settings) in [
        ("reverse + fixed", true, defaults),
        (
            "reverse only",
            true,
            Settings {
                fixed: false,
                ..defaults
            },
        ),
        ("continuous bypass", false, defaults),
    ] {
        let processor = black_box(ScrollFilter::new(settings));
        bench(name, |i| {
            let n = [1, 2, 1, 5, -1, -2, -5, -1][i & 7];
            let mut p = black_box(Packet(discrete, n, n as f64, n * 10));
            processor.apply(&mut p);
            black_box(p);
        });
    }
    let reverse = black_box(ScrollFilter::new(Settings {
        fixed: false,
        ..defaults
    }));
    bench("sub-line reverse", |i| {
        let dy = if i & 1 == 0 { 0.125 } else { -0.125 };
        let mut p = black_box(Packet(true, 0, dy, 1));
        reverse.apply(&mut p);
        black_box(p);
    });
    bench("down + drag + up", |i| {
        let mut g = Gesture::Idle;
        black_box(g.down(0., 0., 0, true));
        black_box(g.drag(black_box((i % 44) as f64), 2.));
        black_box(g.up(1., 1.));
    });
}
