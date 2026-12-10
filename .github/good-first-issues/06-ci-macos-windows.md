---
title: Run the test suite on macOS and Windows in CI
labels: good first issue,area: ci
---
## Context
`.github/workflows/ci.yml` runs tests and clippy on Linux only. The crates are meant to build anywhere, and some tests use system fonts.

## What to do
Turn the `test` job into a matrix over `ubuntu-latest`, `macos-latest` and `windows-latest`. Make the tests that need a font skip cleanly when none is found (they already return early when `find_system_font()` is None). Keep clippy and the throughput smoke test on Linux only.

## Done when
All three pass in a pull request, or the ones that cannot pass have an issue that says why.
