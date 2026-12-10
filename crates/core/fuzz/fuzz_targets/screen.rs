#![no_main]
//! Arbitrary bytes, arbitrary chunking and arbitrary resizes through the parser + screen. Must never panic,
//! and the screen invariants must hold afterwards.
use libfuzzer_sys::fuzz_target;
use termux_core::screen::Terminal;

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    // first 4 bytes pick the geometry and chunk size; the rest is the byte stream
    let cols = 1 + (data[0] as usize % 120);
    let rows = 1 + (data[1] as usize % 50);
    let chunk = 1 + (data[2] as usize % 64);
    let resize_every = 1 + (data[3] as usize % 16);
    let mut t = Terminal::new(cols, rows, 200);
    for (i, c) in data[4..].chunks(chunk).enumerate() {
        t.feed(c);
        if i % resize_every == 0 {
            let (nc, nr) = (1 + (c[0] as usize % 130), 1 + (c[c.len() - 1] as usize % 60));
            t.screen.resize(nc, nr);
        }
        assert!(t.screen.cur.row < t.screen.rows() && t.screen.cur.col < t.screen.cols());
    }
    for r in 0..t.screen.rows() {
        let _ = t.screen.row_text(r);
    }
    let mut v = Vec::new();
    t.screen.placement_views(0, &mut v);
    for p in &v {
        assert!(p.image.rgba.len() == p.image.width as usize * p.image.height as usize * 4);
    }
    let _ = t.screen.kitty_keyboard_flags();
    let _ = t.screen.transcript_text();
    let _ = t.screen.text_range(0, -(t.screen.transcript_rows() as i32), t.screen.cols() as i32, t.screen.rows() as i32);
});
