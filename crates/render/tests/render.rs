use termux_core::screen::Terminal;
use termux_render::*;
use termux_session::Staging;

fn fonts() -> Option<FontSet> {
    let (r, b) = find_system_font()?;
    FontSet::from_files(&r, b.as_deref(), 18.0).ok()
}

#[test]
fn only_dirty_rows_and_cursor_rows_are_rebuilt() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let pal = Palette::default();
    let mut t = Terminal::new(20, 10, 10);
    let mut st = Staging::default();
    let mut ib = InstanceBuffer::default();
    t.feed(b"hello");
    st.sync_from(t.screen_term());
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    assert_eq!(ib.updated_rows.len(), 10, "first update builds everything");

    // change one row far from the cursor
    t.feed(b"\x1b[8;1Hx\x1b[1;1H");
    st.sync_from(t.screen_term());
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    // dirty: row 7 (written) ; cursor moved from row 7 to row 0 => rows 0 and 7
    assert_eq!(ib.updated_rows, [0, 7]);

    // nothing changed => only the cursor row is refreshed (blink)
    st.sync_from(t.screen_term());
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    assert_eq!(ib.updated_rows, [0]);
}

#[test]
fn instance_fields_reflect_style() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let pal = Palette::default();
    let mut t = Terminal::new(10, 2, 0);
    t.feed(b"\x1b[31;4mA\x1b[0m\x1b[7mB\x1b[0m\xe6\x97\xa5");
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    let a = ib.instances[0];
    assert_eq!(a.fg, pal.ansi[1]);
    assert_ne!(a.flags & iflags::UNDERLINE, 0);
    assert!(a.gw > 0 && a.gh > 0, "glyph rasterized");
    let b = ib.instances[1];
    assert_eq!(b.fg, pal.bg);
    assert_eq!(b.bg, pal.fg);
    let wide = ib.instances[2];
    assert_ne!(wide.flags & iflags::WIDE, 0);
}

#[test]
fn atlas_caches_and_reset_forces_full_rebuild() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(64); // tiny: forces resets
    for c in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars() {
        atlas.glyph(&f, c, false, false);
    }
    assert!(atlas.generation > 0, "tiny atlas must have reset at least once");
    let m = atlas.misses;
    let _ = atlas.glyph(&f, 'z', false, false);
    let _ = atlas.glyph(&f, 'z', false, false);
    assert!(atlas.misses <= m + 1);
}

#[test]
fn golden_smoke_image_has_expected_colors() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let pal = Palette::default();
    let mut t = Terminal::new(12, 3, 0);
    t.feed(b"\x1b[44m   \x1b[0m ok");
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    let mut img = Vec::new();
    let (w, h) = rasterize_cpu(&ib, &atlas, &f, &mut img);
    assert_eq!(img.len(), (w * h * 4) as usize);
    // top-left pixel is the blue background
    let px = u32::from_le_bytes([img[0], img[1], img[2], img[3]]);
    assert_eq!(px, pal.ansi[4]);
    // bottom-right pixel is the default background
    let n = img.len();
    let px = u32::from_le_bytes([img[n - 4], img[n - 3], img[n - 2], img[n - 1]]);
    assert_eq!(px, pal.bg);
}

#[test]
fn cursor_shapes_follow_decscusr() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let mut pal = Palette::default();
    pal.cursor = rgb(1, 2, 3);
    let mut st = Staging::default();
    let mut ib = InstanceBuffer::default();
    for (seq, want_flag, block) in [(&b"\x1b[2 q"[..], 0u32, true), (&b"\x1b[4 q"[..], iflags::CURSOR_UNDERLINE, false), (&b"\x1b[6 q"[..], iflags::CURSOR_BAR, false)] {
        let mut t = Terminal::new(10, 3, 0);
        t.feed(b"ab");
        t.feed(seq);
        t.feed(b"\x1b[1;1H");
        st.sync_from(t.screen_term());
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
        ib.update(&st, &mut cx);
        let c = ib.instances[0];
        assert_ne!(c.flags & iflags::CURSOR, 0);
        assert_eq!(c.flags & (iflags::CURSOR_UNDERLINE | iflags::CURSOR_BAR), want_flag);
        if block {
            assert_eq!(c.bg, pal.cursor, "block cursor uses the palette cursor colour");
        } else {
            assert_ne!(c.bg, pal.cursor);
        }
    }
}

#[test]
fn cursor_blink_off_hides_cursor_and_rebuilds_only_its_row() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let pal = Palette::default();
    let mut t = Terminal::new(10, 5, 0);
    t.feed(b"x");
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    assert_ne!(ib.instances[1].flags & iflags::CURSOR, 0);
    st.sync_from(t.screen_term());
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    assert_eq!(ib.updated_rows, [0]);
    assert_eq!(ib.instances[1].flags & iflags::CURSOR, 0);
}

#[test]
fn palette_change_rebuilds_everything() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let mut pal = Palette::default();
    let mut t = Terminal::new(10, 4, 0);
    t.feed(b"\x1b[31mred");
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    {
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
        ib.update(&st, &mut cx);
    }
    t.feed(b"\x1b]4;1;rgb:00/ff/00\x07");
    st.sync_from(t.screen_term());
    let argb: Vec<i32> = st.palette.iter().map(|&c| c as i32).collect();
    pal.set_from_argb(&argb);
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    assert_eq!(ib.updated_rows.len(), 4, "palette change forces a full rebuild");
    assert_eq!(ib.instances[0].fg, rgb(0, 255, 0), "red cell now resolves to the new colour");
}

#[test]
fn wide_tail_instances_are_marked_so_gpu_backends_skip_them() {
    let Some(f) = fonts() else { return };
    let mut atlas = Atlas::new(512);
    let pal = Palette::default();
    let mut t = Terminal::new(10, 2, 0);
    t.feed("日a".as_bytes());
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    assert_ne!(ib.instances[0].flags & iflags::WIDE, 0);
    assert_eq!(ib.instances[0].flags & iflags::TAIL, 0, "the head is drawn");
    assert_ne!(ib.instances[1].flags & iflags::TAIL, 0, "the tail is skipped");
    assert_eq!(ib.instances[2].flags & iflags::TAIL, 0);
}

#[test]
fn synthetic_bold_is_wider_and_italic_is_sheared() {
    let Some(f) = fonts() else { return };
    // use a font without a real bold face so the synthetic path is exercised
    let (r, _) = find_system_font().unwrap();
    let f = FontSet::from_files(&r, None, f.px).unwrap();
    let mut atlas = Atlas::new(512);
    let regular = atlas.glyph(&f, 'l', false, false);
    let bold = atlas.glyph(&f, 'l', true, false);
    let italic = atlas.glyph(&f, 'l', false, true);
    assert!(bold.w > regular.w, "bold strokes are thicker/wider: {} vs {}", bold.w, regular.w);
    assert!(italic.w > regular.w, "sheared glyph needs extra width: {} vs {}", italic.w, regular.w);
    // distinct atlas entries for each style
    assert_ne!((bold.x, bold.y), (regular.x, regular.y));
    assert_ne!((italic.x, italic.y), (regular.x, regular.y));
}
