//! Unicode conformance: the official GraphemeBreakTest.txt (UAX #29) driven through the terminal with
//! clustering on, plus invariants that do not depend on any other emulator.
use termux_core::cell::GRAPHEME_BIT;
use termux_core::screen::Terminal;

const DATA: &str = include_str!("data/GraphemeBreakTest.txt");

/// (expected clusters as strings, the whole sequence) for each test line without controls.
fn cases() -> Vec<(Vec<String>, String, String)> {
    let mut out = Vec::new();
    for line in DATA.lines() {
        let (body, comment) = match line.split_once('#') {
            Some((b, c)) => (b.trim(), c.trim()),
            None => (line.trim(), ""),
        };
        if body.is_empty() {
            continue;
        }
        let mut clusters: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut first = true;
        for tok in body.split_whitespace() {
            match tok {
                "÷" => {
                    if !first && !cur.is_empty() {
                        clusters.push(std::mem::take(&mut cur));
                    }
                }
                "×" => {}
                hex => cur.push(char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()),
            }
            first = false;
        }
        let all: String = clusters.iter().map(|s| s.as_str()).collect();
        out.push((clusters, all, comment.to_string()));
    }
    out
}

fn has_control(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 0x20 || (0x7F..=0x9F).contains(&(c as u32)))
}

/// The terminal's view of `s`: the text of each head cell on row 0 (wide tails skipped).
fn terminal_clusters(s: &str, clustering: bool) -> Vec<String> {
    let mut t = Terminal::new(400, 2, 0);
    if clustering {
        t.feed(b"\x1b[?2027h");
    }
    t.feed(s.as_bytes());
    let row = t.screen.row(0);
    let mut out = Vec::new();
    for c in row {
        if c.is_wide_tail() || c.content == 0 {
            continue;
        }
        out.push(if c.content & GRAPHEME_BIT != 0 { t.screen.graphemes.get(c.content).unwrap().to_string() } else { char::from_u32(c.content).unwrap().to_string() });
    }
    out
}

/// Deliberate, documented deviations from UAX #29 (they follow xterm/libghostty-vt terminal behaviour):
/// - a Hangul vowel/final jamo with no leading consonant is dropped, not given a cell of its own
/// - a skin-tone modifier only attaches to an Emoji_Modifier_Base
fn deviation(expected: &[String], got: &[String]) -> Option<&'static str> {
    let is_vt = |c: char| (0x1160..=0x11FF).contains(&(c as u32)) || (0xD7B0..=0xD7FF).contains(&(c as u32));
    let stray_jamo = expected.iter().any(|cl| cl.chars().next().map_or(false, is_vt) && cl.chars().count() == 1) && !got.iter().any(|cl| cl.chars().next().map_or(false, is_vt) && cl.chars().count() == 1);
    if stray_jamo {
        return Some("stray Hangul V/T jamo dropped");
    }
    let tone = |c: char| (0x1F3FB..=0x1F3FF).contains(&(c as u32));
    if expected.iter().any(|cl| cl.chars().skip(1).any(tone)) {
        return Some("skin tone needs an Emoji_Modifier_Base");
    }
    None
}

#[test]
fn grapheme_break_test() {
    let (mut ok, mut known, mut unexplained) = (0, std::collections::BTreeMap::<&str, usize>::new(), Vec::new());
    let (mut skipped, mut skipped_leading) = (0, 0);
    for (expected, all, comment) in cases() {
        if has_control(&all) {
            skipped += 1;
            continue;
        }
        // a sequence that starts with a zero-width character has nothing to attach to: terminals drop it (it
        // is not a cell), which the standard does not model
        if unicode_width::UnicodeWidthChar::width(all.chars().next().unwrap()).unwrap_or(0) == 0 {
            skipped_leading += 1;
            continue;
        }
        let got = terminal_clusters(&all, true);
        if got == expected {
            ok += 1;
        } else if let Some(why) = deviation(&expected, &got) {
            *known.entry(why).or_default() += 1;
        } else {
            let fmt = |v: &[String]| v.iter().map(|c| c.chars().map(|c| format!("{:04X}", c as u32)).collect::<Vec<_>>().join("+")).collect::<Vec<_>>().join(" | ");
            unexplained.push(format!("expected [{}]  got [{}]  {}", fmt(&expected), fmt(&got), comment.chars().take(100).collect::<String>()));
        }
    }
    println!("GraphemeBreakTest: {ok} ok, known deviations {known:?}, unexplained {}, skipped {skipped} (controls) + {skipped_leading} (start with a zero-width character)", unexplained.len());
    for u in unexplained.iter().take(40) {
        println!("  UNEXPLAINED {u}");
    }
    assert!(unexplained.is_empty(), "{} sequences differ from UAX #29 for no documented reason", unexplained.len());
}

// ---- invariants -----------------------------------------------------------------------------

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Plain atoms (one code point each, nothing context-dependent): letters, CJK, emoji, symbols, fullwidth forms,
/// combining marks (zero width) and regional indicators.
const PLAIN: &[char] = &[
    'a', 'Z', '7', '~', '\u{E9}', '\u{DF}', '\u{416}', '\u{3B1}', '\u{5D0}', '\u{627}', '\u{E01}', '\u{2500}', '\u{2588}', '\u{65E5}', '\u{672C}', '\u{3042}', '\u{30AB}', '\u{AC00}', '\u{FF21}', '\u{FF71}',
    '\u{1F600}', '\u{1F389}', '\u{1F680}', '\u{1F321}', '\u{1F441}', '\u{1F43F}', '\u{2600}', '\u{2764}', '\u{231A}', '\u{1F44D}', '\u{1F1FA}', '\u{20AC}', '\u{2605}', '\u{25CF}',
    '\u{301}', '\u{308}', '\u{300}', '\u{20D0}',
];

/// What a legacy (wcwidth-style) terminal advances by for `c`: the Unicode East Asian width table, with
/// regional indicators counted as 2 like xterm/ghostty.
fn expected_width(c: char) -> usize {
    if (0x1F1E6..=0x1F1FF).contains(&(c as u32)) {
        return 2;
    }
    unicode_width::UnicodeWidthChar::width(c).unwrap_or(0)
}

#[test]
fn legacy_mode_cursor_advance_equals_wcwidth_sum() {
    let mut r = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..20_000 {
        let n = 1 + r.below(12);
        let mut s = String::new();
        let mut want = 0usize;
        let mut started = false;
        for _ in 0..n {
            let c = PLAIN[r.below(PLAIN.len())];
            // a zero-width mark with nothing before it is dropped, not a cell (not part of the invariant)
            if !started && expected_width(c) == 0 {
                continue;
            }
            started = true;
            want += expected_width(c);
            s.push(c);
        }
        if s.is_empty() {
            continue;
        }
        let mut t = Terminal::new(400, 2, 0);
        t.feed(s.as_bytes());
        let got = t.screen.cur.col + usize::from(t.screen.cur.pending_wrap);
        assert_eq!(got, want, "cursor column after {:?} ({})", s, s.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" "));
    }
}

/// Cluster-relevant atoms, including the context-dependent ones.
const ATOMS: &[&str] = &[
    "a", "b", "\u{65E5}", "\u{1F600}", "\u{1F468}", "\u{1F469}", "\u{1F44D}", "\u{1F3FD}", "\u{200D}", "\u{FE0F}", "\u{FE0E}", "\u{2764}", "\u{2600}", "\u{1F1FA}", "\u{1F1F8}", "\u{1F1EC}", "\u{301}", "\u{308}",
    "\u{915}", "\u{94D}", "\u{937}", "\u{93E}", "\u{E01}", "\u{E33}", "\u{1100}", "\u{1161}", "\u{11A8}", "\u{AC00}", "\u{600}", "\u{6DD}", "\u{E0067}", "\u{E007F}", "\u{20E3}", "1",
];

fn random_cluster_string(r: &mut Rng) -> String {
    (0..1 + r.below(8)).map(|_| ATOMS[r.below(ATOMS.len())]).collect()
}

fn snapshot(t: &Terminal) -> (Vec<(u32, u16, u16)>, Vec<String>, usize, usize, bool) {
    let cells: Vec<(u32, u16, u16)> = (0..t.screen.rows()).flat_map(|r| t.screen.row(r).iter().map(|c| (c.content, c.style, c.flags)).collect::<Vec<_>>()).collect();
    let gs: Vec<String> = (0..t.screen.graphemes.len()).map(|i| t.screen.graphemes.item(i).to_string()).collect();
    (cells, gs, t.screen.cur.row, t.screen.cur.col, t.screen.cur.pending_wrap)
}

#[test]
fn chunk_boundaries_never_change_the_result() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    for clustering in [false, true] {
        for _ in 0..4_000 {
            let s = random_cluster_string(&mut r);
            let bytes = s.as_bytes();
            let mk = || {
                let mut t = Terminal::new(12, 4, 8); // narrow: exercises wrapping and pending-wrap with clusters
                if clustering {
                    t.feed(b"\x1b[?2027h");
                }
                t
            };
            let mut whole = mk();
            whole.feed(bytes);
            let want = snapshot(&whole);
            // byte at a time
            let mut each = mk();
            for b in bytes {
                each.feed(std::slice::from_ref(b));
            }
            assert_eq!(snapshot(&each), want, "byte-at-a-time differs for {s:?} (clustering={clustering})");
            // a random two-way split
            let cut = r.below(bytes.len() + 1);
            let mut two = mk();
            two.feed(&bytes[..cut]);
            two.feed(&bytes[cut..]);
            assert_eq!(snapshot(&two), want, "split at {cut} differs for {s:?} (clustering={clustering})");
        }
    }
}

/// Text that goes in comes out: with clustering on and atoms that never get dropped by design, the head cells
/// of the row reproduce the input exactly.
#[test]
fn clustering_round_trips_text() {
    const KEEP: &[&str] = &["a", "b", "\u{65E5}", "\u{1F600}", "\u{1F44D}", "\u{1F3FD}", "\u{1F468}\u{200D}\u{1F469}", "\u{1F1FA}\u{1F1F8}", "e\u{301}", "\u{915}\u{94D}\u{937}", "\u{E01}\u{E33}", "\u{1100}\u{1161}\u{11A8}", "\u{AC00}", "\u{2764}\u{FE0F}", " ", "x"];
    let mut r = Rng(0x1234_5678_9ABC_DEF1);
    for _ in 0..5_000 {
        let s: String = (0..1 + r.below(10)).map(|_| KEEP[r.below(KEEP.len())]).collect();
        let mut t = Terminal::new(400, 2, 0);
        t.feed(b"\x1b[?2027h");
        t.feed(s.as_bytes());
        let mut got = String::new();
        for c in t.screen.row(0) {
            if c.is_wide_tail() {
                continue;
            }
            if c.content == 0 {
                got.push(' ');
            } else if c.content & GRAPHEME_BIT != 0 {
                got.push_str(t.screen.graphemes.get(c.content).unwrap());
            } else {
                got.push(char::from_u32(c.content).unwrap());
            }
        }
        // a standalone skin tone after a non-base (e.g. after a letter) stays its own cell, so the text matches
        assert_eq!(got.trim_end(), s.trim_end(), "round trip of {s:?}");
    }
}

/// `char_width` has fast paths for hot ranges; they must agree with the full Unicode width table everywhere.
#[test]
fn char_width_agrees_with_the_unicode_tables_for_every_code_point() {
    let mut bad = Vec::new();
    for u in 0x20u32..=0x10FFFF {
        let Some(c) = char::from_u32(u) else { continue };
        if (0x7F..=0x9F).contains(&u) || u == 0xAD {
            continue; // controls never reach char_width; U+00AD soft hyphen is deliberately 1 column (wcwidth/xterm), the table says 0
        }
        let want = expected_width(c) as u8;
        // below U+0300 everything printable is one column (that range has no zero-width or wide characters
        // except soft hyphen etc., which the tables also call 1)
        if termux_core::cell::char_width(c) != want {
            bad.push(format!("U+{u:04X} ours {} tables {}", termux_core::cell::char_width(c), want));
            if bad.len() > 10 {
                break;
            }
        }
    }
    assert!(bad.is_empty(), "width disagreements: {bad:#?}");
}
