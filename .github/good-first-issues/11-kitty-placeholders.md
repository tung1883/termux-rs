---
title: Kitty graphics: unicode placeholders
labels: help wanted,area: core
---
## Context
Kitty graphics placements work, but images cannot be placed with the Unicode placeholder (U+10EEEE) method that programs like tmux need to show images inside panes.

## What to do
Implement the placeholder method from the [kitty graphics specification](https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders): the cell's foreground colour and the diacritics encode the image id, row and column. The renderer then draws the matching part of the image in that cell.

## Where to look
`crates/core/src/graphics.rs`, `crates/render/src/images.rs`, `crates/core/tests/graphics.rs`.

## Done when
A test places an image by placeholders and checks the placement; a picture from `render_file` shows it.
