---
title: Run vttest and record what passes
labels: good first issue,area: docs
---
## Context
We test the engine with unit tests, fuzzing and comparisons with other emulators, but nobody has recorded a pass or fail for each [vttest](https://invisible-island.net/vttest/) menu.

## What to do
Install vttest (`pkg install vttest` in Termux, or your distribution), run menus 1 (cursor), 2 (screen features), 3 (character sets), 6 (terminal reports), 8 (VT102) and 11 (non-VT100 features), and write what looked right and what did not, with a screenshot for each failure. Put the result in `bench/results/vttest.md`.

## Done when
The file lists every menu you ran, the device and the commit, and every failure has the exact vttest screen number. File a separate bug issue for each failure.
