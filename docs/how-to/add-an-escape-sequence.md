# How to add an escape sequence

Example: you want the engine to understand a new CSI sequence.

1. **Write the test first** in `crates/core/tests/screen.rs`
   (see [Tutorial 2](../tutorials/02-first-test.md)). Feed the sequence and
   check the result. Run it and watch it fail.
2. **Find where it belongs.** The parser (`crates/core/src/parser.rs`) splits
   the byte stream into events and calls the `Perform` trait. The screen
   (`crates/core/src/screen.rs`) implements it:
   - `esc(inter, byte)` for `ESC x`;
   - `csi(params, inter, ignored, action)` for `ESC [ ... x`;
   - `osc(payload, bell)` for `ESC ] ... ST`;
   - `dcs_hook` / `dcs_put` / `dcs_unhook` for `ESC P ...`;
   - `apc(payload)` for `ESC _ ...`.
3. **Add a match arm.** In `csi`, arms look like `([], b'G') => ...`: the first
   part is the intermediate bytes, the second the final byte. Use `p.get(i, default)`
   for numeric parameters.
4. **Set a DEC private mode?** Add a bit to `screen::mode`, map the number in
   the mode-setting function (the table that has `1 => mode::APP_CURSOR`), and
   answer DECRQM in `dec_mode_state` so programs can ask whether it is on.
5. **Reply to the program?** Call `self.respond("...")`. Replies are written
   back to the PTY by the session thread.
6. **Run everything**:

   ```sh
   cargo test -p termux-core
   cargo clippy --workspace --exclude termux-android -- -D warnings
   ```

7. **Check the speed.** The hot path (`print_run_bytes`, `csi_fast`, `sgr`) is
   tuned. If you touched it, [measure before and after](measure-performance.md).
8. **Document it** in [the sequence reference](../reference/escape-sequences.md).

The parser has a fuzz target. If your change reads parameters or allocates,
[run it](fuzz.md).
