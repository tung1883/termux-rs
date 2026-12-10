---
title: Build and package libtermux_android.so for x86_64
labels: help wanted,area: android
---
## Context
Only arm64 has the Rust library, so the release build packages arm64 only and the app crashes on x86_64 emulators and 32-bit phones.

## What to do
Build `x86_64-linux-android` (the linker path is already in `.cargo/config.toml`), copy the library to `app/src/main/jniLibs/x86_64/`, remove the `abiFilters` restriction for that ABI in the patch, and write the steps in the tutorial (`docs/tutorials/03-run-on-a-phone.md`). Check that GLES 3.0 emulation works (the emulator needs `-gpu host`).

## Done when
The app starts in an x86_64 emulator and `seq 1 1000` scrolls.
