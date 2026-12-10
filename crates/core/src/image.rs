//! Image support for the terminal: decoders (base64, PNG, sixel) and the image/placement store shared by the
//! kitty graphics protocol and sixel. Everything here is bounded: every decoder takes a pixel budget and
//! returns `None`/`Err` instead of allocating past it, because the input is untrusted terminal output.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// A decoded image: tightly packed RGBA8, shared with the renderer through `Arc`.
#[derive(Debug)]
pub struct ImageData {
    pub id: u32,
    /// process-unique serial; the renderer keys its texture cache on this (new pixels => new serial)
    pub serial: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

static SERIAL: AtomicU64 = AtomicU64::new(1);

impl ImageData {
    pub fn new(id: u32, width: u32, height: u32, rgba: Vec<u8>) -> ImageData {
        debug_assert_eq!(rgba.len(), width as usize * height as usize * 4);
        ImageData { id, serial: SERIAL.fetch_add(1, Ordering::Relaxed), width, height, rgba }
    }
}

/// An image shown on the grid. `line` is an absolute line number (it scrolls with the text).
#[derive(Clone, Debug)]
pub struct Placement {
    pub image: Arc<ImageData>,
    pub placement_id: u32,
    pub line: i64,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
    /// source rectangle in image pixels (x, y, w, h)
    pub src: (u32, u32, u32, u32),
    /// size on screen in pixels (native size when the cell span was derived from the image, else cols*rows of cells)
    pub dst: (u32, u32),
    /// pixel offset inside the first cell
    pub x_off: u32,
    pub y_off: u32,
    pub z: i32,
    /// monotonically increasing creation order (stable draw order within a z level)
    pub seq: u64,
}

/// Limits for decoded image memory.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// maximum pixels in one image
    pub max_pixels: u64,
    /// maximum decoded bytes kept across all images
    pub max_total_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_pixels: 16 * 1024 * 1024, max_total_bytes: 256 * 1024 * 1024 }
    }
}

/// Decoded images by id with a total-size cap.
#[derive(Default)]
pub struct ImageStore {
    images: HashMap<u32, Arc<ImageData>>,
    order: Vec<u32>, // least recently stored/used first
    bytes: usize,
    pub limits: Limits,
    next_auto: u32,
}

impl ImageStore {
    pub fn get(&self, id: u32) -> Option<&Arc<ImageData>> {
        self.images.get(&id)
    }
    pub fn len(&self) -> usize {
        self.images.len()
    }
    pub fn is_empty(&self) -> bool {
        self.images.is_empty()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn ids(&self) -> Vec<u32> {
        self.order.clone()
    }
    pub fn touch(&mut self, id: u32) {
        if let Some(p) = self.order.iter().position(|&x| x == id) {
            self.order.remove(p);
            self.order.push(id);
        }
    }
    /// An unused id from the private range (clients choose ids below 2^31).
    pub fn alloc_id(&mut self) -> u32 {
        loop {
            self.next_auto = self.next_auto.wrapping_add(1) & 0x3FFF_FFFF;
            let id = 0x8000_0000 | self.next_auto;
            if !self.images.contains_key(&id) {
                return id;
            }
        }
    }
    /// Store (replacing any image with the same id). Evicts least-recently-used images that `in_use` does not
    /// protect until under the cap; returns false if the image alone exceeds the cap.
    pub fn insert(&mut self, img: ImageData, in_use: &dyn Fn(u32) -> bool) -> Option<Arc<ImageData>> {
        let size = img.rgba.len();
        if size > self.limits.max_total_bytes {
            return None;
        }
        self.remove(img.id);
        while self.bytes + size > self.limits.max_total_bytes {
            let victim = self.order.iter().copied().find(|&id| !in_use(id)).or_else(|| self.order.first().copied());
            {
                let v = victim?;
                self.remove(v)
            }
        }
        let id = img.id;
        let arc = Arc::new(img);
        self.bytes += size;
        self.images.insert(id, arc.clone());
        self.order.push(id);
        Some(arc)
    }
    pub fn remove(&mut self, id: u32) {
        if let Some(i) = self.images.remove(&id) {
            self.bytes -= i.rgba.len();
            self.order.retain(|&x| x != id);
        }
    }
    pub fn clear(&mut self) {
        self.images.clear();
        self.order.clear();
        self.bytes = 0;
    }
}

// ---- base64 -------------------------------------------------------------------------------------

/// Decode standard base64 (padding optional, ASCII whitespace ignored). `None` on any invalid byte.
pub fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut pad = 0;
    for &b in input {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        if pad > 0 {
            return None; // data after padding
        }
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// zlib-inflate with an output cap.
pub fn zlib_inflate(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, limit).ok()
}

// ---- PNG ----------------------------------------------------------------------------------------

#[derive(Debug, PartialEq, Eq)]
pub enum DecodeError {
    Malformed,
    Unsupported,
    TooLarge,
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Decode a PNG into RGBA8. Non-interlaced only; all colour types and bit depths.
pub fn png_decode(data: &[u8], max_pixels: u64) -> Result<(u32, u32, Vec<u8>), DecodeError> {
    use DecodeError::*;
    if data.len() < 8 || data[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err(Malformed);
    }
    let mut pos = 8;
    let (mut w, mut h, mut depth, mut ctype, mut interlace) = (0u32, 0u32, 0u8, 0u8, 0u8);
    let mut have_ihdr = false;
    let mut plte: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    while pos + 8 <= data.len() {
        let len = be32(&data[pos..]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body_start = pos + 8;
        let body_end = body_start.checked_add(len).ok_or(Malformed)?;
        if body_end + 4 > data.len() {
            return Err(Malformed);
        }
        let body = &data[body_start..body_end];
        match kind {
            b"IHDR" => {
                if len != 13 {
                    return Err(Malformed);
                }
                w = be32(body);
                h = be32(&body[4..]);
                depth = body[8];
                ctype = body[9];
                interlace = body[12];
                have_ihdr = true;
                if w == 0 || h == 0 || w as u64 * h as u64 > max_pixels {
                    return Err(TooLarge);
                }
            }
            b"PLTE" => {
                plte = body.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect();
            }
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => {
                if !have_ihdr {
                    return Err(Malformed);
                }
                if idat.len() + body.len() > 64 * 1024 * 1024 {
                    return Err(TooLarge);
                }
                idat.extend_from_slice(body);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = body_end + 4;
    }
    if !have_ihdr || idat.is_empty() {
        return Err(Malformed);
    }
    if interlace != 0 {
        return Err(Unsupported);
    }
    let channels = match ctype {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(Malformed),
    };
    let valid_depth = match ctype {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        _ => matches!(depth, 8 | 16),
    };
    if !valid_depth {
        return Err(Malformed);
    }
    let bits_per_px = channels as usize * depth as usize;
    let stride = (w as usize * bits_per_px).div_ceil(8);
    let raw_len = (stride + 1) * h as usize;
    let raw = zlib_inflate(&idat, raw_len).ok_or(Malformed)?;
    if raw.len() != raw_len {
        return Err(Malformed);
    }
    let bpp = bits_per_px.div_ceil(8).max(1);
    // unfilter in place into `pix` (rows without the filter byte)
    let mut pix = vec![0u8; stride * h as usize];
    for y in 0..h as usize {
        let ft = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (before, cur) = pix.split_at_mut(y * stride);
        let cur = &mut cur[..stride];
        let prev: &[u8] = if y > 0 { &before[(y - 1) * stride..] } else { &[] };
        for x in 0..stride {
            let a = if x >= bpp { cur[x - bpp] } else { 0 };
            let b = if y > 0 { prev[x] } else { 0 };
            let c = if x >= bpp && y > 0 { prev[x - bpp] } else { 0 };
            let v = match ft {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => {
                    let (ia, ib, ic) = (a as i32, b as i32, c as i32);
                    let p = ia + ib - ic;
                    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
                    let pr = if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c };
                    src[x].wrapping_add(pr)
                }
                _ => return Err(Malformed),
            };
            cur[x] = v;
        }
    }
    // expand to RGBA8
    let mut out = vec![0u8; w as usize * h as usize * 4];
    let sample = |row: &[u8], i: usize| -> u16 {
        // i-th sample in the row, `depth` bits each
        match depth {
            8 => row[i] as u16,
            16 => (row[2 * i] as u16) << 8 | row[2 * i + 1] as u16,
            d => {
                let bit = i * d as usize;
                let byte = row[bit / 8];
                let shift = 8 - d as usize - (bit % 8);
                ((byte >> shift) & ((1u16 << d) - 1) as u8) as u16
            }
        }
    };
    let scale8 = |v: u16| -> u8 {
        match depth {
            16 => (v >> 8) as u8,
            8 => v as u8,
            d => ((v as u32 * 255) / ((1u32 << d) - 1)) as u8,
        }
    };
    let trns_gray = if ctype == 0 && trns.len() >= 2 { Some(u16::from_be_bytes([trns[0], trns[1]])) } else { None };
    let trns_rgb = if ctype == 2 && trns.len() >= 6 {
        Some([u16::from_be_bytes([trns[0], trns[1]]), u16::from_be_bytes([trns[2], trns[3]]), u16::from_be_bytes([trns[4], trns[5]])])
    } else {
        None
    };
    for y in 0..h as usize {
        let row = &pix[y * stride..(y + 1) * stride];
        for x in 0..w as usize {
            let o = (y * w as usize + x) * 4;
            let px: [u8; 4] = match ctype {
                0 => {
                    let g = sample(row, x);
                    let a = if trns_gray == Some(g) { 0 } else { 255 };
                    let g8 = scale8(g);
                    [g8, g8, g8, a]
                }
                2 => {
                    let (r, g, b) = (sample(row, 3 * x), sample(row, 3 * x + 1), sample(row, 3 * x + 2));
                    let a = if trns_rgb == Some([r, g, b]) { 0 } else { 255 };
                    [scale8(r), scale8(g), scale8(b), a]
                }
                3 => {
                    let i = sample(row, x) as usize;
                    let c = *plte.get(i).ok_or(Malformed)?;
                    let a = trns.get(i).copied().unwrap_or(255);
                    [c[0], c[1], c[2], a]
                }
                4 => {
                    let g = scale8(sample(row, 2 * x));
                    [g, g, g, scale8(sample(row, 2 * x + 1))]
                }
                _ => [scale8(sample(row, 4 * x)), scale8(sample(row, 4 * x + 1)), scale8(sample(row, 4 * x + 2)), scale8(sample(row, 4 * x + 3))],
            };
            out[o..o + 4].copy_from_slice(&px);
        }
    }
    Ok((w, h, out))
}

// ---- sixel --------------------------------------------------------------------------------------

/// VT340 default 16-colour palette (RGB, 0..=100 scaled to 0..=255).
const SIXEL_DEFAULT: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (51, 51, 204),
    (204, 33, 33),
    (51, 204, 51),
    (204, 51, 204),
    (51, 204, 204),
    (204, 204, 51),
    (135, 135, 135),
    (66, 66, 66),
    (84, 84, 153),
    (153, 66, 66),
    (84, 153, 84),
    (153, 84, 153),
    (84, 153, 153),
    (153, 153, 84),
    (204, 204, 204),
];

fn hls_to_rgb(h: u32, l: u32, s: u32) -> (u8, u8, u8) {
    // DEC HLS: hue 0..360 with blue at 0 (rotate by 240 to standard), l and s in 0..=100
    let (h, l, s) = ((h % 360) as f32, l.min(100) as f32 / 100.0, s.min(100) as f32 / 100.0);
    let h = (h + 240.0) % 360.0;
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return (v, v, v);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| -> u8 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    (f(h / 360.0 + 1.0 / 3.0), f(h / 360.0), f(h / 360.0 - 1.0 / 3.0))
}

/// Decode a sixel stream (the bytes after `DCS params q`). `transparent_bg` is the P2=1 mode (unset pixels stay
/// transparent); otherwise unset pixels take `bg` (opaque). Returns (width, height, RGBA8).
pub fn sixel_decode(data: &[u8], transparent_bg: bool, bg: u32, max_pixels: u64) -> Option<(u32, u32, Vec<u8>)> {
    // pass 1: measure
    let (mut x, mut width, mut bands) = (0u32, 0u32, 1u32);
    let mut raster: Option<(u32, u32)> = None;
    let mut i = 0;
    let num = |i: &mut usize| -> (u32, bool) {
        let (mut v, mut any) = (0u32, false);
        while *i < data.len() && data[*i].is_ascii_digit() {
            v = (v * 10 + (data[*i] - b'0') as u32).min(1_000_000);
            any = true;
            *i += 1;
        }
        (v, any)
    };
    while i < data.len() {
        match data[i] {
            b'"' => {
                i += 1;
                let (_pan, _) = num(&mut i);
                let mut vals = [0u32; 3];
                let mut n = 0;
                while i < data.len() && data[i] == b';' && n < 3 {
                    i += 1;
                    vals[n] = num(&mut i).0;
                    n += 1;
                }
                if n >= 3 && vals[1] > 0 && vals[2] > 0 {
                    raster = Some((vals[1], vals[2]));
                }
            }
            b'#' => {
                i += 1;
                num(&mut i);
                while i < data.len() && data[i] == b';' {
                    i += 1;
                    num(&mut i);
                }
            }
            b'!' => {
                i += 1;
                let (n, _) = num(&mut i);
                if i < data.len() && (0x3F..=0x7E).contains(&data[i]) {
                    x = x.saturating_add(n.max(1));
                    width = width.max(x);
                    i += 1;
                }
            }
            b'$' => {
                x = 0;
                i += 1;
            }
            b'-' => {
                x = 0;
                bands += 1;
                i += 1;
            }
            0x3F..=0x7E => {
                x += 1;
                width = width.max(x);
                i += 1;
            }
            _ => i += 1,
        }
        if width as u64 * (bands as u64 * 6) > max_pixels.saturating_mul(2) {
            return None;
        }
    }
    let (mut w, mut h) = (width, bands * 6);
    if let Some((rw, rh)) = raster {
        w = w.max(rw);
        h = h.max(rh);
    }
    if w == 0 || h == 0 || w as u64 * h as u64 > max_pixels {
        return None;
    }
    // pass 2: paint
    let fill: u32 = if transparent_bg { 0 } else { bg | 0xFF00_0000 };
    let mut px = vec![fill; w as usize * h as usize];
    let mut pal = [0u32; 256];
    for (k, c) in SIXEL_DEFAULT.iter().enumerate() {
        pal[k] = 0xFF00_0000 | (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
    }
    let mut color = 0usize;
    let (mut x, mut band) = (0u32, 0u32);
    let mut i = 0;
    while i < data.len() {
        match data[i] {
            b'"' => {
                i += 1;
                num(&mut i);
                while i < data.len() && data[i] == b';' {
                    i += 1;
                    num(&mut i);
                }
            }
            b'#' => {
                i += 1;
                let (c, _) = num(&mut i);
                let c = (c as usize).min(255);
                if i < data.len() && data[i] == b';' {
                    let mut v = [0u32; 4];
                    let mut n = 0;
                    while i < data.len() && data[i] == b';' && n < 4 {
                        i += 1;
                        v[n] = num(&mut i).0;
                        n += 1;
                    }
                    if n == 4 {
                        let (r, g, b) = match v[0] {
                            1 => hls_to_rgb(v[1], v[2], v[3]),
                            2 => (((v[1].min(100) * 255 + 50) / 100) as u8, ((v[2].min(100) * 255 + 50) / 100) as u8, ((v[3].min(100) * 255 + 50) / 100) as u8),
                            _ => (0, 0, 0),
                        };
                        pal[c] = 0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32;
                    }
                }
                color = c;
            }
            b'!' => {
                i += 1;
                let (n, _) = num(&mut i);
                if i < data.len() && (0x3F..=0x7E).contains(&data[i]) {
                    paint(&mut px, w, h, x, band, data[i] - 0x3F, n.max(1), pal[color]);
                    x = x.saturating_add(n.max(1));
                    i += 1;
                }
            }
            b'$' => {
                x = 0;
                i += 1;
            }
            b'-' => {
                x = 0;
                band += 1;
                i += 1;
            }
            c @ 0x3F..=0x7E => {
                paint(&mut px, w, h, x, band, c - 0x3F, 1, pal[color]);
                x += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let mut out = Vec::with_capacity(px.len() * 4);
    for p in px {
        out.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
    }
    Some((w, h, out))
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn paint(px: &mut [u32], w: u32, h: u32, x: u32, band: u32, bits: u8, repeat: u32, color: u32) {
    if bits == 0 {
        return;
    }
    let x_end = x.saturating_add(repeat).min(w);
    for bit in 0..6u32 {
        if bits & (1 << bit) != 0 {
            let y = band * 6 + bit;
            if y >= h {
                break;
            }
            let row = y as usize * w as usize;
            for xx in x..x_end {
                px[row + xx as usize] = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrips_and_rejects() {
        assert_eq!(base64_decode(b"aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode(b"aGVsbG8").unwrap(), b"hello"); // unpadded
        assert_eq!(base64_decode(b"aGVs\nbG8=").unwrap(), b"hello"); // whitespace
        assert_eq!(base64_decode(b"").unwrap(), b"");
        assert!(base64_decode(b"aGV$bG8=").is_none());
        assert!(base64_decode(b"aG=Vs").is_none(), "data after padding");
        let all: Vec<u8> = (0..=255).collect();
        let enc = {
            const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut s = Vec::new();
            for c in all.chunks(3) {
                let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
                s.push(T[(n >> 18) as usize & 63]);
                s.push(T[(n >> 12) as usize & 63]);
                s.push(if c.len() > 1 { T[(n >> 6) as usize & 63] } else { b'=' });
                s.push(if c.len() > 2 { T[n as usize & 63] } else { b'=' });
            }
            s
        };
        assert_eq!(base64_decode(&enc).unwrap(), all);
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    /// Minimal PNG writer for tests (filter type 0 or a chosen filter applied to every row).
    fn make_png(w: u32, h: u32, depth: u8, ctype: u8, rows: &[Vec<u8>], plte: Option<&[u8]>, trns: Option<&[u8]>, filter: u8) -> Vec<u8> {
        let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]| {
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let mut c = kind.to_vec();
            c.extend_from_slice(body);
            out.extend_from_slice(&c);
            out.extend_from_slice(&crc32(&c).to_be_bytes());
        };
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[depth, ctype, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        if let Some(p) = plte {
            chunk(&mut out, b"PLTE", p);
        }
        if let Some(t) = trns {
            chunk(&mut out, b"tRNS", t);
        }
        let bits = match ctype {
            0 => 1,
            2 => 3,
            3 => 1,
            4 => 2,
            _ => 4,
        } * depth as usize;
        let bpp = ((bits + 7) / 8).max(1);
        let mut raw = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            raw.push(filter);
            for x in 0..row.len() {
                let a = if x >= bpp { row[x - bpp] } else { 0 };
                let b = if y > 0 { rows[y - 1][x] } else { 0 };
                let c = if x >= bpp && y > 0 { rows[y - 1][x - bpp] } else { 0 };
                let pred = match filter {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => ((a as u16 + b as u16) / 2) as u8,
                    _ => {
                        let p = a as i32 + b as i32 - c as i32;
                        let (pa, pb, pc) = ((p - a as i32).abs(), (p - b as i32).abs(), (p - c as i32).abs());
                        if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                    }
                };
                raw.push(row[x].wrapping_sub(pred));
            }
        }
        chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn png_rgba_all_filters() {
        let rows: Vec<Vec<u8>> = (0..5u8)
            .map(|y| (0..4u8).flat_map(|x| [x * 60, y * 50, x.wrapping_mul(y).wrapping_mul(17), 255 - x * 30]).collect())
            .collect();
        let want: Vec<u8> = rows.concat();
        for filter in 0..=4 {
            let png = make_png(4, 5, 8, 6, &rows, None, None, filter);
            let (w, h, px) = png_decode(&png, 1 << 20).unwrap();
            assert_eq!((w, h), (4, 5), "filter {filter}");
            assert_eq!(px, want, "filter {filter}");
        }
    }

    #[test]
    fn png_other_color_types() {
        // gray 1-bit: 8 px row 10101010
        let png = make_png(8, 1, 1, 0, &[vec![0b1010_1010]], None, None, 0);
        let (_, _, px) = png_decode(&png, 1000).unwrap();
        assert_eq!(&px[0..4], &[255, 255, 255, 255]);
        assert_eq!(&px[4..8], &[0, 0, 0, 255]);
        // palette 2-bit with tRNS: indices 0,1,2,3
        let png = make_png(4, 1, 2, 3, &[vec![0b0001_1011]], Some(&[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]), Some(&[0, 128]), 0);
        let (_, _, px) = png_decode(&png, 1000).unwrap();
        assert_eq!(&px[0..4], &[10, 20, 30, 0]);
        assert_eq!(&px[4..8], &[40, 50, 60, 128]);
        assert_eq!(&px[12..16], &[100, 110, 120, 255]);
        // gray+alpha 16-bit
        let png = make_png(1, 1, 16, 4, &[vec![0x80, 0x00, 0x40, 0x00]], None, None, 0);
        let (_, _, px) = png_decode(&png, 1000).unwrap();
        assert_eq!(px, vec![0x80, 0x80, 0x80, 0x40]);
        // rgb 8-bit
        let png = make_png(2, 1, 8, 2, &[vec![1, 2, 3, 4, 5, 6]], None, None, 2);
        assert_eq!(png_decode(&png, 1000).unwrap().2, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn png_rejects_bad_input() {
        assert_eq!(png_decode(b"nope", 100), Err(DecodeError::Malformed));
        let png = make_png(4, 4, 8, 6, &vec![vec![0u8; 16]; 4], None, None, 0);
        assert_eq!(png_decode(&png, 10), Err(DecodeError::TooLarge));
        // truncated at every length must be an error, never a panic
        for n in 0..png.len() {
            let _ = png_decode(&png[..n], 1000);
        }
        // corrupt every byte
        for i in 0..png.len() {
            let mut bad = png.clone();
            bad[i] ^= 0xFF;
            let _ = png_decode(&bad, 1000);
        }
        // decompression bomb: claims a huge image
        let mut bomb = make_png(1, 1, 8, 6, &[vec![0u8; 4]], None, None, 0);
        bomb[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(png_decode(&bomb, 1 << 20).is_err());
    }

    #[test]
    fn sixel_basic_colors_and_repeat() {
        // red column 2 wide x 6 tall using #1 (default palette 1 = blue-ish) then explicit RGB
        let data = b"#2;2;100;0;0#2!4~"; // 4 columns, all six pixels red
        let (w, h, px) = sixel_decode(data, true, 0, 1 << 20).unwrap();
        assert_eq!((w, h), (4, 6));
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        assert_eq!(px.len(), 4 * 6 * 4);
    }

    #[test]
    fn sixel_bands_cr_and_transparency() {
        // band 0: pixel bit0 only ('@'+1 = 'A' = 0x41 -> bits 000010? 'A'-0x3F = 2 -> bit 1); band 1 via '-'
        let data = b"#1~$#2~~-#1~";
        let (w, h, px) = sixel_decode(data, true, 0, 1 << 20).unwrap();
        assert_eq!((w, h), (2, 12));
        // '$' returned to column 0 and overpainted with colour 2 over the same two columns? (only 1 col first)
        assert_eq!(px[3], 255);
        // second band exists
        assert_eq!(px[(6 * 2) * 4 + 3], 255);
        // transparent where nothing was painted
        let (_, _, px) = sixel_decode(b"#1?~", true, 0, 1000).unwrap();
        assert_eq!(px[3], 0, "unpainted pixel is transparent in P2=1 mode");
        let (_, _, px) = sixel_decode(b"#1?~", false, 0x112233, 1000).unwrap();
        assert_eq!(&px[0..4], &[0x11, 0x22, 0x33, 255]);
    }

    #[test]
    fn sixel_raster_attributes_and_limits() {
        let (w, h, _) = sixel_decode(b"\"1;1;10;20#1~", true, 0, 1 << 20).unwrap();
        assert_eq!((w, h), (10, 20));
        assert!(sixel_decode(b"#1!65535~-!65535~-!65535~", true, 0, 1000).is_none());
        assert!(sixel_decode(b"", true, 0, 1000).is_none());
        // garbage never panics
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..2000 {
            let n = (s % 64) as usize;
            let buf: Vec<u8> = (0..n)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 7;
                    s ^= s << 17;
                    b"#!$-\";0123456789?~@ACZ"[(s % 22) as usize]
                })
                .collect();
            let _ = sixel_decode(&buf, true, 0, 1 << 16);
        }
    }

    #[test]
    fn store_evicts_lru_but_protects_in_use() {
        let mut st = ImageStore::default();
        st.limits.max_total_bytes = 100;
        let mk = |id| ImageData::new(id, 5, 1, vec![0; 20]);
        for id in 1..=5 {
            st.insert(mk(id), &|_| false).unwrap();
        }
        assert_eq!(st.len(), 5);
        // adding a sixth evicts the oldest not in use (1 is protected -> 2 goes)
        st.insert(mk(6), &|id| id == 1).unwrap();
        assert!(st.get(1).is_some() && st.get(2).is_none() && st.get(6).is_some());
        assert!(st.bytes() <= 100);
        assert!(st.insert(ImageData::new(9, 30, 1, vec![0; 120]), &|_| false).is_none(), "bigger than the cap");
    }
}
