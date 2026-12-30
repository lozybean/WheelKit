//! Platform-independent input policy. No AppKit objects, timers or heap work here.
mod scroll;
pub use scroll::{ScrollFilter, WheelEvent, filter};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub reverse: bool,
    pub fixed: bool,
    pub lines: u8,
    pub gestures: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            reverse: true,
            fixed: true,
            lines: 5,
            gestures: true,
        }
    }
}

impl Settings {
    pub fn valid_lines(lines: isize) -> u8 {
        if (1..=8).contains(&lines) {
            lines as u8
        } else {
            5
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Direction {
    pub before: i8,
    pub after: i8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Left,
    Right,
    Overview,
    Launcher,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Pass,
    Suppress,
    Click { flags: u64 },
    Trigger(Action),
}

#[derive(Clone, Copy, Debug, Default)]
pub enum Gesture {
    #[default]
    Idle,
    Armed {
        x: f64,
        y: f64,
        flags: u64,
    },
    Fired,
}

impl Gesture {
    pub const THRESHOLD: f64 = 24.0;

    pub fn down(&mut self, x: f64, y: f64, flags: u64, enabled: bool) -> Decision {
        if !enabled {
            *self = Self::Idle;
            return Decision::Pass;
        }
        *self = Self::Armed { x, y, flags };
        Decision::Suppress
    }

    pub fn drag(&mut self, x: f64, y: f64) -> Decision {
        match *self {
            Self::Idle => Decision::Pass,
            Self::Fired => Decision::Suppress,
            Self::Armed { x: ox, y: oy, .. } => {
                let (dx, dy) = (x - ox, y - oy);
                if dx.abs().max(dy.abs()) < Self::THRESHOLD {
                    return Decision::Suppress;
                }
                *self = Self::Fired;
                // Quartz display coordinates grow downwards.
                Decision::Trigger(if dx.abs() > dy.abs() {
                    if dx < 0.0 {
                        Action::Left
                    } else {
                        Action::Right
                    }
                } else if dy < 0.0 {
                    Action::Overview
                } else {
                    Action::Launcher
                })
            }
        }
    }

    pub fn up(&mut self, x: f64, y: f64) -> Decision {
        // A short fast swipe may deliver its first large displacement on up.
        let result = self.drag(x, y);
        match std::mem::take(self) {
            Self::Armed { flags, .. } => Decision::Click { flags },
            _ => result,
        }
    }
}

/// Keep only the most recent directions, never cursor coordinates or timing.
#[derive(Debug, Default)]
pub struct Sample {
    pub count: usize,
    pub changes: usize,
    history: [Option<Direction>; 16],
}

impl Sample {
    pub fn observe(&mut self, direction: Direction) {
        let len = self.history.len();
        if self.count > 0
            && self.history[(self.count - 1) % len]
                .is_some_and(|last| last.before != direction.before)
        {
            self.changes += 1;
        }
        self.history[self.count % len] = Some(direction);
        self.count += 1;
    }

    pub fn recent(&self) -> impl Iterator<Item = Direction> + '_ {
        let len = self.history.len();
        (self.count.saturating_sub(len)..self.count).filter_map(move |i| self.history[i % len])
    }
}
