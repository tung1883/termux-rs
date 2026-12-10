# Crates

| Crate | What it is | Notes |
| --- | --- | --- |
| `termux-simd` (`crates/simd`) | Finds the next control byte in a run of text | NEON, SSE2/AVX2 and a scalar fallback used as the test oracle |
| `termux-core` (`crates/core`) | VT parser, screen, scrollback, reflow, images, Unicode tables, command marks | No I/O. `parser.rs`, `screen.rs`, `grid.rs`, `cell.rs`, `graphics.rs` (kitty + sixel), `image.rs`, `marks.rs`, `emoji_data.rs` |
| `termux-input` (`crates/input`) | Encodes keys (legacy xterm and kitty protocol), mouse, paste and focus | `encode_key_event`, `KeyModes`, `Mods` |
| `termux-pty` (`crates/pty`) | Opens a PTY, runs a child, sets the window size | |
| `termux-session` (`crates/session`) | The thread that reads the PTY and parses; the renderer-facing `Staging` | `Shared::feed`, `Staging::sync_from` |
| `termux-render` (`crates/render`) | Font fallback, glyph atlas, colour atlas, per-cell `InstanceBuffer`, drawn glyphs, CPU reference rasterizer | `FontSet`, `Atlas`, `InstanceBuffer`, `ColorRaster`, `rasterize_cpu` |
| `termux-android` (`crates/android`) | JNI functions, the GLES renderer, the native PTY reader, the render thread | `termux_jni.rs`, `glr.rs`, `gimg.rs`, `tune.rs` |
| `termux-bench` (`bench/`) | Measurement and comparison tools | see [Tools](tools.md) |

## The pieces you will touch most

- `Terminal` (`termux_core::screen`) is a `Parser` plus a `Screen`. `feed(bytes)` runs the engine.
- `Screen` holds the grid, the cursor, the modes, the palette, images and command marks. `visible_text()`, `row(r)`, `snapshot_json(n)` read it.
- `Staging` (`termux_session`) is the renderer's private copy: only changed rows are copied under the lock.
- `InstanceBuffer::update(&Staging, &mut RenderCtx)` builds one `Instance` (28 bytes) per cell for the changed rows.
- `Instance.flags` (`iflags`): underline, strike, wide, double underline, cursor, selected, cursor shapes, wide tail, colour glyph.

## Dependencies

`termux-core`: `unicode-segmentation`, `unicode-width`, `miniz_oxide` (PNG and zlib for images).
`termux-render`: `fontdue` (glyph rasterizer), `libc`. `termux-android`: `jni`, `glow`, `libc`.
