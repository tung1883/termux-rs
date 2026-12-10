# How bytes become pixels

A program writes bytes. A frame appears a few milliseconds later. This page
explains the path and why it is shaped this way.

```text
 PTY  ──read──▶  parser  ──events──▶  screen (grid, cursor, marks)
                                          │  dirty rows
                                          ▼
                                   Staging (renderer's copy)
                                          │
                                          ▼
                       InstanceBuffer (one 28-byte instance per cell)
                                          │
                                          ▼
                              GLES: one draw call ──▶ screen
```

## Threads

- **The reader thread** reads the PTY, runs the parser and the screen, and writes
  replies (device reports, clipboard queries) back. It holds the terminal lock
  only for one slice of 4 KiB at a time, so the renderer never waits behind a
  whole 64 KiB read.
- **The render thread** wakes when something changed. It takes the lock, copies
  only the changed rows into its own `Staging`, and releases it. Everything
  after that, including building instances and drawing, runs without the lock.
- **The UI thread** (Java) handles touch, the keyboard and the layout. It no
  longer parses or draws.

## What "changed" means

The screen marks rows dirty when a cell changes. The renderer wakes up for
changed rows, and also when only the cursor moved or a mode changed, because a
moved cursor changes how two rows look even though no cell changed. With no
output there are no frames at all.

## What is rebuilt

`InstanceBuffer::update` rebuilds the changed rows, the old and new cursor rows,
and any rows the selection touched. A scroll, a palette change, an atlas reset
or a resize rebuilds everything. The GL backend re-uploads the whole instance
array each frame (about 42 KB on the phone) and draws every cell in one
instanced draw call. That is cheap at this size; a damage-rectangle scheme would
save little and needs surface support that is not guaranteed.

## Glyphs

Each glyph is rasterized once into an atlas (a coverage texture). The fragment
shader reads the atlas and mixes background and foreground per pixel.
Box drawing, blocks and similar shapes are drawn procedurally to fit the cell
exactly. Colour emoji go to a second atlas, see [Colour emoji](colour-emoji.md).
Fallback fonts load on a background thread, so a missing character never stalls
a frame; the first frames may show the primary font's version until the
fallback arrives.

## Why not draw on the UI thread

The UI thread also runs layout, the keyboard and scrolling. Drawing there makes
typing wait behind everything else. A separate render thread that writes straight
to a `SurfaceView` surface keeps the key-to-pixel path short. The rest of the
delay is Android's compositor, see [Latency](../../LATENCY.md).
