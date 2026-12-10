---
title: Support DECDHL and DECDWL (double-height and double-width lines)
labels: help wanted,area: core
---
## Context
`ESC # 3` and `ESC # 4` (double-height, top and bottom halves), `ESC # 5` (single width) and `ESC # 6` (double width) are not supported.

## What to do
Store a per-line attribute in the grid, make the cursor limit that line to half the columns, and make the renderer draw those cells two cells wide (and the two halves of a double-height line from the same glyph). Start with DECDWL (`ESC # 6`).

## Where to look
`crates/core/src/screen.rs` (`esc()`), `crates/core/src/grid.rs` (row flags), `crates/render/src/lib.rs` (`make_instance`), the GLES shader in `crates/android/src/glr.rs`.

## Done when
Tests for the cursor limits and for erase and wrap on such lines; a picture from `render_file`.
