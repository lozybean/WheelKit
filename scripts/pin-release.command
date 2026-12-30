#!/bin/bash
# Standalone macOS helper. Sign a fresh copy, never the installed application.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
cd "$(dirname "$0")/.tools"
[[ $(uname -s) == Darwin ]] || { echo '请在 Mac 上打开。' >&2; exit 1; }
shasum -a 256 -c SHA256SUMS
work=$(mktemp -d "${TMPDIR:-/tmp}/wheelkit-release.XXXXXXXX")
mount="$work/mount"
contents="$work/content"
attached=no
detach() {
  hdiutil detach -quiet "$mount" || return 1
  attached=no
}
cleanup() {
  if [[ $attached == yes ]]; then detach || return 1; fi
  rm -rf "$work"
}
trap cleanup EXIT
mkdir "$mount" "$contents"
echo '正在读取 WheelKit 2.0.1。不会替换「应用程序」里的版本，也不会导出私钥。'
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$mount" WheelKit.dmg
attached=yes
for file in WheelKit.app .DS_Store .background .VolumeIcon.icns; do
  ditto "$mount/$file" "$contents/$file"
done
detach
ln -s /Applications "$contents/Applications"
./sign.sh "$contents/WheelKit.app"
image="$work/WheelKit-2.0.1-signed.dmg"
hdiutil create -quiet -fs HFS+ -volname 'WheelKit 2.0.1' -format UDZO -srcfolder "$contents" "$image"
./sign.sh --sign-dmg "$image"
hdiutil verify -quiet "$image"
mkdir -p "$mount"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$mount" "$image"
attached=yes
./sign.sh --verify "$mount/WheelKit.app"
cmp "$contents/WheelKit.app/Contents/MacOS/WheelKit" "$mount/WheelKit.app/Contents/MacOS/WheelKit"
detach
out=$(mktemp -d "$HOME/Downloads/WheelKit-2.0.1.XXXXXXXX")
mv "$image" "$out/"
printf '应用和安装镜像均已签名并验证。\n%s/WheelKit-2.0.1-signed.dmg\n' "$out"
open -R "$out/WheelKit-2.0.1-signed.dmg"
