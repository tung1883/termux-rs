#!/usr/bin/env bash
# Touch-scroll -> display latency: swipe through scrollback; each frame that changes the scroll position is a sample.
# latency = actual present time - the injected touch event's own timestamp.
# usage: sf-scroll-run.sh <fork|stock> <name> [batches=4]   (2 swipes per batch)
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs
PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; KIND=$1; NAME=$2; B=${3:-4}
$P shell svc power stayon true
$P shell am force-stop com.termux; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 6
$P shell "input text 'clear;seq%s1%s6000'"; $P shell input keyevent 66; sleep 3
if [ "$KIND" = fork ]; then
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^SurfaceView\[com.termux.*BLAST' | head -1)
else
  L=$($P shell dumpsys SurfaceFlinger --list | tr -d '\r' | grep -E '^com.termux/com.termux.app.TermuxActivity[$]_[0-9]+#' | head -1)
fi
echo "layer: $L"
: > $W/bench/results/$NAME.sf.txt
$P logcat -c
for b in $(seq 1 $B); do
  $P shell input swipe 360 450 360 1150 450     # drag down: scroll back through history
  sleep 0.6
  $P shell input swipe 360 1150 360 450 450     # drag up: scroll forward
  sleep 0.6
  $P shell "dumpsys SurfaceFlinger --latency '$L'" | tr -d '\r' >> $W/bench/results/$NAME.sf.txt
done
$P logcat -d -s lat termux-rs > $W/bench/results/$NAME.log 2>&1
python C:/Users/Tung/Documents/work/termux-rs/bench/scripts/sf_latency.py $KIND C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.log C:/Users/Tung/Documents/work/termux-rs/bench/results/$NAME.sf.txt
