---
title: Draw rounded box corners (U+256D..U+2570) as arcs
labels: good first issue,area: render
---
## Context
Box drawing characters are drawn by the renderer so that lines meet without gaps. The four rounded corners `╭ ╮ ╯ ╰` are drawn as square corners today, so they look like `┌ ┐ ┘ └`.

## What to do
Draw them as quarter circles that join the straight lines of the neighbouring cells exactly.

## Where to look
`crates/render/src/boxdraw.rs`: `render()` and `draw_lines()`. How to draw a glyph (`docs/how-to/add-a-drawn-glyph.md`).

## How to check
`printf '╭──╮\n│  │\n╰──╯\n' > t.txt` then `cargo run --release -p termux-render --example render_file -- t.txt t.png 10 4 24`. Add a test in `crates/render/tests/render.rs` that the arc touches the middle of the cell edges where the lines continue.

## Done when
The picture shows round corners with no gap or bump, at font sizes 14, 18 and 24.
