---
title: Evict colour glyphs one at a time instead of resetting the atlas
labels: help wanted,area: render
---
## Context
The colour emoji atlas (1024 by 1024) is shelf-packed. When it is full, `Atlas::color_glyph` resets the whole atlas, so every glyph is rasterized again.

## What to do
Keep a last-used time for each colour glyph and, when full, free the least recently used ones (a slot allocator by size class is enough: emoji have two sizes, one and two cells wide). Keep `take_color_dirty()` correct.

## Where to look
`crates/render/src/lib.rs`: `Atlas::color_glyph`, `take_color_dirty`. Explanation: Colour emoji (`docs/explanation/colour-emoji.md`).

## Done when
A test fills the atlas with more emoji than fit and checks that recently used glyphs are kept and the generation does not change.
