# Starter issues

Small, well described tasks for people new to the project. Each file here is
an issue that can be filed as it is: the first lines are its title and labels,
the rest is the body.

**Pick one**, say so on the issue so nobody does it twice, and read
[Contributing](../../CONTRIBUTING.md) and the
[tutorials](../../docs/tutorials/01-build-and-draw.md). If you are stuck for more
than an hour, ask on the issue.

| File | What | Size | You need |
| --- | --- | --- | --- |
| [01-rounded-corners](01-rounded-corners.md) | Draw `╭ ╮ ╯ ╰` as arcs | small | Rust, a PC |
| [02-zsh-fish-integration](02-zsh-fish-integration.md) | Shell integration for zsh and fish | small | zsh or fish |
| [03-history-query](03-history-query.md) | Agent query for scrollback lines | small | Rust |
| [04-cursor-blink-variants](04-cursor-blink-variants.md) | Honour DECSCUSR blink and steady | small | Rust, a phone helps |
| [05-vttest-checklist](05-vttest-checklist.md) | Run vttest and record the results | small | a PC or phone, no Rust |
| [06-ci-macos-windows](06-ci-macos-windows.md) | Run the tests on macOS and Windows in CI | small | GitHub Actions |
| [07-colour-atlas-lru](07-colour-atlas-lru.md) | Evict old colour glyphs one by one | medium | Rust |
| [08-x86-64-library](08-x86-64-library.md) | Package the library for x86_64 (emulator) | medium | Android NDK |
| [09-double-height-lines](09-double-height-lines.md) | DECDHL double-height and double-width lines | medium | Rust |
| [10-complex-script-shaping](10-complex-script-shaping.md) | Shaping for Arabic and Indic scripts | large | Rust, text shaping |
| [11-kitty-placeholders](11-kitty-placeholders.md) | Kitty graphics unicode placeholders | large | Rust |

## Filing them

When the repository has a GitHub remote, with the `gh` tool logged in:

```sh
.github/good-first-issues/file.sh
```

It creates the labels and one issue per file. Run it once.
