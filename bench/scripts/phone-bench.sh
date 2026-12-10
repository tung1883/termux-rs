#!/usr/bin/env bash
# Run the emulator benchmark matrix on ANY connected arm64 Android phone and print its CPU features.
# usage: phone-bench.sh [adb-serial]   (needs target/aarch64-linux-android/release/replay built with --features ghostty,
#        and the 16 MiB traces in bench/traces/*16.bin; run `replay`'s gen first if missing)
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=$(cd "$(dirname "$0")/../.." && (cygpath -m "$PWD" 2>/dev/null || pwd))
SER=${1:-$(adb devices | awk 'NR==2{print $1}')}; P="adb -s $SER"
D=/data/local/tmp/tb
$P shell "mkdir -p $D"
$P push "$W/target/aarch64-linux-android/release/replay" $D/replay >/dev/null
for k in ascii sgr utf8 cursor; do
  f="$W/bench/traces/${k}16.bin"; [ -f "$f" ] || { head -c 16777216 "$W/bench/traces/$k.bin" > "$f"; }
  $P push "$f" $D/${k}16.bin >/dev/null
done
$P shell chmod +x $D/replay
echo "device: $($P shell getprop ro.product.model | tr -d '\r')  soc: $($P shell getprop ro.board.platform | tr -d '\r')"
echo "cpu features: $($P shell "grep -m1 Features /proc/cpuinfo" | tr -d '\r')"
echo "cpu parts:    $($P shell "grep 'CPU part' /proc/cpuinfo | sort | uniq -c | tr -s ' '" | tr -d '\r' | tr '\n' ';')"
# pin to the fastest core (highest max frequency)
BIG=$($P shell 'b=0; m=0; for c in /sys/devices/system/cpu/cpu[0-9]*; do f=$(cat $c/cpufreq/cpuinfo_max_freq 2>/dev/null || echo 0); [ $f -gt $m ] && { m=$f; b=${c##*cpu}; }; done; echo $b' | tr -d '\r')
MASK=$(printf '%x' $((1 << BIG)))
echo "pinned to cpu$BIG (mask $MASK); MB/s  ascii sgr utf8 cursor"
for m in screen ghostty; do
  printf '%-8s' $m
  for k in ascii sgr utf8 cursor; do
    $P shell "cd $D && taskset $MASK ./replay ${k}16.bin 64 8 $m" | sed 's/.*median=//; s/ MB.*//' | tr '\n' ' '
  done; echo
done
