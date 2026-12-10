---
title: Test the fast path on a newer Android phone and report the numbers
labels: good first issue,area: android
---
## Context
All phone numbers so far come from one Galaxy A22 (Helio G80, 2 Cortex-A75 big cores, Android 13). The fast path that finds the next control byte in a run of text uses NEON (`crates/simd`). Newer phones have wider and faster cores and more CPU features (dot product, SVE/SVE2 on recent chips), and we do not know how the engine behaves there: whether the speed scales, whether the NEON scan is still the best choice, and whether anything breaks.

## What to do
You need an arm64 phone newer than 2022 with USB debugging on. No Rust knowledge needed beyond building.

1. Build the benchmark for the phone and run the matrix (see `docs/how-to/measure-performance.md`):
   `cargo build --release --target aarch64-linux-android -p termux-bench` then `bench/scripts/phone-bench.sh`.
   The script also prints the CPU features. Let the phone cool down between runs and keep it on the charger with the screen on.
2. Post in this issue: phone model, SoC, Android version, the CPU feature line, and the full table the script prints (ascii, sgr, utf8, cursor; parse and screen modes; median MB/s).
3. Install the app if you want (see `docs/tutorials/03-run-on-a-phone.md`; it replaces Termux, so back up first) and tell us if these work: `seq 1 100000` scrolling, a colour emoji line (`printf '\U0001F389\n'`), pinch zoom, the arrow keys, `cat` of a 16 MiB file.
4. Optional: try the latency tuning masks (`adb shell setprop debug.termuxrs.tune 2`, then 1, 4, 8) and say if typing feels different.

## Done when
The numbers are in this issue, together with anything that looked wrong. A phone where something fails is the most useful result: add the exact output and `adb logcat -s termux-rs`.

Compare with the A22 in `bench/results` and, if the speed does not scale as you would expect, open a follow-up issue with the profile (`simpleperf`) if you can.
