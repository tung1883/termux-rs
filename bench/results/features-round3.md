# Round 3: features and optimizations (A22, Android 13, aarch64)

## Features
| feature | where | verification |
|---|---|---|
| Grapheme clusters (ZWJ, flags, skin tone, VS16) | core `print_char`/`print_run` | 6 unit tests incl. byte-at-a-time splits; colour-emoji glyphs NOT drawn (base glyph only) |
| Kitty keyboard protocol | core flag stacks (per screen), `input::encode_key_event`, JNI `encodeKey`, `TerminalView` hook | 3 core + 6 encoder tests; **on phone**: flags=1 Esc -> `CSI 27u`, Ctrl+C -> `CSI 99;5u`, Alt+X -> `CSI 120;3u`; flags=11 reports presses/releases as `CSI n;1:3u`; flags=0 sends raw ESC |
| DECCOLM | `?40h` + `?3h/l` -> `take_resize_request`, optional `deccolm_resize` | 2 tests |
| Sixel | DCS decoder (limits, P2 transparency), placement + cursor | 5 decoder tests, 2 screen tests, **on phone** (3 coloured bars, text below) |
| Kitty graphics | APC parser, transmit/display/put/query/delete, chunking, PNG + zlib + RGB(A), z-order, scroll/prune, alt screen, limits | 17 integration tests, 8 codec tests, GLES image pass (**on phone**: RGBA, PNG, a=p scaled placements, z=-1 under text) |

Safety: kitty `t=f/t/s` (file/shm) refused unless `set_allow_file_transfer(true)`; per-image 16 MPix, 256 MiB total (LRU), 4 MiB per APC, 32 MiB per sixel, 4096 placements.
Fuzz (cargo-fuzz): `screen` 11,540 runs and new `graphics` target 203,996 runs, no crashes.
Host tests: 136 pass (was 89). Conformance vs alacritty unchanged (16/18).

## Optimizations (parse + screen, 64 KiB chunks, MB/s)
| trace | start of round 3 | end | ghostty |
|---|---:|---:|---:|
| ascii  | 225 | 228 | 221 |
| sgr    | 80  | 80  | 50 |
| utf8   | 81  | 84  | 61 |
| cursor | 97  | 108 | 57 |
Done: cheaper `Params` reset, locals-then-publish CSI fast path, skip SIMD scan on controls, 16-entry pen cache, ASCII glyph table + FxHash atlas map,
per-row style memo. Renderer instance build (200x60, host): 403 -> 166 us full, 13 -> 6 us for one dirty row.
Measured and NOT done:
- lazy row clear on scroll: removing the clear entirely gains 8% on ascii (247 vs 228), so a correct lazy version gains less, at the price of aliasing risk.
- event-driven renderer wake: the render thread already sleeps on a condvar (0 idle wakeups); the hand-off costs 3% of parse throughput (ascii 221.7 -> 214.6, sgr 78.9 -> 75.8, utf8 76.0 -> 73.9; snapshot hold avg ~70 us, mostly CPU wake-up cost).
- scroll-aware sync: a full instance build is <1% of a 90 Hz frame and every row changes under flood anyway.
A regression found and fixed on the way: treating U+1F1E6..U+1F3FF as cluster candidates sent common emoji (U+1F389) down the slow path (-17% utf8 on x86); narrowed to regional indicators and skin tones.

Not re-measured: key-to-display latency (needs the probe APK build); the renderer change adds two uniform writes and an image-pass branch per frame.
