use std::{
    cell::{Cell, OnceCell},
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, Ordering},
        mpsc,
    },
    thread,
};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopDefaultMode};
use objc2_core_graphics::{
    CGEvent, CGEventField as Field, CGEventFlags, CGEventTapInformation,
    CGEventTapLocation as Location, CGEventTapOptions, CGEventTapPlacement, CGEventTapProxy,
    CGEventType as Kind, CGGetEventTapList, CGMouseButton,
};
use objc2_foundation::{NSString, NSURL};
use wheelkit::{Action, Decision, Gesture, Sample, Settings, WheelEvent, filter};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

pub fn trusted() -> bool {
    // AXIsProcessTrusted takes no arguments and does not prompt.
    unsafe { AXIsProcessTrusted() }
}

struct Scroll<'a>(&'a CGEvent);

impl WheelEvent for Scroll<'_> {
    fn is_discrete(&self) -> bool {
        CGEvent::integer_value_field(Some(self.0), Field::ScrollWheelEventIsContinuous) == 0
            && CGEvent::integer_value_field(Some(self.0), Field::ScrollWheelEventScrollPhase) == 0
            && CGEvent::integer_value_field(Some(self.0), Field::ScrollWheelEventMomentumPhase) == 0
    }

    fn lines(&self) -> i64 {
        CGEvent::integer_value_field(Some(self.0), Field::ScrollWheelEventDeltaAxis1)
    }

    fn precise(&self) -> f64 {
        CGEvent::double_value_field(Some(self.0), Field::ScrollWheelEventFixedPtDeltaAxis1)
    }

    fn points(&self) -> i64 {
        CGEvent::integer_value_field(Some(self.0), Field::ScrollWheelEventPointDeltaAxis1)
    }

    fn set_vertical(&mut self, lines: i64, precise: f64, points: i64) {
        // Quartz may recalculate both secondary deltas when DeltaAxis1 changes.
        CGEvent::set_integer_value_field(Some(self.0), Field::ScrollWheelEventDeltaAxis1, lines);
        CGEvent::set_double_value_field(
            Some(self.0),
            Field::ScrollWheelEventFixedPtDeltaAxis1,
            precise,
        );
        CGEvent::set_integer_value_field(
            Some(self.0),
            Field::ScrollWheelEventPointDeltaAxis1,
            points,
        );
    }
}

struct Shared {
    settings: AtomicU16,
    sampling: AtomicBool,
    sample: Mutex<Sample>,
}

// Only the input thread accesses this state. The tap is invalidated before
// the context leaves the stack, including on failure to create its source.
struct Context {
    shared: Arc<Shared>,
    gesture: Cell<Gesture>,
    port: OnceCell<CFRetained<CFMachPort>>,
}

const SCROLL: u64 = 1 << Kind::ScrollWheel.0;
const MIDDLE: u64 =
    (1 << Kind::OtherMouseDown.0) | (1 << Kind::OtherMouseDragged.0) | (1 << Kind::OtherMouseUp.0);

pub fn mask(settings: Settings) -> u64 {
    let scroll = if settings.fixed || settings.reverse {
        SCROLL
    } else {
        0
    };
    scroll | if settings.gestures { MIDDLE } else { 0 }
}

struct LoopHandle(CFRetained<CFRunLoop>);
// SAFETY: CFRunLoopPerformBlock and CFRunLoopWakeUp explicitly support
// scheduling from another thread. No other run-loop operations cross threads.
unsafe impl Send for LoopHandle {}

pub struct Worker {
    pub mask: u64,
    shared: Arc<Shared>,
    handle: LoopHandle,
    thread: Option<thread::JoinHandle<()>>,
}

impl Worker {
    pub fn start(settings: Settings) -> Option<Self> {
        let mask = mask(settings);
        if mask == 0 {
            return None;
        }
        let shared = Arc::new(Shared {
            settings: AtomicU16::new(settings.pack()),
            sampling: AtomicBool::new(false),
            sample: Mutex::new(Sample::default()),
        });
        let state = shared.clone();
        let (ready, rx) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("WheelKit.Input".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let Some(run_loop) = CFRunLoop::current() else {
                    return;
                };
                let context = Context {
                    shared: state,
                    gesture: Cell::new(Gesture::Idle),
                    port: OnceCell::new(),
                };
                // SAFETY: this source runs only on this thread and the context
                // address is stable until the port has been invalidated.
                let port = unsafe {
                    CGEvent::tap_create(
                        Location::SessionEventTap,
                        CGEventTapPlacement::HeadInsertEventTap,
                        CGEventTapOptions::Default,
                        mask,
                        Some(callback),
                        ptr::from_ref(&context).cast_mut().cast(),
                    )
                };
                let Some(port) = port else { return };
                let Some(source) = CFMachPort::new_run_loop_source(None, Some(&port), 0) else {
                    port.invalidate();
                    return;
                };
                let port = context.port.get_or_init(|| port);
                let mode = unsafe { kCFRunLoopDefaultMode };
                run_loop.add_source(Some(&source), mode);
                CGEvent::tap_enable(port, true);
                if CGEvent::tap_is_enabled(port) && ready.send(LoopHandle(run_loop.clone())).is_ok()
                {
                    CFRunLoop::run();
                }
                port.invalidate();
                source.invalidate();
            })
            .ok()?;
        let handle = rx.recv().ok()?;
        Some(Self {
            mask,
            shared,
            handle,
            thread: Some(thread),
        })
    }

    pub fn has_stopped(&self) -> bool {
        self.thread
            .as_ref()
            .is_none_or(thread::JoinHandle::is_finished)
    }

    pub fn update(&self, settings: Settings) {
        self.shared
            .settings
            .store(settings.pack(), Ordering::Relaxed);
    }

    pub fn start_sample(&self) {
        *self.shared.sample.lock().unwrap() = Sample::default();
        self.shared.sampling.store(true, Ordering::Release);
    }

    pub fn stop_sample(&self) -> Sample {
        self.shared.sampling.store(false, Ordering::Release);
        std::mem::take(&mut *self.shared.sample.lock().unwrap())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Enqueue the stop, so even a pause immediately before run() is safe.
        let stop = RcBlock::new(|| {
            if let Some(current) = CFRunLoop::current() {
                current.stop();
            }
        });
        unsafe {
            self.handle
                .0
                .perform_block(kCFRunLoopDefaultMode.map(|mode| mode.as_ref()), Some(&stop));
        }
        self.handle.0.wake_up();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

unsafe extern "C-unwind" fn callback(
    proxy: CGEventTapProxy,
    kind: Kind,
    event: NonNull<CGEvent>,
    user: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: the worker owns this context for the lifetime of the tap.
    let context = unsafe { &*user.cast::<Context>() };
    if matches!(
        kind,
        Kind::TapDisabledByTimeout | Kind::TapDisabledByUserInput
    ) {
        context.gesture.set(Gesture::Idle);
        if let Some(port) = context.port.get() {
            CGEvent::tap_enable(port, true);
        }
        return event.as_ptr();
    }
    let e = unsafe { event.as_ref() };
    let shared = &context.shared;
    let settings = Settings::unpack(shared.settings.load(Ordering::Relaxed));
    if kind == Kind::ScrollWheel {
        if let Some(direction) = filter(&mut Scroll(e), settings) {
            if shared.sampling.load(Ordering::Acquire) {
                if let Ok(mut sample) = shared.sample.try_lock() {
                    sample.observe(direction);
                }
            }
        }
        return event.as_ptr();
    }
    if CGEvent::integer_value_field(Some(e), Field::MouseEventButtonNumber) != 2 {
        return event.as_ptr();
    }

    let point = CGEvent::location(Some(e));
    let mut gesture = context.gesture.get();
    let result = match kind {
        Kind::OtherMouseDown => gesture.down(
            point.x,
            point.y,
            CGEvent::flags(Some(e)).bits(),
            settings.gestures,
        ),
        Kind::OtherMouseDragged => gesture.drag(point.x, point.y),
        Kind::OtherMouseUp => gesture.up(point.x, point.y),
        _ => Decision::Pass,
    };
    context.gesture.set(gesture);
    match result {
        Decision::Pass => event.as_ptr(),
        Decision::Suppress => ptr::null_mut(),
        Decision::Trigger(action) => {
            execute(action);
            ptr::null_mut()
        }
        Decision::Click { flags } => {
            // Post the delayed down downstream of our own tap, then let the
            // physical up through. The pair keeps the modifier and click count.
            if let Some(down) =
                CGEvent::new_mouse_event(None, Kind::OtherMouseDown, point, CGMouseButton::Center)
            {
                CGEvent::set_flags(Some(&down), CGEventFlags::from_bits_retain(flags));
                CGEvent::set_integer_value_field(
                    Some(&down),
                    Field::MouseEventClickState,
                    CGEvent::integer_value_field(Some(e), Field::MouseEventClickState),
                );
                unsafe { CGEvent::tap_post_event(proxy, Some(&down)) };
            }
            event.as_ptr()
        }
    }
}

pub fn has_launchpad() -> bool {
    std::path::Path::new("/System/Applications/Launchpad.app").is_dir()
}

fn execute(action: Action) {
    match action {
        Action::Left | Action::Right => {
            let key = if action == Action::Left { 123 } else { 124 };
            let flags = CGEventFlags::MaskControl
                | CGEventFlags::MaskNumericPad
                | CGEventFlags::MaskSecondaryFn;
            if let (Some(down), Some(up)) = (
                CGEvent::new_keyboard_event(None, key, true),
                CGEvent::new_keyboard_event(None, key, false),
            ) {
                for event in [&*down, &*up] {
                    CGEvent::set_flags(Some(event), flags);
                    CGEvent::post(Location::HIDEventTap, Some(event));
                }
            }
        }
        Action::Overview | Action::Launcher => DispatchQueue::main().exec_async(move || {
            let path = if action == Action::Overview {
                "/System/Applications/Mission Control.app"
            } else if has_launchpad() {
                "/System/Applications/Launchpad.app"
            } else {
                "/System/Applications/Apps.app"
            };
            let app = NSURL::fileURLWithPath(&NSString::from_str(path));
            if !NSWorkspace::sharedWorkspace().openURL(&app) {
                objc2_app_kit::NSBeep();
            }
        }),
    }
}

/// Only checked when entering diagnostics. Listen-only taps cannot conflict.
pub fn other_filters() -> Option<usize> {
    let mut taps = [std::mem::MaybeUninit::<CGEventTapInformation>::uninit(); 128];
    let mut count = 0;
    let error =
        unsafe { CGGetEventTapList(taps.len() as u32, taps.as_mut_ptr().cast(), &mut count) };
    if error.0 != 0 {
        return None;
    }
    let mut others = 0;
    for tap in taps.iter().take(count as usize) {
        // SAFETY: CGGetEventTapList initialized count items on success.
        let tap = unsafe { tap.assume_init_ref() };
        if tap.enabled
            && tap.tappingProcess != std::process::id() as i32
            && tap.options == CGEventTapOptions::Default
            && tap.eventsOfInterest & SCROLL != 0
        {
            others += 1;
        }
    }
    Some(others)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_graphics::CGScrollEventUnit;

    fn wheel(y: i32) -> CFRetained<CGEvent> {
        CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 2, y, -2, 0).unwrap()
    }

    #[test]
    fn quartz_fields_preserve_horizontal_scrolling_and_modifiers() {
        for n in [1, 3, 7, -1, -5, 1] {
            let event = wheel(n);
            CGEvent::set_flags(Some(&event), CGEventFlags::MaskAlternate);
            let mut scroll = Scroll(&event);
            let y = -5 * i64::from(n.signum());
            filter(&mut scroll, Settings::default());
            assert_eq!(scroll.lines(), y);
            assert_eq!(scroll.precise(), y as f64);
            assert_eq!(scroll.points(), 10 * y);
            assert_eq!(CGEvent::flags(Some(&event)), CGEventFlags::MaskAlternate);
            assert_eq!(
                CGEvent::integer_value_field(Some(&event), Field::ScrollWheelEventDeltaAxis2),
                -2
            );
            assert_eq!(
                CGEvent::integer_value_field(Some(&event), Field::ScrollWheelEventPointDeltaAxis2),
                -20
            );
            assert_eq!(
                CGEvent::double_value_field(Some(&event), Field::ScrollWheelEventFixedPtDeltaAxis2),
                -2.
            );
        }
    }

    #[test]
    fn quartz_phases_and_continuous_wheels_pass_through() {
        for field in [
            Field::ScrollWheelEventIsContinuous,
            Field::ScrollWheelEventMomentumPhase,
            Field::ScrollWheelEventScrollPhase,
        ] {
            let event = wheel(2);
            CGEvent::set_integer_value_field(Some(&event), field, 1);
            let mut scroll = Scroll(&event);
            assert_eq!(filter(&mut scroll, Settings::default()), None);
            assert_eq!(scroll.lines(), 2);
        }
    }

    #[test]
    fn event_tap_subscribes_only_to_enabled_features() {
        let mut prefs = Settings::default();
        assert_eq!(mask(prefs), SCROLL | MIDDLE);
        prefs.gestures = false;
        assert_eq!(mask(prefs), SCROLL);
        prefs.reverse = false;
        prefs.fixed = false;
        assert_eq!(mask(prefs), 0);
        prefs.gestures = true;
        assert_eq!(mask(prefs), MIDDLE);
    }

    #[test]
    #[ignore = "macOS Quartz microbenchmark, no events posted"]
    fn quartz_cost() {
        use std::{hint::black_box, time::Instant};
        let e = wheel(1);
        let mut event = Scroll(&e);
        let settings = AtomicU16::new(Settings::default().pack());
        let mut rounds = [0.; 21];
        for round in &mut rounds {
            let start = Instant::now();
            for _ in 0..100_000 {
                let prefs = Settings::unpack(settings.load(Ordering::Relaxed));
                black_box(filter(&mut event, prefs));
            }
            *round = start.elapsed().as_nanos() as f64 / 100_000.;
            assert_eq!(event.lines(), 5);
        }
        rounds.sort_by(f64::total_cmp);
        println!(
            "Quartz read + filter + write (ns/event, median of 21 batches) {:.2}",
            rounds[10]
        );
    }
}
