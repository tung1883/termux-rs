# Why it is faster, and what it gives up

The numbers are in the [README](../../README.md#speed) and, with caveats, in
[`bench/results`](../../bench/results). This page explains the causes.

## Against stock Termux

Stock Termux parses on the UI thread's side of a queue, one character at a time
through Java objects, and draws with Canvas. This engine reads a run of plain
text in one step with SIMD, writes 8-byte cells directly, and keeps the parser
on its own thread. On mixed UTF-8 the gap is largest, because the Java path handles each
character through several method calls.

## Against libghostty-vt

The two engines are close. Where this one is ahead (colours, cursor moves,
mixed UTF-8) it is because of choices that cost something:

- **Less work per character.** Common ranges of `wcwidth` are checked with
  tables built in; the full Unicode tables are only consulted for the rest.
  Clusters (mode 2027) take a slower path only when a character can join.
- **A smaller cell and a cache of styles.** 8 bytes per cell, and the last 1024
  distinct pens are cached so a colour change is a lookup.
- **Fewer features in the hot path.** libghostty-vt does more: more of the
  grapheme rules, hyperlinks and years of real-world fixes. Part of the speed
  here comes from doing less.

On plain text both spend their time writing memory and clearing the row that
scrolls in, so memory speed is the limit and they tie.

## How to trust a speed claim

- Same trace, same machine, release build, median of many runs.
- Check correctness first: a faster parser that draws the wrong screen is not
  faster. The conformance tools and the Unicode `GraphemeBreakTest` run in CI.
- Look at the whole path. Parsing is a small part of `cat bigfile` in the app:
  the PTY, the renderer and the screen take the rest.

See [How to measure](../how-to/measure-performance.md).
