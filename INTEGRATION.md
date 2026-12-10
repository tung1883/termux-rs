# Integrating termux-rs into a Termux fork (option 1)

Goal: keep applicationId `com.termux` (so the existing prefix/packages keep working), replace the Java
emulator + Canvas drawing with the Rust core. Keep Termux's gestures, IME, selection UI, KeyHandler, extra keys,
service/session management untouched.

## Why this is a small surface
Outside `terminal-view`, only ~8 call sites use `TerminalSession.getEmulator()` (paste, colors, mode queries,
transcript text). Inside `terminal-view`, `TerminalView` (1520 lines) and `TextSelectionCursorController` read
the emulator through a limited API (rows/cols, cursor, mode flags, transcript row counts, selected text,
scroll counter). `TerminalRenderer` (Canvas) is the only drawing code.

## Data path today vs target
- Today: reader thread -> ByteQueue -> UI-thread Handler -> `TerminalEmulator.append` (Java, UI thread) -> `invalidate()` -> Canvas.
- Target: reader thread -> `RustCore.feed` (parse under Rust mutex, off UI thread) -> Rust render thread draws a
  `SurfaceView` placed under `TerminalView`. UI thread only gets a coalesced "screen updated" message.

## Java facade (keeps source compatibility)
- `TerminalEmulator.java`: same public fields/methods the app uses (`mColumns`, `mRows`, `mColors`, `isMouseTrackingActive`,
  `isAlternateBufferActive`, `paste`, `getCursorRow/Col`, `getScrollCounter`, `getScreen()` ...) implemented over `RustCore`.
- `TerminalBuffer.java`: facade for `getActiveRows`, `getActiveTranscriptRows`, `getSelectedText`, `getTranscriptText`, `getWordAtLocation`.
- `TerminalView.java`: `onDraw` no longer paints text; creates the GL `SurfaceView`, forwards size, top row (scroll),
  selection rectangle and palette to Rust. Gestures/IME/selection logic unchanged.
- `TerminalSession.java`: reader thread calls `RustCore.feed` directly; DSR/DA replies are drained and written to the process.

## JNI surface (`libtermux_rs.so`, built from `crates/android`)
create/destroy, feed(bytes), takeResponses, resize, state() (cursor, modes, transcript rows, scroll counter, flags),
getTitle/takeClipboard, getText(x1,y1,x2,y2), reset, setPalette(int[]), attachSurface/detachSurface, setViewport(topRow),
setSelection(x1,y1,x2,y2), setFont(path, px).

## Rust additions required
1. Viewport snapshot: copy scrollback lines at `top_row` (not only the active screen); all rows dirty when top_row changes.
2. Selection highlight flag in `Instance` (swap fg/bg) with per-row rebuild.
3. Text extraction for selection/transcript (wide chars, wrapped-line joining).
4. Palette from Java `TerminalColors`; OSC 4/10/11/104-112 set/query.
5. Scroll counter and auto-scroll semantics expected by `TerminalView`.
6. Cursor shape/blink. Sixel was dropped from the Java side at first and has since been re-implemented in the Rust core (plus the kitty graphics protocol).

## Test/deploy plan (no risk to the phone's real Termux)
1. Build stock fork with Gradle, run on the x86_64 API 28 emulator (`avd termux_test`), confirm bootstrap works.
2. Add the Rust core stage by stage, re-run on the emulator (UI automation via adb input + screenshots).
3. Only for the final phone install: back up (`tar -czf` of `files/home` and `files/usr` from inside Termux to
   shared storage), then uninstall the original (signature differs) and install the fork. Needs explicit user OK.
