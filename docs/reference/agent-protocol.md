# The OSC 7770 agent protocol

A program in the terminal reads the screen, the cursor and the last commands.

## Enabling

Off unless the file `$HOME/.termux/agent-api` existed when the session started.
When off, the terminal ignores the query and sends nothing.

## Marks the shell sends

| Sequence | Meaning |
| --- | --- |
| `ESC ] 133 ; A ST` | Prompt starts |
| `ESC ] 133 ; B ST` | The command the user types starts |
| `ESC ] 133 ; C ST` | The command's output starts |
| `ESC ] 133 ; D ; <code> ST` | The command finished with this exit code |
| `ESC ] 7 ; file://host/path ST` | Working directory |

`ST` is `ESC \` or BEL. Marks are ignored on the alternate screen. A prompt with
no command (just Enter) is not a command. At most 512 commands are kept; marks
are anchored to the text, so they survive scrolling and resizing.
`bench/scripts/shell-integration.bash` sends these for bash.

## The query

```text
ESC ] 7770 ; snapshot [; N] ST
```

`N` is how many of the last commands to include (default 5, at most 512). The reply:

```text
ESC ] 7770 ; <json> ESC \
```

## The JSON

```json
{
  "cols": 54, "rows": 28,
  "cursor": {"row": 27, "col": 0, "visible": true},
  "alt_screen": false,
  "title": "",
  "cwd": "/data/data/com.termux/files/home",
  "screen": ["row 0 text", "row 1 text"],
  "commands": [
    {
      "id": 2,
      "command": "ls /nonexistent",
      "output": "ls: cannot access '/nonexistent': No such file or directory",
      "output_truncated": false,
      "exit_code": 2,
      "running": false,
      "cwd": "/data/data/com.termux/files/home"
    }
  ]
}
```

- `exit_code` is `null` while the command runs. `running` is true until the `D` mark.
- `output` keeps the last 8 KiB; `output_truncated` says if the start was cut, or if the output scrolled out of the history.
- Wrapped lines in `output` are joined. Control characters are escaped, so the reply is valid JSON.
- The whole reply is at most 48 KiB; the oldest commands are dropped first.
