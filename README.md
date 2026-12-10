<h1>
<p align="center">
  termux-rs
</h1>
  <p align="center">
    A fast terminal engine for Termux, written in Rust.
    <br />
    It replaces Termux's emulator and renderer and keeps its apps and packages.
    <br />
    <a href="#about">About</a>
    ·
    <a href="#download">Download</a>
    ·
    <a href="#documentation">Documentation</a>
    ·
    <a href="CONTRIBUTING.md">Contributing</a>
    ·
    <a href="HACKING.md">Developing</a>
  </p>
</p>

![A phone terminal showing images drawn with the kitty graphics protocol](docs/images/graphics.png)

## About

Termux's terminal is written in Java. It is slow when a program prints a lot:
on a Galaxy A22, `cat` of a 16 MiB file takes 23 seconds, and under a steady
flood of output the screen can stop for more than ten seconds. termux-rs
replaces the emulator and the renderer with Rust. The app, the packages and the
`com.termux` name stay as they are, so `pkg` and your files keep working.

It is the terminal engine of Termux, not all of Termux. The activities,
services, settings, extra keys row and the plugins are still Termux's Java.

![Japanese, Korean, Thai and symbols in the terminal](docs/images/unicode.png)

The engine is a set of crates that also work without Android:

**`termux-core`** is the VT parser, the screen, the scrollback and the image
decoders: [`crates/core`](crates/core).
**`termux-render`** turns a screen into glyphs and image quads:
[`crates/render`](crates/render).
**`termux-input`** encodes keys, mouse, paste and focus:
[`crates/input`](crates/input).

It speaks xterm, grapheme clusters (mode 2027), the kitty keyboard protocol,
sixel and the kitty graphics protocol.

> [!CAUTION]
> termux-rs is experimental and replaces the Termux you have installed. The
> build is signed with a debug key. Android only updates an app that has the
> same key, so you must uninstall Termux first, and that deletes its files.
> **Back up your home directory before you try it.**

## Download

There is no release yet. Build the Rust library and the app, then install it:
[Developing termux-rs](HACKING.md).

## Documentation

- [Plan and status](PLAN.md): what is done, what is not, and why.
- [Integration](INTEGRATION.md): how the Rust core sits behind Termux's Java API.
- [Latency](LATENCY.md): where the time between a key and the pixels goes.
- [Measurements](bench/results): every benchmark, with its caveats.
- [Architecture](design/architecture.html): the design deck.

## Contributing and Developing

Bug reports with the bytes that broke it are the most useful thing you can
send. Read [Contributing to termux-rs](CONTRIBUTING.md) first, and
[Developing termux-rs](HACKING.md) to build it.

## Roadmap and Status

termux-rs is used by its author on one phone and has not yet been used widely.

The plan, roughly in order:

|  #  | Step | Status |
| :-: | --- | :----: |
| 1 | Parser, screen, scrollback and reflow | ✅ |
| 2 | GPU renderer with font fallback and drawn box characters | ✅ |
| 3 | A Termux fork with the Rust engine behind its Java API | ✅ |
| 4 | PTY output read and parsed in Rust | ✅ |
| 5 | Grapheme clusters, sixel and kitty graphics | ✅ |
| 6 | Kitty keyboard protocol | ⚠️ |
| 7 | Colour emoji | ❌ |
| 8 | Termux:API, Boot and Widget tested | ❌ |
| 9 | A release build and a signing key | ❌ |
| 10 | Sending the engine to Termux | ❌ |
| 11 | Command marks and screen snapshots for AI agents | ❌ |

#### Speed

All numbers are from one phone (Galaxy A22) and from made-up output, so read
them as a guide. Termux's own emulator parses 7 to 11 MB/s of plain, coloured
and cursor-heavy output and 0.5 MB/s of mixed UTF-8. This engine parses the same
output at the speeds below, next to [libghostty-vt](https://github.com/ghostty-org/ghostty),
the terminal library of Ghostty:

| Output | termux-rs | libghostty-vt |
| --- | ---: | ---: |
| Plain text | 240 MB/s | 225 MB/s |
| Colours (SGR) | 107 MB/s | 51 MB/s |
| Mixed UTF-8 | 83 MB/s | 60 MB/s |
| Cursor moves | 112 MB/s | 58 MB/s |

In the whole app, `cat` of 16 MiB takes about 0.4 seconds for plain text and
about 0.6 seconds for mixed UTF-8. Parsing is a small part of that: the rest is
the PTY, the renderer and the screen. The time from a key to the pixels is
about 35 ms, and most of it is Android's compositor (see [LATENCY.md](LATENCY.md)).

On a PC with an AMD Ryzen 5 5600H, the engine is faster than libghostty-vt on
plain text, colours and cursor moves, and about 7% slower on mixed UTF-8.

#### Kitty keyboard protocol

The encoder is finished and tested. The hook in Termux's key handler works on
the author's phone, but it is not yet in the patch file in `termux-fork`.

#### Colour emoji

The engine puts emoji in the right cells, but it draws them as the plain
outline of the character or as an empty box. Android's colour emoji font is a
bitmap font that the renderer can not read yet.

#### Sending the engine to Termux

The fork has not been offered to Termux. It would have to be a change of the
terminal modules only, and the maintainers may not want a Rust dependency.

## How it is tested

- About 150 unit and integration tests, including the Unicode `GraphemeBreakTest`
  (385 sequences match, and 41 differ for two documented reasons).
- After every 1 KiB of output, the screen is compared with `alacritty_terminal`
  on 18 recorded sessions (vim, tmux, less, vttest and more). 16 match at every
  step. Two vttest sessions differ.
- Fuzzing of the parser, the screen and the image decoders.
- Differential tests against libghostty-vt, which found real mistakes in the
  grapheme rules.

## How it treats untrusted output

Terminal output can come from anyone, so every decoder has a limit.

- One image is limited to 16 megapixels, and all images together to 256 MiB.
- A kitty graphics command that reads a file from the phone is refused, unless
  the host turns it on.
- The payload of one escape sequence is limited to 4 MiB.
- A program that never reads its replies can not make the engine grow without end.

## Related projects

Other projects by the same author:

- [Totality](https://github.com/tung1883/totality): A fast file manager for Windows that reads and writes Mac disks.
- [Umbr](https://github.com/tung1883/umbr): Run many AI coding agents without losing grip on your system.
- [faultdisk](https://github.com/tung1883/faultdisk): Inject a faulty mock disk to test your program.
- [alloc-guard](https://github.com/tung1883/alloc-guard): Guard yourself against bad allocations.

## License

MIT or Apache-2.0. You can select the license. The Termux fork contains code
from [Termux](https://github.com/termux/termux-app), which is GPLv3, so an app
built from it is GPLv3.
