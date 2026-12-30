#[path = "events.rs"]
mod events;

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_core_foundation::{CFRunLoop, kCFRunLoopDefaultMode};
use objc2_foundation::{NSAppleEventDescriptor, NSArray, NSString, NSURL, ns_string};

use super::report::{self, BURST_LEN, BURSTS, ORDER, Round, TOTAL, Usage};
use events::{Probe, validate_target};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type App = Retained<NSRunningApplication>;

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn interrupted(_: i32) {
    STOP.store(true, Ordering::Relaxed);
}

fn check_cancel() -> Result<()> {
    if STOP.load(Ordering::Relaxed) {
        return Err("用户中止。".into());
    }
    Ok(())
}

fn pump(seconds: f64) {
    autoreleasepool(|_| {
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, seconds, false);
    });
}

fn wait_until(deadline: Instant) -> Result<()> {
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        check_cancel()?;
        pump(left.as_secs_f64().min(0.1));
    }
    Ok(())
}

fn current() -> Result<Option<App>> {
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(ns_string!(
        "local.wheelkit.mouse"
    ));
    match apps.count() {
        0 => Ok(None),
        1 => Ok(Some(apps.objectAtIndex(0))),
        _ => Err("有多个 WheelKit 正在运行，请先只保留旧版。".into()),
    }
}

fn verify_path(app: &App, path: &Path) -> Result<()> {
    let actual = app
        .bundleURL()
        .and_then(|url| url.path())
        .ok_or("无法确认应用路径。")?;
    if PathBuf::from(actual.to_string()).canonicalize()? != path {
        return Err(
            format!("检测到另一个 WheelKit 副本，未操作该进程。实际路径为 {actual}。").into(),
        );
    }
    Ok(())
}

fn stop(app: &App) -> Result<()> {
    if app.isTerminated() {
        return Ok(());
    }
    if !app.terminate() {
        return Err("无法正常退出 WheelKit。".into());
    }
    for _ in 0..100 {
        pump(0.05);
        if app.isTerminated() && current()?.is_none() {
            return Ok(());
        }
    }
    Err("等待 WheelKit 正常退出超时，未强制退出。".into())
}

fn launch(path: &Path, testing: bool) -> Result<App> {
    if current()?.is_some() {
        return Err("启动前检测到另一个 WheelKit。".into());
    }
    let config = NSWorkspaceOpenConfiguration::configuration();
    config.setAddsToRecentItems(false);
    config.setActivates(false);
    config.setCreatesNewApplicationInstance(true);
    // The same login event is understood by the Swift and Rust versions.
    let event = NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
        u32::from_be_bytes(*b"aevt"), u32::from_be_bytes(*b"oapp"), None, -1, 0,
    );
    event.setParamDescriptor_forKeyword(
        &NSAppleEventDescriptor::descriptorWithEnumCode(u32::from_be_bytes(*b"lgit")),
        u32::from_be_bytes(*b"prdt"),
    );
    config.setAppleEvent(Some(&event));
    if testing {
        // NSArgumentDomain is volatile. No defaults write or login registration.
        let options = [
            "-reverse",
            "YES",
            "-fixed",
            "YES",
            "-lines",
            "5",
            "-gestures",
            "YES",
        ];
        config.setArguments(&NSArray::from_retained_slice(
            &options.map(NSString::from_str),
        ));
    }
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str().ok_or("应用路径无效。")?));
    NSWorkspace::sharedWorkspace()
        .openApplicationAtURL_configuration_completionHandler(&url, &config, None);
    for _ in 0..200 {
        pump(0.05);
        if let Some(app) = current()? {
            verify_path(&app, path)?;
            return Ok(app);
        }
    }
    Err(format!("未能启动 {}，请检查签名及系统安全提示。", path.display()).into())
}

struct Snapshot {
    at: Instant,
    ticks: u64,
    memory: f64,
    rss: f64,
}

impl Snapshot {
    fn get(pid: i32) -> Result<Self> {
        let mut stats = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
        // SAFETY: RUSAGE_INFO_V4 fixes the size and layout of the output buffer.
        if unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, stats.as_mut_ptr().cast()) }
            != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let s = unsafe { stats.assume_init() };
        Ok(Self {
            at: Instant::now(),
            ticks: s.ri_user_time + s.ri_system_time,
            memory: s.ri_phys_footprint as f64 / 1048576.,
            rss: s.ri_resident_size as f64 / 1048576.,
        })
    }

    fn record(&self, u: &mut Usage) {
        u.memory_mib.push(self.memory);
        u.rss_mib.push(self.rss);
    }

    fn finish(&self, pid: i32, u: &mut Usage) -> Result<()> {
        let end = Self::get(pid)?;
        let mut scale = mach2::mach_time::mach_timebase_info { numer: 0, denom: 0 };
        if unsafe { mach2::mach_time::mach_timebase_info(&mut scale) } != 0 || scale.denom == 0 {
            return Err("无法取得时钟换算比例。".into());
        }
        end.record(u);
        u.wall_s = end.at.duration_since(self.at).as_secs_f64();
        u.cpu_s = end.ticks.checked_sub(self.ticks).ok_or("进程计时异常。")? as f64
            * f64::from(scale.numer)
            / f64::from(scale.denom)
            / 1e9;
        Ok(())
    }
}

fn measure(pid: i32, probe: &mut Probe) -> Result<Round> {
    let mut round = Round::default();
    round.packets.reserve(TOTAL);
    wait_until(Instant::now() + Duration::from_secs(3))?;
    validate_target(pid)?;
    probe.reset();
    // Never mix warm-up with the timed packets.
    for i in 0..16 {
        let packet = probe.send(if i < 8 { 1 } else { -1 })?;
        if packet.output != if i < 8 { -5 } else { 5 } {
            return Err("预热结果不符合预期。请确认已启用反转并固定为每格 5 行。".into());
        }
        wait_until(Instant::now() + Duration::from_millis(15))?;
    }
    println!("  静置 15 秒，采集 CPU 与内存");
    let idle = Snapshot::get(pid)?;
    for sec in 1..=15 {
        wait_until(idle.at + Duration::from_secs(sec))?;
        if sec < 15 {
            Snapshot::get(pid)?.record(&mut round.idle);
        }
        probe.check()?;
    }
    idle.finish(pid, &mut round.idle)?;
    validate_target(pid)?;
    println!("  测量 12 组短滚动与首格延迟");
    for i in 0..BURSTS * BURST_LEN {
        if i % BURST_LEN == 0 {
            wait_until(Instant::now() + Duration::from_millis(600))?;
        }
        let next = Instant::now() + Duration::from_secs_f64(1. / 60.);
        round.packets.push(probe.send(report::input(i))?);
        wait_until(next)?;
    }
    validate_target(pid)?;
    println!("  测量 720 次连续滚动");
    let active = Snapshot::get(pid)?;
    for i in BURSTS * BURST_LEN..TOTAL {
        let next = Instant::now() + Duration::from_micros(12500);
        round.packets.push(probe.send(report::input(i))?);
        if (i + 1) % 80 == 0 && i + 1 < TOTAL {
            Snapshot::get(pid)?.record(&mut round.busy);
        }
        wait_until(next)?;
    }
    active.finish(pid, &mut round.busy)?;
    probe.check()?;
    validate_target(pid)?;
    if round.busy.wall_s > 10.0 || round.idle.wall_s > 16.0 {
        return Err("采样节奏明显偏离目标，请关闭高负载任务再试。".into());
    }
    Ok(round)
}

fn compare(old: &Path, new: &Path, out: &Path, probe: &mut Probe) -> Result<()> {
    let mut csv = File::create(out.join("events.csv"))?;
    writeln!(csv, "round,version,phase,index,input,output,latency_us")?;
    let mut usage = File::create(out.join("resources.csv"))?;
    writeln!(
        usage,
        "round,version,phase,elapsed_s,cpu_s,physical_mib_samples,rss_mib_samples"
    )?;
    let mut rounds = Vec::new();
    for (i, kind) in ORDER.iter().enumerate() {
        check_cancel()?;
        println!("第 {} / 4 轮，{kind}", i + 1);
        let path = if *kind == "Swift" { old } else { new };
        let app = launch(path, true)?;
        let result = measure(app.processIdentifier(), probe);
        stop(&app)?;
        let round = result?;
        csv.write_all(round.csv(i).as_bytes())?;
        for (phase, u) in [("idle", &round.idle), ("stream", &round.busy)] {
            let samples = |values: &[f64]| {
                values
                    .iter()
                    .map(|v| format!("{v:.4}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            writeln!(
                usage,
                "{},{},{phase},{:.8},{:.8},{},{}",
                i + 1,
                kind,
                u.wall_s,
                u.cpu_s,
                samples(&u.memory_mib),
                samples(&u.rss_mib)
            )?;
        }
        round.validate()?;
        rounds.push(round);
    }
    let text = report::summary(&rounds)?;
    fs::write(out.join("对比报告.md"), &text)?;
    println!("{text}");
    Ok(())
}

pub fn run() -> Result<()> {
    let paths = std::env::args_os()
        .skip(1)
        .map(fs::canonicalize)
        .collect::<std::io::Result<Vec<_>>>()?;
    let [old, new, out] = paths.as_slice() else {
        return Err("用法  WheelKitBench 旧版.app 新版.app 输出目录".into());
    };
    if old == new || !out.is_dir() {
        return Err("请传入两个不同的应用路径和输出目录。".into());
    }
    // The handler only sets a flag. Normal shutdown and restoration stay on the main thread.
    unsafe {
        libc::signal(libc::SIGINT, interrupted as *const () as libc::sighandler_t);
        libc::signal(
            libc::SIGTERM,
            interrupted as *const () as libc::sighandler_t,
        );
    }
    let mut probe = Probe::new()?;
    let previous = current()?;
    if let Some(app) = &previous {
        verify_path(app, old)?;
        validate_target(app.processIdentifier())?;
        stop(app)?;
    } else if !events::filters()?.is_empty() {
        return Err("请先暂停其他滚轮过滤器。".into());
    }
    let result = compare(old, new, out, &mut probe);
    drop(probe);
    if previous.is_some() {
        let restored = launch(old, false)?;
        println!("已重新启动旧版，PID {}。", restored.processIdentifier());
    }
    result
}
