//! External benchmark. It is never linked into WheelKit.
#[cfg(target_os = "macos")]
mod mac;
#[cfg(any(target_os = "macos", test))]
mod report;

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    match objc2::rc::autoreleasepool(|_| mac::run()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("对测未完成，{e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("需要在 Mac 上运行。");
    std::process::exit(1);
}
