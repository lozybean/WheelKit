#!/bin/bash
# Measure the running app externally so production builds need no counters.
set -euo pipefail
pid=${1:-$(pgrep -x WheelKit || true)}
if [[ $(uname -s) != Darwin || ! "$pid" =~ ^[0-9]+$ ]]; then
  echo '请在 Mac 上只打开一个 WheelKit，或把它的 PID 传给此脚本。' >&2
  exit 1
fi
export LC_ALL=C
sample_phase() {
  local phase="$1" start end
  printf '\n%s\n' "$phase"
  start=$(ps -p "$pid" -o time=)
  sleep 15
  end=$(ps -p "$pid" -o time=)
  awk -v a="$start" -v b="$end" '
    function seconds(t, f, n) {
      n = split(t, f, ":")
      return f[n]+60*f[n-1]+(n>2 ? 3600*f[n-2] : 0)
    }
    BEGIN { printf "15 秒平均 CPU 约 %.2f%%（单核为 100%%）\n", (seconds(b)-seconds(a))*100/15 }
  '
  ps -p "$pid" -o rss= | awk '{printf "末次 RSS %.2f MiB\n", $1/1024}'
}
printf '请关闭设置窗口，保持应用启用。三秒后开始测量 PID %s。\n' "$pid"
sleep 3
sample_phase '第一轮，保持鼠标静止 15 秒。'
sample_phase '第二轮，持续滚动鼠标滚轮 15 秒。'
