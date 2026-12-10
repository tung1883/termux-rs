#!/usr/bin/env bash
# Rebuild native lib + fork APK, install on the phone, run N x {char,backspace} samples, print latency stats.
# usage: fork-latency-run.sh <logname> [pairs=30]   (env: PHONE serial, default R58T10XRBBV)
set -euo pipefail
export PATH="/c/Android/sdk/platform-tools:$PATH" MSYS_NO_PATHCONV=1
W=/c/Users/Tung/Documents/work/termux-rs
S=/c/Users/Tung/AppData/Local/Temp/claude/s/450732596416/scratchpad/termux-app
PHONE=${PHONE:-R58T10XRBBV}; P="adb -s $PHONE"; N=${2:-30}
cd $W && cargo build --release --target aarch64-linux-android -p termux-android 2>&1 | grep -E "^error" -A8 || true
cp target/aarch64-linux-android/release/libtermux_android.so $S/app/src/main/jniLibs/arm64-v8a/
cd $S && ./gradlew.bat assembleDebug -PndkVersion=27.1.12297006 --offline -q > ../termux-build-lat.log 2>&1 || { cat ../termux-build-lat.log | tail -20; exit 1; }
$P shell svc power stayon true
$P install -r C:/Users/Tung/AppData/Local/Temp/claude/s/450732596416/scratchpad/termux-app/app/build/outputs/apk/debug/termux-app_apt-android-7-debug_arm64-v8a.apk | tail -1
$P shell am force-stop com.termux; $P shell am start -n com.termux/.app.TermuxActivity >/dev/null; sleep 6
$P shell "input text 'clear'"; $P shell input keyevent 66; sleep 1; $P logcat -c
$P shell "i=0; while [ \$i -lt $N ]; do input text a; sleep 0.4; input keyevent 67; sleep 0.4; i=\$((i+1)); done"
$P logcat -d -s lat termux-rs > $W/bench/results/$1.log 2>&1
python C:/Users/Tung/Documents/work/termux-rs/bench/scripts/latency.py fork C:/Users/Tung/Documents/work/termux-rs/bench/results/$1.log
python - "C:/Users/Tung/Documents/work/termux-rs/bench/results/$1.log" <<'PY'
import re, statistics, sys
st = [list(map(int, m.group(1).split(','))) for l in open(sys.argv[1], encoding='utf8', errors='replace') for m in [re.search(r"stages=\[([\d, ]+)\]", l)] if m]
names = ["buffer upload", "atlas check", "uniforms+viewport+clear", "bg draw call", "glyph draw+uniforms"]
for i, n in enumerate(names):
    if st: print(f"    GL stage {n:26s} median={statistics.median(r[i] for r in st)/1e6:5.2f} ms")
PY
