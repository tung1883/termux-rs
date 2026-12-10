#!/usr/bin/env bash
# Key -> display latency WHILE the terminal is receiving a heavy output flood (yes). Marker key '=' (keycode 70).
# usage: sf-load-run.sh <fork|stock> <name> [pairs_per_batch=8] [batches=4]
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs
PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; KIND=$1; NAME=$2; N=${3:-8}; B=${4:-4}; GAP=${GAP:-0.45}
$P push C:/Users/Tung/Documents/work/termux-rs/bench/scripts/flood.sh /data/local/tmp/flood.sh >/dev/null
$P shell svc power stayon true
$P shell am force-stop com.termux; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 6
if [ "$KIND" = fork ]; then
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^SurfaceView\[com.termux.*BLAST' | head -1)
else
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^com.termux/com.termux.app.TermuxActivity[$]_[0-9]+#' | head -1)
fi
echo "layer: $L"
$P shell "input text 'clear;sh%s/data/local/tmp/flood.sh'"; $P shell input keyevent 66; sleep 4
: > $W/bench/results/$NAME.sf.txt
$P logcat -c
# the compositor only keeps the last 128 frames (~1.4 s at 90 fps under flood): dump right after every marker key
for i in $(seq 1 $((N*B))); do
  $P shell input keyevent 70
  if [ "$GAP" = 0.45 ]; then sleep 0.$((350 + RANDOM % 300)); else sleep $GAP; fi
  $P shell "dumpsys SurfaceFlinger --latency '$L'" | tr -d '
' >> $W/bench/results/$NAME.sf.txt
  $P shell input keyevent 67
  sleep 0.$((300 + RANDOM % 300))
done
$P logcat -d -s lat termux-rs > $W/bench/results/$NAME.log 2>&1
python C:/Users/Tung/Documents/work/termux-rs/bench/scripts/sf_latency.py $KIND C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.log C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.sf.txt
