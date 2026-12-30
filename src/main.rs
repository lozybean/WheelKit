#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!(
        "WheelKit 需要 macOS 13 或更高版本。可在本机运行 cargo test 或 cargo bench --bench input。"
    );
    std::process::exit(1);
}
