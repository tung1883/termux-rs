# How to report a bug with a recording

Most screen bugs are one program printing bytes that the engine draws wrongly.
The bytes are the best bug report.

1. Record the output of the program on a Linux or Termux shell:

   ```sh
   script -q -c 'the-program --its --arguments' recording.bin
   ```

2. Shrink it. Find the shortest part that still shows the problem. A few lines
   is ideal. If you do not know how, send the whole file and say so.
3. Check that it holds no passwords, tokens, host names or personal text.
4. Replay it on the PC, to see if the bug is in the engine and not the phone:

   ```sh
   cargo run --release -p termux-render --example render_file -- recording.bin out.png 100 30 18
   ```

5. Open an issue with the *Bug* template and attach `recording.bin` (and
   `out.png` if it shows the problem).

If you are able to, turn the recording into a test: see
[Tutorial 2](../tutorials/02-first-test.md). A bug with a failing test is the
fastest to fix.
