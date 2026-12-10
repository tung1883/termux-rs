#![no_main]
//! Kitty graphics (APC) and sixel (DCS) with arbitrary payloads, mixed with cursor movement, scrolling and
//! screen clears. Must never panic, never exceed the image budget, and placements must stay consistent.
use libfuzzer_sys::fuzz_target;
use termux_core::screen::Terminal;

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let mut t = Terminal::new(1 + (data[0] as usize % 60), 1 + (data[1] as usize % 30), 50);
    t.screen.set_cell_px(1 + (data[2] as u32 % 20), 1 + (data[2] as u32 / 13));
    let mut rest = &data[3..];
    let mut n = 0;
    while !rest.is_empty() && n < 64 {
        n += 1;
        let take = (1 + rest[0] as usize * 3).min(rest.len());
        let (body, tail) = rest.split_at(take);
        rest = tail;
        // wrap each piece as one of: kitty APC, sixel DCS, raw text, or a screen operation
        match body[0] % 6 {
            0 => {
                t.feed(b"\x1b_G");
                t.feed(&body[1..]);
                t.feed(b"\x1b\\");
            }
            1 => {
                t.feed(b"\x1bPq");
                t.feed(&body[1..]);
                t.feed(b"\x1b\\");
            }
            2 => t.feed(b"\x1b[2J\x1b[H"),
            3 => t.feed(b"\n\n\n\n\n\n\n\n"),
            4 => t.feed(b"\x1b[?1049h\x1b[?1049l"),
            _ => t.feed(&body[1..]),
        }
        t.screen.take_responses();
        assert!(t.screen.cur.row < t.screen.rows() && t.screen.cur.col < t.screen.cols());
        assert!(t.screen.image_bytes() <= 256 * 1024 * 1024);
        let mut v = Vec::new();
        t.screen.placement_views(-(t.screen.transcript_rows() as i32).min(5), &mut v);
        for p in &v {
            assert!(p.rows > 0 && p.cols > 0);
        }
    }
});
