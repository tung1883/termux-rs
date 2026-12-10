# Round 4: kitty keyboard, colour emoji, release build, command marks

Phone: Galaxy A22, Android 13. Everything below was run on the phone unless noted.

| Feature | Where | Test |
| --- | --- | --- |
| Kitty keyboard in the app | `TerminalView` hook + `RustCore.encodeKey`, now in `termux-fork/0001-rust-core.patch` (applies to termux-app `8629e63`, checked with `git apply --check`) | round 3 phone checks; encoder tests |
| Colour emoji | `ColorRaster` trait (render), colour atlas + `COLOR` instance flag, GLES `u_ctex` on unit 1, JNI -> `RustCore.colorGlyph` (Canvas draws the cluster) | 2 render tests (fake rasterizer reaches the pixels; `wants_color` rules); phone: emoji, flag, family, skin tone and keycap in colour with mode 2027 |
| Release build | `app/build.gradle` release signing from `~/.termux-rs/keystore.properties`, R8 keep rules for JNI-called names, arm64 only | `apksigner verify` ok, signer `CN=termux-rs release`; dex contains `colorGlyph`, `nativeInput`, `setAgentApi`, `encodeKey`, `startReader`. Not installed: it cannot update the debug-signed app without an uninstall |
| Command marks + agent snapshot | `crates/core/src/marks.rs` (OSC 133, OSC 7, OSC 7770), `RustCore.setAgentApi` | 9 core tests (output survives scrolling into history, running command, empty prompt, hostile text JSON, reply <= 48 KiB, query off by default); phone with a bash integration script: command, output (wrapped lines joined), exit code 2 for a failing `ls`, cwd, `running` for the query itself, valid JSON |

Fixed on the way: cursor-only moves (arrows) did not redraw (`Shared::feed` now also wakes the renderer when the cursor, the modes or the cursor style change).

Fixed after the first round
- A new emoji uploads only the rows of the colour atlas that changed (`Atlas::take_color_dirty` + `glTexSubImage2D`), not the whole 4 MiB; the first use or an atlas reset still sends everything. Test: `colour_atlas_reports_only_the_changed_rows`.
- The CPU rasterizer keeps underlines, strike-through and cursor shapes on colour glyphs. Test: `an_underlined_emoji_keeps_its_underline_in_the_cpu_output`; on the phone an underlined emoji shows its underline.
- Command marks and image placements follow the text when a resize re-wraps lines: `Grid::reflow` now returns where each tracked old line went, and `Screen::resize` remaps marks and placements (those whose line fell out of the window are dropped). Tests: `marks_follow_the_text_when_a_resize_re_wraps_lines` (fails without the remap), `resizing_does_not_invent_or_lose_a_visible_command`.

Known limits
- Colour emoji need mode 2027 to form flags, families and skin tones; a text-presentation symbol stays monochrome.
- A command or image whose line is pushed out of the scrollback window by a resize is dropped.
- The agent API is a per-terminal opt-in file (`~/.termux/agent-api`); the JSON reply drops the oldest commands to stay under the 64 KiB PTY write cap.
