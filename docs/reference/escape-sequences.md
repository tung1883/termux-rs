# Supported escape sequences and modes

This lists what the engine understands. If something you need is missing, see
[Add an escape sequence](../how-to/add-an-escape-sequence.md).

## Text

- UTF-8, double-width characters, combining marks, and (with mode 2027) grapheme clusters: ZWJ sequences, flags, skin tones, Hangul, keycaps.
- Reflow on resize (wrapped lines re-wrap); the alternate screen is cleared on resize.

## Controls and ESC

BEL, BS, HT, LF, VT, FF, CR, SO/SI; `ESC 7` / `ESC 8` (save/restore), `ESC D` / `E` / `M` / `H`, `ESC c` (reset), `ESC =` / `ESC >` (keypad modes).

## CSI

Cursor moves (`A B C D E F G H f ` ` d`), erase (`J K X`, `ED 3` drops scrollback), insert/delete (`@ L M P`), scroll (`S T`), tab stops, scroll region (`r`), save/restore cursor, device reports (`DSR`, `DA`, `DECRQM`), `DECSCUSR` cursor shapes, window size reports.

## SGR

Bold, dim, italic, underline (single, double, curly), blink, inverse, hidden, strike, overline; 8, 16, 256 and truecolor foreground, background and underline colours (semicolon and colon forms).

## DEC private modes

| Mode | Meaning |
| --- | --- |
| 1 | Application cursor keys |
| 3 | 80/132 columns (DECCOLM, only when mode 40 is on and the host asks for the resize) |
| 5 | Reverse video |
| 6 | Origin mode |
| 7 | Autowrap |
| 9, 1000, 1002, 1003, 1006 | Mouse: X10, button, drag, any motion, SGR encoding |
| 12 | Cursor blink |
| 25 | Cursor visible |
| 40 | Allow DECCOLM |
| 1004 | Focus reporting |
| 47, 1047, 1049 | Alternate screen |
| 2004 | Bracketed paste |
| 2026 | Synchronized output |
| 2027 | Grapheme clustering (off by default; programs opt in and can ask with DECRQM) |

## OSC

| OSC | Meaning |
| --- | --- |
| 0, 1, 2 | Title |
| 4, 104 | Set, query, reset palette colours |
| 7 | Working directory (`file://host/path`) |
| 8 | Hyperlinks |
| 10, 11, 12, 110, 111, 112 | Default foreground, background, cursor colours |
| 52 | Clipboard |
| 133 | Semantic prompts: A prompt, B command, C output, D exit code |
| 7770 | Agent snapshot, see [protocol](agent-protocol.md) |

## Graphics

- **Kitty graphics** (APC `G`): transmit, place, delete, query; PNG and RGB/RGBA, zlib; placements scroll with the text. Not done: unicode placeholders, animation, file and shared-memory transmission (refused by default).
- **Sixel** (DCS `q`).

## Keyboard

The kitty keyboard protocol: `CSI > flags u` push, `CSI < n u` pop, `CSI = flags ; mode u` set, `CSI ? u` query, flags 1 to 31, per screen. Legacy xterm encoding otherwise.

## Not supported

Complex-script shaping, DECDHL (double-height lines), VT52 mode, kitty unicode placeholders.
