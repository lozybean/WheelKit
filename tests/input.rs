use std::cell::Cell;
use wheelkit::{Action::*, Decision::*, *};

#[derive(Default)]
struct Packet {
    continuous: bool,
    phase: bool,
    momentum: bool,
    y: (i64, f64, i64),
    extra_reads: Cell<u32>,
    writes: u32,
}

impl Packet {
    fn new(y: (i64, f64, i64)) -> Self {
        Self {
            y,
            ..Self::default()
        }
    }
}

impl WheelEvent for Packet {
    fn is_discrete(&self) -> bool {
        !self.continuous && !self.phase && !self.momentum
    }
    fn lines(&self) -> i64 {
        self.y.0
    }
    fn precise(&self) -> f64 {
        self.extra_reads.set(self.extra_reads.get() + 1);
        self.y.1
    }
    fn points(&self) -> i64 {
        self.extra_reads.set(self.extra_reads.get() + 1);
        self.y.2
    }
    fn set_vertical(&mut self, lines: i64, precise: f64, points: i64) {
        self.y = (lines, precise, points);
        self.writes += 1;
    }
}

#[test]
fn live_filter_updates_all_modes_and_speeds() {
    let processor = ScrollFilter::new(Settings::default());
    for flags in 0..8 {
        for lines in 1..=8 {
            let s = Settings {
                reverse: flags & 1 != 0,
                fixed: flags & 2 != 0,
                gestures: flags & 4 != 0,
                lines,
            };
            processor.update(s);
            for n in [-3, 3] {
                let mut e = Packet::new((n, n as f64, 10 * n));
                processor.apply(&mut e);
                let scaled = if s.fixed {
                    n.signum() * i64::from(lines)
                } else {
                    n
                };
                let wanted = if s.reverse { -scaled } else { scaled };
                assert_eq!(e.y, (wanted, wanted as f64, wanted * 10));
                assert_eq!(e.writes, u32::from(s.reverse || s.fixed));
            }
        }
    }
    for n in [isize::MIN, -1, 0, 9, 257, isize::MAX] {
        assert_eq!(Settings::valid_lines(n), 5);
    }
}

#[test]
fn fixed_distance_starts_with_first_event_and_changes_direction_immediately() {
    for n in [1, 1, 3, 9, -1, -3, -1, 2, -1, 1] {
        let mut e = Packet::new((n, 0.25, 2));
        let d = filter(&mut e, Settings::default()).unwrap();
        let step = -n.signum() * 5;
        assert_eq!(e.y, (step, step as f64, step * 10));
        assert_eq!(e.writes, 1);
        assert_eq!(
            d,
            Direction {
                before: n.signum() as i8,
                after: step.signum() as i8
            }
        );
        assert_eq!(e.extra_reads.get(), 0);
    }
}

#[test]
fn discrete_tiny_first_packet_uses_fraction_then_point_fallback() {
    for (fields, expected) in [
        ((0, 0.125, -2), -5),
        ((0, -0.125, 1), 5),
        ((0, 0., 1), -5),
        ((0, 0., -1), 5),
    ] {
        let mut e = Packet::new(fields);
        filter(&mut e, Settings::default());
        assert_eq!(e.y, (expected, expected as f64, expected * 10));
    }
}

#[test]
fn both_switches_are_independent_and_every_speed_is_supported() {
    for lines in 1..=8 {
        for n in [-7, -1, 1, 12] {
            let mut e = Packet::new((n, 0., 0));
            let s = Settings {
                fixed: true,
                reverse: false,
                lines,
                gestures: false,
            };
            filter(&mut e, s);
            let y = n.signum() * i64::from(lines);
            assert_eq!(e.y, (y, y as f64, y * 10));
        }
    }
    let mut e = Packet::new((-1, -0.25, -2));
    let mut s = Settings {
        fixed: false,
        ..Settings::default()
    };
    filter(&mut e, s);
    assert_eq!(e.y, (1, 0.25, 2));
    s.reverse = false;
    filter(&mut e, s);
    assert_eq!(e.writes, 1);
}

#[test]
fn continuous_phase_momentum_and_horizontal_are_untouched() {
    for bits in 0..8 {
        let mut e = Packet {
            continuous: bits & 1 != 0,
            phase: bits & 2 != 0,
            momentum: bits & 4 != 0,
            ..Packet::new(if bits == 0 { (0, 0., 0) } else { (1, 1., 10) })
        };
        assert_eq!(filter(&mut e, Settings::default()), None);
        assert_eq!(e.writes, 0);
    }
}

#[test]
fn reverse_keeps_system_acceleration_and_fractional_precision() {
    let settings = Settings {
        fixed: false,
        ..Settings::default()
    };
    for (n, fraction, points) in [(0, 0.125, 1), (0, 0., -3), (3, 7.35, 73), (-9, -19.5, -195)] {
        let mut e = Packet::new((n, fraction, points));
        filter(&mut e, settings);
        assert_eq!(e.y, (-n, -fraction, -points));
        assert_eq!(e.extra_reads.get(), 2, "read each secondary field once");
    }
    let mut extreme = Packet::new((i64::MIN, -1., i64::MIN));
    filter(&mut extreme, settings);
    assert_eq!(extreme.y, (i64::MAX, 1., i64::MAX));
}

#[test]
fn middle_click_survives_small_movements_and_keeps_flags() {
    let mut g = Gesture::Idle;
    assert_eq!(g.down(-200., 123., 0x2_0000, true), Suppress);
    assert_eq!(g.drag(-223.9, 145.), Suppress);
    assert_eq!(g.up(-201., 124.), Click { flags: 0x2_0000 });
    assert_eq!(g.up(-201., 124.), Pass);
}

#[test]
fn dominant_axis_fires_once_even_when_drag_changes_direction() {
    for (x, y, action) in [
        (-24., 9., Left),
        (30., -24., Right),
        (0., -24., Overview),
        (25., 25., Launcher),
    ] {
        let mut g = Gesture::Idle;
        assert_eq!(g.down(0., 0., 0, true), Suppress);
        assert_eq!(g.drag(x, y), Trigger(action));
        assert_eq!(g.drag(-100., 65.), Suppress);
        assert_eq!(g.up(0., 0.), Suppress);
        assert_eq!(g.drag(x, y), Pass);
    }
}

#[test]
fn fast_swipe_can_trigger_on_release_and_new_down_recovers_from_lost_up() {
    let mut g = Gesture::Idle;
    g.down(0., 0., 0, true);
    assert_eq!(g.up(-25., 0.), Trigger(Left));
    g.down(0., 0., 0, true);
    assert_eq!(g.drag(26., 10.), Trigger(Right));
    g.down(10., 10., 2, true);
    assert_eq!(g.up(12., 12.), Click { flags: 2 });
}

#[test]
fn disabled_gestures_pass_all_events() {
    let mut g = Gesture::Idle;
    assert_eq!(g.down(0., 0., 0, false), Pass);
    assert_eq!(g.drag(0., -200.), Pass);
    assert_eq!(g.up(50., 0.), Pass);
}

#[test]
fn sample_counts_changes_across_ring_wrap_and_preserves_order() {
    let mut sample = Sample::default();
    let mut sequence = vec![];
    for i in 0..41 {
        let before = if i % 3 == 0 { 1 } else { -1 };
        let d = Direction {
            before,
            after: -before,
        };
        sequence.push(d);
        sample.observe(d);
    }
    assert_eq!(sample.count, 41);
    assert_eq!(sample.changes, 27);
    assert_eq!(sample.recent().collect::<Vec<_>>(), &sequence[25..]);
}

#[test]
fn live_filter_skips_continuous_and_reads_only_required_fields() {
    let processor = ScrollFilter::new(Settings::default());
    processor.start_sample();
    let mut e = Packet::new((1, 0.125, 1));
    e.continuous = true;
    assert_eq!(processor.apply(&mut e), None);
    assert_eq!(e.writes, 0);
    assert_eq!(e.extra_reads.get(), 0);
    for (fields, reads) in [
        ((1, 0.25, 2), 0),
        ((0, -0.5, 1), 1),
        ((0, 0., 2), 2),
        ((0, 0., 0), 2),
    ] {
        let mut packet = Packet::new(fields);
        processor.apply(&mut packet);
        assert_eq!(packet.extra_reads.get(), reads);
    }
    let result = processor.stop_sample();
    assert_eq!(result.count, 3);
    assert_eq!(result.changes, 2);
}

#[test]
fn configuration_updates_preserve_active_diagnostics_but_restarting_resets_them() {
    let processor = ScrollFilter::new(Settings::default());
    let mut event = Packet::new((1, 1., 10));
    processor.apply(&mut event);
    assert_eq!(processor.stop_sample().count, 0);
    processor.start_sample();
    processor.apply(&mut event);
    processor.update(Settings {
        reverse: false,
        ..Settings::default()
    });
    processor.apply(&mut event);
    let result = processor.stop_sample();
    assert_eq!(
        result.recent().collect::<Vec<_>>(),
        [
            Direction {
                before: -1,
                after: 1
            },
            Direction {
                before: 1,
                after: 1
            },
        ]
    );
    processor.start_sample();
    processor.apply(&mut event);
    processor.start_sample();
    assert_eq!(processor.stop_sample().count, 0);
    assert_eq!(processor.stop_sample().count, 0);
}
