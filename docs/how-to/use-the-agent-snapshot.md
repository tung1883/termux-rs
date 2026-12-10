# How to let a program read the screen and commands

A program running inside termux-rs (for example an AI coding agent) can ask the
terminal for the screen and for the last commands with their output and exit
codes. It is off by default.

1. **Opt in.** The terminal only answers if this file exists:

   ```sh
   mkdir -p ~/.termux && touch ~/.termux/agent-api
   ```

   Open a new session after you create it.

2. **Teach your shell to send marks.** For bash, add to `~/.bashrc`:

   ```sh
   . /path/to/termux-rs/bench/scripts/shell-integration.bash
   ```

   This makes the prompt send OSC 133 (prompt start, command start, output
   start, exit code) and OSC 7 (working directory). Other shells: send the same
   sequences, see [the protocol](../reference/agent-protocol.md).

3. **Ask.**

   ```sh
   sh /path/to/termux-rs/bench/scripts/agent-snapshot.sh 3 | head -c 600
   ```

   You get one JSON object on stdout: the screen, the cursor, and the last 3
   commands.

4. **From your own program**: write `ESC ] 7770 ; snapshot ; N ESC \` to the
   terminal, put the tty in raw mode, and read until `ESC \`. The reply is
   `ESC ] 7770 ; <json> ESC \`.

Why opt-in: a program on a remote machine you are connected to could otherwise
read what is on your local screen.
