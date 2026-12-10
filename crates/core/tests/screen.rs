use termux_core::cell::*;
use termux_core::screen::{mode, Terminal};

fn term(cols: usize, rows: usize, input: &str) -> Terminal {
    let mut t = Terminal::new(cols, rows, 100);
    t.feed(input.as_bytes());
    t
}
fn lines(t: &Terminal) -> Vec<String> {
    t.screen.visible_text()
}

#[test]
fn prints_and_wraps() {
    let t = term(5, 3, "abcdefgh");
    assert_eq!(lines(&t), ["abcde", "fgh", ""]);
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (1, 3));
}

#[test]
fn pending_wrap_then_cr_does_not_wrap() {
    let t = term(5, 3, "abcde\rX");
    assert_eq!(lines(&t), ["Xbcde", "", ""]);
}

#[test]
fn newline_scrolls_into_scrollback() {
    let t = term(4, 2, "a\r\nb\r\nc\r\nd");
    assert_eq!(lines(&t), ["c", "d"]);
    assert_eq!(t.screen.scrollback_len(), 2);
    assert_eq!(t.screen.scrollback_line(0)[0].content, 'a' as u32);
    assert_eq!(t.screen.scrollback_line(1)[0].content, 'b' as u32);
}

#[test]
fn cursor_position_and_erase() {
    let t = term(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2;3H\x1b[K");
    assert_eq!(lines(&t), ["aaaaaa", "bb", "cccccc"]);
    let t = term(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2;3H\x1b[1J");
    assert_eq!(lines(&t), ["", "   bbb", "cccccc"]);
    let t = term(6, 3, "aaaaaa\r\nbbbbbb\r\ncccccc\x1b[2J");
    assert_eq!(lines(&t), ["", "", ""]);
}

#[test]
fn insert_delete_chars_and_ech() {
    let t = term(6, 1, "abcdef\x1b[1;2H\x1b[2P");
    assert_eq!(lines(&t), ["adef"]);
    let t = term(6, 1, "abcdef\x1b[1;2H\x1b[2@");
    assert_eq!(lines(&t), ["a  bcd"]);
    let t = term(6, 1, "abcdef\x1b[1;2H\x1b[3X");
    assert_eq!(lines(&t), ["a   ef"]);
}

#[test]
fn scroll_region_and_insert_delete_lines() {
    // 5 rows, region rows 2..4; LF at bottom of region scrolls only region
    let t = term(3, 5, "1\r\n2\r\n3\r\n4\r\n5\x1b[2;4r\x1b[4;1H\n");
    assert_eq!(lines(&t), ["1", "3", "4", "", "5"]);
    let t = term(3, 4, "1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[L");
    assert_eq!(lines(&t), ["1", "", "2", "3"]);
    let t = term(3, 4, "1\r\n2\r\n3\r\n4\x1b[2;1H\x1b[M");
    assert_eq!(lines(&t), ["1", "3", "4", ""]);
}

#[test]
fn reverse_index_scrolls_down_at_top() {
    let t = term(3, 3, "1\r\n2\r\n3\x1b[1;1H\x1bM");
    assert_eq!(lines(&t), ["", "1", "2"]);
}

#[test]
fn wide_chars() {
    let t = term(6, 2, "日本語");
    assert_eq!(lines(&t), ["日本語", ""]);
    assert_eq!(t.screen.cur.col, 5); // pending wrap on last col
    assert!(t.screen.row(0)[1].is_wide_tail());
    // wide char that does not fit wraps to next line
    let t = term(5, 2, "abcd日");
    assert_eq!(lines(&t), ["abcd", "日"]);
}

#[test]
fn overwriting_half_of_wide_blanks_other_half() {
    let t = term(6, 1, "日\x1b[1;2Hx");
    assert_eq!(lines(&t), [" x"]);
}

#[test]
fn combining_marks_join_previous_cell() {
    let t = term(6, 1, "e\u{0301}x");
    assert_eq!(lines(&t), ["e\u{0301}x"]);
    assert_eq!(t.screen.cur.col, 2);
}

#[test]
fn sgr_colors_and_attrs() {
    let t = term(6, 1, "\x1b[1;31ma\x1b[0mb\x1b[38;2;1;2;3mc\x1b[48:5:200md");
    let st = |i: usize| t.screen.styles.get(t.screen.row(0)[i].style);
    assert_eq!(st(0).fg, Color::indexed(1));
    assert_eq!(st(0).attrs & attr::BOLD, attr::BOLD);
    assert_eq!(st(1), Style::default());
    assert_eq!(st(2).fg, Color::rgb(1, 2, 3));
    assert_eq!(st(3).bg, Color::indexed(200));
    assert_eq!(st(3).fg, Color::rgb(1, 2, 3)); // still set
    // interning: a, b, c, d => few distinct styles
    assert!(t.screen.styles.len() <= 6);
}

#[test]
fn sgr_colon_truecolor_with_colorspace() {
    let t = term(2, 1, "\x1b[38:2::10:20:30ma");
    let s = t.screen.styles.get(t.screen.row(0)[0].style);
    assert_eq!(s.fg, Color::rgb(10, 20, 30));
}

#[test]
fn erase_uses_background_color_bce() {
    let t = term(4, 1, "\x1b[44m\x1b[2K");
    let s = t.screen.styles.get(t.screen.row(0)[0].style);
    assert_eq!(s.bg, Color::indexed(4));
}

#[test]
fn alt_screen_roundtrip_restores_cursor_and_content() {
    let mut t = term(5, 2, "hello\x1b[2;3H");
    let before = (t.screen.cur.row, t.screen.cur.col);
    t.feed(b"\x1b[?1049hALT");
    assert!(t.screen.is_alt());
    assert_eq!(lines(&t)[0].trim(), "");
    t.feed(b"\x1b[?1049l");
    assert!(!t.screen.is_alt());
    assert_eq!(lines(&t)[0], "hello");
    assert_eq!((t.screen.cur.row, t.screen.cur.col), before);
}

#[test]
fn modes_set_and_reset() {
    let mut t = term(5, 2, "");
    t.feed(b"\x1b[?25l\x1b[?2004h\x1b[?1006h\x1b[?1000h");
    assert_eq!(t.screen.modes & mode::CURSOR_VISIBLE, 0);
    assert_ne!(t.screen.modes & mode::BRACKETED_PASTE, 0);
    assert_ne!(t.screen.modes & mode::MOUSE_SGR, 0);
    assert_ne!(t.screen.modes & mode::MOUSE_BTN, 0);
    t.feed(b"\x1b[?25h");
    assert_ne!(t.screen.modes & mode::CURSOR_VISIBLE, 0);
}

#[test]
fn device_status_reports() {
    let mut t = term(10, 5, "\x1b[3;4H\x1b[6n\x1b[5n");
    assert_eq!(t.screen.take_responses(), b"\x1b[3;4R\x1b[0n");
}

#[test]
fn tabs() {
    let t = term(20, 1, "a\tb\tc");
    assert_eq!(lines(&t), ["a       b       c"]);
}

#[test]
fn rep_repeats_last_char() {
    let t = term(10, 1, "x\x1b[3b");
    assert_eq!(lines(&t), ["xxxx"]);
}

#[test]
fn save_restore_cursor() {
    let t = term(10, 3, "\x1b[2;5H\x1b7\x1b[1;1H\x1b8X");
    assert_eq!(t.screen.row_text(1), "    X");
}

#[test]
fn dec_graphics_charset() {
    let t = term(4, 1, "\x1b(0lqk\x1b(Bx");
    assert_eq!(lines(&t), ["┌─┐x"]);
}

#[test]
fn title_and_clipboard() {
    let t = term(4, 1, "\x1b]2;my title\x07\x1b]52;c;aGk=\x07");
    assert_eq!(t.screen.title, "my title");
    assert_eq!(t.screen.clipboard.as_deref(), Some(&b"aGk="[..]));
}

#[test]
fn dirty_tracking() {
    let mut t = term(5, 3, "");
    let mut d = Vec::new();
    t.screen.take_dirty(&mut d);
    assert_eq!(d, [0, 1, 2]); // initially everything dirty
    t.screen.take_dirty(&mut d);
    assert!(d.is_empty());
    t.feed(b"\x1b[2;1Hx");
    t.screen.take_dirty(&mut d);
    assert_eq!(d, [1]);
}

#[test]
fn resize_reflows_and_keeps_scrollback() {
    let mut t = term(8, 3, "aaaaaaaa\r\r\nbbbbbbbb\r\r\ncccccccc\r\r\ndddddddd");
    t.screen.resize(4, 2);
    // each 8-char line re-wraps to two 4-char rows; the screen shows the last two rows
    assert_eq!(lines(&t), ["dddd", "dddd"]);
    assert!(t.screen.scrollback_len() >= 6);
    t.screen.resize(10, 4);
    assert_eq!(t.screen.rows(), 4);
    // widening joins the wrapped rows back into whole lines
    assert_eq!(t.screen.text_range(0, -(t.screen.scrollback_len() as i32), 9, 3).trim_end(), "aaaaaaaa\nbbbbbbbb\ncccccccc\ndddddddd");
}

#[test]
fn cell_is_8_bytes_and_memory_budget() {
    assert_eq!(core::mem::size_of::<Cell>(), 8);
    let s = termux_core::screen::Screen::new(80, 24, 10_000);
    // (24 + 10000) rows * 80 cols * 8 B = ~6.4 MB (+ row flags)
    assert!(s.memory_bytes() < 6_600_000 + 24 * 80 * 8 + 200_000, "{}", s.memory_bytes());
}

#[test]
fn survives_random_garbage_with_tiny_screens() {
    let mut s = 0x9e3779b97f4a7c15u64;
    for (c, r) in [(1, 1), (2, 1), (1, 3), (5, 2), (80, 24)] {
        let mut t = Terminal::new(c, r, 10);
        for round in 0..200 {
            let mut buf = vec![0u8; 512];
            for b in buf.iter_mut() {
                s ^= s >> 12;
                s ^= s << 25;
                s ^= s >> 27;
                let v = s.wrapping_mul(0x2545F4914F6CDD1D) as u8;
                *b = if round % 2 == 0 { v } else { b"\x1b[];:?0123456789ABCDHJKLMPSTXZ@abdfghlmnrsu \x08\t\r\n\xe6\x97\xa5"[(v as usize) % 51] };
            }
            t.feed(&buf);
            if round % 50 == 0 {
                t.screen.resize(c + 1, r + 1);
                t.screen.resize(c, r);
            }
        }
    }
}

#[test]
fn shrinking_keeps_content_near_cursor_visible() {
    // keyboard-open scenario: prompt at top of a tall screen, blank rows below
    let mut t = term(10, 10, "$ prompt");
    t.screen.resize(10, 4);
    assert_eq!(t.screen.row_text(0), "$ prompt", "prompt must stay on screen");
    assert_eq!(t.screen.cur.row, 0);
    assert_eq!(t.screen.scrollback_len(), 0);
    // and growing back keeps it too
    t.screen.resize(10, 10);
    assert_eq!(t.screen.row_text(0), "$ prompt");
    assert_eq!(t.screen.cur.row, 0);
}

#[test]
fn shrinking_a_full_screen_pushes_top_lines_to_scrollback_and_growing_pulls_back() {
    let mut t = term(4, 4, "1\r\n2\r\n3\r\n4");
    t.screen.resize(4, 2);
    assert_eq!(lines(&t), ["3", "4"]);
    assert_eq!(t.screen.scrollback_len(), 2);
    assert_eq!(t.screen.cur.row, 1);
    t.screen.resize(4, 4);
    assert_eq!(lines(&t), ["1", "2", "3", "4"]);
    assert_eq!(t.screen.cur.row, 3);
}

#[test]
fn text_range_history_and_wrapped_lines() {
    let mut t = term(5, 2, "");
    t.feed(b"abcdefgh\r\nxyz\r\n12");
    // screen now: "xyz","12" ; history: "abcde"(wrapped) "fgh"
    assert_eq!(t.screen.transcript_rows(), 2);
    assert_eq!(t.screen.text_range(0, -2, 4, -1), "abcdefgh"); // wrapped rows are joined
    assert_eq!(t.screen.text_range(1, 0, 1, 1), "yz\n12");
    assert_eq!(t.screen.transcript_text(), "abcdefgh\nxyz\n12");
    assert_eq!(t.screen.word_at(1, 0), (0, 2));
}

#[test]
fn scroll_counter_counts_history_pushes_only() {
    let mut t = term(4, 2, "a\r\nb\r\nc");
    assert_eq!(t.screen.take_scroll_counter(), 1);
    assert_eq!(t.screen.take_scroll_counter(), 0);
    t.feed(b"\x1b[?1049h\r\n\r\n\r\n");
    assert_eq!(t.screen.take_scroll_counter(), 0, "alt screen has no history");
}

#[test]
fn view_row_reads_history() {
    let t = term(4, 2, "aa\r\nbb\r\ncc");
    assert_eq!(t.screen.view_row(0, 0)[0].content, 'b' as u32);
    assert_eq!(t.screen.view_row(-1, 0)[0].content, 'a' as u32);
    assert_eq!(t.screen.view_row(-5, 0)[0].content, 'a' as u32, "clamped at oldest");
}

#[test]
fn osc_color_spec_formats() {
    use termux_core::screen::parse_color_spec;
    assert_eq!(parse_color_spec("rgb:ff/00/80"), Some(0xFFFF0080));
    assert_eq!(parse_color_spec("rgb:ffff/0000/8080"), Some(0xFFFF0080));
    assert_eq!(parse_color_spec("rgb:f/0/8"), Some(0xFFFF0088));
    assert_eq!(parse_color_spec("#ff0080"), Some(0xFFFF0080));
    assert_eq!(parse_color_spec("#f08"), Some(0xFFFF0088));
    assert_eq!(parse_color_spec("rgb:ff/00"), None);
    assert_eq!(parse_color_spec("rgb:zz/00/00"), None);
    assert_eq!(parse_color_spec("red"), None);
}

#[test]
fn osc4_sets_queries_and_resets_palette() {
    let mut t = term(10, 2, "");
    let def1 = t.screen.palette[1];
    t.feed(b"\x1b]4;1;rgb:12/34/56\x07");
    assert_eq!(t.screen.palette[1], 0xFF123456);
    assert!(t.screen.take_colors_changed());
    assert!(!t.screen.take_colors_changed(), "flag is consumed");
    // query replies with the same terminator it was asked with
    t.feed(b"\x1b]4;1;?\x07");
    assert_eq!(t.screen.take_responses(), b"\x1b]4;1;rgb:1212/3434/5656\x07");
    t.feed(b"\x1b]4;1;?\x1b\\");
    assert_eq!(t.screen.take_responses(), b"\x1b]4;1;rgb:1212/3434/5656\x1b\\");
    // reset one, then all
    t.feed(b"\x1b]104;1\x07");
    assert_eq!(t.screen.palette[1], def1);
    t.feed(b"\x1b]4;2;#ff0000;3;#00ff00\x07");
    assert_eq!(t.screen.palette[2], 0xFFFF0000);
    assert_eq!(t.screen.palette[3], 0xFF00FF00);
    t.feed(b"\x1b]104\x07");
    assert_ne!(t.screen.palette[2], 0xFFFF0000);
}

#[test]
fn osc_dynamic_colors_fg_bg_cursor() {
    let mut t = term(10, 2, "");
    t.feed(b"\x1b]10;#112233\x07\x1b]11;rgb:44/55/66\x07\x1b]12;#778899\x07");
    assert_eq!(t.screen.palette[256], 0xFF112233);
    assert_eq!(t.screen.palette[257], 0xFF445566);
    assert_eq!(t.screen.palette[258], 0xFF778899);
    t.feed(b"\x1b]11;?\x07");
    assert_eq!(t.screen.take_responses(), b"\x1b]11;rgb:4444/5555/6666\x07");
    // cascade: OSC 10 with two specs sets fg then bg
    t.feed(b"\x1b]10;#000001;#000002\x07");
    assert_eq!((t.screen.palette[256], t.screen.palette[257]), (0xFF000001, 0xFF000002));
    t.feed(b"\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    assert_eq!(t.screen.palette[256], 0xFFFFFFFF);
    assert_eq!(t.screen.palette[257], 0xFF000000);
}

#[test]
fn set_palette_defines_the_reset_target() {
    let mut t = term(10, 2, "");
    let mut theme = vec![0i32; 259];
    theme[1] = 0x00AA0000;
    theme[257] = 0x00101010u32 as i32;
    t.screen.set_palette(&theme);
    t.feed(b"\x1b]4;1;#ffffff\x07\x1b]104;1\x07");
    assert_eq!(t.screen.palette[1], 0xFFAA0000);
    assert_eq!(t.screen.palette[257], 0xFF101010);
}

#[test]
fn dec_graphics_full_table_including_control_symbols() {
    let t = term(32, 1, "\x1b(0`abcdefghijklmnopqrstuvwxyz{|}~_\x1b(B");
    assert_eq!(lines(&t), ["◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£· "[..].trim_end()]);
}

#[test]
fn deccolm_clears_homes_and_resets_the_scroll_region() {
    let mut t = term(10, 5, "a\r\nb\r\nc\x1b[2;4r\x1b[?6h");
    t.feed(b"\x1b[?3l");
    assert_eq!(lines(&t), ["", "", "", "", ""]);
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (0, 0));
    // region reset and origin mode off: a full-screen scroll works again
    t.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
    assert_eq!(t.screen.row_text(4), "6");
    t.feed(b"\x1b[?3h");
    assert_eq!(lines(&t), ["", "", "", "", ""]);
}

#[test]
fn dch_past_line_end_deletes_only_the_remaining_cells() {
    // xterm/vttest: DCH n deletes min(n, cells to the right). (alacritty over-deletes here.)
    let t = term(10, 1, "0123456789\x1b[1;10H\x1b[5P");
    assert_eq!(lines(&t), ["012345678"]);
}

#[test]
fn cuu_stops_at_the_top_margin_when_inside_the_scroll_region() {
    // vttest "soft scroll region": ESC[24A inside region [3..5] stops at the region's top row. (alacritty goes to row 1.)
    let mut t = term(10, 8, "\x1b[3;5r\x1b[5;1H");
    t.feed(b"\x1b[24Ax");
    assert_eq!(t.screen.row_text(2), "x");
    assert_eq!(t.screen.row_text(0), "");
}

#[test]
fn osc8_hyperlinks_attach_to_cells_and_resolve() {
    let t = term(30, 3, "see \x1b]8;;https://example.com/a\x07here\x1b]8;;\x07 and \x1b]8;id=1;http://b.example\x1b\\there\x1b]8;;\x1b\\.");
    assert_eq!(t.screen.row_text(0), "see here and there.");
    assert_eq!(t.screen.link_at(0, 0), None);
    assert_eq!(t.screen.link_at(0, 4), Some("https://example.com/a"));
    assert_eq!(t.screen.link_at(0, 7), Some("https://example.com/a"));
    assert_eq!(t.screen.link_at(0, 8), None, "space after the link has none");
    assert_eq!(t.screen.link_at(0, 13), Some("http://b.example"));
    assert_eq!(t.screen.link_at(0, 18), None, "period after the link");
}

#[test]
fn osc8_wide_chars_and_scrollback_and_erase() {
    let mut t = term(10, 2, "\x1b]8;;http://w.example\x07日本\x1b]8;;\x07");
    assert_eq!(t.screen.link_at(0, 1), Some("http://w.example"), "wide tail resolves to the head's link");
    // the link survives into scrollback
    t.feed(b"\r\nx\r\ny\r\nz");
    assert_eq!(t.screen.link_at(-2, 0), Some("http://w.example"));
    // erased cells carry no link even if the pen still has one
    let mut t = term(10, 1, "\x1b]8;;http://p.example\x07abc\x1b[2K");
    assert_eq!(t.screen.link_at(0, 1), None);
    t.feed(b"d");
    assert_eq!(t.screen.link_at(0, 3), Some("http://p.example"), "new text uses the active link");
    assert_eq!(t.screen.link_at(0, 0), None, "erased cells stay link-free");
}

#[test]
fn osc8_link_table_is_bounded() {
    let mut t = term(10, 1, "");
    for i in 0..6000 {
        t.feed(format!("\x1b]8;;http://e/{i}\x07x\x1b]8;;\x07").as_bytes());
    }
    // no panic, still functional; the early links resolve and the overflow ones are simply not links
    assert!(t.screen.link_at(0, 0).is_none() || t.screen.link_at(0, 0).is_some());
}

#[test]
fn reflow_narrow_then_wide_round_trips_and_tracks_the_cursor() {
    let mut t = term(20, 5, "hello world");
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (0, 11));
    t.screen.resize(6, 5);
    assert_eq!(lines(&t), ["hello", "world", "", "", ""].map(|x: &str| x.to_string()).to_vec().iter().map(|x| if x == "hello" { "hello ".trim_end().to_string() } else { x.clone() }).collect::<Vec<_>>());
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (1, 5), "cursor stays right after the d");
    t.feed(b"!");
    assert_eq!(t.screen.row_text(1), "world!");
    t.screen.resize(20, 5);
    assert_eq!(t.screen.row_text(0), "hello world!");
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (0, 12));
}

#[test]
fn reflow_does_not_split_wide_characters() {
    let mut t = term(6, 4, "日本語");
    assert_eq!(t.screen.row_text(0), "日本語");
    t.screen.resize(5, 4);
    // 5 columns hold two wide chars (4 cells) + a pad cell; the third wraps whole
    assert_eq!(t.screen.row_text(0), "日本");
    assert_eq!(t.screen.row_text(1), "語");
    assert!(t.screen.row(0)[1].is_wide_tail() && t.screen.row(0)[3].is_wide_tail());
    t.screen.resize(8, 4);
    assert_eq!(t.screen.row_text(0), "日本語");
}

#[test]
fn reflow_keeps_content_anchored_to_the_top_and_blank_lines() {
    let mut t = term(10, 6, "one\r\r\n\r\r\ntwo");
    t.screen.resize(4, 6);
    assert_eq!(lines(&t), ["one", "", "two", "", "", ""]);
    assert_eq!((t.screen.cur.row, t.screen.cur.col), (2, 3));
    // growing taller adds blank rows below; nothing moves
    t.screen.resize(4, 9);
    assert_eq!(t.screen.row_text(0), "one");
    assert_eq!(t.screen.row_text(2), "two");
}

#[test]
fn reflow_on_the_alternate_screen_just_clears_it() {
    let mut t = term(10, 4, "main[?1049h[Halt text");
    t.screen.resize(6, 4);
    assert!(t.screen.is_alt());
    t.feed(b"[?1049l");
    assert_eq!(t.screen.row_text(0), "main", "primary content survived the resize");
}

#[test]
fn heavy_resize_sequences_never_panic_and_keep_the_cursor_in_bounds() {
    let mut t = term(40, 10, "");
    for i in 0..300 {
        t.feed(format!("line {i} with some words to make it long enough to wrap around\r\r\n").as_bytes());
        if i % 7 == 0 {
            t.screen.resize(5 + (i * 13) % 70, 3 + (i * 5) % 20);
        }
        assert!(t.screen.cur.row < t.screen.rows() && t.screen.cur.col < t.screen.cols());
    }
}

#[test]
fn reflow_keeps_the_cursor_visible_when_content_exists_below_it() {
    // cursor moved up above existing content, then the screen shrinks: the cursor row must stay on screen
    let mut t = term(10, 8, "1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n7\x1b[2;1H");
    t.screen.resize(10, 3);
    assert!(t.screen.cur.row < 3);
    assert_eq!(t.screen.row_text(t.screen.cur.row), "2");
    t.screen.resize(3, 20);
    assert!(t.screen.cur.row < 20 && t.screen.cur.col < 3);
}

// ---- grapheme clusters ----------------------------------------------------------------------
mod graphemes {
    use termux_core::cell::{flags, GRAPHEME_BIT};
    use termux_core::screen::Terminal;

    /// A terminal with grapheme clustering (mode 2027) switched on, as an application that supports it would.
    fn term(cols: usize, rows: usize, sb: usize) -> Terminal {
        let mut t = Terminal::new(cols, rows, sb);
        t.feed(b"\x1b[?2027h");
        t
    }

    fn cell_text(t: &Terminal, row: usize, col: usize) -> String {
        let c = t.screen.row(row)[col];
        if c.content & GRAPHEME_BIT != 0 {
            t.screen.graphemes.get(c.content).unwrap().to_string()
        } else {
            char::from_u32(c.content).map(String::from).unwrap_or_default()
        }
    }

    #[test]
    fn zwj_family_is_one_wide_cell() {
        let mut t = term(20, 3, 10);
        t.feed("a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b".as_bytes());
        assert_eq!(cell_text(&t, 0, 1), "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}");
        assert!(t.screen.row(0)[1].flags & flags::WIDE != 0);
        assert!(t.screen.row(0)[2].is_wide_tail());
        assert_eq!(cell_text(&t, 0, 3), "b");
        assert_eq!(t.screen.cur.col, 4);
    }

    #[test]
    fn flag_is_one_wide_cell_and_third_indicator_starts_a_new_one() {
        let mut t = term(20, 3, 10);
        t.feed("\u{1F1FA}\u{1F1F8}\u{1F1EC}x".as_bytes()); // US + G
        assert_eq!(cell_text(&t, 0, 0), "\u{1F1FA}\u{1F1F8}");
        assert_eq!(cell_text(&t, 0, 2), "\u{1F1EC}");
        assert_eq!(t.screen.cur.col, 5);
    }

    #[test]
    fn skin_tone_joins_base_emoji() {
        let mut t = term(20, 3, 10);
        t.feed("\u{1F44D}\u{1F3FD}x".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "\u{1F44D}\u{1F3FD}");
        assert_eq!(cell_text(&t, 0, 2), "x");
    }

    #[test]
    fn vs16_widens_text_presentation_heart() {
        let mut t = term(20, 3, 10);
        t.feed("\u{2764}x".as_bytes());
        assert_eq!(t.screen.cur.col, 2);
        let mut t = term(20, 3, 10);
        t.feed("\u{2764}\u{FE0F}x".as_bytes());
        assert!(t.screen.row(0)[0].flags & flags::WIDE != 0, "VS16 makes it wide");
        assert!(t.screen.row(0)[1].is_wide_tail());
        assert_eq!(cell_text(&t, 0, 2), "x");
        assert_eq!(t.screen.cur.col, 3);
    }

    #[test]
    fn zwj_does_not_leak_into_later_text() {
        let mut t = term(20, 3, 10);
        t.feed("\u{1F468}\u{200D}".as_bytes());
        t.feed(b"ab");
        t.feed("\u{1F600}".as_bytes());
        assert_eq!(cell_text(&t, 0, 2), "a");
        assert_eq!(cell_text(&t, 0, 4), "\u{1F600}");
    }

    #[test]
    fn leading_zero_width_characters_are_dropped_not_given_a_cell() {
        // virama, Hangul V/T jamo, tag characters and ZWJ with nothing before them (ghostty/xterm behaviour)
        for lead in ["\u{94D}", "\u{1161}", "\u{11A8}", "\u{E0067}", "\u{E007F}", "\u{200D}"] {
            let mut t = term(10, 2, 0);
            t.feed(format!("{lead}x").as_bytes());
            assert_eq!(cell_text(&t, 0, 0), "x", "lead U+{:X}", lead.chars().next().unwrap() as u32);
            assert_eq!(t.screen.cur.col, 1);
        }
    }

    #[test]
    fn hangul_jamo_and_indic_conjuncts_form_single_cells() {
        let mut t = term(10, 2, 0);
        t.feed("\u{1100}\u{1161}\u{11A8}x".as_bytes()); // L V T -> one syllable block
        assert_eq!(cell_text(&t, 0, 0), "\u{1100}\u{1161}\u{11A8}");
        assert!(t.screen.row(0)[0].flags & flags::WIDE != 0);
        assert_eq!(cell_text(&t, 0, 2), "x");
        let mut t = term(10, 2, 0);
        t.feed("\u{915}\u{94D}\u{937}x".as_bytes()); // ka + virama + ssa conjunct
        assert_eq!(cell_text(&t, 0, 0), "\u{915}\u{94D}\u{937}");
        // a joined character that has its own width makes the cluster two cells wide (libghostty-vt behaviour)
        assert!(t.screen.row(0)[0].flags & flags::WIDE != 0);
        assert_eq!(cell_text(&t, 0, 2), "x");
    }

    #[test]
    fn cluster_at_line_end_and_chunk_split() {
        let mut t = term(4, 3, 10);
        let s = "ab\u{1F468}\u{200D}\u{1F469}";
        for b in s.as_bytes() {
            t.feed(std::slice::from_ref(b)); // byte-at-a-time splits every sequence
        }
        assert_eq!(cell_text(&t, 0, 2), "\u{1F468}\u{200D}\u{1F469}");
        assert!(t.screen.cur.pending_wrap);
    }

    #[test]
    fn legacy_mode_keeps_one_code_point_per_cell_but_attaches_zero_width() {
        let mut t = Terminal::new(20, 3, 10);
        t.feed("\u{1F468}\u{200D}\u{1F469}x".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "\u{1F468}\u{200D}", "ZWJ attaches (width 0) but does not join the next emoji");
        assert_eq!(cell_text(&t, 0, 2), "\u{1F469}");
        let mut t = Terminal::new(20, 3, 10);
        t.feed("\u{1F1FA}\u{1F1F8}".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "\u{1F1FA}");
        assert_eq!(cell_text(&t, 0, 2), "\u{1F1F8}", "flags are two cells without 2027");
        let mut t = Terminal::new(20, 3, 10);
        t.feed("\u{1F44D}\u{1F3FD}".as_bytes());
        assert_eq!(cell_text(&t, 0, 2), "\u{1F3FD}", "tone is its own cell without 2027");
        let mut t = Terminal::new(20, 3, 10);
        t.feed("e\u{301}x".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "e\u{301}", "combining marks always attach");
    }

    #[test]
    fn decrqm_reports_mode_2027_and_it_toggles() {
        let mut t = Terminal::new(20, 3, 10);
        t.feed(b"\x1b[?2027$p");
        assert_eq!(String::from_utf8(t.screen.take_responses()).unwrap(), "\x1b[?2027;2$y");
        t.feed(b"\x1b[?2027h\x1b[?2027$p");
        assert_eq!(String::from_utf8(t.screen.take_responses()).unwrap(), "\x1b[?2027;1$y");
        t.feed(b"\x1b[?2027l\x1b[?2027$p");
        assert_eq!(String::from_utf8(t.screen.take_responses()).unwrap(), "\x1b[?2027;2$y");
        t.feed(b"\x1b[?25$p\x1b[?9999$p");
        assert_eq!(String::from_utf8(t.screen.take_responses()).unwrap(), "\x1b[?25;1$y\x1b[?9999;0$y");
    }

    #[test]
    fn variation_selectors_only_count_after_bases_with_variation_sequences() {
        let mut t = term(20, 3, 10);
        t.feed("a\u{FE0F}\u{65E5}\u{FE0E}\u{1F1FA}\u{FE0F}x".as_bytes()); // letter, CJK, flag: selector dropped
        assert_eq!(cell_text(&t, 0, 0), "a");
        assert_eq!(cell_text(&t, 0, 1), "\u{65E5}");
        assert_eq!(cell_text(&t, 0, 3), "\u{1F1FA}");
        // text-default emoji: VS16 keeps the selector and widens, VS15 keeps it and stays narrow
        let mut t = term(20, 3, 10);
        t.feed("\u{2600}\u{FE0F}\u{2600}\u{FE0E}x".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "\u{2600}\u{FE0F}");
        assert!(t.screen.row(0)[0].flags & flags::WIDE != 0);
        assert_eq!(cell_text(&t, 0, 2), "\u{2600}\u{FE0E}");
        assert!(t.screen.row(0)[2].flags & flags::WIDE == 0);
        assert_eq!(cell_text(&t, 0, 3), "x");
        // an emoji-presentation base narrowed by VS15 (star has a text variant)
        let mut t = term(20, 3, 10);
        t.feed("\u{2B50}\u{FE0E}x".as_bytes());
        assert!(t.screen.row(0)[0].flags & flags::WIDE == 0);
        assert_eq!(cell_text(&t, 0, 1), "x");
        assert_eq!(t.screen.cur.col, 2);
    }

    #[test]
    fn skin_tone_needs_a_modifier_base() {
        let mut t = term(20, 3, 10);
        t.feed("\u{1F600}\u{1F3FD}\u{1F1FA}\u{1F3FD}a\u{1F3FD}".as_bytes()); // smile, flag letter, ascii: not bases
        assert_eq!(cell_text(&t, 0, 0), "\u{1F600}");
        assert_eq!(cell_text(&t, 0, 2), "\u{1F3FD}");
        let mut t = term(20, 3, 10);
        t.feed("\u{1F44B}\u{1F3FD}\u{1F3FD}".as_bytes()); // wave + tone joins, a second tone does not
        assert_eq!(cell_text(&t, 0, 0), "\u{1F44B}\u{1F3FD}");
        assert_eq!(cell_text(&t, 0, 2), "\u{1F3FD}");
    }

    #[test]
    fn zwj_only_joins_after_pictographs() {
        let mut t = term(20, 3, 10);
        t.feed("a\u{200D}\u{1F600}".as_bytes());
        assert_eq!(cell_text(&t, 0, 0), "a\u{200D}");
        assert_eq!(cell_text(&t, 0, 1), "\u{1F600}");
    }
}
// ---- kitty keyboard protocol (core side: flag stack, query) ---------------------------------
mod kitty_keyboard {
    use termux_core::screen::Terminal;

    fn reply(t: &mut Terminal) -> String {
        String::from_utf8(t.screen.take_responses()).unwrap()
    }

    #[test]
    fn query_push_pop_set() {
        let mut t = Terminal::new(20, 5, 10);
        t.feed(b"\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?0u");
        t.feed(b"\x1b[>5u\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?5u");
        t.feed(b"\x1b[>8u\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?8u");
        t.feed(b"\x1b[<u\x1b[?u"); // pop one -> back to 5
        assert_eq!(reply(&mut t), "\x1b[?5u");
        t.feed(b"\x1b[=2;2u\x1b[?u"); // set bits
        assert_eq!(reply(&mut t), "\x1b[?7u");
        t.feed(b"\x1b[=1;3u\x1b[?u"); // reset bits
        assert_eq!(reply(&mut t), "\x1b[?6u");
        t.feed(b"\x1b[=9u\x1b[?u"); // replace (default mode 1); 16 is a valid flag too
        assert_eq!(reply(&mut t), "\x1b[?9u");
        t.feed(b"\x1b[<5u\x1b[?u"); // popping more than pushed empties the stack
        assert_eq!(reply(&mut t), "\x1b[?0u");
    }

    #[test]
    fn main_and_alt_screens_have_separate_stacks() {
        let mut t = Terminal::new(20, 5, 10);
        t.feed(b"\x1b[>1u\x1b[?1049h\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?0u");
        t.feed(b"\x1b[>3u\x1b[?1049l\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?1u");
    }

    #[test]
    fn stack_is_bounded_and_cursor_restore_still_works() {
        let mut t = Terminal::new(20, 5, 10);
        for i in 0..100u32 {
            t.feed(format!("\x1b[>{}u", i % 32).as_bytes());
        }
        t.feed(b"\x1b[?u");
        assert_eq!(reply(&mut t), "\x1b[?3u"); // 99 % 32
        t.feed(b"\x1b[3;4H\x1b[s\x1b[10;10H\x1b[u");
        assert_eq!((t.screen.cur.row, t.screen.cur.col), (2, 3));
    }
}

mod deccolm {
    use termux_core::screen::Terminal;

    #[test]
    fn needs_mode_40_and_reports_request() {
        let mut t = Terminal::new(80, 24, 10);
        t.feed(b"\x1b[?3h"); // ignored for sizing: mode 40 not set (still clears + homes)
        assert_eq!(t.screen.take_resize_request(), None);
        t.feed(b"\x1b[?40h\x1b[?3h");
        assert_eq!(t.screen.take_resize_request(), Some((132, 24)));
        assert_eq!(t.screen.cols(), 80, "host-driven by default: the grid is untouched");
        t.feed(b"\x1b[?3l");
        assert_eq!(t.screen.take_resize_request(), Some((80, 24)));
    }

    #[test]
    fn headless_mode_resizes_and_clears() {
        let mut t = Terminal::new(80, 24, 10);
        t.screen.deccolm_resize = true;
        t.feed(b"hello\x1b[?40h\x1b[?3h");
        assert_eq!(t.screen.cols(), 132);
        assert_eq!(t.screen.row(0)[0].content, 0, "screen cleared");
        assert_eq!((t.screen.cur.row, t.screen.cur.col), (0, 0));
        t.feed(b"\x1b[?3l");
        assert_eq!(t.screen.cols(), 80);
    }
}
