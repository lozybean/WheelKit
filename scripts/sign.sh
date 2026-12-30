#!/bin/bash
# Sign only the supplied bundle, without changing the keychain or trust settings.
set -euo pipefail
cd "$(dirname "$0")"
app="${1:-$PWD/WheelKit.app}"
identity="${WHEELKIT_SIGN_IDENTITY:-WheelKit Local Code Signing}"
if [[ $(uname -s) != Darwin || ! -f "$app/Contents/MacOS/WheelKit" ]]; then
  echo '请在 Mac 上运行，并指定 WheelKit.app 的完整路径。' >&2
  exit 1
fi
if [[ $(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist") != local.wheelkit.mouse ]]; then
  echo '应用标识不符，已停止。' >&2
  exit 1
fi
/usr/bin/codesign --force --sign "$identity" --timestamp=none "$app"
/usr/bin/codesign --verify --strict --all-architectures --verbose=2 "$app"
echo '已完成签名校验。'
