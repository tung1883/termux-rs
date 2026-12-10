//! Render a text file (escape sequences allowed) to PNG with the CPU reference rasterizer.
//! usage: render_file <in.txt> <out.png> [cols=100] [rows=24] [px=18]
use termux_core::screen::Terminal;
use termux_render::*;
use termux_session::Staging;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (input, out) = (a.get(1).expect("in.txt"), a.get(2).expect("out.png"));
    let cols: usize = a.get(3).map_or(100, |s| s.parse().unwrap());
    let rows: usize = a.get(4).map_or(24, |s| s.parse().unwrap());
    let px: f32 = a.get(5).map_or(18.0, |s| s.parse().unwrap());
    let (r, b) = find_system_font().expect("no system font");
    let f = FontSet::from_files(&r, b.as_deref(), px).unwrap().with_system_fallbacks();
    f.wait_for_fallbacks();
    let mut atlas = Atlas::new(2048);
    let pal = Palette::default();
    let mut t = Terminal::new(cols, rows, 0);
    let data = std::fs::read(input).unwrap();
    // plain files use bare \n: make it a newline + carriage return like a tty does
    let text: Vec<u8> = data.iter().flat_map(|&c| if c == b'\n' { vec![b'\r', b'\n'] } else { vec![c] }).collect();
    t.feed(&text);
    let mut st = Staging::default();
    st.sync_from(t.screen_term());
    let mut ib = InstanceBuffer::default();
    let mut cx = RenderCtx { fonts: &f, atlas: &mut atlas, palette: &pal, cursor_blink_on: true };
    ib.update(&st, &mut cx);
    let mut img = Vec::new();
    let (w, h) = rasterize_cpu(&ib, &atlas, &f, &mut img);
    let file = std::fs::File::create(out).unwrap();
    let mut enc = png::Encoder::new(file, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img).unwrap();
    eprintln!("wrote {out} {w}x{h}, atlas glyphs={}", atlas.len());
}
