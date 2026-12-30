#!/bin/bash
# Development tool only. With no arguments, use the standalone benchmark ZIP.
set -euo pipefail
fail() { echo "$1" >&2; exit 1; }
[[ $(uname -s) == Darwin ]] || fail '此工具需要 macOS。'
here=$(cd "$(dirname "$0")" && pwd)
case $# in
  0)
    export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    swift=${WHEELKIT_SWIFT_APP:-/Applications/WheelKit.app}
    rust="/Volumes/WheelKit 2.0.1/WheelKit.app"
    [[ -d "$rust" ]] || rust=/Volumes/WheelKit/WheelKit.app
    rust=${WHEELKIT_RUST_APP:-$rust}
    [[ -x "$here/.tools/WheelKitBench" ]] || fail '在源码目录请执行 scripts/compare.sh Swift版.app Rust版.app'
    ;;
  2) swift=$1; rust=$2 ;;
  *) fail '用法  scripts/compare.sh Swift版.app Rust版.app' ;;
esac
info() {
  /usr/libexec/PlistBuddy -c "Print :$2" "$1/Contents/Info.plist"
}
check_version() {
  [[ -x "$1/Contents/MacOS/WheelKit" ]] || fail "找不到 $1，请保留旧版并挂载新版 DMG。"
  [[ $(info "$1" CFBundleIdentifier) == local.wheelkit.mouse && $(info "$1" CFBundleShortVersionString) == "$2" ]] ||
    fail "需要 WheelKit $2，请检查 $1。"
}
check_version "$swift" 1.5.0
check_version "$rust" 2.0.1
codesign --verify --all-architectures --strict "$swift"
if [[ $# == 0 ]]; then
  (cd "$here" && shasum -a 256 -c .tools/probe.sha256)
  (cd "$rust" && shasum -a 256 -c "$here/.tools/app.sha256")
  out=$(mktemp -d "$HOME/Downloads/WheelKit-Compare.XXXXXXXX")
  echo "测试副本和报告目录  $out"
  ditto "$rust" "$out/WheelKit.app"
  rust="$out/WheelKit.app"
  "$here/.tools/sign.sh" "$rust"
  ditto "$here/.tools/WheelKitBench" "$out/WheelKitBench"
  codesign --force --sign - --identifier local.wheelkit.compare --timestamp=none "$out/WheelKitBench"
  codesign --verify --strict --all-architectures "$out/WheelKitBench"
  run=("$out/WheelKitBench")
else
  "$here/sign.sh" --verify "$rust"
  mkdir -p "$here/../dist"
  out=$(mktemp -d "$here/../dist/compare.XXXXXXXX")
  echo "报告目录  $out"
  run=(cargo run --manifest-path "$here/../Cargo.toml" --locked --release --example compare --)
fi
codesign --verify --all-architectures --strict "$rust"
{
  printf 'Swift 1.5.0 · Rust 2.0.1\n'
  sw_vers
  sysctl -n hw.model
  uname -m
} > "$out/测试环境.txt"
echo '测试约 3 分钟，请勿滚动鼠标或触控板。会临时退出正在运行的旧版，结束后尝试重启。'
"${run[@]}" "$swift" "$rust" "$out" 2>&1 | tee "$out/运行日志.txt"
{
  printf '\n## 测试环境\n\n'
  sed 's/^/    /' "$out/测试环境.txt"
} >> "$out/对比报告.md"
open -R "$out/对比报告.md"
