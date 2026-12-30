#!/bin/bash
# Assemble the portable installer from the two universal binaries.
set -euo pipefail
cd "$(dirname "$0")/.."
app=${1:-dist/WheelKit.app}
probe=${2:-dist/WheelKitBench}
output=${3:-dist/WheelKit-2.0.0.dmg}
[[ -x "$app/Contents/MacOS/WheelKit" && -x "$probe" ]] || {
  echo "请指定 WheelKit.app 和 WheelKitBench。"; exit 1;
}
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/stage.XXXXXXXX")
mkdir -p "$stage/.tools"
cp -R "$app" "$stage/WheelKit.app"
# A restrictive build-host umask must not make the installer owner-only.
chmod -R a+rX "$stage/WheelKit.app"
cp "$probe" "$stage/.tools/WheelKitBench"
cp packaging/签名并对比.command packaging/使用说明.txt "$stage/"
chmod 755 "$stage" "$stage/.tools" "$stage/.tools/WheelKitBench" "$stage/签名并对比.command"
chmod 644 "$stage/使用说明.txt"
(
  cd "$stage"
  if command -v shasum >/dev/null; then
    digest=(shasum -a 256)
  else
    digest=(sha256sum)
  fi
  "${digest[@]}" WheelKit.app/Contents/{Info.plist,MacOS/WheelKit,Resources/WheelKit.icns,_CodeSignature/CodeResources} .tools/WheelKitBench >.tools/SHA256SUMS
  chmod 644 .tools/SHA256SUMS
)
dmgr create -V WheelKit -f UDZO -s "$stage" --owner 99:99 \
  --applications-link --open-folder --icon assets/WheelKit.icns \
  --window-pos 180,100 --window-size 680,484 --background packaging/Installer.png \
  --icon-size 80 --text-size 13 --hide .tools \
  --hide-extension 签名并对比.command --hide-extension 使用说明.txt --hide-extension WheelKit.app \
  --position 签名并对比.command=184,169 --position 使用说明.txt=496,169 \
  --position WheelKit.app=184,373 --position Applications=496,373 -o "$output"
dmgr verify "$output"
