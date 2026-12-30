#!/bin/bash
# One local certificate and designated requirement, established by WheelKit 2.0.1.
# No private key or personal signing configuration is stored in the checkout.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
fail() { printf '%s\n' "$1" >&2; exit 1; }
[[ $(uname -s) == Darwin ]] || fail '固定签名需要 macOS 钥匙串，未签名。'
mode=sign
case ${1:-} in
  --pin|--verify|--sign-dmg) mode=$1; shift ;;
esac
[[ $# == 1 && -e "$1" ]] || fail '用法  scripts/sign.sh [--pin|--verify] WheelKit.app 或 --sign-dmg 文件.dmg'
case "$1" in /*) target=$1 ;; *) target="$PWD/$1" ;; esac
baseline=2.0.1
bundle=local.wheelkit.mouse
label='WheelKit Local Code Signing'
installed=/Applications/WheelKit.app
config="$HOME/Library/Application Support/WheelKit"
pin="$config/signing-$baseline"
work=$(mktemp -d "${TMPDIR:-/tmp}/wheelkit-sign.XXXXXXXX")
trap 'rm -rf "$work"' EXIT

info() { /usr/libexec/PlistBuddy -c "Print :$2" "$1/Contents/Info.plist"; }
check_app() {
  [[ -x "$1/Contents/MacOS/WheelKit" && $(info "$1" CFBundleIdentifier) == "$bundle" ]] ||
    fail '应用标识或可执行文件不符，已停止。'
}

# The first line is the SHA-1 selector used by security/codesign. Compare the
# SHA-256 of the DER leaf and the full designated requirement as well.
record() {
  local app=$1 arch archs dir req
  check_app "$app"
  codesign --verify --strict --all-architectures -R="identifier \"$bundle\"" "$app"
  archs=$(lipo -archs "$app/Contents/MacOS/WheelKit")
  [[ -n "$archs" ]] || fail '无法读取应用架构。'
  for arch in $archs; do
    dir=$(mktemp -d "$work/arch.XXXXXXXX")
    codesign -d --arch "$arch" --extract-certificates="$dir/cert" "$app"
    [[ -s "$dir/cert0" ]] || fail '临时签名没有可复用的证书，不能固定。'
    req=$(codesign -d --arch "$arch" -r- "$app" 2>&1 | sed -n 's/^designated => //p')
    [[ -n "$req" ]] || fail '无法读取指定签名要求。'
    {
      shasum -a 1 < "$dir/cert0" | awk '{print toupper($1)}'
      shasum -a 256 < "$dir/cert0" | awk '{print toupper($1)}'
      printf '%s\n' "$req"
    } > "$dir/record"
    if [[ -e "$2" ]]; then
      cmp -s "$dir/record" "$2" || fail '不同架构的证书或签名要求不一致。'
    else
      cp "$dir/record" "$2"
    fi
  done
}

check_pin() {
  [[ -f "$pin" && ! -L "$pin" ]] || fail '未固定签名，请先签署 2.0.1 或用 --pin 指定已签名的 2.0.1。'
  cmp -s "$1" "$pin" || fail '签名与固定的 WheelKit 2.0.1 不一致，已停止。'
}

save_pin() {
  # Publish only a complete verified record. Never replace an existing pin.
  if [[ ! -e "$pin" && ! -L "$pin" ]]; then
    mkdir -p "$config"
    local tmp
    tmp=$(mktemp "$config/.signing.XXXXXXXX")
    cat "$1" > "$tmp"
    ln "$tmp" "$pin" 2>/dev/null || true
    rm -f "$tmp"
  fi
  check_pin "$1"
  printf '已确认固定的 WheelKit %s 签名。\n' "$baseline"
}

pin_reference() {
  [[ $(info "$1" CFBundleShortVersionString) == "$baseline" ]] || fail '只能以 WheelKit 2.0.1 为签名基准。'
  record "$1" "$work/reference"
  save_pin "$work/reference"
}

# A pre-existing certificate-signed release takes precedence over a name
# lookup. The original downloadable ad hoc build cannot be a reference.
use_existing_release() {
  local app=$1 details
  [[ -f "$app/Contents/_CodeSignature/CodeResources" ]] || return 0
  [[ $(info "$app" CFBundleShortVersionString) == "$baseline" ]] || return 0
  details=$(codesign -dvv "$app" 2>&1) || fail '无法检查已有 2.0.1 的签名，已停止。'
  if [[ "$details" != *Signature=adhoc* && "$details" != *"(adhoc)"* ]]; then
    pin_reference "$app"
  fi
}

case "$mode" in
  --pin) pin_reference "$target"; exit 0 ;;
  --verify) record "$target" "$work/verified"; check_pin "$work/verified"; exit 0 ;;
  --sign-dmg) [[ -f "$target" && "$target" == *.dmg ]] || fail '需要指定 DMG 文件。' ;;
  sign)
    check_app "$target"
    if [[ ! -e "$pin" && ! -L "$pin" ]]; then use_existing_release "$installed"; fi
    if [[ ! -e "$pin" && ! -L "$pin" ]]; then use_existing_release "$target"; fi
    ;;
esac

identities=$(security find-identity -p codesigning)
if [[ -e "$pin" || -L "$pin" ]]; then
  [[ -f "$pin" && ! -L "$pin" ]] || fail '本机签名记录异常，已停止。'
  identity=$(head -n 1 "$pin")
  [[ "$identity" =~ ^[A-F0-9]{40}$ ]] || fail '固定的签名记录损坏，已停止。'
  printf '%s\n' "$identities" | awk -v id="$identity" 'toupper($2)==id {found=1} END {exit !found}' ||
    fail '钥匙串中找不到 2.0.1 的原签名身份，请恢复原证书和私钥。'
else
  [[ "$mode" == sign && $(info "$target" CFBundleShortVersionString) == "$baseline" ]] ||
    fail '还没有固定签名。请先使用已签名的 2.0.1 运行 scripts/sign.sh --pin。'
  identity=$(printf '%s\n' "$identities" | awk -F '"' -v name="$label" '
    $2 == name { n=split($1,t,/ +/); for (i=1;i<=n;++i) if(length(t[i])==40 && t[i] ~ /^[[:xdigit:]]+$/) print toupper(t[i]) }
  ' | sort -u)
  [[ "$identity" =~ ^[A-F0-9]{40}$ ]] || fail "首次签名需要钥匙串中唯一的「$label」身份。"
fi
[[ -z ${WHEELKIT_SIGN_IDENTITY:-} || "$WHEELKIT_SIGN_IDENTITY" == "$identity" || "$WHEELKIT_SIGN_IDENTITY" == "$label" ]] ||
  fail '不允许覆盖固定签名，请取消 WHEELKIT_SIGN_IDENTITY 设置。'
codesign --force --sign "$identity" --timestamp=none "$target"
if [[ "$mode" == --sign-dmg ]]; then
  codesign --verify --strict -R="certificate leaf = H\"$identity\"" "$target"
else
  record "$target" "$work/signed"
  [[ $(head -n 1 "$work/signed") == "$identity" ]] || fail '签名证书与所选身份不符。'
  save_pin "$work/signed"
fi
