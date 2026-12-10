# Native PTY reader (A22, Termux fork, `cat` of a 16 MiB trace inside Termux, 5 runs each, ms)

Before: Java `TermSessionInputReader` thread: `FileInputStream.read` into a 32 KiB `byte[]`, then `RustCore.feed` JNI (copies it again), replies returned to Java and written by the Java writer thread.
After: a native `TermReader` thread `poll`s + `read(2)`s the PTY master (own `dup`, so Java closing its fd can never make us read a recycled fd number) into a reusable 64 KiB buffer, parses it, writes terminal replies (DSR/DA...) straight back (only when the PTY accepts data; bounded at 64 KiB), and calls `TerminalSession.nativeInput()` (coalesced by the existing `mUpdatePending` flag). `stopReader` wakes it through a pipe and joins it; `destroy` stops it first.

| trace | before (median / min) | after (median / min) | change |
|---|---:|---:|---:|
| ascii | 441 / 383 | **396 / 377** | -10% |
| sgr | 460 / 439 | **414 / 413** | -10% |
| utf8 | 891 / 561 | 864 / 523 | -3% (renderer-bound, see below) |

CPU for 2x `cat` 16 MiB (55 s window): 2.75 s -> **2.53 s** (-8%); the reader thread 0.80 s -> 0.62 s. 60 s of typing: 2.93 s -> 3.00 s (noise). PSS idle 82 -> 88 MB, after flood 74 -> 79 MB (native heap +4 MB; includes the image/LTO changes made since the earlier build, not isolated to the reader).
For reference the parse-only cost of 16 MiB is ~70 ms (ascii) and ~210 ms (utf8) on this phone, so the remaining time is `cat`/kernel PTY transfer, the render thread and the UI.

Verified on the device: typing and echo, a DSR round trip (`ESC[6n` answered by the native reader, received by the shell), `exit` closes the session without a crash.
The utf8 flood is dominated by something else: random CJK/emoji means constant glyph-atlas misses (fontdue rasterization) in the render thread, not PTY or parsing.

## Follow-up: the utf8 flood (simpleperf on the phone)
Profiling the flood showed the PTY reader was NOT the cost; the render thread was. First time a character that the primary font lacks appears, `FontSet::font_for` loaded every fallback font on the render thread: with an emoji (present in no font) that means all 17 fallbacks, and fontdue parses every glyph outline of a font when it loads it (CFF CJK fonts: `_parse_char_string` 25%, `Geometry::curve_to`/`push`/`finalize` another 28% of that thread). One frame took **3,043 ms** (logged by a new "slow instance build" diagnostic), i.e. the screen froze for 3 s at the first CJK/emoji/symbol character. It also explained why the first ~3 utf8 `cat` runs took ~950 ms and later ones ~560 ms.
Fix: fallbacks load on a background `font-loader` thread (nice 19). The render thread skips fallbacks that are still loading (glyph marked provisional), the atlas resets when more fonts have arrived, and the loader requests a redraw each time one finishes, so tofu squares are replaced a few seconds later without any output having to arrive. Host test: first async frame 186 us, converges to exactly the blocking result.
Not done: the JNI "new input" callback still looks its method up by name on every chunk (about 4% of the reader thread on this CheckJNI-enabled debug build); caching the method id and coalescing callbacks would remove it.

| `cat` 16 MiB, A22, median of 5 (ms) | Java reader | native reader | + async fonts |
|---|---:|---:|---:|
| ascii | 441 | 396 | 439-443 (re-run, same code path; run-to-run drift ~10%) |
| sgr | 460 | 414 | 422-426 |
| utf8 | 891 | 864 | **578-591** (-35% vs Java reader; steady state ~550) |
Per-run utf8 sequence before: 896 943 956 614 559 576 534 569; after: 632 624 763 862 708 631 539 / 596 562 657 565 759 882 560 (the first runs no longer pay for font loading in the foreground; the remaining spikes are the low-priority loader finishing plus full atlas rebuilds).
Checked on the device: Japanese, Korean, Thai, symbols and the check mark render after the fonts arrive (colour emoji such as U+1F600 are still tofu: no colour-bitmap font support), no frame over 15 ms logged.
