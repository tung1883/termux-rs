# Settings, files and environment

## On the phone

| What | Where | Effect |
| --- | --- | --- |
| Agent snapshot | `~/.termux/agent-api` (empty file) | Lets programs query the screen with OSC 7770 |
| Colours, font, extra keys | Termux's own `colors.properties`, `font.ttf`, `termux.properties` | Handled by Termux; colour changes reload live in the Rust renderer |
| Cursor blink | `terminal-cursor-blink-rate` in `termux.properties` | The Rust cursor follows it |
| Latency tuning | system property `debug.termuxrs.tune` (bitmask) | 1 ADPF hint, 2 pin render threads to big cores, 4 GPU pre-kick, 8 compositor keep-alive, 16 direct swapchain. Default 0 (all off). Set with `adb shell setprop` |
| Log | `adb logcat -s termux-rs` | Attach times, slow frames, GL errors |

## For building

| What | Where | Effect |
| --- | --- | --- |
| NDK linker paths | `.cargo/config.toml` | Change to your NDK |
| Release key | `~/.termux-rs/keystore.properties` or `$TERMUX_RS_KEYSTORE_PROPERTIES` | `storeFile`, `keyAlias`, `storePassword`, `keyPassword` |
| libghostty-vt | `$GHOSTTY_LIB_DIR` with `--features ghostty` | Builds the comparison tools |
| Android NDK for Gradle | `-PndkVersion=...` | Your installed NDK version |

## Build profile

Release builds use `lto = "fat"` and `codegen-units = 1`. Never compare speed
numbers from a debug build.
