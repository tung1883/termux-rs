# Pinch zoom and scrolling on the phone (A22)

## Zoom
Each font size step (a pinch sends many) made `TerminalView.setTextSize` -> `updateSize` -> `RustCore.attach`, and the render thread answered every one by destroying and recreating the EGL context, the surface and the shaders, reloading the font file, and starting the system fallback fonts over from scratch.
Measured with a temporary key hook that emulates one pinch step (12 steps, 250 ms apart): **every step took 87-144 ms on the render thread** ("attach took ... ms" log), so a pinch of 10 steps per second kept it permanently busy and the UI behind it waited.
Fix (render thread, `termux_jni.rs`):
- all queued `Attach` commands are taken at once and only the last one is applied (the skipped ones just release their window reference);
- when the surface is the same as before, the GL context, shaders and surface are kept; only the font set and the atlas are rebuilt (the atlas texture is invalidated so the new glyph sizes are uploaded);
- the new `FontSet` inherits the already loaded (or loading) fallback fonts (`FontSet::inherit_fallbacks`), so no system font is parsed again.
Result: **87-144 ms -> 12-18 ms per step** (the rest is parsing the primary 100 KB font file).

## Scroll
Profile during repeated swipes (simpleperf, 4 s): the app's main thread used 49.7% of the samples, mostly in the fling loop `post(this)` re-posting itself back to back (no vsync pacing), and every step called `invalidate()` -> a JNI call to push the view state even when nothing had changed, once per scrolled row.
Fix (Termux Java, `TerminalView`): fling steps use `postOnAnimation` (once per frame); `doScroll` applies the whole distance in one step; `pushViewState` skips the native call when the scroll row and selection are unchanged.
Result: main-thread samples 3,450 -> 1,304 (-62%), total samples for the same swipes 6,946 -> 4,757 (-31%). Frame times stay smooth: 255 frames, 0.4% janky, p50 7 ms, p95 9 ms, p99 11 ms (before: 252 frames, 0.8% janky, p95 10 ms).

Not changed: the Java edits are in the fork tree only; they are not in `termux-fork/0001-rust-core.patch`.
