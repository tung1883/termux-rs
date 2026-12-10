//! Render a sample screen to PNG with the CPU reference rasterizer.
//! usage: render_png <out.png>
use termux_core::screen::Terminal;
use termux_render::*;
use termux_session::Staging;

fn main() {
    let out = std::env::args().nth(1).expect("out.png");
    let (r, b) = find_system_font().expect("no system font");
    let f = FontSet::from_files(&r, b.as_deref(), 20.0).unwrap();
    let mut atlas = Atlas::new(1024);
    let pal = Palette::default();
    let mut t = Terminal::new(48, 12, 0);
    t.feed(b"\x1b[1;32mtermux-rs\x1b[0m renderer smoke test\r\n");
    t.feed(b"\x1b[31mred\x1b[0m \x1b[32mgreen\x1b[0m \x1b[34mblue\x1b[0m \x1b[1mbold\x1b[0m \x1b[4munder\x1b[0m \x1b[9mstrike\x1b[0m \x1b[7minv\x1b[0m\r\n");
    t.feed(b"\x1b[38;2;255;128;0mtruecolor\x1b[0m \x1b[48;5;27m 256 \x1b[0m \x1b[2mdim\x1b[0m\r\n");
    t.feed("wide: 日本語 ok  box: ┌──┬──┐\r\n".as_bytes());
    t.feed(b"\x1b[100m \x1b[101m \x1b[102m \x1b[103m \x1b[104m \x1b[105m \x1b[106m \x1b[107m \x1b[0m\r\n");
    for i in 16..52 {
        t.feed(format!("\x1b[48;5;{}m  ", i).as_bytes());
    }
    t.feed(b"\x1b[0m\r\n$ ");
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
