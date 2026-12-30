#!/bin/bash
# Optional ZIP, distributed separately from the drag-and-drop installer.
set -euo pipefail
app=${1:?需要 WheelKit.app 的路径}
probe=${2:?需要对测程序的路径}
[[ -x "$probe" && -x "$app/Contents/MacOS/WheelKit" ]] || exit 1
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$here/../dist"
stage=$(mktemp -d "$here/../dist/benchmark.XXXXXXXX")
name=WheelKit-Compare-1.5.0-2.0.1
mkdir -p "$stage/$name/.tools"
cp "$here/sign.sh" "$stage/$name/.tools/"
cp "$here/compare.sh" "$stage/$name/对比性能.command"
cp "$probe" "$stage/$name/.tools/WheelKitBench"
chmod 755 "$stage/$name/.tools/sign.sh" "$stage/$name/对比性能.command" "$stage/$name/.tools/WheelKitBench"
(cd "$app" && shasum -a 256 Contents/{Info.plist,MacOS/WheelKit,Resources/WheelKit.icns,_CodeSignature/CodeResources}) > "$stage/$name/.tools/app.sha256"
(cd "$stage/$name" && shasum -a 256 .tools/WheelKitBench .tools/sign.sh > .tools/probe.sha256)
(cd "$stage" && zip -qr "$name.zip" "$name")
echo "$stage/$name.zip"
