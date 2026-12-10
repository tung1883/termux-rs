//! Conformance diff: replay raw terminal traces through termux-core and through alacritty_terminal (oracle),
//! compare the visible screen (text per row + cursor) after every chunk.
//!
//! usage: conformance [--cols 80] [--rows 24] [--chunk 1024] [--verbose] <trace.bin>...
//! Exit code is 0 even when traces diverge: this is a report, not a gate (alacritty is itself not perfect).

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use termux_core::screen::Terminal;
#[cfg(feature = "ghostty")]
#[path = "../ghostty.rs"]
mod ghostty;

struct Size {
    cols: usize,
    rows: usize,
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone)]
struct Quiet;
impl EventListener for Quiet {
    fn send_event(&self, _event: Event) {}
}

struct Snapshot {
    rows: Vec<String>,
    cursor: (usize, usize),
}

fn oracle_snapshot(term: &Term<Quiet>, rows: usize, cols: usize) -> Snapshot {
    let grid = term.grid();
    let mut out = Vec::new();
    for r in 0..rows {
        let mut s = String::new();
        for c in 0..cols {
            let cell = &grid[Line(r as i32)][Column(c)];
            if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            // alacritty stores a literal TAB in cells that a tab stop skipped over; normalise to blank
            s.push(if cell.c == '\0' || cell.c == '\t' { ' ' } else { cell.c });
            if let Some(z) = cell.zerowidth() {
                s.extend(z.iter());
            }
        }
        out.push(s.trim_end().to_string());
    }
    let p = grid.cursor.point;
    Snapshot { rows: out, cursor: (p.line.0.max(0) as usize, p.column.0) }
}

fn ours_snapshot(t: &Terminal) -> Snapshot {
    Snapshot { rows: t.screen.visible_text(), cursor: (t.screen.cur.row, t.screen.cur.col) }
}

fn diff_rows(a: &Snapshot, b: &Snapshot) -> Vec<usize> {
    (0..a.rows.len().min(b.rows.len())).filter(|&i| a.rows[i] != b.rows[i]).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut cols, mut rows, mut chunk, mut verbose) = (80usize, 24usize, 1024usize, false);
    let mut sabotage: Option<usize> = None; // negative control: drop this byte from OUR input only
    let mut files = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cols" => {
                cols = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--rows" => {
                rows = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--chunk" => {
                chunk = args[i + 1].parse().unwrap();
                i += 1;
            }
            "--sabotage" => {
                sabotage = Some(args[i + 1].parse().unwrap());
                i += 1;
            }
            "--verbose" => verbose = true,
            f => files.push(f.to_string()),
        }
        i += 1;
    }
    let (mut pass, mut total) = (0, 0);
    for path in &files {
        let data = std::fs::read(path).expect("read trace");
        let ours_data: Vec<u8> = match sabotage {
            Some(n) if n < data.len() => data.iter().enumerate().filter(|(i, _)| *i != n).map(|(_, b)| *b).collect(),
            _ => data.clone(),
        };
        let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().to_string();
        let mut oracle = Term::new(Config::default(), &Size { cols, rows }, Quiet);
        let mut parser: Processor = Processor::new();
        let mut ours = Terminal::new(cols, rows, 10_000);
        #[cfg(feature = "ghostty")]
        let mut gh = ghostty::Ghostty::new(cols, rows);
        #[cfg(feature = "ghostty")]
        let (mut gh_vs_oracle, mut gh_vs_ours) = (0usize, 0usize);
        let (mut first_bad, mut bad_chunks, mut chunks) = (None, 0usize, 0usize);
        let mut first_detail = String::new();
        let mut ours_chunks = ours_data.chunks(chunk);
        for (idx, c) in data.chunks(chunk).enumerate() {
            parser.advance(&mut oracle, c);
            if let Some(oc) = ours_chunks.next() {
                ours.feed(oc);
            }
            chunks += 1;
            let (o, u) = (oracle_snapshot(&oracle, rows, cols), ours_snapshot(&ours));
            #[cfg(feature = "ghostty")]
            {
                gh.feed(c);
                let g = Snapshot { rows: gh.rows_text(), cursor: gh.cursor() };
                if !diff_rows(&o, &g).is_empty() || o.cursor != g.cursor {
                    gh_vs_oracle += 1;
                }
                if !diff_rows(&u, &g).is_empty() || u.cursor != g.cursor {
                    if gh_vs_ours == 0 {
                        println!("    [ghostty vs ours] first divergence at byte {}:", idx * chunk);
                        for r in diff_rows(&u, &g).into_iter().take(3) {
                            println!("       row {r:2}: ours   =[{}]
                ghostty=[{}]", u.rows[r], g.rows[r]);
                        }
                        if u.cursor != g.cursor {
                            println!("       cursor: ours={:?} ghostty={:?}", u.cursor, g.cursor);
                        }
                    }
                    gh_vs_ours += 1;
                }
            }
            let bad_rows = diff_rows(&o, &u);
            if !bad_rows.is_empty() || o.cursor != u.cursor {
                bad_chunks += 1;
                if first_bad.is_none() {
                    first_bad = Some(idx * chunk);
                    for &r in bad_rows.iter().take(4) {
                        first_detail.push_str(&format!("    row {r:2}: oracle=[{}]\n            ours  =[{}]\n", o.rows[r], u.rows[r]));
                    }
                    if o.cursor != u.cursor {
                        first_detail.push_str(&format!("    cursor: oracle={:?} ours={:?}\n", o.cursor, u.cursor));
                    }
                }
            }
        }
        let (o, u) = (oracle_snapshot(&oracle, rows, cols), ours_snapshot(&ours));
        let final_bad = diff_rows(&o, &u).len();
        let cursor_ok = o.cursor == u.cursor;
        total += 1;
        let ok = bad_chunks == 0;
        if ok {
            pass += 1;
        }
        println!(
            "{:18} {:>8} B  {}  chunks diverging {}/{}  final: {} rows differ, cursor {}",
            name,
            data.len(),
            if ok { "PASS" } else { "DIFF" },
            bad_chunks,
            chunks,
            final_bad,
            if cursor_ok { "same" } else { "differs" }
        );
        #[cfg(feature = "ghostty")]
        println!("{:18} ghostty vs alacritty: {} diverging chunks, ghostty vs ours: {}", "", gh_vs_oracle, gh_vs_ours);
        if !ok {
            println!("  first divergence at byte {}:\n{}", first_bad.unwrap(), first_detail.trim_end_matches('\n'));
        }
        if verbose && final_bad > 0 {
            for r in diff_rows(&o, &u) {
                println!("  final row {r:2}: oracle=[{}]\n            ours  =[{}]", o.rows[r], u.rows[r]);
            }
        }
    }
    println!("\n{pass}/{total} traces match the oracle at every chunk boundary");
}
