#!/bin/bash
# This file runs from a read-only disk image. Never modify the installed app.
set -euo pipefail
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
cd "$(dirname "$0")"
[[ $(uname -s) == Darwin ]] || { echo "请在 Mac 上运行。"; exit 1; }

identity='WheelKit Local Code Signing'
swift="${WHEELKIT_SWIFT_APP:-/Applications/WheelKit.app}"
bundle_id=local.wheelkit.mouse
mode=${1:-compare}
case "$mode" in
    compare|sign) ;;
    *) echo '使用方式：双击启动，或传入 sign 只做签名。'; exit 1 ;;
esac

info() {
    /usr/libexec/PlistBuddy -c "Print :$2" "$1/Contents/Info.plist"
}
fail() {
    printf '%s\n' "$1" >&2
    exit 1
}

printf 'WheelKit · 本机签名与同机对测\n不会替换已安装的应用，也不会导出私钥。\n'
[[ $(info WheelKit.app CFBundleIdentifier) == "$bundle_id" ]] || fail "应用标识不匹配。"
version=$(info WheelKit.app CFBundleShortVersionString)
[[ "$version" == 2.0.0 ]] || fail "这套工具仅适用于 WheelKit 2.0.0。"
shasum -a 256 -c .tools/SHA256SUMS || fail "镜像内容不完整，已停止。"
# Without -v, security also lists the user's locally issued signing identity.
matches=$(security find-identity -p codesigning | awk -F '"' -v name="$identity" '
    $2 == name { n=split($1,t,/ +/); for (i=1;i<=n;++i) if(length(t[i])==40 && t[i] ~ /^[[:xdigit:]]+$/) print t[i] }
' | sort -u)
[[ "$matches" =~ ^[[:xdigit:]]{40}$ ]] || fail "未找到唯一的「$identity」签名身份。请确认原证书和私钥仍在已解锁的登录钥匙串中。"
printf '使用钥匙串中的 %s。\n' "$identity"

out=$(mktemp -d "$HOME/Downloads/WheelKit-$version.XXXXXXXX")
stage="$out/安装内容"
app="$stage/WheelKit.app"
image="$out/WheelKit-$version-signed.dmg"
mount="$out/镜像校验"
printf '本次输出保存在 %s\n' "$out"
mkdir "$stage" "$mount"
ditto WheelKit.app "$app"
codesign --force --sign "$matches" --timestamp=none "$app"
codesign --verify --all-architectures --strict --verbose=2 "$app"

# A second, signed installer contains only the signed app and the drag target.
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname WheelKit -srcfolder "$stage" -fs HFS+ -format UDZO "$image"
codesign --force --sign "$matches" --timestamp=none "$image"
codesign --verify --verbose=2 "$image"
hdiutil verify -quiet "$image"
hdiutil attach -quiet -readonly -noautoopen -nobrowse -mountpoint "$mount" "$image"
trap 'hdiutil detach -quiet "$mount" || true' EXIT
codesign --verify --all-architectures --strict --verbose=2 "$mount/WheelKit.app"
cmp "$app/Contents/MacOS/WheelKit" "$mount/WheelKit.app/Contents/MacOS/WheelKit"
hdiutil detach -quiet "$mount"
trap - EXIT
rmdir "$mount"
printf '应用和 DMG 已签名并验证。\n%s\n' "$image"
if [[ "$mode" == sign ]]; then exit 0; fi

[[ -d "$swift" ]] || fail "没有找到已安装的 Swift 版。已保留签名 DMG，未进行对测。"
[[ $(info "$swift" CFBundleIdentifier) == "$bundle_id" ]] || fail "旧版标识不符，未进行对测。"
previous=$(info "$swift" CFBundleShortVersionString)
[[ "$previous" == 1.* ]] || fail "对照应用版本为 $previous，需要旧版 WheelKit 1.x。没有覆盖或退出该应用。"
codesign --verify --strict --verbose=2 "$swift"
if [[ "$previous" == 1.5.0 ]]; then
    for arch in arm64 x86_64; do
        old_req=$(codesign -d --arch "$arch" -r- "$swift" 2>&1 | sed -n 's/^designated => //p')
        new_req=$(codesign -d --arch "$arch" -r- "$app" 2>&1 | sed -n 's/^designated => //p')
        [[ -n "$old_req" && "$old_req" == "$new_req" ]] ||
            fail "$arch 签名要求与 Swift 1.5.0 不一致，未启动对测。"
    done
    echo "两个架构的签名要求均与 Swift 1.5.0 一致。"
fi

# Measure the complete applications from a separate process. Keep the
# monitor outside WheelKit.app so no test code ships in the signed DMG.
ditto .tools/WheelKitBench "$out/WheelKitBench"
codesign --force --sign - --identifier local.wheelkit.compare --timestamp=none "$out/WheelKitBench"
codesign --verify --strict --all-architectures "$out/WheelKitBench"
{
    printf 'Swift %s · Rust %s\n' "$previous" "$version"
    sw_vers
    sysctl -n hw.model
    uname -m
} > "$out/测试环境.txt"
printf '开始对比 Swift %s 和 Rust %s，约 3 分钟。期间请勿滚动或操作 WheelKit。\n' "$previous" "$version"
printf '必要时，会临时退出旧版并在完成后重新启动。按 Control+C 可以取消。\n'
if "$out/WheelKitBench" "$swift" "$app" "$out" 2>&1 | tee "$out/运行日志.txt"; then
    printf '\n测试完成，报告在 %s/对比报告.md\n' "$out"
    {
        printf '\n## 测试环境\n\n'
        sed 's/^/    /' "$out/测试环境.txt"
    } >> "$out/对比报告.md"
    open -R "$out/对比报告.md"
else
    printf '\n对测没有完成，签名安装包仍在 %s\n' "$out" >&2
    exit 1
fi
