//! Renderer core: font metrics, glyph atlas, per-cell instance buffer built from a [`Staging`]
//! snapshot (dirty rows only), and a CPU reference rasterizer used for golden-image tests and
//! as a fallback. The GL backend consumes exactly the same `Instance` buffer.

pub mod boxdraw;
mod legacy;
mod legacy_data;
pub mod images;

use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use termux_core::cell::{attr, flags, Cell, Color, Style, GRAPHEME_BIT};
use termux_core::screen::mode;
use termux_session::Staging;

// ---- colours -------------------------------------------------------------------------------

pub type Rgba = u32; // r | g<<8 | b<<16 | a<<24

pub fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    r as u32 | (g as u32) << 8 | (b as u32) << 16 | 0xFF00_0000
}

pub struct Palette {
    /// full 256-entry override (e.g. from Termux's colors.properties); None = built-in cube/grays
    pub table: Option<Box<[Rgba; 256]>>,
    pub ansi: [Rgba; 16],
    pub fg: Rgba,
    pub bg: Rgba,
    pub cursor: Rgba,
}
impl Default for Palette {
    fn default() -> Self {
        Palette {
            table: None,
            ansi: [
                rgb(0x1d, 0x1f, 0x21), rgb(0xcc, 0x66, 0x66), rgb(0xb5, 0xbd, 0x68), rgb(0xf0, 0xc6, 0x74),
                rgb(0x81, 0xa2, 0xbe), rgb(0xb2, 0x94, 0xbb), rgb(0x8a, 0xbe, 0xb7), rgb(0xc5, 0xc8, 0xc6),
                rgb(0x96, 0x98, 0x96), rgb(0xde, 0x93, 0x5f), rgb(0xa3, 0xbe, 0x8c), rgb(0xff, 0xe0, 0x8a),
                rgb(0x9c, 0xc2, 0xe8), rgb(0xd1, 0xb3, 0xdc), rgb(0xa8, 0xdc, 0xd5), rgb(0xff, 0xff, 0xff),
            ],
            fg: rgb(0xc5, 0xc8, 0xc6),
            bg: rgb(0x1d, 0x1f, 0x21),
            cursor: rgb(0xc5, 0xc8, 0xc6),
        }
    }
}
impl Palette {
    /// Load Termux's `int[259]` ARGB palette (256 indexed + fg, bg, cursor).
    pub fn set_from_argb(&mut self, argb: &[i32]) {
        let conv = |c: i32| -> Rgba { let c = c as u32; ((c >> 16) & 0xFF) | (c & 0xFF00) | ((c & 0xFF) << 16) | 0xFF00_0000 };
        if argb.len() >= 256 {
            let mut t = Box::new([0u32; 256]);
            for i in 0..256 {
                t[i] = conv(argb[i]);
            }
            self.table = Some(t);
        }
        if argb.len() >= 259 {
            self.fg = conv(argb[256]);
            self.bg = conv(argb[257]);
            self.cursor = conv(argb[258]);
        }
    }
    pub fn indexed(&self, i: u8) -> Rgba {
        if let Some(t) = &self.table {
            return t[i as usize];
        }
        match i {
            0..=15 => self.ansi[i as usize],
            16..=231 => {
                let n = i - 16;
                let c = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
                rgb(c(n / 36), c((n / 6) % 6), c(n % 6))
            }
            _ => {
                let v = 8 + 10 * (i - 232);
                rgb(v, v, v)
            }
        }
    }
    pub fn resolve(&self, c: Color, default: Rgba) -> Rgba {
        match c.0 >> 24 {
            1 => self.indexed(c.0 as u8),
            2 => rgb((c.0 >> 16) as u8, (c.0 >> 8) as u8, c.0 as u8),
            _ => default,
        }
    }
}

fn blend(a: Rgba, b: Rgba, t: u32) -> Rgba {
    // t in 0..=255: result = a*(255-t) + b*t
    let mix = |sa: u32, sb: u32| ((sa * (255 - t) + sb * t) / 255) as u8;
    rgb(
        mix(a & 0xFF, b & 0xFF),
        mix((a >> 8) & 0xFF, (b >> 8) & 0xFF),
        mix((a >> 16) & 0xFF, (b >> 16) & 0xFF),
    )
}

// ---- fonts + atlas -------------------------------------------------------------------------

/// Draws colour glyphs (emoji) that the monochrome rasterizer cannot: the host renders `text` into a `w` x `h` box
/// and returns premultiplied RGBA bytes (`w * h * 4`), or None when it cannot.
pub trait ColorRaster: Send + Sync {
    fn raster(&self, text: &str, w: u32, h: u32) -> Option<Vec<u8>>;
}

pub struct FontSet {
    /// host colour-glyph renderer (Android: the platform's Canvas, which reads the colour emoji font)
    pub color: Option<std::sync::Arc<dyn ColorRaster>>,
    pub regular: Font,
    pub bold: Option<Font>,
    pub px: f32,
    pub cell_w: u32,
    pub cell_h: u32,
    pub ascent: i32,
    /// fractional cell width used by GPU backends
    pub cell_wf: f32,
    /// y offset (px) of the grid's first row from the top of the surface
    pub origin_y: f32,
    /// lazily loaded fallback fonts, tried in order for characters the primary font lacks
    pub fallbacks: Vec<std::sync::Arc<Fallback>>,
    /// Load fallback fonts on a background thread instead of on the first glyph that needs them. Parsing a big CJK
    /// font takes seconds on a phone (measured: one frame took 3 s), and the render thread must never stall for it.
    pub async_fallbacks: bool,
    loader_started: std::sync::atomic::AtomicBool,
    /// bumped every time a fallback finishes loading
    epoch: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// set when a glyph was resolved while some fallback was still loading (the result may change later)
    provisional: std::sync::atomic::AtomicBool,
    /// called (from the loader thread) each time a fallback finishes loading, so the host can schedule a redraw
    on_loaded: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
}

pub struct Fallback {
    pub path: String,
    pub collection_index: u32,
    font: std::sync::OnceLock<Option<Font>>,
}

impl Fallback {
    /// address of the loaded font (diagnostics only)
    pub fn loaded_ptr(&self) -> Option<usize> {
        self.font.get().and_then(|o| o.as_ref()).map(|f| f as *const Font as usize)
    }
    /// Non-blocking: the font if it has finished loading (successfully).
    fn loaded(&self) -> Option<&Font> {
        self.font.get().and_then(|o| o.as_ref())
    }
    fn is_done(&self) -> bool {
        self.font.get().is_some()
    }
    fn get(&self) -> Option<&Font> {
        self.font
            .get_or_init(|| {
                let data = std::fs::read(&self.path).ok()?;
                Font::from_bytes(data, FontSettings { collection_index: self.collection_index, ..FontSettings::default() }).ok()
            })
            .as_ref()
    }
}

impl FontSet {
    pub fn new(regular: &[u8], bold: Option<&[u8]>, px: f32) -> Result<FontSet, &'static str> {
        let regular = Font::from_bytes(regular, FontSettings::default())?;
        let bold = match bold {
            Some(b) => Some(Font::from_bytes(b, FontSettings::default())?),
            None => None,
        };
        let lm = regular.horizontal_line_metrics(px).ok_or("no line metrics")?;
        let adv = regular.metrics('M', px).advance_width;
        Ok(FontSet {
            cell_wf: adv.round().max(1.0),
            origin_y: 0.0,
            color: None,
            fallbacks: Vec::new(),
            async_fallbacks: false,
            loader_started: std::sync::atomic::AtomicBool::new(false),
            epoch: std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            provisional: std::sync::atomic::AtomicBool::new(false),
            on_loaded: None,
            cell_w: adv.round().max(1.0) as u32,
            cell_h: (lm.ascent - lm.descent + lm.line_gap).ceil().max(1.0) as u32,
            ascent: lm.ascent.round() as i32,
            regular,
            bold,
            px,
        })
    }
    /// Override layout metrics so the GPU grid matches an external layout engine exactly.
    pub fn with_metrics(mut self, cell_wf: f32, cell_h: u32, baseline_from_top: i32, origin_y: f32) -> FontSet {
        self.cell_wf = cell_wf;
        self.cell_w = cell_wf.round().max(1.0) as u32;
        self.cell_h = cell_h.max(1);
        self.ascent = baseline_from_top;
        self.origin_y = origin_y;
        self
    }
    pub fn with_color_raster(mut self, c: std::sync::Arc<dyn ColorRaster>) -> FontSet {
        self.color = Some(c);
        self
    }
    pub fn add_fallback(&mut self, path: &str, collection_index: u32) {
        self.fallbacks.push(std::sync::Arc::new(Fallback { path: path.to_string(), collection_index, font: std::sync::OnceLock::new() }));
    }

    /// Append the fonts found on this system (Android/Linux/Windows) as fallbacks. Nothing is read until a glyph is missing.
    pub fn with_system_fallbacks(mut self) -> FontSet {
        let candidates: [(&str, u32); 17] = [
            ("/system/fonts/Roboto-Regular.ttf", 0),
            ("/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf", 0),
            ("/system/fonts/NotoSansSymbols-Regular-Subsetted2.ttf", 0),
            // TrueType (glyf) CJK first: fontdue renders those correctly; the CFF-based Noto CJK is the last resort
            ("/system/fonts/SECCJK-Regular.ttc", 0),
            ("/system/fonts/SamsungKorean-Regular.ttf", 0),
            ("/system/fonts/SECCJK-Regular-Extra.ttf", 0),
            ("/system/fonts/NotoSansCJK-Regular.ttc", 0),
            ("/system/fonts/NotoSansThai-Regular.ttf", 0),
            ("/system/fonts/NotoSansDevanagari-VF.ttf", 0),
            ("/system/fonts/NotoNaskhArabic-Regular.ttf", 0),
            ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", 0),
            ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 0),
            ("C:/Windows/Fonts/seguisym.ttf", 0),
            ("C:/Windows/Fonts/msgothic.ttc", 0),
            ("C:/Windows/Fonts/segoeui.ttf", 0),
            ("C:/Windows/Fonts/malgun.ttf", 0),
            ("C:/Windows/Fonts/arial.ttf", 0),
        ];
        for (path, idx) in candidates {
            if std::path::Path::new(path).exists() {
                self.add_fallback(path, idx);
            }
        }
        self
    }

    /// Reuse the fallback fonts of `other` (already loaded or still loading). A new `FontSet` made for another pixel
    /// size (pinch zoom) must not parse every system font again: the fonts do not depend on the size.
    pub fn inherit_fallbacks(&mut self, other: &FontSet) {
        self.fallbacks = other.fallbacks.clone();
        self.color = other.color.clone();
        self.async_fallbacks = other.async_fallbacks;
        self.on_loaded = other.on_loaded.clone();
        self.epoch = other.epoch.clone();
        self.loader_started.store(other.loader_started.load(std::sync::atomic::Ordering::Acquire), std::sync::atomic::Ordering::Release);
    }

    /// Load fallbacks on a background thread (see `async_fallbacks`).
    pub fn with_async_fallbacks(mut self) -> FontSet {
        self.async_fallbacks = true;
        self
    }

    /// Register a callback run each time a fallback finishes loading (use it to request a redraw).
    pub fn with_loader_callback(mut self, cb: std::sync::Arc<dyn Fn() + Send + Sync>) -> FontSet {
        self.on_loaded = Some(cb);
        self
    }

    /// Number of fallbacks that have finished loading (changes whenever glyph choices may change).
    pub fn epoch(&self) -> u32 {
        self.epoch.load(std::sync::atomic::Ordering::Acquire)
    }

    /// True once every fallback has finished loading (or failed to).
    pub fn fallbacks_ready(&self) -> bool {
        self.fallbacks.iter().all(|f| f.is_done())
    }

    /// Block until all fallbacks are loaded (tests and tools; the renderer never calls this).
    pub fn wait_for_fallbacks(&self) {
        self.start_loader();
        while !self.fallbacks_ready() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn start_loader(&self) {
        if self.loader_started.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let fbs = self.fallbacks.clone();
        let epoch = self.epoch.clone();
        let cb = self.on_loaded.clone();
        let _ = std::thread::Builder::new().name("font-loader".into()).spawn(move || {
            // parsing big fonts is pure background work: let the PTY reader, the render thread and the UI win the CPU
            #[cfg(unix)]
            unsafe {
                libc::setpriority(libc::PRIO_PROCESS, 0, 19);
            }
            for fb in fbs {
                let _ = fb.get();
                epoch.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                if let Some(cb) = &cb {
                    cb();
                }
            }
        });
    }

    /// Was any glyph resolved while fallbacks were still loading since the last call? (clears the flag)
    pub fn take_provisional(&self) -> bool {
        self.provisional.swap(false, std::sync::atomic::Ordering::AcqRel)
    }

    /// The font that will draw `ch`: primary (or bold) if it has the glyph, else the first fallback that does.
    /// With `async_fallbacks`, fallbacks that are still loading are skipped (and the result is flagged provisional).
    pub fn font_for(&self, ch: char, bold: bool) -> &Font {
        let primary = if bold { self.bold.as_ref().unwrap_or(&self.regular) } else { &self.regular };
        if ch.is_ascii() || primary.lookup_glyph_index(ch) != 0 {
            return primary;
        }
        for fb in &self.fallbacks {
            let font = if self.async_fallbacks {
                match fb.loaded() {
                    Some(f) => Some(f),
                    None => {
                        if !fb.is_done() {
                            self.start_loader();
                            self.provisional.store(true, std::sync::atomic::Ordering::Release);
                        }
                        None
                    }
                }
            } else {
                fb.get()
            };
            if let Some(f) = font {
                if f.lookup_glyph_index(ch) != 0 {
                    return f;
                }
            }
        }
        primary
    }

    pub fn from_files(regular: &str, bold: Option<&str>, px: f32) -> Result<FontSet, String> {
        let r = std::fs::read(regular).map_err(|e| format!("{regular}: {e}"))?;
        let b = bold.and_then(|p| std::fs::read(p).ok());
        FontSet::new(&r, b.as_deref(), px).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Glyph {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// pixel offset of the bitmap's top-left from the cell's top-left
    pub ox: i16,
    pub oy: i16,
}

/// Side of the (square) colour glyph atlas in pixels.
pub const COLOR_ATLAS: u32 = 1024;

/// Does this cluster want the colour emoji font? Wide cells with a pictographic base, anything with VS16 (U+FE0F),
/// regional-indicator pairs and keycaps. Text-presentation symbols stay monochrome.
pub fn wants_color(text: &str, wide: bool) -> bool {
    let mut it = text.chars();
    let Some(first) = it.next() else { return false };
    if text.contains('\u{FE0F}') {
        return (first as u32) >= 0x23 && first != '\u{FE0E}';
    }
    let f = first as u32;
    if (0x1F1E6..=0x1F1FF).contains(&f) {
        return true;
    }
    wide && ((0x1F000..=0x1FAFF).contains(&f) || (0x2190..=0x2BFF).contains(&f) || (0x231A..=0x23FF).contains(&f))
}

pub struct Atlas {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>, // R8 coverage
    /// colour glyphs (RGBA premultiplied, `COLOR_ATLAS` wide); empty until the first colour glyph is drawn
    pub cdata: Vec<u8>,
    cmap: HashMap<String, Glyph>,
    /// rows of `cdata` written since the last `take_color_dirty` (half-open); lets the GPU upload only that band
    cdirty: std::cell::Cell<Option<(u32, u32)>>,
    cshelf_y: u32,
    cshelf_h: u32,
    ccur_x: u32,
    map: HashMap<(char, u8), Glyph, termux_core::cell::FastBuild>,
    /// ASCII glyphs by (style variant, char): the hot path, no hashing
    ascii: Vec<Option<Glyph>>,
    shelf_y: u32,
    shelf_h: u32,
    cur_x: u32,
    /// bumped when the atlas is reset; consumers must rebuild all instances
    pub generation: u32,
    /// bytes of `data` changed since last `take_dirty`
    pub dirty: bool,
    pub misses: u64,
    /// some cached glyphs were chosen while fallbacks were still loading
    provisional: bool,
    fonts_epoch: u32,
}

impl Atlas {
    pub fn new(size: u32) -> Atlas {
        Atlas { w: size, h: size, data: vec![0; (size * size) as usize], cdata: Vec::new(), cmap: HashMap::new(), cdirty: std::cell::Cell::new(None), cshelf_y: 0, cshelf_h: 0, ccur_x: 0, map: HashMap::default(), ascii: vec![None; 4 * 128], shelf_y: 0, shelf_h: 0, cur_x: 0, generation: 0, dirty: true, misses: 0, provisional: false, fonts_epoch: 0 }
    }
    fn reset(&mut self) {
        self.data.fill(0);
        self.map.clear();
        self.ascii.fill(None);
        self.cmap.clear();
        self.cdata.clear();
        self.cdirty.set(None);
        self.cshelf_y = 0;
        self.cshelf_h = 0;
        self.ccur_x = 0;
        self.shelf_y = 0;
        self.shelf_h = 0;
        self.cur_x = 0;
        self.generation += 1;
        self.dirty = true;
    }
    /// Drop glyphs that were picked before all fallback fonts were available, once more fonts have loaded.
    /// Returns true if the atlas was reset (consumers rebuild every instance, via `generation`).
    pub fn refresh_for_fonts(&mut self, fonts: &FontSet) -> bool {
        let epoch = fonts.epoch();
        if self.provisional && epoch != self.fonts_epoch {
            self.fonts_epoch = epoch;
            self.provisional = false;
            self.reset();
            return true;
        }
        self.fonts_epoch = epoch;
        false
    }

    pub fn len(&self) -> usize {
        self.map.len() + self.cmap.len() + self.ascii.iter().filter(|g| g.is_some()).count()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Rows (half-open) of `cdata` that changed since the last call; None when nothing did.
    pub fn take_color_dirty(&self) -> Option<(u32, u32)> {
        self.cdirty.take()
    }
    /// number of colour glyphs cached (changes when the colour texture needs a new upload)
    pub fn color_len(&self) -> usize {
        self.cmap.len()
    }

    /// Colour glyph for `text` in a box of `w` x `h` px (cached). None when the host cannot draw it.
    pub fn color_glyph(&mut self, fonts: &FontSet, text: &str, w: u32, h: u32) -> Option<Glyph> {
        if let Some(g) = self.cmap.get(text) {
            return if g.w == 0 { None } else { Some(*g) };
        }
        self.misses += 1;
        let raster = fonts.color.as_ref()?;
        let bm = match raster.raster(text, w, h) {
            Some(b) if b.len() == (w * h * 4) as usize => b,
            _ => {
                self.cmap.insert(text.to_string(), Glyph::default());
                return None;
            }
        };
        if self.cdata.is_empty() {
            self.cdata = vec![0; (COLOR_ATLAS * COLOR_ATLAS * 4) as usize];
        }
        if self.ccur_x + w + 1 > COLOR_ATLAS {
            self.cshelf_y += self.cshelf_h + 1;
            self.cshelf_h = 0;
            self.ccur_x = 0;
        }
        if self.cshelf_y + h + 1 > COLOR_ATLAS {
            self.reset(); // every consumer rebuilds its instances (generation changed)
            self.cdata = vec![0; (COLOR_ATLAS * COLOR_ATLAS * 4) as usize];
        }
        let (x, y) = (self.ccur_x, self.cshelf_y);
        for row in 0..h {
            let dst = (((y + row) * COLOR_ATLAS + x) * 4) as usize;
            let src = (row * w * 4) as usize;
            self.cdata[dst..dst + (w * 4) as usize].copy_from_slice(&bm[src..src + (w * 4) as usize]);
        }
        self.ccur_x += w + 1;
        self.cshelf_h = self.cshelf_h.max(h);
        self.dirty = true;
        let band = self.cdirty.get().map_or((y, y + h), |(a, b)| (a.min(y), b.max(y + h)));
        self.cdirty.set(Some(band));
        let g = Glyph { x: x as u16, y: y as u16, w: w as u16, h: h as u16, ox: 0, oy: 0 };
        self.cmap.insert(text.to_string(), g);
        Some(g)
    }

    /// Shelf-pack a `gw` x `gh` bitmap; returns its top-left. Resets the atlas (bumping `generation`) when full.
    fn place(&mut self, bitmap: &[u8], gw: u32, gh: u32) -> (u32, u32) {
        if self.cur_x + gw + 1 > self.w {
            self.shelf_y += self.shelf_h + 1;
            self.shelf_h = 0;
            self.cur_x = 0;
        }
        if self.shelf_y + gh + 1 > self.h {
            self.reset();
        }
        let (x, y) = (self.cur_x, self.shelf_y);
        for row in 0..gh {
            let dst = ((y + row) * self.w + x) as usize;
            self.data[dst..dst + gw as usize].copy_from_slice(&bitmap[(row * gw) as usize..((row + 1) * gw) as usize]);
        }
        self.cur_x += gw + 1;
        self.shelf_h = self.shelf_h.max(gh);
        self.dirty = true;
        (x, y)
    }

    #[inline]
    pub fn glyph(&mut self, fonts: &FontSet, ch: char, bold: bool, italic: bool) -> Glyph {
        let variant = bold as u8 | (italic as u8) << 1;
        if (ch as u32) < 128 {
            let slot = (variant as usize) << 7 | ch as usize;
            if let Some(g) = self.ascii[slot] {
                return g;
            }
            let g = self.glyph_slow(fonts, ch, bold, italic);
            // `glyph_slow` may have reset the atlas (clearing the table): only cache if still valid
            self.ascii[slot] = Some(g);
            return g;
        }
        self.glyph_slow(fonts, ch, bold, italic)
    }

    fn glyph_slow(&mut self, fonts: &FontSet, ch: char, bold: bool, italic: bool) -> Glyph {
        let key = (ch, bold as u8 | (italic as u8) << 1);
        if let Some(g) = self.map.get(&key) {
            return *g;
        }
        self.misses += 1;
        let mut g = Glyph::default();
        // box drawing / blocks / powerline: exact cell-size procedural bitmaps (no seams between cells)
        let (cw, chh) = (fonts.cell_wf.ceil() as usize, fonts.cell_h as usize);
        if let Some(bm) = boxdraw::render(ch, cw, chh) {
            let (x, y) = self.place(&bm, cw as u32, chh as u32);
            g = Glyph { x: x as u16, y: y as u16, w: cw as u16, h: chh as u16, ox: 0, oy: 0 };
            self.map.insert(key, g);
            return g;
        }
        let font = fonts.font_for(ch, bold);
        if fonts.take_provisional() {
            self.provisional = true;
        }
        let (m, mut bitmap) = font.rasterize(ch, fonts.px);
        let (mut gw, gh) = (m.width as u32, m.height as u32);
        let mut extra_left = 0i32;
        // synthetic styles when the style has no real font: bold thickens the strokes, italic shears the glyph
        if gw > 0 && gh > 0 && bold && fonts.bold.is_none() {
            let (nb, nw) = embolden(&bitmap, gw as usize, gh as usize, ((fonts.px / 14.0).round() as usize).max(1));
            bitmap = nb;
            gw = nw as u32;
        }
        if gw > 0 && gh > 0 && italic {
            let (nb, nw, left) = shear(&bitmap, gw as usize, gh as usize, 0.22);
            bitmap = nb;
            gw = nw as u32;
            extra_left = left;
        }
        if gw > 0 && gh > 0 {
            let (x, y) = self.place(&bitmap, gw, gh);
            let mut ox = m.xmin + extra_left;
            // double-width characters: centre the glyph in the two cells when it is narrower
            if termux_core::cell::char_width(ch) == 2 {
                let extra = (2.0 * fonts.cell_wf - m.advance_width) / 2.0;
                if extra > 0.0 {
                    ox += extra.round() as i32;
                }
            }
            g = Glyph { x: x as u16, y: y as u16, w: gw as u16, h: gh as u16, ox: ox as i16, oy: (fonts.ascent - (m.ymin + m.height as i32)) as i16 };
        }
        self.map.insert(key, g);
        g
    }
}

/// Horizontal dilation by `amount` px (synthetic bold). Returns (bitmap, new width).
fn embolden(src: &[u8], w: usize, h: usize, amount: usize) -> (Vec<u8>, usize) {
    let nw = w + amount;
    let mut out = vec![0u8; nw * h];
    for y in 0..h {
        for x in 0..w {
            let v = src[y * w + x];
            if v == 0 {
                continue;
            }
            for d in 0..=amount {
                let o = &mut out[y * nw + x + d];
                *o = (*o).max(v);
            }
        }
    }
    (out, nw)
}

/// Shear the glyph to the right towards the top (synthetic italic). Returns (bitmap, new width, left bearing shift).
fn shear(src: &[u8], w: usize, h: usize, slant: f32) -> (Vec<u8>, usize, i32) {
    let max_shift = ((h as f32) * slant).ceil() as usize;
    let nw = w + max_shift;
    let mut out = vec![0u8; nw * h];
    for y in 0..h {
        // rows near the top move right; the baseline region stays put
        let shift = (((h - 1 - y) as f32) * slant * 0.5).round() as usize;
        let shift = shift.min(max_shift);
        for x in 0..w {
            out[y * nw + x + shift] = src[y * w + x];
        }
    }
    (out, nw, -((max_shift / 2) as i32))
}

// ---- instances -----------------------------------------------------------------------------

pub mod iflags {
    pub const UNDERLINE: u32 = 1;
    pub const STRIKE: u32 = 2;
    pub const WIDE: u32 = 4;
    pub const DBL_UNDERLINE: u32 = 8;
    pub const CURSOR: u32 = 16;
    pub const SELECTED: u32 = 32;
    pub const CURSOR_UNDERLINE: u32 = 64;
    pub const CURSOR_BAR: u32 = 128;
    /// right half of a double-width character: covered by the head instance, must not be drawn by GPU backends
    pub const TAIL: u32 = 256;
    /// the glyph rect points into the colour atlas (RGBA, premultiplied) instead of the coverage atlas
    pub const COLOR: u32 = 512;
}

/// One per cell (28 bytes). The GL backend uploads this array as-is for dirty rows.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    pub col: u16,
    pub row: u16,
    pub gx: u16,
    pub gy: u16,
    pub gw: u16,
    pub gh: u16,
    pub ox: i16,
    pub oy: i16,
    pub fg: Rgba,
    pub bg: Rgba,
    pub flags: u32,
}
const _: () = assert!(core::mem::size_of::<Instance>() == 28);

pub struct InstanceBuffer {
    pub cols: usize,
    pub rows: usize,
    pub instances: Vec<Instance>,
    atlas_gen: u32,
    last_cursor_row: Option<usize>,
    last_selection: Option<(i32, i32, i32, i32)>,
    last_top: i32,
    last_palette_gen: u32,
    last_cursor_on: bool,
    /// rows rebuilt by the last `update` (what the GPU needs to re-upload)
    pub updated_rows: Vec<usize>,
}

impl Default for InstanceBuffer {
    fn default() -> Self {
        InstanceBuffer { cols: 0, rows: 0, instances: Vec::new(), atlas_gen: u32::MAX, last_cursor_row: None, last_selection: None, last_top: 0, last_palette_gen: u32::MAX, last_cursor_on: true, updated_rows: Vec::new() }
    }
}

pub struct RenderCtx<'a> {
    pub fonts: &'a FontSet,
    pub atlas: &'a mut Atlas,
    pub palette: &'a Palette,
    pub cursor_blink_on: bool,
}

impl InstanceBuffer {
    /// Rebuild only rows that changed in `st` (plus cursor rows / all after atlas reset or resize).
    pub fn update(&mut self, st: &Staging, cx: &mut RenderCtx) {
        self.updated_rows.clear();
        cx.atlas.refresh_for_fonts(cx.fonts);
        let mut full = false;
        if self.cols != st.cols || self.rows != st.rows {
            self.cols = st.cols;
            self.rows = st.rows;
            self.instances.clear();
            self.instances.resize(st.cols * st.rows, Instance::default());
            full = true;
        }
        if self.atlas_gen != cx.atlas.generation || self.last_palette_gen != st.palette_gen {
            full = true;
        }
        let cursor_row = if st.top_row == 0 && st.modes & mode::CURSOR_VISIBLE != 0 && st.cursor.row < st.rows { Some(st.cursor.row) } else { None };
        let mut want = vec![false; st.rows];
        if full {
            want.fill(true);
        } else {
            for &r in &st.dirty_rows {
                want[r] = true;
            }
            if let Some(r) = cursor_row {
                want[r] = true;
            }
            if let Some(r) = self.last_cursor_row {
                if r < st.rows {
                    want[r] = true;
                }
            }
            // rows touched by the old or new selection (external rows -> viewport rows)
            for sel in [self.last_selection, st.selection].into_iter().flatten() {
                for y in sel.1.min(sel.3)..=sel.1.max(sel.3) {
                    let vr = y - st.top_row;
                    if vr >= 0 && (vr as usize) < st.rows {
                        want[vr as usize] = true;
                    }
                }
            }
            if self.last_selection != st.selection || self.last_top != st.top_row {
                // a scroll or selection change can alter any row's highlight
                if self.last_top != st.top_row {
                    want.fill(true);
                }
            }
        }
        #[allow(clippy::needless_range_loop)]
        for r in 0..st.rows {
            if want[r] {
                self.build_row(st, r, cursor_row, cx);
                self.updated_rows.push(r);
            }
        }
        self.atlas_gen = cx.atlas.generation;
        self.last_cursor_row = cursor_row;
        self.last_selection = st.selection;
        self.last_top = st.top_row;
        self.last_palette_gen = st.palette_gen;
        self.last_cursor_on = cx.cursor_blink_on;
    }

    fn build_row(&mut self, st: &Staging, r: usize, cursor_row: Option<usize>, cx: &mut RenderCtx) {
        let cols = st.cols;
        let row_cells = &st.cells[r * cols..(r + 1) * cols];
        let mut last_style: (u16, Style) = (0, st.styles.first().copied().unwrap_or_default());
        for c in 0..cols {
            let cell = row_cells[c];
            if cell.style != last_style.0 {
                last_style = (cell.style, st.styles.get(cell.style as usize).copied().unwrap_or_default());
            }
            let style = last_style.1;
            let is_cursor = cursor_row == Some(r) && st.cursor.col == c && cx.cursor_blink_on;
            let selected = match st.selection {
                Some((x1, y1, x2, y2)) => {
                    let (x1, y1, x2, y2) = if (y1, x1) <= (y2, x2) { (x1, y1, x2, y2) } else { (x2, y2, x1, y1) };
                    let y = r as i32 + st.top_row;
                    y >= y1 && y <= y2 && {
                        let a = if y == y1 { x1 } else { 0 };
                        let b = if y == y2 { x2 } else { cols as i32 };
                        (c as i32) >= a && (c as i32) <= b
                    }
                }
                None => false,
            };
            let mut inst = make_instance(st, cell, style, r, c, is_cursor, cx);
            if selected {
                std::mem::swap(&mut inst.fg, &mut inst.bg);
                inst.flags |= iflags::SELECTED;
            }
            self.instances[r * cols + c] = inst;
        }
    }
}

fn make_instance(st: &Staging, cell: Cell, style: Style, row: usize, col: usize, is_cursor: bool, cx: &mut RenderCtx) -> Instance {
    let p = cx.palette;
    let mut fg = p.resolve(style.fg, p.fg);
    let mut bg = p.resolve(style.bg, p.bg);
    if style.attrs & attr::INVERSE != 0 {
        std::mem::swap(&mut fg, &mut bg);
    }
    if style.attrs & attr::DIM != 0 {
        fg = blend(fg, bg, 110);
    }
    if style.attrs & attr::HIDDEN != 0 {
        fg = bg;
    }
    let mut fl = 0;
    if style.attrs & attr::UNDERLINE != 0 || style.link != 0 {
        fl |= iflags::UNDERLINE; // hyperlinks are underlined so they are discoverable
    }
    if style.attrs & (attr::DBL_UNDERLINE | attr::CURLY_UNDERLINE) != 0 {
        fl |= iflags::DBL_UNDERLINE;
    }
    if style.attrs & attr::STRIKE != 0 {
        fl |= iflags::STRIKE;
    }
    if cell.flags & flags::WIDE != 0 {
        fl |= iflags::WIDE;
    }
    if is_cursor {
        // DECSCUSR: 3/4 underline, 5/6 bar, otherwise block (uses the palette's cursor colour)
        match st.cursor_style {
            3 | 4 => fl |= iflags::CURSOR | iflags::CURSOR_UNDERLINE,
            5 | 6 => fl |= iflags::CURSOR | iflags::CURSOR_BAR,
            _ => {
                let text = bg;
                bg = p.cursor;
                fg = text;
                fl |= iflags::CURSOR;
            }
        }
    }
    let mut inst = Instance { col: col as u16, row: row as u16, fg, bg, flags: fl, ..Default::default() };
    if cell.flags & flags::WIDE_TAIL != 0 {
        inst.flags |= iflags::TAIL;
        return inst; // covered by the wide head's quad (span 2); GPU backends skip it
    }
    // colour emoji: the host draws the whole cluster into the cell box (2 cells when wide)
    if cx.fonts.color.is_some() && cell.content != 0 {
        let wide = cell.flags & flags::WIDE != 0;
        let mut buf = [0u8; 4];
        let text: Option<&str> = if cell.content & GRAPHEME_BIT != 0 {
            st.graphemes.get((cell.content & !GRAPHEME_BIT) as usize).map(|s| s.as_str())
        } else if cell.content >= 0x203C {
            char::from_u32(cell.content).map(|c| &*c.encode_utf8(&mut buf))
        } else {
            None
        };
        if let Some(t) = text {
            if wants_color(t, wide) {
                let w = (cx.fonts.cell_wf.ceil() as u32) * if wide { 2 } else { 1 };
                if let Some(g) = cx.atlas.color_glyph(cx.fonts, t, w, cx.fonts.cell_h) {
                    inst.gx = g.x;
                    inst.gy = g.y;
                    inst.gw = g.w;
                    inst.gh = g.h;
                    inst.flags |= iflags::COLOR;
                    return inst;
                }
            }
        }
    }
    let ch = if cell.content == 0 {
        None
    } else if cell.content & GRAPHEME_BIT != 0 {
        // render the base character; combining marks need shaping (not yet)
        st.graphemes.get((cell.content & !GRAPHEME_BIT) as usize).and_then(|s| s.chars().next())
    } else {
        char::from_u32(cell.content)
    };
    if let Some(ch) = ch {
        if ch != ' ' {
            let g = cx.atlas.glyph(cx.fonts, ch, style.attrs & attr::BOLD != 0, style.attrs & attr::ITALIC != 0);
            inst.gx = g.x;
            inst.gy = g.y;
            inst.gw = g.w;
            inst.gh = g.h;
            inst.ox = g.ox;
            inst.oy = g.oy;
        }
    }
    inst
}

// ---- CPU reference rasterizer --------------------------------------------------------------

/// Draw instances into an RGBA8 image (width = cols*cell_w, height = rows*cell_h).
pub fn rasterize_cpu(buf: &InstanceBuffer, atlas: &Atlas, fonts: &FontSet, out: &mut Vec<u8>) -> (u32, u32) {
    rasterize_cpu_with_images(buf, atlas, fonts, &[], 0, out)
}

/// Like `rasterize_cpu`, plus image placements: z < 0 images go under the text (default-background cells become
/// transparent so they show through), z >= 0 images on top. `default_bg` is the palette background.
pub fn rasterize_cpu_with_images(buf: &InstanceBuffer, atlas: &Atlas, fonts: &FontSet, placements: &[termux_core::screen::PlacementView], default_bg: Rgba, out: &mut Vec<u8>) -> (u32, u32) {
    let (cw, ch) = (fonts.cell_w as i32, fonts.cell_h as i32);
    let (w, h) = (buf.cols as i32 * cw, buf.rows as i32 * ch);
    out.resize((w * h * 4) as usize, 0);
    let quads = images::image_quads(placements, cw as f32, ch as f32, 0.0);
    let below = images::has_below_text(&quads);
    if below {
        for px in out.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&default_bg.to_le_bytes());
        }
        images::composite_cpu(out, w, h, &quads, true);
    }
    let put = |out: &mut Vec<u8>, x: i32, y: i32, c: Rgba| {
        if x >= 0 && y >= 0 && x < w && y < h {
            let i = ((y * w + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&c.to_le_bytes());
        }
    };
    // pass 1: backgrounds (wide head paints 2 cells)
    for ins in &buf.instances {
        if below && ins.bg == default_bg {
            continue; // let the image underneath show through
        }
        let (x0, y0) = (ins.col as i32 * cw, ins.row as i32 * ch);
        let span = if ins.flags & iflags::WIDE != 0 { 2 } else { 1 };
        for y in 0..ch {
            for x in 0..cw * span {
                put(out, x0 + x, y0 + y, ins.bg);
            }
        }
    }
    // pass 2: glyphs + decorations
    for ins in &buf.instances {
        let (x0, y0) = (ins.col as i32 * cw, ins.row as i32 * ch);
        if ins.flags & iflags::COLOR != 0 {
            for gy in 0..ins.gh as i32 {
                for gx in 0..ins.gw as i32 {
                    let si = ((((ins.gy as i32 + gy) as u32) * COLOR_ATLAS + (ins.gx as i32 + gx) as u32) * 4) as usize;
                    let (sr, sg, sb, sa) = (atlas.cdata[si] as u32, atlas.cdata[si + 1] as u32, atlas.cdata[si + 2] as u32, atlas.cdata[si + 3] as u32);
                    if sa == 0 {
                        continue;
                    }
                    let (px, py) = (x0 + gx, y0 + gy);
                    if px < 0 || py < 0 || px >= w || py >= h {
                        continue;
                    }
                    let i = ((py * w + px) * 4) as usize;
                    let inv = 255 - sa;
                    out[i] = (sr + out[i] as u32 * inv / 255).min(255) as u8;
                    out[i + 1] = (sg + out[i + 1] as u32 * inv / 255).min(255) as u8;
                    out[i + 2] = (sb + out[i + 2] as u32 * inv / 255).min(255) as u8;
                    out[i + 3] = 255;
                }
            }
        }
        // coverage glyph (colour glyphs were composited above)
        for gy in 0..if ins.flags & iflags::COLOR != 0 { 0 } else { ins.gh as i32 } {
            for gx in 0..ins.gw as i32 {
                let a = atlas.data[((ins.gy as i32 + gy) as u32 * atlas.w + (ins.gx as i32 + gx) as u32) as usize] as u32;
                if a == 0 {
                    continue;
                }
                let (px, py) = (x0 + ins.ox as i32 + gx, y0 + ins.oy as i32 + gy);
                if px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let i = ((py * w + px) * 4) as usize;
                let dst = u32::from_le_bytes([out[i], out[i + 1], out[i + 2], out[i + 3]]);
                out[i..i + 4].copy_from_slice(&blend(dst, ins.fg, a).to_le_bytes());
            }
        }
        let span = if ins.flags & iflags::WIDE != 0 { 2 } else { 1 };
        if ins.flags & iflags::UNDERLINE != 0 {
            for x in 0..cw * span {
                put(out, x0 + x, y0 + ch - 2, ins.fg);
            }
        }
        if ins.flags & iflags::DBL_UNDERLINE != 0 {
            for x in 0..cw * span {
                put(out, x0 + x, y0 + ch - 2, ins.fg);
                put(out, x0 + x, y0 + ch - 4, ins.fg);
            }
        }
        if ins.flags & iflags::STRIKE != 0 {
            for x in 0..cw * span {
                put(out, x0 + x, y0 + ch / 2, ins.fg);
            }
        }
        if ins.flags & iflags::CURSOR_UNDERLINE != 0 {
            for y in ch - ch / 4..ch {
                for x in 0..cw {
                    put(out, x0 + x, y0 + y, ins.fg);
                }
            }
        }
        if ins.flags & iflags::CURSOR_BAR != 0 {
            for y in 0..ch {
                for x in 0..cw / 4 {
                    put(out, x0 + x, y0 + y, ins.fg);
                }
            }
        }
    }
    images::composite_cpu(out, w, h, &quads, false);
    (w as u32, h as u32)
}

/// First existing path from a list of common monospace fonts (desktop dev + Android).
pub fn find_system_font() -> Option<(String, Option<String>)> {
    let c: [(&str, Option<&str>); 4] = [
        ("C:/Windows/Fonts/consola.ttf", Some("C:/Windows/Fonts/consolab.ttf")),
        ("/system/fonts/DroidSansMono.ttf", None),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf", Some("/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf")),
        ("/System/Library/Fonts/Menlo.ttc", None),
    ];
    for (r, b) in c {
        if std::path::Path::new(r).exists() {
            return Some((r.to_string(), b.map(String::from)));
        }
    }
    None
}
