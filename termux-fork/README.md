# Termux fork with the termux-rs core

`0001-rust-core.patch` applies to termux/termux-app at commit `8629e63` (master, Dec 2026).

What it changes
- `terminal-emulator`: `TerminalEmulator` / `TerminalBuffer` become thin facades over `RustCore` (JNI);
  `TerminalRow`, `TerminalSixel`, `TerminalBitmap`, `ITermImage` and the Java emulator tests are removed.
  `TerminalSession`'s reader thread now parses (`RustCore.feed`) instead of queueing bytes for the UI thread.
- `terminal-view`: `TerminalView` extends `SurfaceView`; the Rust renderer draws into its surface (frames go straight to the compositor).
  `TerminalRenderer` keeps only the font metrics that define the grid.

Build
1. `cargo build --release --target x86_64-linux-android -p termux-android` (and `aarch64-linux-android`)
2. copy `libtermux_android.so` into `app/src/main/jniLibs/{x86_64,arm64-v8a}/`
3. `./gradlew assembleDebug -PndkVersion=<installed ndk>` (needs `local.properties` with `sdk.dir`)

Added since first cut: OSC 4/10/11/12 set + query and 104/110-112 resets, cursor shapes (DECSCUSR) and blink, theme reload sync.

Kitty keyboard protocol: `TerminalView` routes key events through `RustCore.encodeKey` while the application has enabled any kitty flag; legacy encoding otherwise.

Colour emoji: the render thread calls `RustCore.colorGlyph(String, w, h)` (Canvas, which reads the platform colour font) and keeps the result in a colour atlas.
Agent API: `RustCore.setAgentApi`; `TerminalSession` enables it when `$HOME/.termux/agent-api` exists (OSC 7770 snapshot, see README).
Release: `app/build.gradle` signs `release` with `~/.termux-rs/keystore.properties` if present (arm64 only); `app/proguard-rules.pro` keeps the classes the Rust library calls by name.
Zoom/scroll: pinch steps no longer rebuild the GL context (render thread, coalesced `Attach`); flings step once per frame; `pushViewState` skips unchanged state.

Latency probe: `RustCore.LATENCY_PROBE` (compile-time, default false) logs key-write/echo/frame timestamps;
`stock-latency-probe.patch` adds the equivalent to unmodified Termux; `bench/scripts/latency.py` summarises logcat.

Known regressions vs stock
- images: sixel and the kitty graphics protocol are now supported by the Rust core and renderer (see bench/results/features-round3.md); Termux's old Java sixel path stays removed
  or complex shaping (box-drawing/CJK need the font to contain them); transcript/selection use simplified joining.
- the Rust cursor ignores DECSCUSR blink variants (blink follows Termux's terminal-cursor-blink-rate setting).
- eglChooseConfig falls back to the ES2 bit; requires GLES 3.0 (emulator needs `-feature GLESDynamicVersion -gpu host`).
