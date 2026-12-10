# Tools and scripts

## Binaries (`bench/`, crate `termux-bench`)

| Tool | Does |
| --- | --- |
| `gen <ascii\|sgr\|utf8\|cursor> <MiB> <file>` | Seeded synthetic trace |
| `replay <trace> [KiB] [runs] [parse\|screen\|ghostty...]` | Throughput in MB/s and allocations |
| `conformance [--cols N] [--rows N] [--chunk N] <trace>...` | Diff of the visible screen against `alacritty_terminal` |
| `cluster_diff` | Grapheme cluster behaviour against libghostty-vt (needs `--features ghostty`) |
| `sync_check` | Renderer-facing state against libghostty-vt per chunk (needs `--features ghostty`) |
| `fb_probe` | Android only: can the device allocate front-buffer hardware buffers |

## Examples

| Command | Does |
| --- | --- |
| `cargo run --release -p termux-render --example render_file -- in out.png [cols rows px]` | Draw a file of text and escape sequences into a PNG with the CPU rasterizer |

## Scripts (`bench/scripts/`)

| Script | Does |
| --- | --- |
| `phone-bench.sh` | Run the throughput matrix on a connected phone |
| `flood.sh` | Background output flood for latency-under-load tests |
| `tune-ab.sh` | A/B the `debug.termuxrs.tune` masks with the key-to-display latency test |
| `cost-run.sh` | Memory and per-thread CPU cost of a build |
| `latency.py`, `sf_latency.py`, `fork-latency-run.sh`, `sf-*.sh` | Latency measurement |
| `gen_gfx_payloads.py` | Kitty graphics and sixel test payloads |
| `shell-integration.bash` | OSC 133 and OSC 7 marks for bash |
| `agent-snapshot.sh` | Ask the terminal for its snapshot |
