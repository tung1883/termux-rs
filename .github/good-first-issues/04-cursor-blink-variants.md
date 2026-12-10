---
title: Honour DECSCUSR blinking and steady cursor styles
labels: good first issue,area: render
---
## Context
`CSI Ps SP q` (DECSCUSR) sets the cursor shape and whether it blinks: 1 blinking block, 2 steady block, 3 blinking underline, 4 steady underline, 5 blinking bar, 6 steady bar. The shape is honoured, but blinking follows the Termux setting `terminal-cursor-blink-rate` whatever the program asks.

## What to do
Keep the blink state in the screen (the shape is already in `cursor_style`) and make the renderer blink only when the style says so, or when the user setting turns it on for style 0/1. Decide and document the rule.

## Where to look
`crates/core/src/screen.rs` (`cursor_style`, `CURSOR_BLINK`), `crates/android/src/termux_jni.rs` (`cursor_on`).

## Done when
A test sets each style and checks the reported blink state; on a phone, `printf '\e[2 q'` gives a steady block.
