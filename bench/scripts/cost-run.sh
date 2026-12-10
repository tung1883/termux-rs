#!/usr/bin/env bash
# Cost of a build: memory (dumpsys meminfo) and per-thread CPU time (/proc) over a flood workload and an idle-typing workload.
# usage: cost-run.sh <label>      (installs nothing; run with the APK under test already installed)
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs; PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; L=$1
O=$W/bench/results/cost-$L; mkdir -p $O
snap() { # $1 = tag
  local pid; pid=$($P shell pidof com.termux | tr -d '\r')
  $P shell "for t in /proc/$pid/task/*; do cat \$t/stat; done" | tr -d '\r' > $O/threads-$1.txt
  $P shell dumpsys meminfo com.termux | tr -d '\r' > $O/meminfo-$1.txt
}
$P shell svc power stayon true
$P shell am force-stop com.termux; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 8
$P shell "input text 'clear'"; $P shell input keyevent 66; sleep 2
snap idle0
# workload A: flood (2 x cat of 16 MiB), fixed 55 s window so slow builds finish too
$P shell "input text 'sh%s/data/local/tmp/cat.sh;sh%s/data/local/tmp/cat.sh'"; $P shell input keyevent 66
sleep 55
snap afterflood
# workload B: 60 s of typing, one character per second
$P shell "i=0; while [ \$i -lt 60 ]; do input keyevent 70; sleep 0.5; input keyevent 67; sleep 0.5; i=\$((i+1)); done"
snap aftertyping
python C:/Users/Tung/Documents/work/termux-rs/bench/scripts/cost_report.py "$L" C:/Users/Tung/Documents/work/termux-rs/bench/results/cost-$L
