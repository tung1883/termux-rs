# Tutorial 2: write your first engine test

You will write a test that feeds bytes to the engine and checks what is on the
screen. Almost every change to the parser or the screen starts like this.

Finish [tutorial 1](01-build-and-draw.md) first.

## 1. Open the test file

Tests for the screen live in `crates/core/tests/screen.rs`. Look at the top of it:

```rust
fn term(cols: usize, rows: usize, input: &str) -> Terminal {
    let mut t = Terminal::new(cols, rows, 100);
    t.feed(input.as_bytes());
    t
}
fn lines(t: &Terminal) -> Vec<String> {
    t.screen.visible_text()
}
```

`term` makes a terminal of the size you give, feeds it text, and returns it.
`lines` returns the text of each row.

## 2. Add a test

Append this to the file:

```rust
#[test]
fn erase_to_end_of_line_keeps_the_text_before_the_cursor() {
    // CSI K erases from the cursor to the end of the line; \x1b[3G moves to column 3
    let t = term(10, 2, "abcdefgh\x1b[3G\x1b[K");
    assert_eq!(lines(&t), ["ab", ""]);
}
```

## 3. Run it

```sh
cargo test -p termux-core --test screen erase_to_end_of_line
```

It passes. Now break it on purpose: change `["ab", ""]` to `["abc", ""]` and run
it again. Read the failure message, which shows the real rows, then put it back.

## 4. Look at the cursor and the cells

A test can also check the cursor and single cells:

```rust
let t = term(5, 3, "abcdefgh");
assert_eq!((t.screen.cur.row, t.screen.cur.col), (1, 3));
```

`t.screen.row(r)` gives the `Cell`s of row `r` if you need colours or flags.

## Next

[Add an escape sequence](../how-to/add-an-escape-sequence.md) uses exactly this
test to drive a new feature.
