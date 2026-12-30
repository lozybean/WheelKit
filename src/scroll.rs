//! The main thread publishes a complete mode. The event thread only loads it
//! after ruling out trackpad, momentum and other continuous input.
use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering},
};

use crate::{Direction, Sample, Settings};

/// Only the vertical axis can be written. Each getter may cross the Quartz FFI.
pub trait WheelEvent {
    fn is_discrete(&self) -> bool;
    fn lines(&self) -> i64;
    fn precise(&self) -> f64;
    fn points(&self) -> i64;
    fn set_vertical(&mut self, lines: i64, precise: f64, points: i64);
}

// One snapshot contains distance (0 = system acceleration), direction,
// recording status, and a generation number for distinguishing sessions.
const DISTANCE: u32 = 0x0f;
const REVERSE: u32 = 0x10;
const RECORDING: u32 = 0x20;
const NEXT_SESSION: u32 = 0x40;
const OPTIONS: u32 = DISTANCE | REVERSE;

fn options(settings: Settings) -> u32 {
    let distance = if settings.fixed {
        u32::from(Settings::valid_lines(settings.lines.into()))
    } else {
        0
    };
    distance | if settings.reverse { REVERSE } else { 0 }
}

pub struct ScrollFilter {
    mode: AtomicU32,
    sample: Mutex<Sample>,
}

impl ScrollFilter {
    pub fn new(settings: Settings) -> Self {
        Self {
            mode: AtomicU32::new(options(settings)),
            sample: Mutex::default(),
        }
    }

    // Updates and sampling transitions have one writer (the AppKit thread).
    pub fn update(&self, settings: Settings) {
        let generation = self.mode.load(Ordering::Relaxed) & !OPTIONS;
        self.mode
            .store(generation | options(settings), Ordering::Relaxed);
    }

    pub fn start_sample(&self) {
        let mut sample = self.sample.lock().unwrap();
        *sample = Sample::default();
        let mode = self.mode.load(Ordering::Relaxed);
        // Restarting an active session also gets a new generation.
        let next = mode.wrapping_add(NEXT_SESSION) | RECORDING;
        self.mode.store(next, Ordering::Relaxed);
    }

    pub fn stop_sample(&self) -> Sample {
        let mut sample = self.sample.lock().unwrap();
        self.mode.fetch_and(!RECORDING, Ordering::Relaxed);
        std::mem::take(&mut *sample)
    }

    #[inline]
    pub fn apply(&self, event: &mut impl WheelEvent) -> Option<Direction> {
        if !event.is_discrete() {
            return None;
        }
        let mode = self.mode.load(Ordering::Relaxed);
        let direction = transform(event, mode)?;
        if mode & RECORDING != 0 {
            self.record(mode, direction);
        }
        Some(direction)
    }

    #[cold]
    fn record(&self, mode: u32, direction: Direction) {
        // The mutex publishes the sample. Never wait for the UI or append
        // an in-flight event to a later session after a quick stop/start.
        if let Ok(mut sample) = self.sample.try_lock() {
            if self.mode.load(Ordering::Relaxed) & !OPTIONS == mode & !OPTIONS {
                sample.observe(direction);
            }
        }
    }
}

/// Stateless entry point for individual packets.
#[inline]
pub fn filter(event: &mut impl WheelEvent, settings: Settings) -> Option<Direction> {
    if !event.is_discrete() {
        return None;
    }
    transform(event, options(settings))
}

#[inline]
fn direction(lines: i64, precise: impl FnOnce() -> f64, points: impl FnOnce() -> i64) -> i8 {
    if lines != 0 {
        return lines.signum() as i8;
    }
    let fine = precise();
    if fine > 0. {
        1
    } else if fine < 0. {
        -1
    } else {
        points().signum() as i8
    }
}

#[inline]
fn transform(event: &mut impl WheelEvent, mode: u32) -> Option<Direction> {
    let lines = event.lines();
    let distance = mode & DISTANCE;
    let reverse = mode & REVERSE != 0;
    if distance == 0 && reverse {
        // Quartz can recalculate the other deltas on write. Snapshot each
        // field exactly once, including fractional first packets.
        let precise = event.precise();
        let points = event.points();
        let before = direction(lines, || precise, || points);
        if before == 0 {
            return None;
        }
        event.set_vertical(lines.saturating_neg(), -precise, points.saturating_neg());
        return Some(Direction {
            before,
            after: -before,
        });
    }
    let before = direction(lines, || event.precise(), || event.points());
    if before == 0 {
        return None;
    }
    let after = if reverse { -before } else { before };
    if distance != 0 {
        let step = i64::from(after) * i64::from(distance);
        event.set_vertical(step, step as f64, step * 10);
    }
    Some(Direction { before, after })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_flight_events_cannot_cross_sampling_sessions() {
        let filter = ScrollFilter::new(Settings::default());
        let event = Direction {
            before: 1,
            after: -1,
        };
        filter.start_sample();
        let stale = filter.mode.load(Ordering::Relaxed);
        filter.stop_sample();
        filter.start_sample();
        filter.record(stale, event);
        assert_eq!(filter.stop_sample().count, 0);
    }
}
