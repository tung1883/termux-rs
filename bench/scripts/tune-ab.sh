#!/usr/bin/env bash
# A/B the runtime tuning masks (debug.termuxrs.tune) with the idle key->display latency test.
# usage: tune-ab.sh "0 1 2 4 7" [runs=2]
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs; PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; RUNS=${2:-2}
R=C:/Users/Tung/Documents/work/termux-rs/bench/results
for m in $1; do
  $P shell setprop debug.termuxrs.tune $m
  $P shell am force-stop com.termux; $P logcat -c; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 7
  echo "mask=$m -> $($P logcat -d -s termux-rs | grep 'tune mask' | tail -1 | sed 's/.*termux-rs: //')"
  args=""
  for r in $(seq 1 $RUNS); do
    $W/bench/scripts/sf-latency-run.sh fork tune-$m-$r 10 3 >/dev/null 2>&1
    args="$args $R/tune-$m-$r.log $R/tune-$m-$r.sf.txt"
  done
  python $R/../scripts/sf_latency.py fork $args | tail -2
done
$P shell setprop debug.termuxrs.tune 0
