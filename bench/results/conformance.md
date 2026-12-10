# Conformance: termux-core vs alacritty_terminal (oracle)

`bench/src/bin/conformance.rs` replays raw PTY traces through both emulators and compares the visible screen (text per row,
trailing blanks trimmed, wide-char spacers skipped) and the cursor after **every chunk** (1 KiB by default; also run at 7 bytes,
which exercises every mid-sequence state). `bench/traces/record.py` regenerates the traces inside Linux/WSL.

Negative control: `--sabotage N` drops one byte from our input only; the harness flags it at once (verified on `vim-edit.bin`).

## Traces (80x24, TERM=xterm-256color, UTF-8)
Real programs: `ls --color`, `git log --graph` + `git diff`, `seq` flood, UTF-8 text (CJK/combining/box/emoji), `less` paging+search,
`vim` edit session (number/cursorline/syntax/scroll/search), `nano` edit session, `tmux` split panes + zoom, `top -b`, 256-colour/truecolor SGR,
scroll regions, alternate screen. vttest menus: 1 cursor, 2 screen features, 3 character sets, 8 VT102 (insert/delete), 9 known bugs, 11 xterm.

## Result
- **16 of 18 traces match at every chunk boundary** (including all 12 real-application traces, at 1 KiB and at 7-byte chunks).
- Bugs found by vttest and fixed in termux-core: incomplete DEC special-graphics table (control-symbol glyphs `b c d e h i`, `_` = blank);
  DECCOLM (`CSI ? 3 h/l`) now clears the screen, homes the cursor and resets margins/origin mode (the host still owns the window size).
- Harness normalisation: alacritty stores literal TAB characters in cells skipped by a tab stop; mapped to blanks.
- The 2 remaining traces diverge where **alacritty deviates from xterm/vttest semantics** (our behaviour is the specified one; regression tests added):
  1. `vttest-2-screen`: `ESC[24A` inside a scroll region must stop at the region's top margin; alacritty jumps to row 1.
  2. `vttest-8-vt102`: `DCH n` past the end of line deletes only the cells that exist; alacritty clears `n` cells at the end (78 vs 79 cells for DCH 2 at the last column).
- Not covered: DECDHL/DECDWL double-size lines (menu 4), VT52 mode (menu 7), DECCOLM actual 132-column resize, sixel, keyboard/report menus (need replies).

esctest (iTerm2's Python suite) was not run: it drives a live terminal and relies on iTerm-specific queries; vttest + the oracle diff above is the practical equivalent here.
