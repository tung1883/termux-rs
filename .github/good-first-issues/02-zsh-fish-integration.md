---
title: Shell integration scripts for zsh and fish
labels: good first issue,area: docs
---
## Context
`bench/scripts/shell-integration.bash` makes bash send OSC 133 (prompt, command, output, exit code) and OSC 7 (directory), which the terminal uses for command marks and the agent snapshot (`docs/reference/agent-protocol.md`). zsh and fish have no script yet.

## What to do
Write `shell-integration.zsh` and `shell-integration.fish` next to the bash one, sending the same sequences (use `precmd`/`preexec` in zsh, `fish_prompt`/`fish_preexec` events in fish). Mention them in the how-to (`docs/how-to/use-the-agent-snapshot.md`).

## How to check
Source the script in a Termux session with `~/.termux/agent-api` present, run `echo hi` and `ls /nonexistent`, then `sh bench/scripts/agent-snapshot.sh 3`. The JSON must show both commands, their output and exit codes 0 and 2.

## Done when
Both scripts work and an empty Enter does not create a command.
