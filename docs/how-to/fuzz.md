# How to fuzz the parser and screen

You need nightly Rust and `cargo install cargo-fuzz`.

```sh
cd crates/core
cargo +nightly fuzz run screen       # bytes, resizes and chunk sizes
cargo +nightly fuzz run graphics     # kitty graphics and sixel payloads
```

A crash prints the input that caused it and saves it under
`fuzz/artifacts/`. Turn it into a test in `crates/core/tests/` so it never comes
back, fix it, and run the fuzzer again for a few minutes.

The goal: no panics, no unbounded memory, no hangs, whatever the bytes are.
