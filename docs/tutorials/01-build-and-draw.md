# Tutorial 1: build the engine and draw a screen

In this tutorial you build termux-rs on your computer, run its tests, and make
the engine draw a coloured screen into a PNG file. You need no phone.

You need [Rust](https://rustup.rs) (stable) and a copy of this repository.

## 1. Run the tests

```sh
cargo test --workspace --exclude termux-android --exclude termux-bench
```

This takes a minute the first time. Every line that ends in `ok` is a passing
test. If one fails, stop and ask in an issue: the tests pass on a clean checkout.

## 2. Make a file with escape sequences

Create `hello.txt`. A terminal draws colour when it reads an *escape sequence*,
the byte `ESC` (written `\x1b`) followed by a code. Put this in the file, with a
real ESC character before each `[`:

```text
Plain text, then [1;31mbold red[0m, then [38;2;80;200;120mgreen[0m.
Wide: 日本語 and an emoji: 🎉
Box:  ┌──────┐
      │ ok   │
      └──────┘
```

The easiest way to get the ESC bytes is a shell:

```sh
printf 'Plain text, then \033[1;31mbold red\033[0m, then \033[38;2;80;200;120mgreen\033[0m.\nWide: 日本語 and an emoji: 🎉\nBox:  ┌──────┐\n      │ ok   │\n      └──────┘\n' > hello.txt
```

## 3. Draw it

```sh
cargo run --release -p termux-render --example render_file -- hello.txt hello.png 60 8 20
```

The arguments are the input, the output, the columns, the rows and the font size
in pixels. Open `hello.png`. You should see the red and green text, the wide
characters taking two cells each, and the box drawn without gaps. The emoji
shows as a plain outline here: colour emoji are drawn by Android, so you only
see them in colour on a phone (see [Colour emoji](../explanation/colour-emoji.md)).

You just ran the whole engine: the parser read the bytes, the screen put
characters in cells, and the renderer turned the cells into pixels.

## 4. Change something

Edit `hello.txt`: add `\033[4munderlined\033[0m`, run step 3 again, and look at
the picture. Try `\033[7minverse\033[0m` and `\033[9mstrike\033[0m` too.

## Next

[Write your first engine test](02-first-test.md), or see
[how a frame is made](../explanation/how-a-frame-is-made.md) to learn what you
just ran.
