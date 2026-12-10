# termux-rs

Experimental Rust rewrite of the Termux terminal stack (VT emulator, grid, renderer, Android shell),
written from scratch with a data-oriented design. See `design/architecture.html` (deck),
`PLAN.md` (plan) and `bench/results/` (measured numbers; read the caveats there before quoting).

Status: runs as a fork of the real Termux (`com.termux`, same packages and prefix) with the Rust core behind the Java API; see PLAN.md for
phase status, bench/results for measurements, LATENCY.md for the latency analysis. Debug-signed; no release key yet.

License: MIT OR Apache-2.0.

## Layout
crates/{simd,core,input,pty,session,render,android}, bench/, android/ (Java shell + `build.sh`, no Gradle).

## Build / test
    cargo test --workspace --exclude termux-android
    android/build.sh          # needs Android SDK build-tools + NDK 27; installs nothing
