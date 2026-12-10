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

// ---- images ---------------------------------------------------------------------------------

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        s.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    s
}

fn render_with_images(t: &mut Terminal, f: &FontSet, pal: &Palette) -> (u32, u32, Vec<u8>) {
    let mut atlas = Atlas::new(512);
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: f, atlas: &mut atlas, palette: pal, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    let mut out = Vec::new();
    let (w, h) = rasterize_cpu_with_images(&ib, &atlas, f, &st.placements, pal.bg, &mut out);
    (w, h, out)
}

fn px(out: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [out[i], out[i + 1], out[i + 2]]
}

#[test]
fn image_is_drawn_at_its_cells_on_top_of_text() {
    let Some(f) = fonts() else { return };
    let pal = Palette::default();
    let (cw, ch) = (f.cell_w as u32, f.cell_h as u32);
    let mut t = Terminal::new(12, 6, 0);
    t.screen.set_cell_px(cw, ch);
    let red: Vec<u8> = (0..(3 * cw * 2 * ch)).flat_map(|_| [255, 0, 0, 255]).collect();
    t.feed(b"XXXXXXXXXXXX\x1b[2;3H");
    t.feed(format!("\x1b_Ga=T,f=32,s={},v={},i=1,C=1,q=1;{}\x1b\\", 3 * cw, 2 * ch, b64(&red)).as_bytes());
    let (w, _h, out) = render_with_images(&mut t, &f, &pal);
    // inside the image rectangle: cells (col 2..5, row 1..3)
    assert_eq!(px(&out, w, 2 * cw + cw / 2, ch + ch / 2), [255, 0, 0]);
    assert_eq!(px(&out, w, 5 * cw - 1, 3 * ch - 1), [255, 0, 0]);
    // just outside is background
    let bg = [(pal.bg & 0xFF) as u8, (pal.bg >> 8 & 0xFF) as u8, (pal.bg >> 16 & 0xFF) as u8];
    assert_eq!(px(&out, w, 5 * cw + 1, ch + ch / 2), bg);
    assert_eq!(px(&out, w, 2 * cw + 1, 3 * ch + 1), bg);
}

#[test]
fn negative_z_image_shows_through_default_background_under_glyphs() {
    let Some(f) = fonts() else { return };
    let pal = Palette::default();
    let (cw, ch) = (f.cell_w as u32, f.cell_h as u32);
    let mut t = Terminal::new(8, 3, 0);
    t.screen.set_cell_px(cw, ch);
    let blue: Vec<u8> = (0..(8 * cw * 3 * ch)).flat_map(|_| [0, 0, 255, 255]).collect();
    t.feed(format!("\x1b_Ga=T,f=32,s={},v={},i=1,z=-1,C=1,q=1;{}\x1b\\", 8 * cw, 3 * ch, b64(&blue)).as_bytes());
    t.feed(b"\x1b[1;1HMMMM\x1b[44mYY\x1b[0m");
    let (w, _h, out) = render_with_images(&mut t, &f, &pal);
    // an empty cell shows the image
    assert_eq!(px(&out, w, 7 * cw + 2, 2 * ch + 2), [0, 0, 255]);
    // glyph pixels of 'M' are drawn over it in the foreground colour
    let fg = [(pal.fg & 0xFF) as u8, (pal.fg >> 8 & 0xFF) as u8, (pal.fg >> 16 & 0xFF) as u8];
    let mut found_fg = false;
    for y in 0..ch {
        for x in 0..cw {
            if px(&out, w, x, y) == fg {
                found_fg = true;
            }
        }
    }
    assert!(found_fg, "text is drawn above a z<0 image");
    // a cell with an explicit background covers the image (blue 44 differs from pure image blue only by palette; check it is painted)
    let cell = px(&out, w, 4 * cw + 1, 1);
    assert_ne!(cell, [0, 0, 0]);
}

#[test]
fn partially_scrolled_off_image_is_clipped_without_panicking() {
    let Some(f) = fonts() else { return };
    let pal = Palette::default();
    let (cw, ch) = (f.cell_w as u32, f.cell_h as u32);
    let mut t = Terminal::new(10, 4, 10);
    t.screen.set_cell_px(cw, ch);
    let green: Vec<u8> = (0..(4 * cw * 3 * ch)).flat_map(|_| [0, 255, 0, 255]).collect();
    t.feed(b"\x1b[3;1H");
    t.feed(format!("\x1b_Ga=T,f=32,s={},v={},i=1,C=1,q=1;{}\x1b\\", 4 * cw, 3 * ch, b64(&green)).as_bytes());
    t.feed(b"\x1b[4;1H\n\n"); // scroll two lines: the image now starts above the viewport
    let (w, _h, out) = render_with_images(&mut t, &f, &pal);
    assert_eq!(px(&out, w, 2, 1), [0, 255, 0], "top rows of the viewport still show the image");
    let bg = [(pal.bg & 0xFF) as u8, (pal.bg >> 8 & 0xFF) as u8, (pal.bg >> 16 & 0xFF) as u8];
    assert_eq!(px(&out, w, 2, 3 * ch + 1), bg);
}

#[test]
fn async_fallbacks_never_block_and_converge() {
    let Some(f) = fonts() else { return };
    let f = f.with_system_fallbacks().with_async_fallbacks();
    if f.fallbacks.is_empty() {
        return;
    }
    let pal = Palette::default();
    let mut atlas = Atlas::new(512);
    let mut t = Terminal::new(12, 2, 0);
    t.feed("a\u{65E5}\u{672C}\u{1F600}b".as_bytes());
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    // first frame: fallbacks are still loading, so the build must not wait for them (glyphs may be provisional)
    let t0 = std::time::Instant::now();
    {
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
        ib.update(&st, &mut cx);
    }
    let first = t0.elapsed();
    // once everything has loaded the next frame resolves them properly (the atlas is reset because the first
    // frame's choices were provisional)
    f.wait_for_fallbacks();
    let gen_before = atlas.generation;
    {
        let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: false };
        ib.update(&st, &mut cx);
    }
    // the blocking path for comparison: same text, fallbacks loaded synchronously
    let sync_fonts = fonts().unwrap().with_system_fallbacks();
    let mut atlas2 = Atlas::new(512);
    let mut ib2 = InstanceBuffer::default();
    {
        let mut cx = RenderCtx { fonts: &sync_fonts, atlas: &mut atlas2, palette: &pal, cursor_blink_on: false };
        ib2.update(&st, &mut cx);
    }
    for c in 0..5 {
        assert_eq!((ib.instances[c].gw, ib.instances[c].gh), (ib2.instances[c].gw, ib2.instances[c].gh), "glyph {c} converges to the blocking result");
    }
    assert!(atlas.generation >= gen_before);
    eprintln!("first async frame took {first:?}");
}

#[test]
fn a_new_font_size_reuses_the_loaded_fallback_fonts() {
    let Some(a) = fonts() else { return };
    let mut a = a.with_system_fallbacks().with_async_fallbacks();
    if a.fallbacks.is_empty() {
        return;
    }
    a.wait_for_fallbacks();
    assert!(a.fallbacks_ready());
    // pinch zoom builds a FontSet for the new size: it must not parse the system fonts again
    let (r, b) = find_system_font().unwrap();
    let mut z = FontSet::from_files(&r, b.as_deref(), 26.0).unwrap();
    z.inherit_fallbacks(&a);
    assert!(z.fallbacks_ready(), "inherited fallbacks are already loaded");
    assert_eq!(z.epoch(), a.epoch());
    assert_eq!(z.fallbacks.len(), a.fallbacks.len());
    // and glyphs from a fallback still resolve at the new size
    let mut atlas = Atlas::new(1024);
    let g = atlas.glyph(&z, '\u{65E5}', false, false);
    assert!(g.w > 0 && g.h > 0);
}

struct Solid;
impl termux_render::ColorRaster for Solid {
    fn raster(&self, _text: &str, w: u32, h: u32) -> Option<Vec<u8>> {
        // opaque red, premultiplied
        Some([255u8, 0, 0, 255].repeat((w * h) as usize))
    }
}

fn staging_with(text: &str) -> termux_session::Staging {
    let mut t = termux_core::screen::Terminal::new(8, 2, 10);
    t.feed(text.as_bytes());
    let mut st = termux_session::Staging::default();
    st.sync_from(&mut t);
    st
}

#[test]
fn colour_emoji_use_the_host_rasterizer() {
    let Some(f) = fonts() else { return };
    let f = f.with_color_raster(std::sync::Arc::new(Solid));
    let st = staging_with("a\u{1F389}b");
    let mut atlas = Atlas::new(512);
    let mut ib = InstanceBuffer::default();
    let palette = Palette::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &palette, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    let a = ib.instances[0];
    let e = ib.instances[1];
    assert_eq!(a.flags & termux_render::iflags::COLOR, 0, "plain text stays monochrome");
    assert_ne!(e.flags & termux_render::iflags::COLOR, 0, "emoji goes to the colour atlas");
    assert_eq!(e.gw as u32, 2 * f.cell_wf.ceil() as u32, "a wide emoji covers two cells");
    let mut px = Vec::new();
    let (w, _h) = termux_render::rasterize_cpu(&ib, &atlas, &f, &mut px);
    let cx0 = (1 * f.cell_w + f.cell_w / 2) as usize;
    let cy0 = (f.cell_h / 2) as usize;
    let i = (cy0 * w as usize + cx0) * 4;
    assert_eq!(&px[i..i + 3], &[255, 0, 0], "colour pixels reach the output");
}

#[test]
fn wants_color_rules() {
    use termux_render::wants_color;
    assert!(wants_color("\u{1F389}", true));
    assert!(wants_color("\u{2764}\u{FE0F}", false)); // VS16 asks for emoji presentation
    assert!(wants_color("\u{1F1EF}\u{1F1F5}", true)); // flag
    assert!(wants_color("1\u{FE0F}\u{20E3}", true)); // keycap
    assert!(!wants_color("\u{2764}", false)); // text presentation
    assert!(!wants_color("a", false));
    assert!(!wants_color("\u{4E2D}", true)); // CJK
}

#[test]
fn colour_atlas_reports_only_the_changed_rows() {
    let Some(f) = fonts() else { return };
    let f = f.with_color_raster(std::sync::Arc::new(Solid));
    let mut atlas = Atlas::new(256);
    assert_eq!(atlas.take_color_dirty(), None);
    let (w, h) = (20, 16);
    atlas.color_glyph(&f, "\u{1F389}", w, h).unwrap();
    assert_eq!(atlas.take_color_dirty(), Some((0, h)), "first glyph: its rows only");
    assert_eq!(atlas.take_color_dirty(), None, "taken");
    atlas.color_glyph(&f, "\u{1F680}", w, h).unwrap();
    atlas.color_glyph(&f, "\u{1F600}", w, h).unwrap();
    assert_eq!(atlas.take_color_dirty(), Some((0, h)), "same shelf: still the same band, not the whole atlas");
    atlas.color_glyph(&f, "\u{1F601}", w, h).unwrap();
    assert!(atlas.take_color_dirty().is_some());
    // a cached glyph changes nothing
    atlas.color_glyph(&f, "\u{1F389}", w, h).unwrap();
    assert_eq!(atlas.take_color_dirty(), None);
}

#[test]
fn an_underlined_emoji_keeps_its_underline_in_the_cpu_output() {
    let Some(f) = fonts() else { return };
    let f = f.with_color_raster(std::sync::Arc::new(Solid));
    let st = staging_with("\x1b[4m\u{1F389}\x1b[m");
    let mut atlas = Atlas::new(512);
    let mut ib = InstanceBuffer::default();
    let palette = Palette::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &palette, cursor_blink_on: false };
    ib.update(&st, &mut cx);
    assert_ne!(ib.instances[0].flags & termux_render::iflags::UNDERLINE, 0);
    let mut px = Vec::new();
    let (w, _) = termux_render::rasterize_cpu(&ib, &atlas, &f, &mut px);
    // the underline row is drawn in the foreground colour over the red emoji
    let y = (f.cell_h - 2) as usize;
    let x = 1usize;
    let i = (y * w as usize + x) * 4;
    let fg = palette.fg.to_le_bytes();
    assert_eq!(&px[i..i + 3], &fg[..3], "underline over a colour glyph");
}
