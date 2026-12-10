# Developing termux-rs

This page is a short summary. The [documentation](docs/README.md) has tutorials,
how-to guides and a reference.

## What you need

- Rust, stable.
- For the Android library: the Android NDK 27 and `rustup target add aarch64-linux-android`.
  The linker paths are in [`.cargo/config.toml`](.cargo/config.toml); change them to your NDK.
- For the app: a checkout of [termux-app](https://github.com/termux/termux-app) at the commit in
  [`termux-fork/README.md`](termux-fork/README.md), and the Android SDK.
- Optional: Zig 0.17 to build libghostty-vt for the comparison tools, and `cargo-fuzz` on nightly.

## Build and test

```sh
cargo test --workspace --exclude termux-android --exclude termux-bench
cargo build --release --target aarch64-linux-android -p termux-android
```

The second command makes `libtermux_android.so`. Copy it into
`app/src/main/jniLibs/arm64-v8a/` of the Termux checkout and build the app with
`./gradlew assembleDebug`. The Java changes are described in
[termux-fork/README.md](termux-fork/README.md).

## Layout

- `crates/simd`: the scan that finds the next control byte in a run of text.
- `crates/core`: parser, screen, scrollback, images and the Unicode tables.
- `crates/input`: key, mouse, paste and focus encoders.
- `crates/pty`, `crates/session`: the PTY and the thread that parses its output.
- `crates/render`: font fallback, the glyph atlas and the per-cell instance buffer.
- `crates/android`: the JNI functions, the GLES renderer and the standalone shell.
- `bench/`: the tools that measure speed and compare the engine with other emulators.

## Measuring

```sh
cargo build --release -p termux-bench --bin replay
bench/scripts/phone-bench.sh          # any phone with USB debugging
```

Read the caveats in [`bench/results`](bench/results) before you quote a number.

## Fuzzing

```sh
cd crates/core
cargo +nightly fuzz run screen
cargo +nightly fuzz run graphics
```

## Comparing with libghostty-vt

Build `libghostty-vt` with Zig, then:

```sh
GHOSTTY_LIB_DIR=/path/to/lib cargo build --release -p termux-bench --features ghostty
```

This adds `replay ... ghostty`, `conformance` against ghostty and the
`cluster_diff` tool.
