//! Render box drawing, blocks, powerline, CJK and symbols (fallback fonts) to PNG with the CPU rasterizer.
//! usage: render_fallback <out.png>
use termux_core::screen::Terminal;
use termux_render::*;
use termux_session::Staging;

fn main() {
    let out = std::env::args().nth(1).expect("out.png");
    let (r, b) = find_system_font().expect("no system font");
    let f = FontSet::from_files(&r, b.as_deref(), 22.0).unwrap().with_system_fallbacks();
    for ch in ['日', '한', '中', 'П', 'ε', '✓', '★'] {
        let font = f.font_for(ch, false);
        let fonts_ptr = font as *const _ as usize;
        let which = if std::ptr::eq(font, &f.regular) { "primary".to_string() } else { f.fallbacks.iter().find(|fb| fb.loaded_ptr() == Some(fonts_ptr)).map(|fb| fb.path.clone()).unwrap_or("?".into()) };
        eprintln!("FONTDBG {ch} (U+{:04X}) -> {which}", ch as u32);
    }
    let mut atlas = Atlas::new(1024);
    let pal = Palette::default();
    let mut t = Terminal::new(44, 13, 0);
    let lines = [
        "\x1b[1;32mfallback + box drawing test\x1b[0m",
        "┏━━━━━━━┳━━━━━━━┓ ╔═══╦═══╗ ┌─┬─┐",
        "┃ tmux  ┃ pane2 ┃ ║ a ║ b ║ ├─┼─┤",
        "┣━━━━━━━╋━━━━━━━┫ ╠═══╬═══╣ │ │ │",
        "┗━━━━━━━┻━━━━━━━┛ ╚═══╩═══╝ └─┴─┘",
        "▁▂▃▄▅▆▇█ ░▒▓ ▀▌▐▖▗▘▙▛ \u{E0B0}\u{E0B1}\u{E0B2}\u{E0B3}",
        "日本語 한글 中文 Привет ελληνικά",
        "✓ ★ → ∑ ≠ ½ © ® ° € £ ¥",
        "\x1b[44;37m status \x1b[34;42m\u{E0B0}\x1b[30m branch \x1b[32;49m\u{E0B0}\x1b[0m",
    ];
    for l in lines {
        t.feed(l.as_bytes());
        t.feed(b"\r\n");
    }
    t.feed(b"$ ");
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    let mut img = Vec::new();
    let (w, h) = rasterize_cpu(&ib, &atlas, &f, &mut img);
    let file = std::fs::File::create(&out).unwrap();
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img).unwrap();
    eprintln!("wrote {out} {w}x{h}, atlas glyphs={}", atlas.len());
}
