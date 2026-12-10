//! CPU-side render benchmarks: instance build for full screen vs 1 dirty row, atlas miss cost.
use std::time::Instant;
use termux_core::screen::Terminal;
use termux_render::*;
use termux_session::Staging;

fn pct(v: &mut Vec<f64>, q: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * q) as usize]
}

fn main() {
    let (r, b) = find_system_font().expect("no system font");
    let f = FontSet::from_files(&r, b.as_deref(), 18.0).unwrap();
    let (cols, rows) = (200, 60);
    let mut atlas = Atlas::new(2048);
    let pal = Palette::default();
    let mut t = Terminal::new(cols, rows, 0);
    // fill with coloured text
    for r in 0..rows {
        for c in 0..cols {
            t.feed(format!("\x1b[{};{}H\x1b[38;5;{}m{}", r + 1, c + 1, (r * 7 + c) % 256, (b'a' + ((r + c) % 26) as u8) as char).as_bytes());
        }
    }
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    {
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
        ib.update(&st, &mut cx); // warm atlas
    }
    let misses = atlas.misses;
    // full rebuild
    let mut full = Vec::new();
    for _ in 0..200 {
        st.dirty_rows = (0..rows).collect();
        let t0 = Instant::now();
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
        ib.update(&st, &mut cx);
        // force full by resizing trick: mark all rows dirty
        full.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    // one dirty row
    let mut one = Vec::new();
    for i in 0..2000 {
        st.dirty_rows = vec![(i * 7) % rows];
        st.cursor.row = rows - 1;
        let t0 = Instant::now();
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
        ib.update(&st, &mut cx);
        one.push(t0.elapsed().as_secs_f64() * 1e6);
    }
    println!("screen {cols}x{rows} ({} cells), warm atlas misses={misses}", cols * rows);
    println!("render_full  : instance build p50={:.0}us p99={:.0}us", pct(&mut full.clone(), 0.5), pct(&mut full, 0.99));
    let (p50, p99) = (pct(&mut one.clone(), 0.5), pct(&mut one, 0.99));
    println!("render_dirty1: instance build p50={:.0}us p99={:.0}us (includes 1 cursor-row rebuild)", p50, p99);
    // bytes uploaded for 1 dirty row (+ cursor row)
    println!("upload_bytes : full={} B, 1 dirty row (+cursor row)={} B", cols * rows * 28, 2 * cols * 28);
    // atlas miss cost
    let mut a2 = Atlas::new(2048);
    let t0 = Instant::now();
    let mut n = 0;
    for c in (0x21u32..0x7f).chain(0xc0..0x17f) {
        if let Some(ch) = char::from_u32(c) {
            a2.glyph(&f, ch, false, false);
            n += 1;
        }
    }
    println!("atlas_miss   : {:.1}us per glyph raster ({n} glyphs)", t0.elapsed().as_secs_f64() * 1e6 / n as f64);
}
