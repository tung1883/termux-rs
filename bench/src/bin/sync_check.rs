//! Compares the renderer-facing `Staging` produced by our core vs by libghostty-vt (via the adapter), per chunk.
#[cfg(feature = "ghostty")]
#[path = "../ghostty.rs"]
mod ghostty;

#[cfg(feature = "ghostty")]
fn main() {
    use termux_core::cell::{Cell, GRAPHEME_BIT};
    use termux_core::screen::Terminal;
    use termux_session::Staging;
    let a: Vec<String> = std::env::args().collect();
    let chunk: usize = a[1].parse().unwrap();
    let (cols, rows) = (80usize, 24usize);
    let txt = |st: &Staging, c: Cell| -> String {
        if c.content & GRAPHEME_BIT != 0 {
            st.graphemes.get((c.content & !GRAPHEME_BIT) as usize).cloned().unwrap_or_default()
        } else if c.content == 0 || c.content == 32 {
            String::new()
        } else {
            char::from_u32(c.content).map(|c| c.to_string()).unwrap_or_default()
        }
    };
    for path in &a[2..] {
        let data = std::fs::read(path).unwrap();
        let mut ours = Terminal::new(cols, rows, 1000);
        let mut gh = ghostty::Ghostty::new(cols, rows);
        let (mut so, mut sg) = (Staging::default(), Staging::default());
        let (mut bad_chunks, mut n) = (0, 0);
        let mut first = String::new();
        for (i, c) in data.chunks(chunk).enumerate() {
            ours.feed(c);
            gh.feed(c);
            so.sync_from(&mut ours);
            gh.sync(&mut sg);
            n += 1;
            let mut bad = 0;
            for r in 0..rows {
                for x in 0..cols {
                    let (co, cg) = (so.cells[r * cols + x], sg.cells[r * cols + x]);
                    let (to, tg) = (txt(&so, co), txt(&sg, cg));
                    let (stl_o, stl_g) = (so.styles.get(co.style as usize).copied().unwrap_or_default(), sg.styles.get(cg.style as usize).copied().unwrap_or_default());
                    // style only matters on visible content or non-default background
                    let vis = !to.is_empty() || !tg.is_empty() || stl_o.bg != stl_g.bg;
                    let wide_o = co.flags & 3;
                    let wide_g = cg.flags & 3;
                    if to != tg || (vis && (stl_o != stl_g)) || (!to.is_empty() && wide_o != wide_g) {
                        if bad == 0 && first.is_empty() {
                            first = format!("chunk {i} r{r} c{x}: ours=[{to}] {:?} w{wide_o} | ghostty=[{tg}] {:?} w{wide_g}", stl_o, stl_g);
                        }
                        bad += 1;
                    }
                }
            }
            if bad > 0 {
                bad_chunks += 1;
            }
        }
        println!("{:24} chunks={n:3} diverging={bad_chunks:3} {}", std::path::Path::new(path).file_name().unwrap().to_string_lossy(), first);
    }
}
#[cfg(not(feature = "ghostty"))]
fn main() {
    eprintln!("build with --features ghostty");
}
