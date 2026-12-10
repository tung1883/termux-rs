<h1>
<p align="center">
  <img src="docs/images/logo.png" alt="termux-rs logo" width="128">
  <br>termux-rs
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

![A phone terminal showing fonts, languages and box drawing alignment tests](docs/images/rendering.png)

## About

Termux's terminal is written in Java. It is slow when a program prints a lot:
on a phone, `cat` of a 16 MiB file takes 23 seconds, and under a steady
flood of output the screen can stop for more than ten seconds. termux-rs
replaces the emulator and the renderer with Rust. The app, the packages and the
`com.termux` name stay as they are, so `pkg` and your files keep working.

It is the terminal engine of Termux, not all of Termux. The activities,
services, settings, extra keys row and the plugins are still Termux's Java.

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
> termux-rs is experimental and replaces the Termux you have installed (it has
> the same package name, because Termux's packages need it). Android only
> updates an app that has the same key, so you must uninstall Termux first, and
> that deletes its files. **Back up your home directory before you try it.**
> After that, release builds signed with the termux-rs key update in place.

## Download

There is no release yet. Build the Rust library and the app, then install it:
[Developing termux-rs](HACKING.md).

## Documentation

The [documentation](docs/README.md) is arranged by what you need: tutorials to
learn, how-to guides to get a task done, a reference to look things up, and
explanations of why it works this way.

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
| 6 | Kitty keyboard protocol | ✅ |
| 7 | Colour emoji | ✅ |
| 8 | Termux:API, Boot and Widget tested | ❌ |
| 9 | A release build and a signing key | ✅ |
| 10 | Sending the engine to Termux | ❌ |
| 11 | Command marks and screen snapshots for AI agents | ✅ |

#### Speed

All numbers are from one phone (Galaxy A22) and one PC (AMD Ryzen 5 5600H), and
from four generated files of 16 MiB: plain text, text with random colours,
mixed UTF-8 and random cursor moves. Real programs use fewer colours, so read
the numbers as a guide. Termux's own emulator parses 7 to 11 MB/s of plain,
coloured and cursor-heavy output and 0.5 MB/s of mixed UTF-8. This engine parses
the same output at the speeds below, next to
[libghostty-vt](https://github.com/ghostty-org/ghostty), the terminal library of
Ghostty:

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

On the PC, the engine is faster than libghostty-vt on
plain text, colours and cursor moves, and about 7% slower on mixed UTF-8.

#### Why it is faster or slower

**Than Termux.** Termux parses in Java. From its code, the output is queued and
parsed on the UI thread, one `char` at a time, into a row object per line, and
the same thread then draws. This engine parses on its own thread, finds the next
control byte in a run of text with SIMD, stores each cell in 8 bytes of a flat
array, allocates nothing per character and draws only the changed rows with one
GPU call. That is why a flood of output no longer freezes the screen. I did not
profile Termux itself, so the reasons for its slow UTF-8 (0.5 MB/s) are likely
the conversion to UTF-16 and the per-character work, not measured.

**Than libghostty-vt.** I profiled both on the phone.

- Colours and cursor moves are about twice as fast here. These files are full of
  short escape sequences, and each one costs a fixed amount. In libghostty-vt
  every colour change goes through a reference-counted style set and every cursor
  move passes through four layers of code (stream, handler, terminal, screen).
  Here a complete sequence in the buffer is parsed in one loop, colours sit in a
  small cache and a cursor move is one step.
- Mixed UTF-8 is faster on the phone because the text is decoded and placed in
  one pass. libghostty-vt first converts it to UTF-32 with SIMD and then places
  each cell. On the PC that SIMD converter is strong and wins by about 7%.
- Plain text is equal. Both spend their time writing 8 bytes per input byte and
  clearing the row that scrolls in, so memory speed is the limit.

libghostty-vt does more than this engine: more of the grapheme rules, hyperlinks
and years of use. Part of the speed here comes from doing less. Building it for
the phone's own CPU changed nothing.

#### Kitty keyboard protocol

The encoder is tested and the hook in Termux's key handler is in the patch in
`termux-fork`. It is on only while a program asks for it; otherwise keys are
sent the old way.

#### Colour emoji

Emoji, flags, skin tones, family sequences and keycaps are drawn in colour. The
engine puts the cluster in the cells; the Android side draws it with the
platform's text engine, which reads the colour font (Android's colour emoji
font is a vector font, not bitmaps), and the renderer keeps the result in a
second, colour glyph atlas. Clusters need mode 2027 (programs like fish turn it
on); without it, a flag is two letters and a family is three people.

#### Command marks and snapshots for AI agents

Shells that send OSC 133 (prompt, command, output, exit code) and OSC 7 (the
directory) let the terminal remember each command with its output and exit
code, anchored to the text, so it survives scrolling. A program inside the
terminal can ask for the screen and the last commands as JSON:

```sh
mkdir -p ~/.termux && touch ~/.termux/agent-api        # opt in
. bench/scripts/shell-integration.bash                 # in ~/.bashrc
sh bench/scripts/agent-snapshot.sh 3                   # last 3 commands
```

The query is off unless that file exists, because a program on a remote
machine could otherwise read what is on your screen.

#### Release build

`app/build.gradle` in the patch signs release builds with the key in
`~/.termux-rs/keystore.properties` (never in the repository), keeps the
classes that the Rust library calls by name, and packages arm64 only.

#### Sending the engine to Termux

The fork has not been offered to Termux. It would have to be a change of the
terminal modules only, and the maintainers may not want a Rust dependency.

## What it draws

Box drawing, blocks, shades, triangles, sextants, diagonal mosaics and
Powerline arrows are drawn by the renderer to fit the cell exactly, so lines
meet without gaps. Rounded corners (`╭`) are drawn square for now.

![Japanese, Korean, Thai and symbols in the terminal](docs/images/unicode.png)

Text the main font lacks comes from the system fonts, which load in the
background so that the screen never waits for them.

![Three images drawn with the kitty graphics protocol](docs/images/graphics.png)

Sixel and the kitty graphics protocol draw images in the cells, and they scroll
with the text.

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

## License

[GPLv3](https://www.gnu.org/licenses/gpl-3.0.html). The fork is built on Termux, which
is GPLv3 too.
