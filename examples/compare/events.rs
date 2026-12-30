//! Quartz harness. All three taps and the sender live on the same run loop.
//! The monitor never consumes events from another process.
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, CGPoint, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField as Field, CGEventFlags, CGEventSource, CGEventSourceStateID,
    CGEventTapCallBack, CGEventTapInformation, CGEventTapLocation as Location, CGEventTapOptions,
    CGEventTapPlacement as Order, CGEventTapProxy, CGEventType as Kind, CGGetEventTapList,
    CGScrollEventUnit,
};
use std::{
    cell::Cell,
    ffi::c_void,
    ptr::{self, NonNull},
    time::{Duration, Instant},
};

use super::{Result, check_cancel, report::Timing};

const SCROLL: u64 = 1 << Kind::ScrollWheel.0;

pub fn filters() -> Result<Vec<i32>> {
    let mut taps = [std::mem::MaybeUninit::<CGEventTapInformation>::uninit(); 512];
    let mut count = 0;
    // SAFETY: the output array has room for exactly the supplied capacity.
    let result =
        unsafe { CGGetEventTapList(taps.len() as u32, taps.as_mut_ptr().cast(), &mut count) };
    if result.0 != 0 || count as usize >= taps.len() {
        return Err("无法完整查询滚轮监听列表。".into());
    }
    let mut pids = Vec::new();
    for tap in &taps[..count as usize] {
        let t = unsafe { tap.assume_init_ref() };
        if t.enabled
            && t.options == CGEventTapOptions::Default
            && t.eventsOfInterest & SCROLL != 0
            && t.tappingProcess != std::process::id() as i32
        {
            pids.push(t.tappingProcess);
        }
    }
    Ok(pids)
}

pub fn validate_target(pid: i32) -> Result<()> {
    let actual = filters()?;
    if actual != [pid] {
        return Err(format!("预期仅 PID {pid} 接管滚轮，当前为 {actual:?}。请检查辅助功能权限、暂停状态或其他过滤器。").into());
    }
    Ok(())
}

#[derive(Clone, Copy, Default)]
struct Trace {
    tag: i64,
    start: Option<Instant>,
    received: Option<(Instant, i64)>,
    interference: bool,
    failed: bool,
}

thread_local! { static TRACE: Cell<Trace> = Cell::new(Trace::default()); }

fn ours(event: &CGEvent, tag: i64) -> bool {
    tag != 0
        && CGEvent::integer_value_field(Some(event), Field::EventSourceUserData) == tag
        && CGEvent::integer_value_field(Some(event), Field::EventSourceUnixProcessID)
            == i64::from(std::process::id())
}

unsafe extern "C-unwind" fn observe(
    _: CGEventTapProxy,
    kind: Kind,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    if kind == Kind::ScrollWheel {
        let mut t = TRACE.get();
        // SAFETY: borrowed only during this Quartz callback.
        if ours(unsafe { event.as_ref() }, t.tag) {
            t.start = Some(Instant::now());
        } else {
            t.interference = true;
        }
        TRACE.set(t);
    }
    event.as_ptr()
}

unsafe extern "C-unwind" fn consume(
    _: CGEventTapProxy,
    kind: Kind,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    let at = Instant::now();
    if kind == Kind::ScrollWheel {
        let mut t = TRACE.get();
        let e = unsafe { event.as_ref() };
        if ours(e, t.tag) {
            t.received = Some((
                at,
                CGEvent::integer_value_field(Some(e), Field::ScrollWheelEventDeltaAxis1),
            ));
            TRACE.set(t);
            return ptr::null_mut();
        }
    }
    event.as_ptr()
}

unsafe extern "C-unwind" fn guard(
    _: CGEventTapProxy,
    kind: Kind,
    event: NonNull<CGEvent>,
    _: *mut c_void,
) -> *mut CGEvent {
    let t = TRACE.get();
    if kind == Kind::ScrollWheel && ours(unsafe { event.as_ref() }, t.tag) {
        TRACE.set(Trace { failed: true, ..t });
        return ptr::null_mut();
    }
    event.as_ptr()
}

struct Tap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
}

impl Tap {
    fn new(location: Location, order: Order, callback: CGEventTapCallBack) -> Result<Self> {
        let run_loop = CFRunLoop::current().ok_or("无法取得主线程事件循环。")?;
        // SAFETY: static callbacks, no user pointer and only scroll events.
        let port = unsafe {
            CGEvent::tap_create(
                location,
                order,
                CGEventTapOptions::Default,
                SCROLL,
                callback,
                ptr::null_mut(),
            )
        }
        .ok_or("无法创建测试监听。请在辅助功能里允许启动此工具的终端，重开终端后重试。")?;
        let source =
            CFMachPort::new_run_loop_source(None, Some(&port), 0).ok_or("创建事件源失败。")?;
        run_loop.add_source(Some(&source), unsafe { kCFRunLoopDefaultMode });
        CGEvent::tap_enable(&port, true);
        Ok(Self { port, source })
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        self.port.invalidate();
        self.source.invalidate();
    }
}

pub struct Probe {
    taps: [Tap; 3],
    source: CFRetained<CGEventSource>,
    tag: i64,
}

impl Probe {
    pub fn new() -> Result<Self> {
        let source =
            CGEventSource::new(CGEventSourceStateID::Private).ok_or("无法创建测试事件源。")?;
        CGEventSource::set_local_events_suppression_interval(Some(&source), 0.);
        let taps = [
            Tap::new(
                Location::AnnotatedSessionEventTap,
                Order::TailAppendEventTap,
                Some(guard),
            )?,
            Tap::new(
                Location::SessionEventTap,
                Order::TailAppendEventTap,
                Some(consume),
            )?,
            Tap::new(
                Location::HIDEventTap,
                Order::HeadInsertEventTap,
                Some(observe),
            )?,
        ];
        let probe = Self {
            taps,
            source,
            tag: i64::from(std::process::id()) << 32,
        };
        probe.ready()?;
        Ok(probe)
    }

    fn ready(&self) -> Result<()> {
        check_cancel()?;
        if self
            .taps
            .iter()
            .any(|tap| !CGEvent::tap_is_enabled(&tap.port))
        {
            return Err("测试监听失效，已停止发送。".into());
        }
        Ok(())
    }

    pub fn reset(&self) {
        TRACE.set(Trace::default());
    }

    pub fn check(&self) -> Result<()> {
        self.ready()?;
        let t = TRACE.get();
        if t.interference {
            return Err("检测到外部滚轮输入，请在测试时暂停使用鼠标和触控板。".into());
        }
        if t.failed {
            return Err("测试事件越过了采样点，已由备用监听拦截。".into());
        }
        Ok(())
    }

    pub fn send(&mut self, y: i32) -> Result<Timing> {
        self.check()?;
        self.tag += 1;
        CGEventSource::set_user_data(Some(&self.source), self.tag);
        let e = CGEvent::new_scroll_wheel_event2(
            Some(&self.source),
            CGScrollEventUnit::Line,
            1,
            y,
            0,
            0,
        )
        .ok_or("无法创建滚动事件。")?;
        CGEvent::set_flags(Some(&e), CGEventFlags::empty());
        CGEvent::set_location(Some(&e), CGPoint::new(100., 4.));
        CGEvent::set_integer_value_field(Some(&e), Field::EventSourceUserData, self.tag);
        TRACE.set(Trace {
            tag: self.tag,
            ..Trace::default()
        });
        let deadline = Instant::now() + Duration::from_millis(500);
        CGEvent::post(Location::HIDEventTap, Some(&e));
        loop {
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.005, true);
            let t = TRACE.get();
            if let (Some(start), Some((end, output))) = (t.start, t.received) {
                return Ok(Timing {
                    output,
                    micros: end.saturating_duration_since(start).as_secs_f64() * 1e6,
                });
            }
            if t.failed || Instant::now() >= deadline {
                self.check()?;
                return Err("500 ms 内没有收到完整的测试事件，已停止发送。".into());
            }
        }
    }
}
