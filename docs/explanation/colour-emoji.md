# Colour emoji

## The problem

Android's colour emoji font is a vector font (COLRv1): each emoji is a tree of
gradients, transforms and layers. The glyph rasterizer the renderer uses reads
outlines only, so it drew emoji as flat outlines or empty boxes.

## The approach

The engine puts the right characters in the right cells. For a cell that holds a
colour emoji, the render thread asks the platform to draw it:

1. `wants_color(text, wide)` decides: wide cells with a pictographic base, any
   cluster with the emoji variation selector (U+FE0F), regional-indicator pairs
   and keycaps. Text-presentation symbols stay monochrome.
2. The renderer calls the `ColorRaster` trait. On Android that calls
   `RustCore.colorGlyph(text, w, h)` in Java, which draws the whole cluster with
   `Canvas.drawText` into a bitmap sized to the cell box (two cells when wide) and
   returns premultiplied RGBA bytes.
3. The result goes into a second atlas, an RGBA texture (1024 by 1024). The
   instance gets the `COLOR` flag and points into that atlas.
4. The fragment shader samples the colour atlas for flagged instances and blends
   it over the background.

New emoji upload only the changed rows of the colour atlas.

## Why not rasterize COLRv1 ourselves

It needs a paint-graph interpreter (gradients, composite modes, variable
fonts). The platform already has one that matches what every other app shows.
The cost is a JNI call per new emoji, paid once, because results are cached.

## What you need to know as a user

A flag, a family or a skin tone is one cluster only when mode 2027 is on.
Programs such as fish turn it on. Without it, a flag shows as two letters and a
family as three people. See [escape sequences](../reference/escape-sequences.md).
