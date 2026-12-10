# libghostty-vt as a contender (Ghostty's VT core, C API v1.0.3)

Added to the harness as a third emulator: stock Termux (Java), termux-core (ours), libghostty-vt.
Build: Zig 0.17.0, `zig build -Demit-lib-vt -Doptimize=ReleaseFast -Dcpu=baseline` (Linux x86_64: 4 min incl. dependency fetch; Android:
`-Dtarget=aarch64-linux-android.24` with `ANDROID_NDK_HOME`, 2 min). Static lib 22.8 MB (unstripped; .so 11.6 MB). FFI: `bench/src/ghostty.rs`,
enabled with `--features ghostty` and `GHOSTTY_LIB_DIR=<dir with libghostty-vt.a>`. Not stripped/LTO'd; baseline CPU (no AVX2/NEON-specific build flags).

## Parse + screen throughput (MB/s, 64 KiB chunks, median of 8-10 runs, same synthetic traces)
| trace | stock Termux (Java, phone) | ours (phone) | libghostty-vt (phone) | ghostty/ours (phone) | ours (x86_64 WSL2) | ghostty (x86_64 WSL2) | ghostty/ours (x86_64) |
|---|---:|---:|---:|---:|---:|---:|---:|
| ascii  | 6.8  | 142.7 | **227.1** | 1.59x | 648.1 | **708.0** | 1.09x |
| sgr    | 9.8  | 25.6  | **51.8**  | 2.02x | 79.5  | **152.8** | 1.92x |
| utf8   | 0.5  | 28.8  | **60.6**  | 2.10x | 84.9  | **217.7** | 2.56x |
| cursor | 11.4 | 48.0  | **58.0**  | 1.21x | 184.8 | **191.7** | 1.04x |
vs stock Termux's Java emulator on the phone: ghostty is 33x / 5.3x / 121x / 5.1x faster. (Phone numbers re-measured this session; ours differ slightly from the 148.6/27.6/28.9/49.6 reported earlier.)

## Conformance (same 12 real-app traces + 6 vttest menus, compared at every 1 KiB chunk)
- **12/12 real-application traces: libghostty-vt, alacritty and termux-core agree exactly** (vim, nano, tmux, less, git graph, colours, scroll regions, alt screen, UTF-8, ...).
- vttest: ghostty differs from both others on 4 traces. Inspected: it performs a real DECCOLM switch to 132 columns (rows extend past column 80, cursor col 118)
  where termux-core leaves the window size to the host, and one charset row differs only in an invisible character (blank vs NBSP). On the scroll-region test ghostty agrees with us and xterm
  (cursor stops at the top margin) rather than alacritty, except for one chunk. These are feature differences, not crashes or text corruption.

## What it would take to adopt, and what it would buy
- The end-to-end benefits are bounded: `cat` through the PTY is kernel-bound at ~45 MB/s and parsing already runs off the UI thread; the parser was 0.8 s of the fork's 2.75 s flood CPU,
  so a 1.6-2x faster parser saves roughly 0.3-0.4 s there. Colour-heavy and UTF-8-heavy output (2x) benefits most.
- Gains besides speed: grapheme clustering, kitty keyboard/graphics, sixel, real DECCOLM, hyperlinks and many more modes, all maintained upstream.
- Costs: Zig toolchain in the Android build; ~11-23 MB library (unstripped); pinned revision (API still evolving); a render adapter (ghostty's render state -> our Instance buffer),
  plus text extraction / selection / palette / link bridges behind the existing JNI facade.
- Not evaluated: the Android apps built on libghostty (Umbra, Chuchu, Tinyhack SSH, expo-libghostty, Composetty); not verified to run a local shell or Termux packages.

## Backend adapter prototype: ghostty -> our `Staging` (parse + renderer hand-off, A22)
`Ghostty::sync` (bench/src/ghostty.rs) updates ghostty's render state, walks only dirty rows, and converts cells, styles (interned into our table), graphemes
and the cursor into the renderer-side `Staging`, i.e. the same hand-off the real core uses. `sync_check` compares the result with our core per 1 KiB chunk:
**identical cells (text, style, wide flag) on all 12 real-app traces**; only the known vttest edge cases differ (DECCOLM etc.).

Throughput including one sync per chunk (MB/s, median of 8):
| trace | ours, 64K | ghostty, 64K | ours, 4K | ghostty, 4K |
|---|---:|---:|---:|---:|
| ascii  | 138.4 | 165.5 (1.20x) | 134.7 | 34.8 (0.26x) |
| sgr    | 25.7  | 43.2 (1.68x)  | 25.3  | 13.9 (0.55x) |
| utf8   | 28.8  | 55.1 (1.91x)  | 28.5  | 25.2 (0.88x) |
| cursor | 49.0  | 53.7 (1.10x)  | 48.0  | 23.4 (0.49x) |

Reading: the parse-only 1.2-2.1x lead shrinks to 1.1-1.9x with one sync per 64 KiB, and **reverses at one sync per 4 KiB**. The per-cell FFI calls
(raw, wide, style, grapheme length, grapheme buffer: 5 calls/cell) cost more than our plain memcpy of dirty rows. The real session syncs once per frame
(<= 90 Hz), so the 64 KiB column is the closer model, but at low output rates and heavy redraws the adapter is a net loss unless the per-cell path is bulk
(e.g. `ROW_DATA_CELLS_RAW` view + a style-id cache) or done on ghostty's side.
Verdict so far: not worth swapping the default core; the gain is real only on SGR/UTF-8 floods, and costs a Zig build plus an adapter we must maintain.

### Adapter v2: bulk row read (`ROW_DATA_CELLS_RAW`)
Decode ghostty's packed 64-bit cells in Rust (tag, codepoint, style id, wide), and use FFI only for cells that need it: a style lookup per distinct style id per row (8-entry cache),
and the grapheme buffer for cluster cells. The packed layout is not ABI-stable, so `Ghostty::new` self-checks it against `ghostty_cell_get` on a probe terminal and panics if it changed.
Output unchanged (sync_check identical to v1 on all 12 real traces).

| trace | ours 64K | ghostty v1 | **ghostty v2** | ours 4K | ghostty v1 | **ghostty v2** |
|---|---:|---:|---:|---:|---:|---:|
| ascii  | 138.6 | 165.5 | **203.3 (1.47x)** | 132.2 | 34.8 | **102.9 (0.78x)** |
| sgr    | 25.7  | 43.2  | **46.4 (1.81x)**  | 25.4  | 13.9 | **26.9 (1.06x)** |
| utf8   | 28.2  | 55.1  | **58.4 (2.07x)**  | 27.8  | 25.2 | **45.4 (1.63x)** |
| cursor | 50.1  | 53.7  | **55.6 (1.11x)**  | 49.2  | 23.4 | **44.4 (0.90x)** |
Remaining cost at 4K: `render_state_update` + per-sync fixed overhead, which dominates when little changes per sync. With one sync per frame (the real case) ghostty is 1.1-2.1x faster end to end.

## After optimizing our core (A22, MB/s, 64 KiB chunks, parse + screen, median of 8)
Profiled with simpleperf on the phone, then fixed the top items:
1. `StyleTable` used SipHash (27% + 14% of SGR-heavy runs): replaced with an Fx-style hasher, and skip the lookup for the default pen / default background.
2. CSI fast path in `Parser::feed`: a complete `ESC [ ... final` in the chunk is parsed in one tight loop instead of byte-by-byte state transitions (falls back to the state machine on intermediates, `:` sub-params, controls, or chunk splits).
3. `Perform::print_ascii`: pure-ASCII runs skip the second UTF-8/ASCII validation.
4. Scroll: one ring lookup per scroll, plus a read-ahead of the row that will be recycled a few scrolls later (the ring row was last touched 2000 lines ago and is out of cache: this alone was +31% on plain text).
5. `print_char`: one row lookup, wide-char fix-up only when flags are set; hot-range early-out in `char_width`.

| trace | ours before | **ours after** | gain | ghostty (screen) | ours/ghostty |
|---|---:|---:|---:|---:|---:|
| ascii  | 138.6 | **191.1** | +38% | 223.5 | 0.86x |
| sgr    | 25.7  | **74.4**  | +190% | 51.3 | **1.45x** |
| utf8   | 28.2  | **35.9**  | +27% | 60.4 | 0.59x |
| cursor | 50.1  | **83.2**  | +66% | 58.9 | **1.41x** |

With the Staging hand-off, one sync per 64 KiB: ours 189.7 / 74.2 / 35.7 / 82.9 vs ghostty (bulk adapter) 203.8 / 45.3 / 58.4 / 57.4. At one sync per 4 KiB ours wins on ascii (167.6 vs 94.3), SGR (71.4 vs 27.0) and cursor (80.3 vs 44.2); ghostty keeps UTF-8 (44.3 vs 35.1).
x86_64 (WSL2): ours 664 / 245 / 97.5 / 260 vs ghostty 727 / 153 / 209 / 197 (SGR and cursor in our favour, ASCII near parity, UTF-8 still 2x behind).
Correctness unchanged: 88 host tests pass, conformance vs alacritty still 16/18 (same two vttest traces), sync_check vs ghostty adapter 0 diverging chunks outside vttest.
Remaining gap: UTF-8 (std `from_utf8` + per-char `print_char`, 3 passes over the data) and the `screen-ascii` gate (still ~20% of parse-only, now memory-bound on scroll).

## Round 2: ASCII and UTF-8 (A22, MB/s, 64 KiB chunks, parse + screen, median of 8-10)
Further changes (simpleperf-driven):
- UTF-8: removed the std `from_utf8` pass (29% of the time) and the per-char `print_char`. `Perform::print_utf8` lets the screen decode strictly (rejecting overlongs, surrogates, >U+10FFFF) while writing cells directly into the row slice
  with the row lookup, style and cursor bookkeeping hoisted out of the loop. The parser still owns error handling: the screen consumes the longest valid prefix and the parser handles the rest. Unit-tested against std on 20k random byte strings.
- ASCII: one widening 64-bit store per byte (vectorised) instead of struct stores; wide-char fix-up only when flags are set; plain C0 controls in Ground skip the state machine; `prfm pstl1keep` (aarch64) / `prefetch` (x86_64) of the row recycled 16 scrolls ahead (insensitive to distance 2-32).

| trace | start of session | after round 1 | **after round 2** | ghostty |
|---|---:|---:|---:|---:|
| ascii  | 138.6 | 191.1 | **224.8** | 222.7 |
| sgr    | 25.7  | 74.4  | **79.6**  | 50.4 |
| utf8   | 28.2  | 35.9  | **80.5**  | 60.6 |
| cursor | 50.1  | 83.2  | **96.8**  | 56.8 |
(total vs the start: ascii 1.62x, sgr 3.1x, utf8 2.9x, cursor 1.9x)

With the Staging hand-off (parse + sync per chunk): 64 KiB: ours 228.7 / 79.5 / 81.4 / 96.2 vs ghostty 202.8 / 46.8 / 58.5 / 55.8. 4 KiB: ours 210.4 / 76.6 / 76.6 / 92.7 vs ghostty 92.8 / 26.6 / 44.2 / 42.9.
x86_64 (WSL2): ours 799 / 254 / 221 / 256 vs ghostty 735 / 154 / 207 / 175.
Checks: 89 host tests pass, conformance vs alacritty unchanged (16/18; same 2 vttest traces), ghostty-adapter Staging check 0 diverging chunks outside vttest, cargo-fuzz `screen` 9,203 runs / 93 s clean.
Conclusion: on this phone our core is now at least as fast as libghostty-vt on all four trace classes (parity on plain ASCII, 1.3-1.7x faster on the rest), so swapping cores buys speed nowhere; it would only buy features.

## Round 4: x86_64 rerun and a profile of libghostty-vt itself
x86_64 (WSL2, parse + screen, 3 runs each, MB/s, ours / ghostty): ascii 846 / 717, sgr 225 / 153, utf8 213 / 217 (tie), cursor 309 / 192.
The stale utf8 figure (184 vs 204) predated the emoji fast-path fix.

simpleperf on the phone, `replay ghostty` (symbols from the unstripped static lib):
- sgr: `vt_write` (stream parser, inlined) 36%, `vtPrintAscii` 17%, `sgr.Parser.next` 10%, `RefCountedSet<Style>.addContext` 10% + `Screen.manualStyleUpdate` 4%, `Handler.vt` 9%, `csiDispatchFinal` 4%.
  -> every SGR change goes through a ref-counted per-page style set; ours is a 16-entry pen cache in front of a global interned table (pen update ~19% of our sgr profile, no refcounts).
- cursor: `vt_write` 37%, `vtPrintAscii` 27%, `Screen.cursorAbsolute` 11%, `Terminal.setCursorPos` 8%, `csiDispatchFinal` 6%.
  -> a CUP crosses Stream -> Handler -> Terminal -> Screen, each layer updating cursor/page bookkeeping; ours is one match arm and a clamp.
- utf8: `PrintSliceMixedRow.fillRow` 52% + `simdutf convert_utf8_to_utf32` 19%.
  -> two passes (SIMD transcode to UTF-32, then per-cell placement with width/grapheme lookups); ours decodes and places in one scalar pass. simdutf is excellent at bulk transcoding, but this data has a multibyte char every ~3 bytes, which is its worst case.
- ascii: `vtPrintAscii` 33%, `memset` 12%, scroll machinery (`cursorScrollAbove` 8%, `Terminal.index` 6%, `PageList.grow` 5%, `Limits.enforce` 3%) ~22%.
  -> same memory-bound shape as ours (our scroll_up_full + memset ~ 26%), hence the tie.

## Round 5: tuned builds (CPU-targeted, stripped) and core pinning
A22 = Helio G80: 2x Cortex-A75 (cpu6-7) + 6x Cortex-A55 (cpu0-5). Both sides rebuilt with `-Dcpu=cortex_a75` / `cortex_a55` (ghostty, ReleaseFast, strip, SIMD on) and `-C target-cpu=cortex-a75` / `cortex-a55` (ours), pinned with `taskset`. MB/s, ascii / sgr / utf8 / cursor:

big core (A75), 8 runs:
| build | ours | ghostty |
|---|---|---|
| generic baseline | 219 / 80 / 85 / 108 | 224 / 50 / 61 / 57 |
| cortex-a75 | 225 / 80 / 87 / 109 | 217 / 52 / 60 / 58 |
| cortex-a55 | 233 / 80 / 85 / 108 | 228 / 51 / 60 / 58 |
little core (A55): baseline 114 / 39 / 47 / 50 vs 113 / 26 / 39 / 28; cortex-a55 build 113 / 40 / 47 / 50 vs 112 / 25 / 39 / 28.
Result: CPU targeting changes both sides by <= 4% (noise). The ranking is unchanged, so the earlier comparison was not an artefact of a generic build.
The little cores run both at about half speed, with the same ranking.

## Round 6: grapheme clusters, differential-tested against libghostty-vt
`bench/src/bin/cluster_diff.rs` feeds random strings built from 41 cluster-relevant atoms (combining marks, ZWJ, VS15/16, emoji, skin tones, regional indicators, Hangul jamo, Devanagari virama/conjuncts, Thai, Arabic marks, tag characters, keycap...) to both cores and compares the cells (text per cell, wide flags, cursor).
- First version (hand-written rules): **56.8%** of 30,000 strings agreed. The disagreements were systematic gaps in OUR rules: a tiny zero-width table (virama, Hangul V/T jamo, tag characters got their own cell) and no Indic/Hangul clustering.
- Now: cluster joins use UAX #29 (`unicode-segmentation`) for the few characters that can join without being zero-width, and widths come from `unicode-width` (hot CJK/emoji ranges short-circuited): **85.2%** agree.
- The remaining 14.8% are rule differences, not crashes: (a) VS15/VS16 after a non-emoji base: ghostty drops the selector, we keep it in the cluster; (b) skin-tone modifier after a non-emoji base or a flag: UAX #29 says Extend (we join), ghostty does not; (c) some regional-indicator pairs (e.g. B+S, U+G) ghostty leaves as two wide cells.
Cost: utf8 84.8 -> 79 MB/s on the big core (-7%); ascii/sgr/cursor unchanged (228 / 80 / 107). 8 grapheme tests, conformance unchanged (16/18).
Ghostty's own Zig test suite is not reusable here (unit tests of Zig internals, no data files), so differential testing against the library is the practical equivalent.

## Round 7: matching libghostty-vt's cluster behaviour (mode 2027)
The probe (`cluster_diff probe`) showed the earlier 85% was partly a measurement artefact: libghostty-vt clusters ONLY after DEC private mode 2027 is set (legacy wcwidth-style cells otherwise: no ZWJ/flag/tone joining). We now do the same: mode 2027 (`CSI ? 2027 h/l`, DECRQM `CSI ? 2027 $ p` answered), default OFF.
Rules matched, each found by probing ghostty:
- OFF: one code point per cell; width-0 characters (combining marks, ZWJ, variation selectors, tags, Hangul V/T) attach to the previous cell; leading ones are dropped.
- ON: UAX #29 clusters (`unicode-segmentation`) for ZWJ (only after a pictograph), regional-indicator pairs (all 676 pairs, like ghostty), Indic conjuncts and spacing marks; a skin tone only joins an Emoji_Modifier_Base that has none yet; a joined character with its own width (Thai/Lao SARA AM, Devanagari/Khmer/Myanmar spacing marks, virama conjuncts) makes the cluster 2 cells wide; stray Hangul V/T jamo with no leading consonant are dropped.
- VS15/VS16: kept only after a base in emoji-variation-sequences.txt (generated table, Unicode 18.0, `crates/core/gen_emoji.py`), dropped elsewhere; with clustering on, VS16 widens and VS15 narrows.
Differential result (30,000 random strings from 50 atoms, cell text + wide flags + cursor): **mode 2027 ON 99.6% agree, OFF 98.8%** (was 56.8% at the start of this thread). Residuals: ON, 101 exotic multi-atom strings; OFF, ghostty keeps a VS after some emoji-presentation bases (smile, rainbow, black flag) but not others (thumb, digit '1'), which follows no Unicode property we could find, so it is left alone.
Cost: utf8 on the big core 85 -> 78 MB/s over this thread (cluster checks on the per-character path; trigger lookup is a 512-entry table). ascii/sgr/cursor 229 / 81 / 108. 65 screen tests, conformance 16/18 unchanged, fuzz `screen` 6,094 runs clean.

## Round 8: tested against the spec instead of against ghostty (`crates/core/tests/unicode.rs`)
1. **Unicode GraphemeBreakTest.txt (18.0)**, 853 sequences driven through the terminal with mode 2027 on: 385 match exactly; 41 differ for two documented reasons (stray Hangul V/T jamo dropped instead of getting their own cell: 38; skin tone only attaches to an Emoji_Modifier_Base: 3); **0 unexplained**; 427 skipped (223 contain controls, 204 start with a zero-width character, which a terminal drops). The test fails if any other difference appears.
   It found one real gap: Prepend characters (Arabic number sign, etc.) did not join the next character. Fixed (GB9b), including when a chunk boundary separates them.
2. **Legacy-mode cursor advance == wcwidth sum** (20,000 random strings): found that the hot-range shortcut treated ALL of U+1F300..1F64F as wide, but text-presentation symbols there (e.g. U+1F321, U+1F441, U+1F43F) are one column. Fixed with exact Emoji_Presentation runs.
3. **`char_width` == Unicode tables for every code point U+0020..U+10FFFF** (one exemption, U+00AD soft hyphen = 1 column like wcwidth/xterm, tables say 0). Passes.
4. **Chunk-split invariance** (8,000 random cluster strings x byte-at-a-time and random split, both modes, 12 columns so wrapping is exercised): found that an ASCII character arriving in a later chunk ignored a pending join; fixed.
5. **Text round trip** (5,000 strings): clustered text comes out exactly as it went in.
Cost: utf8 on the big core 78 -> 75 MB/s (the exact emoji runs add compares to the per-character path); ascii/sgr/cursor 220 / 79 / 108. Fuzz `screen` re-run clean.

## Round 9: winning back utf8 after the correctness work
Profile (A22): `print_run_bytes` 72% of utf8 time (decode + width + cluster triggers + cell writes per character), `char_width` 5%.
Changes: ASCII bytes inside a mixed run skip decoding, width lookup and cluster triggers; the pending-join test is hoisted out of the per-character loop; `char_width` dispatches on the high bits so CJK / Hangul / emoji resolve in 1-2 compares (exhaustively re-verified against the Unicode tables for all code points). The property tests caught one regression on the way (a truncated sequence after a pending join), fixed.
utf8: phone 75 -> 80 MB/s (ghostty 60), x86_64 184 -> 192 (ghostty 206). ascii/sgr/cursor unchanged (227 / 79 / 108). x86_64 utf8 stays ~7% behind libghostty-vt's SIMD transcode.

## Round 10: x86_64 (Ryzen 5 5600H, WSL2, pinned to one core with `taskset`, median of 20 runs, MB/s)
No profiler is available in this WSL (no perf, no root), so the work was ablation-driven: remove one thing, re-measure pinned.
- Ablations: the cluster-trigger table lookup cost ~11% of utf8, `char_width` ~8%, the wide-cell fix-up check ~3%; the 4-byte-window UTF-8 decoder (code-point range checks instead of per-byte tables) was worth +8% over the byte-at-a-time one.
- Changes: one merged `classify()` (width + trigger in one dispatch, CJK/Hangul/Latin in 1-2 compares), the windowed decoder, a combined fix-up test, and **`[profile.release] lto = "fat", codegen-units = 1`** (the workspace had no release profile: default 16 codegen units, no LTO).
- The spec tests caught a regression from `classify` (Hangul syllable after a leading jamo no longer joined, GB6); fixed with a pending-join flag after leading jamo.

| trace | before | now (default x86-64 build) | ghostty | `-C target-cpu=native` |
|---|---:|---:|---:|---:|
| ascii  | 786 | **782** (800 with LTO alone) | 620-660 | 845-937 |
| sgr    | 219 | **224** | 145 | 240 |
| utf8   | 194 (ghostty 212) | **207** | 206 | 207 |
| cursor | 276 | **305** | 180 | 305-318 |
Result: utf8 is now a tie with libghostty-vt on x86_64 (it trailed by 7%), everything else leads by 1.2-1.7x. `panic = "abort"` gave nothing and was dropped.
Desktop builds can add `-C target-cpu=x86-64-v3` (AVX2/BMI2) for roughly +12-20% on plain text; it is not forced because it would break pre-2013 CPUs.
Phone with the same release profile (A75 core): ascii 220 / sgr 84 / utf8 81 / cursor 117 (ghostty 224 / 50 / 60 / 57).

## Round 11: sgr / ascii
After LTO inlined everything into `Terminal::feed`, profile granularity was lost, but the separate pen symbols showed ~29% of sgr time in pen handling (`sgr` 12%, `update_pen` 11%, `StyleTable::intern` 5%). The sgr trace uses all 256 foreground colours, so the 16-entry pen cache thrashed.
Changes: pen cache 16 -> 1024 entries; `SGR 0` / bare `CSI m` (half of all SGR sequences) resets the pen without hashing; a `Perform::sgr` entry point so `CSI Pm m` skips the general CSI dispatch.
A22 big core: sgr 84 -> **107** MB/s (ghostty 51); ascii 220-254 (memory-bound on the scroll, unchanged by design); cursor 113; utf8 83.
x86_64 pinned: ascii 828, sgr **298** (was 224), utf8 200, cursor 313 (ghostty 715 / 145 / 214 / 183). Conformance 16/18, all tests pass.
ascii cannot go much further in the parser: the remaining time is writing 8 bytes per input byte plus the recycled-row clear; end to end, `cat` of ascii is limited by the PTY transfer and the renderer (parse alone is ~70 ms of a ~420 ms `cat`).
