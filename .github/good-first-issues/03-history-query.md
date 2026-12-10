---
title: Agent API: query scrollback lines
labels: good first issue,area: core
---
## Context
The OSC 7770 `snapshot` query returns the visible screen and the last commands. A program sometimes needs older text that is no longer on the screen.

## What to do
Add `ESC ] 7770 ; history ; N ST` that answers `ESC ] 7770 ; {json} ESC \\` with the last N scrollback lines (default 100, at most 5000) as a JSON array of strings. Keep the reply under 48 KiB and document it in the protocol reference (`docs/reference/agent-protocol.md`).

## Where to look
`crates/core/src/marks.rs`: `agent_query()` and `snapshot_json()`. Tests in `crates/core/tests/marks.rs`.

## Done when
Tests cover: off by default, N larger than the history, the size cap, and wrapped lines.
