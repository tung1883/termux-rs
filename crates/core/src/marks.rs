//! Command marks (OSC 133 semantic prompts) and the agent snapshot. A child module of `screen`.
//!
//! Shells that send OSC 133 let the terminal know where each prompt, command and its output start and end:
//!   `OSC 133 ; A` prompt start, `B` command input start, `C` output start, `D [; exit-code]` command finished.
//! The terminal keeps one [`Command`] per prompt, anchored to absolute line numbers (they scroll with the text).
//! A program inside the terminal (for example an AI agent) can then read the screen, the commands, their output and
//! exit codes as JSON, if the host allowed it (`agent_api`): `OSC 7770 ; snapshot [; N]` answers with
//! `OSC 7770 ; <json> ST`.
use super::*;
use std::collections::VecDeque;

/// Most commands kept (oldest dropped first).
const MAX_COMMANDS: usize = 512;
/// Output text kept per command in a snapshot (the tail is kept).
const MAX_OUTPUT_BYTES: usize = 8 * 1024;
/// A reply is never larger than this: the PTY write path has a 64 KiB cap.
const MAX_REPLY_BYTES: usize = 48 * 1024;

/// One prompt / command / output cycle. Lines are absolute (see `Screen::scrolled`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    pub id: u64,
    pub prompt_line: i64,
    /// where the typed command starts (OSC 133;B)
    pub input: Option<(i64, usize)>,
    /// first line of output (OSC 133;C)
    pub output_line: Option<i64>,
    /// line the cursor was on when the command finished (OSC 133;D); output ends above it unless the cursor was past column 0
    pub end: Option<(i64, usize)>,
    pub exit_code: Option<i32>,
    pub cwd: Option<String>,
}

impl Screen {
    /// `OSC 133 ; <kind> [; args]`.
    pub(super) fn semantic_prompt(&mut self, rest: &[u8]) {
        if self.use_alt {
            return; // full-screen programs do not have prompts
        }
        let text = String::from_utf8_lossy(rest);
        let mut parts = text.split(';');
        let kind = parts.next().unwrap_or("");
        let line = self.scrolled[0] + self.cur.row as i64;
        match kind {
            "A" => {
                self.command_seq += 1;
                self.commands.push_back(Command { id: self.command_seq, prompt_line: line, cwd: self.cwd.clone(), ..Default::default() });
                while self.commands.len() > MAX_COMMANDS {
                    self.commands.pop_front();
                }
            }
            "B" => {
                if let Some(c) = self.commands.back_mut() {
                    c.input = Some((line, self.cur.col));
                }
            }
            "C" => {
                if let Some(c) = self.commands.back_mut() {
                    c.output_line = Some(line);
                }
            }
            "D" => {
                let code = parts.next().and_then(|s| s.trim().parse::<i32>().ok());
                if let Some(c) = self.commands.back_mut() {
                    if c.end.is_none() {
                        c.end = Some((line, self.cur.col));
                        // an empty prompt (just Enter) never ran anything: its status is the previous command's
                        c.exit_code = if c.output_line.is_some() { code } else { None };
                    }
                }
            }
            _ => {}
        }
    }

    /// `OSC 7 ; file://host/path`: the shell's working directory.
    pub(super) fn set_cwd(&mut self, uri: &[u8]) {
        let s = String::from_utf8_lossy(uri);
        let path = s.strip_prefix("file://").map(|r| r.find('/').map(|i| &r[i..]).unwrap_or("/")).unwrap_or(&s);
        let mut out = String::new();
        let b = path.as_bytes();
        let mut i = 0;
        let mut raw = Vec::new();
        while i < b.len() {
            if b[i] == b'%' && i + 3 <= b.len() {
                if let Ok(v) = u8::from_str_radix(&path[i + 1..i + 3], 16) {
                    raw.push(v);
                    i += 3;
                    continue;
                }
            }
            raw.push(b[i]);
            i += 1;
        }
        out.push_str(&String::from_utf8_lossy(&raw));
        if out.len() <= 4096 {
            self.cwd = Some(out);
        }
    }

    /// Every absolute line that must follow the text when it is re-wrapped (resize), `i64::MIN` for "none". Order: five
    /// per command (prompt, input, output, end), then one per primary-screen image placement.
    pub(super) fn tracked_lines(&self) -> Vec<i64> {
        let mut v = Vec::with_capacity(self.commands.len() * 4 + self.placements[0].len());
        for c in &self.commands {
            v.push(c.prompt_line);
            v.push(c.input.map_or(i64::MIN, |x| x.0));
            v.push(c.output_line.unwrap_or(i64::MIN));
            v.push(c.end.map_or(i64::MIN, |x| x.0));
        }
        v.extend(self.placements[0].iter().map(|p| p.line));
        v
    }

    /// Counterpart of `tracked_lines`: the new absolute line of each (None = fell out of the window).
    pub(super) fn apply_tracked_lines(&mut self, new: &[Option<i64>]) {
        let mut it = new.iter();
        let old = std::mem::take(&mut self.commands);
        for mut c in old {
            let prompt = *it.next().unwrap_or(&None);
            let input = *it.next().unwrap_or(&None);
            let output = *it.next().unwrap_or(&None);
            let end = *it.next().unwrap_or(&None);
            let Some(p) = prompt else { continue }; // its prompt scrolled out of history
            c.prompt_line = p;
            c.input = match (c.input, input) {
                (Some((_, x)), Some(l)) => Some((l, x)),
                _ => None,
            };
            c.output_line = if c.output_line.is_some() { output } else { None };
            c.end = match (c.end, end) {
                (Some((_, x)), Some(l)) => Some((l, x)),
                _ => None,
            };
            self.commands.push_back(c);
        }
        let mut kept = Vec::new();
        for mut p in std::mem::take(&mut self.placements[0]) {
            if let Some(Some(l)) = it.next() {
                p.line = *l;
                kept.push(p);
            }
        }
        self.placements[0] = kept;
        self.graphics_gen = self.graphics_gen.wrapping_add(1);
    }

    pub fn commands(&self) -> &VecDeque<Command> {
        &self.commands
    }

    /// Let programs in the terminal read it with `OSC 7770` (off by default: a remote program could otherwise read what
    /// is on the local screen).
    pub fn set_agent_api(&mut self, on: bool) {
        self.agent_api = on;
    }

    /// Text of absolute lines `from..to` (exclusive), wrapped lines joined; history that was dropped is skipped.
    pub fn text_lines(&self, from: i64, to: i64) -> String {
        if to <= from {
            return String::new();
        }
        let base = self.scrolled[0];
        let first = from - base;
        let last = to - 1 - base;
        self.text_range(0, first as i32, (self.cols as i32) - 1, last as i32)
    }

    fn command_text(&self, c: &Command) -> (String, String, bool) {
        let base = self.scrolled[0];
        let oldest = base - self.primary.scrollback_len() as i64;
        let cols = self.cols as i32;
        // typed command: from B to the line before the output (or the end of the cursor line while still typing)
        let command = match (c.input, c.output_line) {
            (Some((l, x)), Some(o)) if o >= l => {
                let y2 = (o - 1).max(l);
                self.text_range(x as i32, (l - base) as i32, cols - 1, (y2 - base) as i32)
            }
            (Some((l, x)), None) => self.text_range(x as i32, (l - base) as i32, cols - 1, (l - base) as i32),
            _ => String::new(),
        };
        let command = command.trim().to_string();
        let (output, truncated) = match c.output_line {
            Some(o) => {
                let end = match c.end {
                    Some((l, col)) => {
                        if col == 0 { l } else { l + 1 }
                    }
                    None => base + self.cur.row as i64 + 1,
                };
                if o < oldest {
                    (String::new(), true)
                } else {
                    let t = self.text_lines(o, end);
                    let t = t.trim_end_matches('\n').to_string();
                    if t.len() > MAX_OUTPUT_BYTES {
                        let mut cut = t.len() - MAX_OUTPUT_BYTES;
                        while !t.is_char_boundary(cut) {
                            cut += 1;
                        }
                        (t[cut..].to_string(), true)
                    } else {
                        (t, false)
                    }
                }
            }
            None => (String::new(), false),
        };
        (command, output, truncated)
    }

    /// The screen, the cursor and the last `last_n` commands as JSON (see the module docs).
    pub fn snapshot_json(&self, last_n: usize) -> String {
        let mut cmds: Vec<String> = Vec::new();
        let skip = self.commands.len().saturating_sub(last_n);
        for c in self.commands.iter().skip(skip).filter(|c| c.output_line.is_some() || c.end.is_none()) {
            let (command, output, truncated) = self.command_text(c);
            let running = c.output_line.is_some() && c.end.is_none() || c.output_line.is_none() && c.input.is_some() && c.end.is_none();
            let mut j = String::from("{");
            j.push_str(&format!("\"id\":{}", c.id));
            j.push_str(",\"command\":");
            json_str(&mut j, &command);
            j.push_str(",\"output\":");
            json_str(&mut j, &output);
            j.push_str(&format!(",\"output_truncated\":{}", truncated));
            match c.exit_code {
                Some(x) => j.push_str(&format!(",\"exit_code\":{x}")),
                None => j.push_str(",\"exit_code\":null"),
            }
            j.push_str(&format!(",\"running\":{running}"));
            j.push_str(",\"cwd\":");
            match &c.cwd {
                Some(s) => json_str(&mut j, s),
                None => j.push_str("null"),
            }
            j.push('}');
            cmds.push(j);
        }
        let build = |cmds: &[String]| -> String {
            let mut j = String::from("{");
            j.push_str(&format!("\"cols\":{},\"rows\":{}", self.cols, self.rows));
            j.push_str(&format!(",\"cursor\":{{\"row\":{},\"col\":{},\"visible\":{}}}", self.cur.row, self.cur.col, self.modes & mode::CURSOR_VISIBLE != 0));
            j.push_str(&format!(",\"alt_screen\":{}", self.use_alt));
            j.push_str(",\"title\":");
            json_str(&mut j, &self.title);
            j.push_str(",\"cwd\":");
            match &self.cwd {
                Some(s) => json_str(&mut j, s),
                None => j.push_str("null"),
            }
            j.push_str(",\"screen\":[");
            for r in 0..self.rows {
                if r > 0 {
                    j.push(',');
                }
                json_str(&mut j, &self.row_text(r));
            }
            j.push_str("],\"commands\":[");
            j.push_str(&cmds.join(","));
            j.push_str("]}");
            j
        };
        let mut out = build(&cmds);
        // too big for the PTY write path: drop the oldest commands first
        while out.len() > MAX_REPLY_BYTES && !cmds.is_empty() {
            cmds.remove(0);
            out = build(&cmds);
        }
        out
    }

    /// `OSC 7770 ; snapshot [; N]` (only when the host enabled the agent API).
    pub(super) fn agent_query(&mut self, rest: &[u8], st: &str) {
        if !self.agent_api {
            return;
        }
        let text = String::from_utf8_lossy(rest);
        let mut parts = text.split(';');
        if parts.next() != Some("snapshot") {
            return;
        }
        let n = parts.next().and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(5).min(MAX_COMMANDS);
        let json = self.snapshot_json(n);
        let reply = format!("\x1b]7770;{json}{st}");
        self.respond(&reply);
    }
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7F => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}
