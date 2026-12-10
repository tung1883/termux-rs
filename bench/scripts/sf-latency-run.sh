#!/usr/bin/env bash
# Key -> display-present latency using SurfaceFlinger present timestamps. Assumes the matching probe APK is installed.
# usage: sf-latency-run.sh <fork|stock> <name> [pairs_per_batch=10] [batches=3]
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs
PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; KIND=$1; NAME=$2; N=${3:-10}; B=${4:-3}
$P shell svc power stayon true
$P shell am force-stop com.termux; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 6
$P shell "input text 'clear'"; $P shell input keyevent 66; sleep 1
if [ -n "${LAYER_RE:-}" ]; then
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E "$LAYER_RE" | tail -1)
elif [ "$KIND" = fork ]; then
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^SurfaceView\[com.termux.*BLAST' | head -1)
else
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^com.termux/com.termux.app.TermuxActivity[$]_[0-9]+#' | head -1)
fi
echo "layer: $L"
: > $W/bench/results/$NAME.sf.txt
$P logcat -c
for b in $(seq 1 $B); do
  $P shell "i=0; while [ \$i -lt $N ]; do input keyevent 70; sleep 0.\$((350 + RANDOM % 300)); input keyevent 67; sleep 0.\$((350 + RANDOM % 300)); i=\$((i+1)); done"
  $P shell "dumpsys SurfaceFlinger --latency '$L'" | tr -d '\r' >> $W/bench/results/$NAME.sf.txt
done
$P logcat -d -s lat termux-rs > $W/bench/results/$NAME.log 2>&1
python C:/Users/Tung/Documents/work/termux-rs/bench/scripts/sf_latency.py $KIND C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.log C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.sf.txt
