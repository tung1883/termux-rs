# termux-rs: plan and status

Architecture: `design/architecture.html`. Latency analysis: `LATENCY.md`. Fork integration: `INTEGRATION.md`, `termux-fork/`.
All measurements and their caveats: `bench/results/phase0-2-baseline.md`, `bench/results/conformance.md`.

## Status by phase
| phase | status | evidence |
|---|---|---|
| 0 baseline + harness | done | Termux vs fork on a Galaxy A22: emulator-only, end-to-end `cat`, latency (3 methods), CPU per thread, memory. Not done: Perfetto frame traces (SurfaceView GL frames are not in gfxinfo), battery drain (not computed while charging), photon latency (needs a camera: `bench/camera/PROTOCOL.md`) |
| 1 parser + SIMD | done | NEON/AVX2/SSE2 + scalar oracle; 77k-input cargo-fuzz run, no findings |
| 2 grid/screen/scrollback | done | 8-byte cells, slab ring, OSC 4/8/10-12/52, reflow on resize, DECCOLM, full DEC graphics |
| 3 conformance + input | done | 16/18 traces match alacritty at every chunk (12 real-app + vttest); 2 diffs are alacritty deviating from xterm; input encoders unit-tested. esctest not run (iTerm-specific) |
| 4 PTY, threads, snapshot | done | measured on device; TSan-clean stress test |
| 5 renderer | done | GLES3 single-pass; fallback fonts, procedural box/blocks/powerline, synthetic bold/italic, OSC 8 underline. Not done: colour emoji, complex-script shaping |
| 6 Android shell | done | runs as the real Termux (`com.termux`) fork; SurfaceView |
| 7 compatibility | done (see below) | pkg install, vim, tmux, htop, git, ssh, python, fzf, less verified on the phone; colors.properties live reload |

## Phase 7 decisions
- **Prefix / ecosystem**: the fork keeps `com.termux`, so `/data/data/com.termux/files/usr` and every package work (verified: `pkg update/install`, vim, tmux, htop, git, openssh, python, fzf, less).
- **Termux plugins (API/Boot/Widget/Styling)**: not installed or tested. They talk to the app through intents and custom permissions and are signature-gated, so they only work if signed with the same key as the fork. Decision: out of scope until a release key exists; the fork does not change the Java service/intent layer they use.
- **Settings**: colors.properties, termux.properties, font.ttf are handled by Termux's unchanged Java code; colour reload is bridged to the Rust palette (verified live). Cursor blink follows `terminal-cursor-blink-rate`.
- **Reflow**: implemented (wrapped lines re-wrap, cursor tracked, wide chars never split); alternate screen is cleared on resize like most terminals.
- **Release / signing**: NOT done. The installed fork is debug-signed. A release key is the maintainer's decision, and changing the signing key on a device forces an uninstall (data loss) unless the same key is reused; see "Open decisions".
- **Licence**: MIT OR Apache-2.0 for termux-rs; the Termux fork patch derives from GPLv3 Termux code, so the combined APK is GPLv3 (`termux-fork/README.md`).

## Known limits
No colour-emoji glyphs (clusters are modelled and positioned correctly, but drawn with the monochrome base glyph), no complex-script shaping, no DECDHL/VT52, no kitty unicode placeholders / animation frames, kitty file/shm transmission is refused by default, DECCOLM only resizes when the host asks for it (`take_resize_request` / `deccolm_resize`), selection text joining follows wrapped-line flags only,
cursor blink variants of DECSCUSR are ignored (blink follows the Termux setting), on-screen latency is bounded by Android's compositor (see LATENCY.md).

## Open decisions (need the owner)
1. Commit the work (nothing is committed; the repo was `git init`ed only).
2. Release signing key and distribution (F-Droid/GitHub), which determines whether current installs can be upgraded in place.
3. Upstream strategy: maintain the fork vs. propose the facade as a Termux PR.
