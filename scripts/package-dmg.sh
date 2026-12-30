#!/bin/bash
# Supply only the final signed application. Never stage the entire build directory.
set -euo pipefail
cd "$(dirname "$0")/.."
app=${1:?请指定 WheelKit.app 路径}
output=${2:?请指定输出 DMG 路径}
[[ "${app##*/}" == WheelKit.app && -x "$app/Contents/MacOS/WheelKit" ]] || {
  echo '需要已编译的 WheelKit.app。' >&2; exit 1;
}
# Finder includes the title bar in WindowBounds. The entire 580 × 280
# background must fit in the content area below it, including the footer.
title_bar=28
content_height=280
# Finder's background alias includes the volume path. Keep concurrently
# mounted releases from resolving an older Installer.png at the same path.
version=$(awk -F '"' '/^version = / {print $2; exit}' Cargo.toml)
dmgr create -V "WheelKit $version" -f UDZO -l 9 "$app" --owner 99:99 \
  --applications-link --open-folder --icon assets/WheelKit.icns \
  --window-pos 180,100 --window-size "580,$((content_height + title_bar))" \
  --background packaging/Installer.png \
  --icon-size 88 --text-size 13 --hide-extension WheelKit.app \
  --position WheelKit.app=144,132 --position Applications=436,132 -o "$output"
dmgr verify "$output"
