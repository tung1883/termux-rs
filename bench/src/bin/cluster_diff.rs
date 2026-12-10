//! Differential test: grapheme-cluster-heavy random text through our core and libghostty-vt, comparing the
//! resulting cells (text per cell, wide flags) after each string. Reports the agreement rate and the most
//! common disagreeing inputs so each can be judged (our bug, ghostty's different rule, or a Unicode-version gap).
#[cfg(feature = "ghostty")]
#[path = "../ghostty.rs"]
mod ghostty;

#[cfg(feature = "ghostty")]
fn main() {
    use std::collections::HashMap;
    if std::env::args().nth(1).as_deref() == Some("probe") {
        probe();
        return;
    }
    use termux_core::cell::{Cell, GRAPHEME_BIT};
    use termux_core::screen::Terminal;
    use termux_session::Staging;
    // building blocks: (name, codepoints)
    let atoms: &[(&str, &[u32])] = &[
        ("a", &[0x61]), ("b", &[0x62]), ("e", &[0x65]),
        ("acute", &[0x301]), ("grave", &[0x300]), ("diaeresis", &[0x308]),
        ("ZWJ", &[0x200D]), ("VS16", &[0xFE0F]), ("VS15", &[0xFE0E]),
        ("smile", &[0x1F600]), ("man", &[0x1F468]), ("woman", &[0x1F469]), ("girl", &[0x1F467]),
        ("thumb", &[0x1F44D]), ("tone", &[0x1F3FD]), ("heart", &[0x2764]), ("sun", &[0x2600]),
        ("RI-U", &[0x1F1FA]), ("RI-S", &[0x1F1F8]), ("RI-G", &[0x1F1EC]), ("RI-B", &[0x1F1E7]),
        ("CJK", &[0x65E5]), ("kana", &[0x3042]), ("hangul-L", &[0x1100]), ("hangul-V", &[0x1161]), ("hangul-T", &[0x11A8]),
        ("hangul-syl", &[0xAC00]), ("devanagari-ka", &[0x0915]), ("virama", &[0x094D]), ("sa", &[0x0937]),
        ("thai-ko", &[0x0E01]), ("thai-am", &[0x0E33]), ("arabic", &[0x0627]), ("tatweel-mark", &[0x064B]),
        ("keycap", &[0x20E3]), ("aa-sign", &[0x093E]), ("visarga", &[0x0903]), ("lao-am", &[0x0EB3]), ("lao-ko", &[0x0E81]), ("myanmar-ka", &[0x1000]), ("myanmar-virama", &[0x1039]), ("khmer-ka", &[0x1780]), ("khmer-aa", &[0x17B6]), ("kr-LV", &[0xAC00]), ("jamo-LV-T", &[0x11A8, 0x11A8]), ("one", &[0x31]), ("flag-tag", &[0xE0067]), ("flag-cancel", &[0xE007F]),
        ("black-flag", &[0x1F3F4]), ("rainbow", &[0x1F308]), ("space", &[0x20]), ("nbsp", &[0xA0]),
    ];
    let mut seed = 0x1234_5678_9ABC_DEF1u64;
    let mut rnd = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
    let (cols, rows) = (40usize, 3usize);
    let text = |st: &Staging, c: Cell| -> String {
        if c.content & GRAPHEME_BIT != 0 {
            st.graphemes.get((c.content & !GRAPHEME_BIT) as usize).cloned().unwrap_or_default()
        } else if c.content == 0 { String::new() } else { char::from_u32(c.content).map(|c| c.to_string()).unwrap_or_default() }
    };
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(20000);
    let (mut agree, mut cells_diff, mut width_diff) = (0usize, 0usize, 0usize);
    let mut bad: HashMap<String, (usize, String)> = HashMap::new();
    for _ in 0..n {
        let len = 1 + (rnd() % 6) as usize;
        let picks: Vec<usize> = (0..len).map(|_| (rnd() as usize) % atoms.len()).collect();
        let mut s = String::new();
        for &p in &picks { for &c in atoms[p].1 { s.push(char::from_u32(c).unwrap()); } }
        let mut ours = Terminal::new(cols, rows, 10);
        let mut gh = ghostty::Ghostty::new(cols, rows);
        if std::env::var("MODE2027").is_ok() {
            ours.feed(b"[?2027h");
            gh.feed(b"[?2027h");
        }
        ours.feed(s.as_bytes());
        gh.feed(s.as_bytes());
        let (mut so, mut sg) = (Staging::default(), Staging::default());
        so.sync_from(&mut ours);
        gh.sync(&mut sg);
        // normalise: per cell (text, wide) for row 0; compare cursor too
        let row = |st: &Staging| -> Vec<(String, bool, bool)> {
            (0..cols).map(|x| { let c = st.cells[x]; (text(st, c), c.flags & 1 != 0, c.flags & 2 != 0) }).collect()
        };
        let (ro, rg) = (row(&so), row(&sg));
        let cur_o = ours.screen.cur.col;
        let cur_g = gh.cursor().1;
        if ro == rg && cur_o == cur_g { agree += 1; continue; }
        let widths_only = ro.iter().map(|c| &c.0).eq(rg.iter().map(|c| &c.0));
        if widths_only { width_diff += 1 } else { cells_diff += 1 }
        let key: String = picks.iter().map(|&p| atoms[p].0).collect::<Vec<_>>().join("+");
        let show = |r: &[(String, bool, bool)], cur: usize| -> String {
            let v: Vec<String> = r.iter().filter(|c| !c.0.is_empty() || c.2).take(8).map(|c| format!("{}{}", c.0.chars().map(|ch| format!("U+{:X}", ch as u32)).collect::<Vec<_>>().join(","), if c.1 { "(w)" } else if c.2 { "(t)" } else { "" })).collect();
            format!("{} cur={cur}", v.join(" "))
        };
        let e = bad.entry(key).or_insert((0, String::new()));
        e.0 += 1;
        if e.1.is_empty() { e.1 = format!("ours: {}\n      ghostty: {}", show(&ro, cur_o), show(&rg, cur_g)); }
    }
    println!("{n} random strings: agree={agree} ({:.1}%), different cell text={cells_diff}, same text but different width/cursor={width_diff}", agree as f64 * 100.0 / n as f64);
    let mut v: Vec<_> = bad.into_iter().collect();
    v.sort_by_key(|(_, (c, _))| std::cmp::Reverse(*c));
    for (k, (c, ex)) in v.iter().take(25) { println!("  x{c:<4} {k}\n      {ex}"); }
}
#[cfg(not(feature = "ghostty"))]
fn main() { eprintln!("build with --features ghostty"); }

/// What does libghostty-vt do with a base + modifier? Prints whether it formed one cell (heads) and the text.
#[cfg(feature = "ghostty")]
fn probe() {
    use termux_core::cell::GRAPHEME_BIT;
    use termux_session::Staging;
    let run = |s: &str| -> (usize, bool, String) {
        let mut gh = ghostty::Ghostty::new(20, 2);
        if std::env::var("MODE2027").is_ok() {
            gh.feed(b"[?2027h");
        }
        gh.feed(s.as_bytes());
        let mut st = Staging::default();
        gh.sync(&mut st);
        let heads = (0..20).filter(|&x| st.cells[x].content != 0).count();
        let c0 = st.cells[0];
        let txt = if c0.content & GRAPHEME_BIT != 0 { st.graphemes[(c0.content & !GRAPHEME_BIT) as usize].clone() } else { char::from_u32(c0.content).map(|c| c.to_string()).unwrap_or_default() };
        (heads, c0.flags & 1 != 0, txt.chars().map(|c| format!("{:X}", c as u32)).collect::<Vec<_>>().join(","))
    };
    println!("== variation selectors: base + VS + 'x'  (heads = non-empty cells incl. x)");
    for (name, b) in [("a", 'a'), ("1", '1'), ("CJK", '\u{65E5}'), ("smile", '\u{1F600}'), ("man", '\u{1F468}'), ("heart", '\u{2764}'), ("sun", '\u{2600}'), ("scissors", '\u{2702}'), ("phone", '\u{260E}'), ("copyright", '\u{A9}'), ("arrow", '\u{2194}'), ("star", '\u{2B50}'), ("RI", '\u{1F1FA}'), ("hangul", '\u{AC00}'), ("thai", '\u{E01}')] {
        for vs in ['\u{FE0E}', '\u{FE0F}'] {
            let (h, w, t) = run(&format!("{b}{vs}x"));
            println!("  {name:9} + VS{} -> heads={h} wide={w} cell0={t}", if vs == '\u{FE0E}' { 15 } else { 16 });
        }
    }
    println!("== skin tone after base");
    for (name, b) in [("a", 'a'), ("CJK", '\u{65E5}'), ("smile", '\u{1F600}'), ("thumb", '\u{1F44D}'), ("man", '\u{1F468}'), ("woman", '\u{1F469}'), ("heart", '\u{2764}'), ("hand-up", '\u{261D}'), ("RI", '\u{1F1FA}'), ("tone", '\u{1F3FD}'), ("rocket", '\u{1F680}'), ("wave", '\u{1F44B}'), ("nbsp", '\u{A0}')] {
        let (h, w, t) = run(&format!("{b}\u{1F3FD}x"));
        println!("  {name:9} + tone -> heads={h} wide={w} cell0={t}");
    }
    println!("== spacing marks / conjuncts (ghostty cell0 wide?)");
    for (name, s) in [("ka+aa", "\u{915}\u{93E}"), ("ka+visarga", "\u{915}\u{903}"), ("ka+virama+ssa", "\u{915}\u{94D}\u{937}"), ("ka+virama", "\u{915}\u{94D}"), ("thai ko+am", "\u{E01}\u{E33}"), ("lao ko+am", "\u{E81}\u{EB3}"), ("khmer ka+aa", "\u{1780}\u{17B6}"), ("myanmar ka+virama+ka", "\u{1000}\u{1039}\u{1000}"), ("a+aa-sign", "a\u{93E}")] {
        let (h, w, t) = run(&format!("{s}x"));
        println!("  {name:20} -> heads={h} wide={w} cell0={t}");
    }
    println!("== ZWJ sequences");
    for (name, s) in [("man ZWJ woman", "\u{1F468}\u{200D}\u{1F469}"), ("woman ZWJ heart", "\u{1F469}\u{200D}\u{2764}"), ("a ZWJ smile", "a\u{200D}\u{1F600}"), ("smile ZWJ smile", "\u{1F600}\u{200D}\u{1F600}"), ("family3", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}")] {
        let (h, w, t) = run(&format!("{s}x"));
        println!("  {name:16} -> heads={h} wide={w} cell0={t}");
    }
    println!("== regional indicator pairs ghostty joins into one cell (of 676)");
    let mut joined = Vec::new();
    for a in 0..26u32 {
        for b in 0..26u32 {
            let s = format!("{}{}x", char::from_u32(0x1F1E6 + a).unwrap(), char::from_u32(0x1F1E6 + b).unwrap());
            let (h, _, _) = run(&s);
            if h == 2 {
                joined.push(format!("{}{}", (b'A' + a as u8) as char, (b'A' + b as u8) as char));
            }
        }
    }
    println!("  {} pairs: {}", joined.len(), joined.join(" "));
}
