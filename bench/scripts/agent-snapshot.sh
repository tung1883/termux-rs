#!/bin/sh
# Ask the terminal for its screen and the last N commands (default 5) as JSON on stdout.
# Needs termux-rs with the agent API enabled:  mkdir -p ~/.termux && touch ~/.termux/agent-api
# and, for commands/output, shell integration (bench/scripts/shell-integration.bash).
n=${1:-5}
[ -t 0 ] || { echo "stdin must be the terminal" >&2; exit 1; }
old=$(stty -g)
trap 'stty "$old"' EXIT INT TERM
stty raw -echo min 0 time 3
printf '\033]7770;snapshot;%s\033\' "$n" > /dev/tty
# the reply is ESC ] 7770 ; <json> ESC \  (read until ESC \)
dd bs=1 2>/dev/null | awk 'BEGIN{RS="\033\\\\"} NR==1{sub(/^\033\]7770;/,""); print; exit}'
