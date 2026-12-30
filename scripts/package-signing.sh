#!/bin/bash
# The bootstrap archive is separate from the shipping drag-and-drop DMG.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
source_image=${1:?请指定 2.0.1 原始 DMG}
dmgr verify "$source_image"
# Only the original r2 image can bootstrap a fresh 2.0.1 installation.
expected=5ccf234d285b00f2dd4fb3651438fc4a784eb8a3ec17d14ef6dce4e8d5d33649
[[ "$(shasum -a 256 < "$source_image" | awk '{print $1}')" == "$expected" ]] || {
  echo '请选择原始的 WheelKit-2.0.1-Mac-r2.dmg。' >&2; exit 1;
}
mkdir -p "$here/../dist"
stage=$(mktemp -d "$here/../dist/signing.XXXXXXXX")
name=WheelKit-Sign-2.0.1
tools="$stage/$name/.tools"
mkdir -p "$tools"
cp "$source_image" "$tools/WheelKit.dmg"
cp "$here/sign.sh" "$tools/"
cp "$here/pin-release.command" "$stage/$name/固定签名.command"
chmod 755 "$tools/sign.sh" "$stage/$name/固定签名.command"
(cd "$tools"; shasum -a 256 sign.sh WheelKit.dmg > SHA256SUMS)
(cd "$stage"; zip -qr "$name.zip" "$name")
echo "$stage/$name.zip"
