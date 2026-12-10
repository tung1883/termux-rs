# Latency architecture notes

Measured on a Galaxy A22 (Helio G80 / Mali, Android 13, fixed 90 Hz panel). All numbers: `bench/results/phase0-2-baseline.md`.

## Where the time goes (fork, idle prompt, key -> display present)
| stage | time | owner |
|---|---:|---|
| key event -> app handles it, PTY write | ~1-4 ms | Android input dispatch (vsync-batched) |
| PTY echo parsed (reader thread, Rust) | 0.7 ms | us |
| snapshot + instance build | 0.02 ms | us |
| GL command encoding (driver) | ~2 ms | us / Mali driver |
| GPU execution | ~3.5 ms | GPU (cold clocks when idle) |
| eglSwapBuffers | ~1.3 ms | us / libEGL |
| **buffer ready -> on screen** | **7-29 ms** (median ~15-24) | SurfaceFlinger + HWC: latch at the next vsync-sf, present one refresh later; panel presentation deadline 12.1 ms |

The last row is a property of Android's BufferQueue presentation model on this device, not of the terminal. Stock Termux pays
it too, plus its own UI-thread parse/draw and an extra HWUI hop.

## What was done (and measured)
1. Parse off the UI thread; 2. SurfaceView instead of TextureView (-6 ms UI pickup, no HWUI hop);
3. one program/one draw call, rotating instance buffers, cached uniforms; 4. post-swap clear (dequeue off the critical path);
5. **async swap (`eglSwapInterval(0)`) + render pacing (>= 10 ms between frames)**: under heavy output a newer frame replaces a
   queued older one instead of waiting behind it: 40.8 -> 29-30 ms, with no idle regression (35.3 vs 35.2 ms) and bounded GPU work.

## What cannot be done on this phone
- **Front-buffer rendering** (`AHARDWAREBUFFER_USAGE_FRONT_BUFFER`, scan-out straight from the buffer we draw into, no queue):
  `bench/src/bin/fb_probe.rs` shows `isSupported=0` and `allocate` fails for FRONT_BUFFER (normal and COMPOSER_OVERLAY usage work).
  The GPU/gralloc stack here does not provide it. It remains the only app-level way to skip the 7-29 ms stage on devices that do
  (many Pixels/recent Qualcomm); a runtime-detected fast path is therefore a reasonable future addition, not a fix for this device.

## Both follow-up ideas were implemented and measured: neither helps on this phone
Same idle test (event-time start, jittered, 2-3 runs x 30 samples per config; SF present as the end). Baseline (async swap, pacing) = 35.1-35.9 ms.

| idea | variant | pooled median | verdict |
|---|---|---:|---|
| keep-warm | ADPF performance-hint session (API 31) | 35.4 ms | **unavailable**: `APerformanceHint_createSession` failed on this device, nothing applied |
| keep-warm | pin render + reader threads to big cores (cpu6/7) | 34.1 ms | within noise (-1 ms) |
| keep-warm | GPU pre-kick on input receipt | 33.1 / 35.7 ms (two sets) | within noise |
| keep-warm | pin + GPU pre-kick | 33.3 ms | within noise |
| keep-warm | compositor keep-alive (re-present the frame at vsync rate for 400 ms after input) | 34.3 / 35.0 ms | no effect, so SurfaceFlinger going idle is not the cause either |
| direct swapchain | own AHardwareBuffers (EGLImage FBOs) + ASurfaceTransaction + release fences, no EGL window surface | **37.1 ms** | works and renders correctly, but **no gain** |

Why: SurfaceFlinger's "buffer ready -> on screen" stage has the *same distribution* with both submission paths
(window surface: min 8.3 / p50 24.0 / p90 29.7 ms; direct swapchain: min 8.2 / p50 25.1 / p90 30.1 ms). That stage is the
compositor/HWC pipeline (about two refresh periods deep on this device) and does not depend on how the buffer is handed over.
Frame-timeline control (`setFrameTimeline`) could only pick among the same vsync slots, so it was not built.
The earlier observation "29 ms under flood vs 35 ms idle" is therefore not a clock/compositor-wakeup effect (both tested above).

All variants stay in the code, default OFF (system property `debug.termuxrs.tune` bitmask: 1 ADPF, 2 pin, 4 GPU kick, 8 keep-alive,
16 direct swapchain; `bench/scripts/tune-ab.sh` A/Bs them). The direct swapchain is the prerequisite for front-buffer rendering on
devices whose gralloc supports `AHARDWAREBUFFER_USAGE_FRONT_BUFFER` (this one does not), so it is worth keeping.

## Remaining options
1. Run on a phone where front-buffer allocation succeeds (`fb_probe`), add the usage flag to the direct path and measure with a camera.
2. Higher refresh panel (120 Hz) shrinks the vsync-quantised stage proportionally.
3. Camera-based photon measurement (`bench/camera/PROTOCOL.md`), the only way to see scan-out and pixel response.

## Method notes (read before quoting)
- Start time = the injected input event's own timestamp (includes input queueing), end = SurfaceFlinger `actualPresentTime`.
  Earlier idle numbers (47 vs 27 ms) used app-receipt time and fixed-cadence injection (phase-locked to the 90 Hz vsync);
  current runs use event time and randomised spacing. The two methods differ by the input-dispatch delay; compare within a method.
- Camera (photon) latency is not measured: `bench/camera/PROTOCOL.md` + `frames_to_ms.py` are provided for whoever has a 240 fps camera.
