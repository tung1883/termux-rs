# How to measure speed, and compare with ghostty

Read the caveats in [`bench/results`](../../bench/results) before you quote a
number. All numbers must come from release builds.

## Parse and screen throughput on your PC

```sh
cargo build --release -p termux-bench
./target/release/gen ascii 16 ascii.bin            # also: sgr, utf8, cursor
./target/release/replay ascii.bin 64 10 screen     # file, read KiB, runs, parse|screen
```

`replay` prints MB/s and allocations per MiB. Run each trace several times and
use the median. Pin to one core (`taskset -c 2` on Linux) to cut noise, and close
other programs.

## On a phone

```sh
cargo build --release --target aarch64-linux-android -p termux-bench --features ghostty
bench/scripts/phone-bench.sh                       # needs USB debugging
```

The script pushes the binary and traces to `/data/local/tmp/tb`, runs the matrix
and prints the CPU features. Phones throttle: wait for it to cool between runs.

## Compare with libghostty-vt

Build `libghostty-vt` with Zig 0.17 (`-Demit-lib-vt`), then:

```sh
GHOSTTY_LIB_DIR=/path/to/lib cargo build --release -p termux-bench --features ghostty
./target/release/replay ascii.bin 64 10 ghostty    # same trace through libghostty-vt
./target/release/cluster_diff                      # grapheme cluster differences with ghostty
./target/release/sync_check                        # renderer-facing state, ours vs ghostty, per chunk
```

`conformance` needs no ghostty: it replays traces through this engine and
through `alacritty_terminal` and reports where the visible screens differ.
It is a report, not a gate: no emulator is the truth.

## Before and after

For a change that claims to be faster, put both numbers in the pull request:
the same trace, the same machine, and the median of at least 10 runs. A change
that is slower on one trace but faster on another is fine if you say so.
