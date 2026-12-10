# How to draw a character in the renderer

Box drawing, blocks, shades, triangles, sextants, mosaics and some Powerline
shapes are drawn by the renderer to fit the cell exactly, so lines meet without
gaps. A font cannot promise that. Use this when a font's version of a character
leaves seams.

1. Look at `render()` in `crates/render/src/boxdraw.rs`. It returns a coverage
   bitmap (`w * h` bytes, 255 = ink) for a code point, or `None` to let the font
   draw it.
2. Add your range to the `match` in `render()` and write a function that fills
   the bitmap. Coordinates are in pixels; the cell is `w` by `h`.
3. For shapes defined by Unicode names (sextants, diagonals), prefer the
   generator: `crates/render/gen_legacy.py` reads the Unicode names and writes
   `src/legacy_data.rs`. Run it with a Python whose `unicodedata` knows the
   characters:

   ```sh
   python crates/render/gen_legacy.py > crates/render/src/legacy_data.rs
   ```

4. See it:

   ```sh
   printf '\xe2\x97\xa2\xe2\x97\xa3\n' > g.txt   # U+25E2 U+25E3
   cargo run --release -p termux-render --example render_file -- g.txt g.png 20 2 24
   ```

5. Add a test to `crates/render/tests/render.rs`: render the cell and check a
   few pixels, and that two neighbours touch (no gap column).
