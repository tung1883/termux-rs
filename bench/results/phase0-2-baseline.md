# Phase 0-2 results: Termux emulator vs termux-rs core

## Device
Samsung Galaxy A22 (SM-A225F), MediaTek MT6768 (Helio G80), 8 cores, 5.6 GiB RAM, Android 13 (SDK 33).
Termux installed: 0.119.0-beta.3 (targetSdk 28). Battery 50%, ~31.6 C at the time of the Java run.
CPU governor/frequency not readable from adb shell (permission denied): **not controlled**. Single run session, no cool-down between traces, no core pinning. Treat numbers as indicative.

## Method
- Traces: seeded synthetic generator (`bench/src/bin/gen.rs`), first 16 MiB of each 64 MiB trace pushed to `/data/local/tmp/tb/`.
  - `ascii`: random printable lines (20-80 chars) + CRLF. Short runs: this is a harsh case for SIMD.
  - `sgr`: short runs with 256-colour SGR + reset every 1-10 chars.
  - `utf8`: 1/3 CJK/accented/emoji mixed with ASCII.
  - `cursor`: random-position CUP + 1 char.
- Termux side: the **real** `terminal-emulator` Java sources from github.com/termux/termux-app (master, shallow clone), compiled with javac + d8, run on the phone via `app_process` (ART, JIT enabled). Harness: `bench/termux-baseline/Bench.java` calls `TerminalEmulator.append()` in 64 KiB chunks, 80x24, 2000-row transcript (Termux default). Median of 7 runs after 1 warm-up. This measures **parse + grid only** (no drawing, no PTY, no UI thread).
- Rust side: `bench/src/bin/replay.rs`, `termux-core` `Terminal` (parser + screen), same chunking, 80x24 with 2000 scrollback, aarch64 release build (NEON), median of 10 runs after warm-up.

## Emulator-only throughput on the phone (MB/s, higher is better)
| trace  | Termux Java | termux-rs (parse+screen) | ratio |
|--------|------------:|-------------------------:|------:|
| ascii  | 6.8  | 148.6 | 21.9x |
| sgr    | 9.8  | 27.6  | 2.8x  |
| utf8   | 0.5  | 28.9  | 58x   |
| cursor | 11.4 | 49.6  | 4.4x  |

Parser-only (no grid), phone, NEON vs forced-scalar:
| trace  | NEON | scalar |
|--------|-----:|-------:|
| ascii  | 996  | 446 (2.2x) |
| sgr    | 84   | 86 |
| utf8   | 158  | 134 |
| cursor | 67   | 78 |

## Desktop (x86_64, AVX2) for reference
parser-only ascii 3168 MB/s SIMD vs 1671 scalar (1.9x); parse+screen: ascii 721, sgr 91, utf8 87, cursor 174 MB/s. Allocations in steady state: 0 per MiB (sgr 0.3 = style interning warm-up).

## Gate status
| gate | target | result |
|------|--------|--------|
| SIMD vs scalar, ASCII | >= 3x (AVX2), >= 2x (NEON) | 1.9x AVX2 (**missed**), 2.2x NEON (met). Trace has ~50-byte runs; long runs would show more. |
| 0 allocs steady state | 0 | met (0.0 on ascii/utf8/cursor) |
| screen_ascii >= 70% of parse-only | 70% | **missed**: 23% desktop (721 vs 3168). Per-line wrap/scroll/dirty overhead dominates short lines. Optimisation target. |
| scrollback mem 10k x 80 | <= 6.4 MB + 5% | met (test `cell_is_8_bytes_and_memory_budget`) |

## Caveats (read before quoting)
- Termux numbers exclude drawing and the UI thread, so they say nothing yet about frame time, input latency or battery. Not measured: simpleperf attribution, Perfetto frames, camera latency, battery (need interactive session / hardware).
- ART in `app_process` as shell uid may differ from the Termux app process (priority, JIT profile). Repeat inside the app for a final claim.
- The Java `utf8` figure (0.5 MB/s) is dominated by wide/emoji handling; verify against a trace of real text before quoting.
- The termux-rs screen does not yet implement reflow, OSC 8 hyperlinks, sixel, or kitty keyboard; Termux does some of these, so the comparison favours termux-rs on feature-parity.


---

# Phases 3-6 results (same device, appended)

## Phase 4: real PTY on the phone (`crates/session/examples/pty_bench.rs`, 16 MiB `cat` through a kernel PTY, 80x24, 5 runs)
| config | median MB/s | notes |
|---|---:|---|
| no renderer polling | 45.8 | PTY/kernel-bound (parse+screen alone is 148 MB/s) |
| renderer snapshot loop at 60 Hz | 43.5 | -5%, borderline vs the <=5% gate |

Snapshot (renderer side) after slicing parse into 4 KiB lock holds + `want_snapshot` yield:
- copy-under-lock (hold): p50 9.5 us, p99 46.8 us, max 85.5 us  -> gate p99 < 50 us **met (barely)**
- wait to acquire the lock: p50 0.6 us, p99 403 us, max 1.2 ms (renderer-side latency only; does not block parsing)
- Before slicing (one lock per 64 KiB read): p99 2.0 ms. The slicing is a measured fix, not a guess.
- Idle wakeups: 0 (render thread blocks on a condvar; no timers; cursor does not blink).

## Phase 5: renderer core (desktop x86_64, 200x60 screen = 12 000 cells)
| bench | result | gate |
|---|---|---|
| render_full (instance build) | p50 320 us, p99 426 us | report |
| render_dirty1 (1 dirty row + cursor row) | p50 11 us, p99 18 us | <= 10% of full: **3.4% met** |
| upload bytes, full vs 1 dirty row | 336 000 B vs 11 200 B | proportional to dirty rows: met |
| atlas miss | 2.2 us per glyph raster | report |
Golden/visual: CPU reference rasterizer image `design/render-smoke.png` (colours, bold, underline, strike, inverse, dim, truecolor, 256-colour, cursor all correct; CJK/box glyphs are tofu because the dev font lacks them).

## Phase 6: Android app on the Galaxy A22 (`android/`, package `com.termuxrs.app`, APK ~1 MB, no Gradle)
Working: PTY shell (`/system/bin/sh`), EGL/GLES3 instanced renderer, IME via `InputConnection`, extra-keys row (ESC TAB CTRL ALT arrows HOME END PGUP PGDN symbols), paste on long-press, resize on keyboard show/hide.
Bugs found and fixed on-device: `unpackUnorm4x8` not in GLES 3.0; uniform precision mismatch; EGL surface leaked on failed init; **shrinking the screen (keyboard opening) pushed the prompt into scrollback** (resize now drops blank rows below the cursor first and pulls scrollback back on grow; 2 regression tests).

### End-to-end `cat` of the same 16 MiB trace, timed inside the shell (`date +%s%N` before/after), 3 runs each
| app | run 1 | run 2 | run 3 | median | MB/s |
|---|---:|---:|---:|---:|---:|
| Termux 0.119.0-beta.3 | 21 740 ms | 23 298 ms | 23 198 ms | **23 198 ms** | 0.7 |
| termux-rs | 507 ms | 389 ms | 403 ms | **403 ms** | 41.6 |
Ratio ~ **57x** on this workload. Termux's in-app time is ~9x worse than its emulator-only throughput (6.8 MB/s -> 2.5 s), so most of the loss is outside the emulator (UI thread / drawing), consistent with the hypothesis in the design deck.

Caveats: one device, one workload (flood), keyboard open in both, adb `input text` used to start runs, different shells (mksh vs Termux's), different column counts (termux-rs 48 cols, Termux fewer/more depending on font), CPU governor not controllable, no thermal control. termux-rs time is "until `cat` returned" (PTY drained), final frames may render slightly later. Not measured: frame-time percentiles (SurfaceView GL frames are not in `gfxinfo`), key-to-pixel latency, battery, memory (RSS), simpleperf attribution.

---

# Option 1: Termux fork (com.termux) with the Rust core, on the Galaxy A22 (USB)
Same app identity as stock Termux (patch `termux-fork/0001-rust-core.patch`), arm64 debug build, installed over a fresh bootstrap.
Same workload as above (`cat` of the 16 MiB trace, timed in-shell, 3 runs, keyboard open, same phone):
| app | run 1 | run 2 | run 3 | median |
|---|---:|---:|---:|---:|
| stock Termux 0.119.0-beta.3 | 21 740 ms | 23 298 ms | 23 198 ms | 23 198 ms |
| termux-rs fork (Rust parse thread + GL) | 617 ms | 585 ms | 539 ms | **585 ms** |
~40x faster on this workload, in the real Termux app with the real shell (this removes the earlier shell-difference caveat; the standalone termux-rs app measured 403 ms because it ran a lighter mksh and no Termux scaffolding).
Verified on the x86_64 API 28 emulator (needs `-feature GLESDynamicVersion -gpu host` for GLES 3): bootstrap, prompt, typing through Termux's IME/KeyHandler, `seq` flood, scrollback swipe, nano (alt screen).
Caveats: one phone, one flood workload, started via adb `input text`; stock build was a release APK, fork is a debug APK (so the real gap is likely slightly larger, not smaller). Not measured: frame times, input latency, battery, RSS. Known gaps: sixel, OSC 4/10/11, cursor shape/blink, font fallback, selection joining semantics.


---

# OSC colours, cursor shape/blink, and input latency (phone, fork vs stock)
## Features verified on the phone (real Termux fork)
- OSC 4 recolours indexed colours; OSC 10/11/12 set fg/bg/cursor; queries reply with the request's terminator
  (`]11;?` -> `]11;rgb:1010/2020/5050`); OSC 104/110/111/112 reset to the theme palette. Java palette + window background mirror the change.
  Unit tests: 6 new in `crates/core/tests/screen.rs`, 3 in `crates/render/tests/render.rs`.
- Cursor: block (palette cursor colour), underline, bar via DECSCUSR; blink follows `terminal-cursor-blink-rate` (frame shown hidden then visible).

## Input latency: key write -> frame ready for the compositor (30 x {char, backspace} = 60 samples each, idle shell, USB, same phone)
| build | write->echo parsed | echo->frame | TOTAL median | p90 | max |
|---|---:|---:|---:|---:|---:|
| stock Termux (instrumented) | 0.95 ms | 9.1 ms (UI-thread parse+draw) | **10.0 ms** | 19.1 ms | 22.8 ms |
| termux-rs fork | 0.63 ms | 3.4 ms render + 6.4 ms TextureView pickup | **10.9 ms** | 15.2 ms | 17.2 ms |
Reading: at an idle prompt latency is a wash (fork is ~0.9 ms worse at the median, ~4 ms better at p90). The Rust render itself is fast
(3.4 ms), but TextureView delivers the frame to the UI thread only on the next UI frame (~6.4 ms), which cancels the gain.
Method: probe timestamps on CLOCK_MONOTONIC in both builds (`bench/scripts/latency.py`); endpoints are "UI thread has the frame"
(fork: `onSurfaceTextureUpdated`; stock: end of `onDraw`), both before the final compositor/scan-out step (~1 vsync more, equal for both).
Not measured: latency under heavy output (where the stock UI thread is parsing; expect a large gap), true photon latency (needs a high-speed camera), battery.
Next lever: switch `TextureView` -> `SurfaceView` (frames go straight to the compositor, removing the ~6 ms pickup); needs the surface to sit above/below
the transparent TerminalView correctly.


---

# Input latency, round 2: SurfaceView + single-pass GL renderer, measured at the display
The first latency table above used different endpoints per build (fork: TextureView update; stock: end of onDraw), which favoured stock.
Re-measured with one common endpoint: **actual display present time** from `dumpsys SurfaceFlinger --latency <layer>` (CLOCK_MONOTONIC),
matched to each key write by the probe (`bench/scripts/sf-latency-run.sh`, `sf_latency.py`). 90 Hz panel (fixed), idle shell, USB, 3 runs x 60 key/backspace samples per build.

| build | per-run medians | POOLED median | p90 | max |
|---|---|---:|---:|---:|
| stock Termux (instrumented) | 50.1, 40.0, 48.0 ms | **47.1 ms** | 55.6 | 67.9 |
| termux-rs fork (SurfaceView, 1-pass GL) | 23.8, 32.3, 21.7 ms | **27.3 ms** | 36.1 | 41.0 |
~20 ms (42%) lower median, ~19 ms (35%) lower p90. Run-to-run medians vary by ~10 ms (vsync phase, bimodal ~15-22 vs ~33-38 ms), so only pooled numbers are quoted.

Where the fork's time goes (earlier build, same method): key write -> echo parsed 0.7 ms; echo -> swap start 2.4 ms (GL command encoding); GPU 3.5 ms;
**buffer ready -> on screen 24 ms** = SurfaceFlinger/HWC pipeline (panel presentation deadline 12.1 ms at 90 Hz). That last part is device-wide, not app-controllable;
the app-owned part is now ~7 ms. Changes made: TextureView -> SurfaceView (removes the ~6 ms UI-thread pickup and the HWUI hop),
one program/one draw call with no blending (compositing in the fragment shader), 3 rotating instance VBOs, cached uniform locations,
render-thread priority -8, and a post-swap `glClear` that moves the next buffer dequeue off the key->pixel path (uniform/clear stage 0.77 -> 0.08 ms).
Not effective: the GL draw call still costs ~1.5 ms of driver time per frame; no further cheap win found.

Throughput check after the rewrite (same `cat` 16 MiB flood): 532 ms and 513 ms (was 585 ms median): no regression.
Caveats: one phone/panel, idle-prompt typing only, adb-injected keys (injection time excluded; probe starts at app receipt), SF ring holds 128 frames per dump (batched).
Not measured: latency under output flood, touch-scroll latency, photon-level latency.


---

# Round 3: heavy output, touch-scroll, jittered idle (event-time start, SF present end)
Start = the injected event's own timestamp (keys: `input keyevent 70` ('=' marker, echo detected by content so a flood cannot fake it);
touch: `input swipe`, first frame that changes the scroll position). End = SurfaceFlinger actualPresentTime. 90 Hz, USB, randomised key spacing.

| scenario | stock Termux (instrumented) | termux-rs fork | notes |
|---|---|---|---|
| idle prompt (90 samples) | **45.2 ms** median, p90 59.5, max 71.6 | **35.4 ms**, p90 40.2, max 46.0 | per-run medians stock 41.8/42.0/55.6, fork 35.2/36.7/32.6 |
| typing during `yes` flood (marker key every ~0.9 s) | **frozen 13 s and 42 s** (one sample per run; Android logged `Choreographer: Skipped 1522 frames`) | **29.4 ms**, p90 36.8 (64 samples) | stock UI thread is saturated by parsing; keys wait behind it |
| touch-scroll through 6000 lines (215 samples each) | 27.9 ms, p90 38.9, max 47.7 | 27.7 ms, p90 28.2, max 39.1 | same median; fork has a much tighter tail |
Async swap + pacing (kept): flood 40.8 -> 29.4 ms; idle 35.3 (sync) vs 35.2 (async). Unbuffered touch dispatch: no gain (28.3 vs 27.7 ms), reverted.
Fork latency under flood (29 ms) is lower than idle (35 ms): a warm GPU/pipeline is faster (see LATENCY.md, keep-warm idea).

Front-buffer feasibility (`bench/src/bin/fb_probe.rs`, run on the phone): normal and overlay AHardwareBuffers allocate; FRONT_BUFFER does not
(`isSupported=0`). See LATENCY.md for the consequences.

Caveats: one phone/panel; injected (not physical) input, so touch-controller and key-switch latency are excluded; stock flood result has one
sample per run because the app was unresponsive; photon latency still needs a camera (`bench/camera/PROTOCOL.md`).


---

# Round 4: keep-warm tunings and the direct swapchain (idle key -> display, jittered, event-time start)
| config | per-run medians (ms) | pooled median | p90 |
|---|---|---:|---:|
| baseline (mask 0) | 33.9, 36.6 / 37.4, 35.5, 34.3 / 36.1, 34.3, 34.8 | 35.1-35.9 | ~39.7 |
| ADPF (1) | 35.2, 35.9 | 35.4 | 39.6 | (session creation failed on this device: effectively baseline)
| pin to big cores (2) | 34.0, 34.7 | 34.1 | 39.7 |
| GPU pre-kick (4) | 31.3, 34.7 / 36.2, 35.7, 35.6 | 33.1 / 35.7 | 39.1 / 39.5 |
| pin + kick (6) | 33.0, 33.4, 34.7 | 33.3 | 39.0 |
| compositor keep-alive (8) | 36.8, 31.0, 34.3 / 33.5, 36.6, 34.0 | 34.3 / 35.0 | 37.4 / 40.1 |
| direct swapchain (16) | 34.5, 38.1, 36.5 | 37.1 | 40.7 |
Run-to-run spread (~2-3 ms) is as large as every difference except the direct swapchain (slightly worse). Compositor stage (ready -> present):
window surface min 8.3 / p50 24.0 / p90 29.7 ms vs direct swapchain min 8.2 / p50 25.1 / p90 30.1 ms: identical. Host tests: 65 pass.

---

# Round 5: cost (CPU time per thread, memory), conformance, robustness
Method: `bench/scripts/cost-run.sh` (per-thread utime+stime from `/proc/<pid>/task/*/stat`, `dumpsys meminfo`), same phone, same workloads, USB.
`simpleperf` cannot attach to a non-debuggable app from the shell, so thread-level CPU accounting is the profile; battery drain is not computed while charging, so CPU time is the energy proxy (GPU not included).

| | stock Termux | termux-rs fork |
|---|---:|---:|
| CPU, 2 x `cat` 16 MiB flood (55 s window) | **11.93 s** (UI thread 7.61, reader 3.37) | **2.75 s** (reader 0.80, UI 0.51, HWUI 0.38, Rust render 0.23) |
| CPU, 60 key presses over 60 s | 3.23 s (HWUI RenderThread 1.03, UI 1.01) | 2.93 s (UI 0.71, HWUI 0.44, Rust render 0.33) |
| PSS idle / after flood / after typing | 75 / 71 / 69 MB | 82 / 74 / 73 MB |
Flood: ~4.3x less CPU (the stock UI thread parses and draws; the fork parses on the reader thread and draws on a GPU thread). Typing: about equal.
Memory: +3 to +7 MB for the fork (graphics +4 MB GL buffers, native +4 MB atlas/grid). Both builds are debug APKs with the latency probe compiled in (stock) / off (fork).

## Conformance (details: `bench/results/conformance.md`)
16/18 traces (12 real-app, 6 vttest) match alacritty at every chunk boundary (1 KiB and 7-byte chunks); the 2 differences are alacritty deviating from xterm semantics. vttest found and we fixed: DEC graphics table, DECCOLM.

## Robustness
- `cargo-fuzz` (`crates/core/fuzz`, target `screen`: arbitrary bytes, chunking, resizes + screen invariants): 46,496 runs / 150 s, no findings.
- ThreadSanitizer (nightly, `-Zbuild-std`, `crates/session/tests/stress.rs`: parse + snapshot + resize threads): clean on the current source.
- The stress test also caught a real panic in the new reflow code (cursor row underflow when content exists below the cursor); fixed + regression test.
- Host tests: 87 pass.

## Features added in this round
Procedural box drawing / block elements / powerline glyphs; fallback font chain (Samsung TrueType CJK, Noto Symbols, Roboto, Thai, Devanagari, Arabic; lazy-loaded); OSC 8 hyperlinks (underlined, tap to open http/https/mailto/tel);
reflow on resize (cursor tracked, wide chars never split, content anchored); DECCOLM side effects; complete DEC special-graphics table.
Verified on the phone: CJK, Hangul, Cyrillic, Greek, symbols, box frames, blocks, powerline bar, underlined link (screenshots `design/phone-glyphs3.png`).
Known limits: colour emoji (bitmap fonts) are not rendered; no complex-script shaping (Devanagari/Arabic joining); VT52 / double-height lines unsupported.
