#!/bin/bash
# Build on macOS. By default build only for the current Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $(uname -s) != Darwin ]]; then
  echo '此脚本使用 macOS 的链接器和签名工具，请在 Mac 上运行。' >&2
  exit 1
fi
export MACOSX_DEPLOYMENT_TARGET=13.0
export CARGO_TARGET_DIR="$PWD/target"
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
test "$version" = "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' assets/Info.plist)"
mkdir -p dist
dest=$(mktemp -d "$PWD/dist/build.XXXXXXXX")
app="$dest/WheelKit.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp assets/Info.plist "$app/Contents/"
cp assets/WheelKit.icns "$app/Contents/Resources/"
binary="$app/Contents/MacOS/WheelKit"
case "${1:-native}" in
  native)
    cargo build --locked --release --bin wheelkit
    cp target/release/wheelkit "$binary"
    ;;
  universal)
    cargo build --locked --release --bin wheelkit --target aarch64-apple-darwin --target x86_64-apple-darwin
    /usr/bin/lipo -create target/{aarch64,x86_64}-apple-darwin/release/wheelkit -output "$binary"
    ;;
  *) echo '用法  scripts/build.sh [native|universal]' >&2; exit 1 ;;
esac
chmod 755 "$binary"
if [[ -z ${WHEELKIT_SIGN_IDENTITY:-} ]]; then
  if /usr/bin/security find-identity -p codesigning | grep -F '"WheelKit Local Code Signing"' >/dev/null; then
    export WHEELKIT_SIGN_IDENTITY='WheelKit Local Code Signing'
  else
    echo '未找到旧版签名身份，将用临时签名。升级时可能需要重新授权。' >&2
    export WHEELKIT_SIGN_IDENTITY=-
  fi
fi
scripts/sign.sh "$app"
/usr/bin/ditto -c -k --keepParent "$app" "$dest/WheelKit-$version.zip"
printf '输出目录  %s\n' "$dest"
