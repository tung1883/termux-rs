---
title: Shape complex scripts (Arabic, Devanagari, Thai marks)
labels: help wanted,area: render
---
## Context
Each cell is drawn from one character's glyph, so scripts that need shaping (joining forms in Arabic, conjuncts in Devanagari) look wrong. Clusters are already modelled by mode 2027; they are drawn with the first character only.

## What to do
Propose a design in the issue first. A likely route: shape the cluster of a cell with a shaping library (for example `rustybuzz`), rasterize the resulting glyph ids, and put them in the atlas keyed by cluster. Keep ASCII and the common path untouched: measure the speed before and after.

## Done when
Arabic and Hindi sample text renders the way other terminals draw it, and the benchmark does not regress.
