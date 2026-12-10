# Why a Rust core behind Termux's Java API

termux-rs is not a new terminal app. It is the engine of Termux, rewritten, plus
a patch that makes Termux use it.

## What was replaced, and what was not

Replaced: the VT parser, the grid and scrollback, the text renderer and the key
encoders. They were Java and Canvas.

Not replaced: everything else in Termux, the service, the notification, the
activity, the extra keys, the settings, the plugins' intents and the package
prefix `/data/data/com.termux`. Termux's packages (`pkg install`) are built for
that prefix, so the fork keeps the package name and the whole ecosystem works.

## Why it sits behind the Java API

`TerminalEmulator` and `TerminalBuffer` keep their public methods but become
thin facades that call Rust over JNI. The rest of Termux does not change, and
the patch stays small enough to keep up with upstream. The cost is a JNI hop
for each call, so the facade batches state (one array for the cursor, modes and
size) instead of exposing many small getters.

## Why Rust

- The parse loop is a tight byte loop. A SIMD scan and fixed-size state beat the
  JVM's per-character calls; see [speed and trade-offs](speed-and-trade-offs.md).
- No garbage collector: no pauses while a program floods the screen.
- The engine is plain Rust crates with no Android code, so it is tested on a PC,
  fuzzed, and measured against other emulators with the same tools.

## The trade-offs

- A Rust dependency and a native library in a Java app: the build needs the NDK,
  and each ABI needs its own library (only arm64 so far).
- The fork must follow Termux upstream. Whether upstream would take the facade
  is an open question, see [Plan](../../PLAN.md).
- Same package name means it replaces an installed Termux, and the debug key
  cannot update one signed differently. Details in [Integration](../../INTEGRATION.md).
