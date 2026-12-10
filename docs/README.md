# termux-rs documentation

The documentation follows the [Diátaxis](https://diataxis.fr) framework. Pick the
kind of page that fits what you need right now.

|  | **Study** | **Work** |
| --- | --- | --- |
| **Practical** | [Tutorials](#tutorials): learn by doing | [How-to guides](#how-to-guides): solve a task |
| **Theory** | [Explanation](#explanation): understand why | [Reference](#reference): look up a fact |

## Tutorials

Start here if you are new. Each one takes you from nothing to a result.

1. [Build the engine and draw a screen](tutorials/01-build-and-draw.md)
2. [Write your first engine test](tutorials/02-first-test.md)
3. [Run termux-rs on a phone](tutorials/03-run-on-a-phone.md)

## How-to guides

For when you know what you want to do.

- [Report a bug with a recording](how-to/report-a-bug.md)
- [Add an escape sequence](how-to/add-an-escape-sequence.md)
- [Draw a character the renderer should own](how-to/add-a-drawn-glyph.md)
- [Measure speed, and compare with ghostty](how-to/measure-performance.md)
- [Let a program read the screen and commands (agent snapshot)](how-to/use-the-agent-snapshot.md)
- [Build a signed release APK](how-to/build-a-release.md)
- [Refresh the Termux fork patch](how-to/refresh-the-fork-patch.md)
- [Fuzz the parser](how-to/fuzz.md)

## Reference

Facts, to look up.

- [Crates and what is in them](reference/crates.md)
- [Supported escape sequences and modes](reference/escape-sequences.md)
- [The OSC 7770 agent protocol](reference/agent-protocol.md)
- [Settings, files and environment](reference/configuration.md)
- [Tools and scripts](reference/tools.md)

## Explanation

Background, trade-offs and the reasons behind the design.

- [How bytes become pixels](explanation/how-a-frame-is-made.md)
- [Why a Rust core behind Termux's Java API](explanation/why-a-rust-core.md)
- [Colour emoji](explanation/colour-emoji.md)
- [Why it is faster, and what it gives up](explanation/speed-and-trade-offs.md)

Older, longer notes: [Plan and status](../PLAN.md), [Integration](../INTEGRATION.md),
[Latency](../LATENCY.md), [Measurements](../bench/results), the
[design deck](../design/architecture.html).

Want to help? Read [Contributing](../CONTRIBUTING.md) and the
[starter issues](../.github/good-first-issues/README.md).
