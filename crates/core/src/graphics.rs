//! Screen-side graphics: the kitty graphics protocol (APC `G`) and sixel (DCS `q`). This is a child module of
//! `screen` so it can drive the cursor and scrolling directly. Placements are anchored to absolute line numbers,
//! so they scroll with the text and fall off with the scrollback.
use super::*;
use crate::image::{base64_decode, png_decode, sixel_decode, zlib_inflate, ImageData, Placement};
use std::sync::Arc;

/// What the renderer needs to draw one placement (positions relative to the viewport; may be partly off-screen).
#[derive(Clone, Debug)]
pub struct PlacementView {
    pub image: Arc<ImageData>,
    pub col: i32,
    pub row: i32,
    pub cols: usize,
    pub rows: usize,
    pub src: (u32, u32, u32, u32),
    pub dst: (u32, u32),
    pub x_off: u32,
    pub y_off: u32,
    pub z: i32,
    pub seq: u64,
}

#[derive(Default, Clone, Debug)]
struct Ctl {
    action: u8,
    format: u32,
    medium: u8,
    more: bool,
    compressed: bool,
    id: u32,
    number: u32,
    placement: u32,
    width: u32,
    height: u32,
    size: u32,
    offset: u32,
    sx: u32,
    sy: u32,
    sw: u32,
    sh: u32,
    xoff: u32,
    yoff: u32,
    cols: u32,
    rows: u32,
    z: i32,
    cursor_policy: u32,
    quiet: u32,
    delete: u8,
    unicode: bool,
}

impl Ctl {
    fn parse(b: &[u8]) -> Ctl {
        let mut c = Ctl { action: b't', format: 32, medium: b'd', ..Default::default() };
        for kv in b.split(|&x| x == b',') {
            if kv.len() < 3 || kv[1] != b'=' {
                continue;
            }
            let v = &kv[2..];
            let num = || -> i64 { std::str::from_utf8(v).ok().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) };
            let u = || num().clamp(0, u32::MAX as i64) as u32;
            match kv[0] {
                b'a' => c.action = v[0],
                b'f' => c.format = u(),
                b't' => c.medium = v[0],
                b'm' => c.more = u() == 1,
                b'o' => c.compressed = v[0] == b'z',
                b'i' => c.id = u(),
                b'I' => c.number = u(),
                b'p' => c.placement = u(),
                b's' => c.width = u(),
                b'v' => c.height = u(),
                b'S' => c.size = u(),
                b'O' => c.offset = u(),
                b'x' => c.sx = u(),
                b'y' => c.sy = u(),
                b'w' => c.sw = u(),
                b'h' => c.sh = u(),
                b'X' => c.xoff = u(),
                b'Y' => c.yoff = u(),
                b'c' => c.cols = u(),
                b'r' => c.rows = u(),
                b'z' => c.z = num().clamp(i32::MIN as i64, i32::MAX as i64) as i32,
                b'C' => c.cursor_policy = u(),
                b'q' => c.quiet = u(),
                b'd' => c.delete = v[0],
                b'U' => c.unicode = u() == 1,
                _ => {}
            }
        }
        c
    }
}

/// A multi-chunk transmission in progress.
pub(super) struct Pending {
    ctl: Ctl,
    data: Vec<u8>,
}

/// An in-progress sixel DCS.
pub(super) struct SixelAcc {
    transparent: bool,
    data: Vec<u8>,
    overflow: bool,
}

const MAX_SIXEL_BYTES: usize = 32 * 1024 * 1024;

impl Screen {
    // ---- public surface ------------------------------------------------------------------------

    /// Cell size in pixels, used to turn image pixel sizes into cell spans. The host sets this from its font.
    pub fn set_cell_px(&mut self, w: u32, h: u32) {
        self.cell_px = (w.max(1), h.max(1));
    }

    /// Allow the kitty `t=f`/`t=t` (read from a local file) transmission media. Off by default: terminal
    /// output must not be able to make the terminal read files.
    pub fn set_allow_file_transfer(&mut self, on: bool) {
        self.allow_file_transfer = on;
    }

    pub fn has_placements(&self) -> bool {
        !self.placements[0].is_empty() || !self.placements[1].is_empty()
    }

    /// Bumped whenever the set of placements changes or the images behind them do.
    pub fn graphics_gen(&self) -> u64 {
        self.graphics_gen
    }

    pub fn image_count(&self) -> usize {
        self.images.len()
    }
    pub fn image_bytes(&self) -> usize {
        self.images.bytes()
    }
    pub fn placement_count(&self) -> usize {
        self.placements[self.use_alt as usize].len()
    }

    /// Placements intersecting the viewport, `top_row` lines (<= 0) into history.
    pub fn placement_views(&self, top_row: i32, out: &mut Vec<PlacementView>) {
        out.clear();
        let alt = self.use_alt as usize;
        let view_top = self.scrolled[alt] + top_row.min(0) as i64;
        for p in &self.placements[alt] {
            let row = p.line - view_top;
            if row >= self.rows as i64 || row + p.rows as i64 <= 0 {
                continue;
            }
            out.push(PlacementView {
                image: p.image.clone(),
                col: p.col as i32,
                row: row as i32,
                cols: p.cols,
                rows: p.rows,
                src: p.src,
                dst: p.dst,
                x_off: p.x_off,
                y_off: p.y_off,
                z: p.z,
                seq: p.seq,
            });
        }
        out.sort_by_key(|p| (p.z, p.seq));
    }

    // ---- placement bookkeeping -----------------------------------------------------------------

    fn gfx_changed(&mut self) {
        self.graphics_gen += 1;
        self.any_dirty = true; // makes the session snapshot pick up the new placements
    }

    /// Drop placements that scrolled out of history, then free images nothing references.
    pub(super) fn prune_placements(&mut self) {
        for alt in 0..2 {
            let keep_from = if alt == 1 { self.scrolled[1] } else { self.scrolled[0] - self.scrollback as i64 };
            let before = self.placements[alt].len();
            self.placements[alt].retain(|p| p.line + p.rows as i64 > keep_from);
            if self.placements[alt].len() != before {
                self.graphics_gen += 1;
            }
        }
        self.free_unreferenced();
    }

    /// Drop images that have no placement, but only the ones that were displayed-on-transmit (sixel and
    /// `a=T` images are single-use; `a=t` images stay stored until deleted so `a=p` can place them later).
    fn free_unreferenced(&mut self) {
        let used: std::collections::HashSet<u32> = self.placements.iter().flatten().map(|p| p.image.id).collect();
        let dead: Vec<u32> = self.transient_images.iter().copied().filter(|id| !used.contains(id)).collect();
        for id in dead {
            self.images.remove(id);
            self.transient_images.retain(|&x| x != id);
        }
    }

    pub(super) fn clear_placements(&mut self, alt: bool) {
        let a = alt as usize;
        if !self.placements[a].is_empty() {
            self.placements[a].clear();
            self.gfx_changed();
        }
        self.free_unreferenced();
    }

    /// `ED 2`: placements on the visible screen go away (kitty semantics).
    pub(super) fn clear_visible_placements(&mut self) {
        let a = self.use_alt as usize;
        let (top, rows) = (self.scrolled[a], self.rows as i64);
        let before = self.placements[a].len();
        self.placements[a].retain(|p| !(p.line < top + rows && p.line + p.rows as i64 > top));
        if self.placements[a].len() != before {
            self.gfx_changed();
        }
        self.free_unreferenced();
    }

    // ---- shared placement creation -------------------------------------------------------------

    /// Show `img` at the cursor and move the cursor as the protocol requires.
    fn place_at_cursor(&mut self, img: Arc<ImageData>, ctl: &Ctl, move_cursor: bool, sixel_style: bool) -> Result<(), &'static str> {
        let (cw, ch) = self.cell_px;
        let (mut sx, mut sy) = (ctl.sx.min(img.width), ctl.sy.min(img.height));
        let mut sw = if ctl.sw == 0 { img.width - sx } else { ctl.sw.min(img.width - sx) };
        let mut sh = if ctl.sh == 0 { img.height - sy } else { ctl.sh.min(img.height - sy) };
        if sw == 0 || sh == 0 {
            sx = 0;
            sy = 0;
            sw = img.width;
            sh = img.height;
        }
        let (xo, yo) = (ctl.xoff.min(cw - 1), ctl.yoff.min(ch - 1));
        let span = |px: u32, cell: u32| px.div_ceil(cell).max(1);
        let (mut cols, mut rows) = (ctl.cols as usize, ctl.rows as usize);
        let derived = cols == 0 && rows == 0;
        if cols == 0 && rows == 0 {
            cols = span(sw + xo, cw) as usize;
            rows = span(sh + yo, ch) as usize;
        } else if cols == 0 {
            // keep the aspect ratio when only the row count is given
            cols = ((rows as u64 * ch as u64 * sw as u64 + (sh as u64 * cw as u64) / 2) / (sh as u64 * cw as u64)).max(1) as usize;
        } else if rows == 0 {
            rows = ((cols as u64 * cw as u64 * sh as u64 + (sw as u64 * ch as u64) / 2) / (sw as u64 * ch as u64)).max(1) as usize;
        }
        // an image can never be taller than the history can hold, nor wider than a sane bound
        rows = rows.min(self.rows + self.scrollback).min(10_000);
        cols = cols.min(10_000);
        let a = self.use_alt as usize;
        let line = self.scrolled[a] + self.cur.row as i64;
        self.placement_seq += 1;
        let p = Placement {
            image: img.clone(),
            placement_id: ctl.placement,
            line,
            col: self.cur.col,
            cols,
            rows,
            src: (sx, sy, sw, sh),
            dst: if derived { (sw, sh) } else { (cols as u32 * cw, rows as u32 * ch) },
            x_off: xo,
            y_off: yo,
            z: ctl.z,
            seq: self.placement_seq,
        };
        if ctl.placement != 0 {
            self.placements[a].retain(|q| !(q.image.id == img.id && q.placement_id == ctl.placement));
        }
        if self.placements[a].len() >= 4096 {
            self.placements[a].remove(0); // bound the bookkeeping, oldest first
        }
        self.placements[a].push(p);
        if move_cursor {
            let col0 = self.cur.col;
            for _ in 1..rows.min(self.rows + 1) {
                self.index();
            }
            if sixel_style {
                // sixel: the cursor ends at the start of the line below the image
                self.index();
                self.cur.col = 0;
            } else {
                self.cur.col = (col0 + cols).min(self.cols - 1);
            }
            self.cur.pending_wrap = false;
        }
        self.gfx_changed();
        Ok(())
    }

    // ---- sixel ---------------------------------------------------------------------------------

    pub(super) fn sixel_hook(&mut self, p: &Params, inter: &[u8], action: u8) {
        if action == b'q' && inter.is_empty() {
            self.sixel = Some(SixelAcc { transparent: p.raw(1) == 1, data: Vec::new(), overflow: false });
        }
    }

    pub(super) fn sixel_put(&mut self, b: u8) {
        if let Some(s) = &mut self.sixel {
            if s.data.len() < MAX_SIXEL_BYTES {
                s.data.push(b);
            } else {
                s.overflow = true;
            }
        }
    }

    pub(super) fn sixel_unhook(&mut self) {
        let Some(s) = self.sixel.take() else { return };
        if s.overflow {
            return;
        }
        let bg = self.palette[PALETTE_BG] & 0x00FF_FFFF;
        let Some((w, h, rgba)) = sixel_decode(&s.data, s.transparent, bg, self.images.limits.max_pixels) else { return };
        let id = self.images.alloc_id();
        let used = self.in_use_fn();
        let Some(img) = self.images.insert(ImageData::new(id, w, h, rgba), &used) else { return };
        self.transient_images.push(id);
        let ctl = Ctl { z: 0, ..Default::default() };
        let _ = self.place_at_cursor(img, &ctl, true, true);
        self.prune_placements();
    }

    fn in_use_fn(&self) -> impl Fn(u32) -> bool {
        let used: std::collections::HashSet<u32> = self.placements.iter().flatten().map(|p| p.image.id).collect();
        move |id| used.contains(&id)
    }

    // ---- kitty graphics ------------------------------------------------------------------------

    fn kitty_reply(&mut self, ctl: &Ctl, id: u32, ok: bool, msg: &str) {
        // replies go to clients that asked for them (an id or image number was given)
        if ctl.id == 0 && ctl.number == 0 {
            return;
        }
        if (ok && ctl.quiet >= 1) || (!ok && ctl.quiet >= 2) {
            return;
        }
        let mut s = format!("\x1b_Gi={id}");
        if ctl.number != 0 {
            s.push_str(&format!(",I={}", ctl.number));
        }
        if ctl.placement != 0 {
            s.push_str(&format!(",p={}", ctl.placement));
        }
        s.push(';');
        s.push_str(msg);
        s.push_str("\x1b\\");
        self.responses.extend_from_slice(s.as_bytes());
    }

    pub(super) fn kitty_apc(&mut self, payload: &[u8]) {
        let Some(rest) = payload.strip_prefix(b"G") else { return };
        let (ctl_bytes, data) = match rest.iter().position(|&b| b == b';') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, &rest[rest.len()..]),
        };
        let ctl = Ctl::parse(ctl_bytes);
        let cap = self.images.limits.max_total_bytes / 3 * 4 + 1024;
        if let Some(mut pend) = self.kitty_pending.take() {
            if pend.data.len() + data.len() > cap {
                return; // too much: drop the whole transmission
            }
            pend.data.extend_from_slice(data);
            if ctl.more {
                self.kitty_pending = Some(pend);
            } else {
                let c = pend.ctl;
                self.kitty_transmit(c, pend.data);
            }
            return;
        }
        match ctl.action {
            b't' | b'T' => {
                if ctl.more {
                    if data.len() <= cap {
                        self.kitty_pending = Some(Pending { ctl, data: data.to_vec() });
                    }
                } else {
                    self.kitty_transmit(ctl, data.to_vec());
                }
            }
            b'p' => self.kitty_put(ctl),
            b'd' => self.kitty_delete(&ctl),
            b'q' => {
                let id = ctl.id;
                self.kitty_reply(&ctl, id, true, "OK");
            }
            _ => {
                let id = ctl.id;
                self.kitty_reply(&ctl, id, false, "ENOSYS:unsupported action");
            }
        }
    }

    fn kitty_decode(&mut self, ctl: &Ctl, data: Vec<u8>) -> Result<(u32, u32, Vec<u8>), &'static str> {
        let max = self.images.limits.max_pixels;
        // 1. get the raw bytes
        let raw: Vec<u8> = match ctl.medium {
            b'd' => base64_decode(&data).ok_or("EINVAL:bad base64")?,
            b'f' | b't' => {
                if !self.allow_file_transfer {
                    return Err("EPERM:file transmission is disabled");
                }
                let path = base64_decode(&data).ok_or("EINVAL:bad base64")?;
                let path = String::from_utf8(path).map_err(|_| "EINVAL:bad path")?;
                let meta = std::fs::metadata(&path).map_err(|_| "ENOENT:cannot read file")?;
                if !meta.is_file() || meta.len() as usize > self.images.limits.max_total_bytes {
                    return Err("EBADF:not a regular file or too large");
                }
                let mut bytes = std::fs::read(&path).map_err(|_| "ENOENT:cannot read file")?;
                if ctl.medium == b't' && path.contains("tty-graphics-protocol") {
                    let _ = std::fs::remove_file(&path);
                }
                let off = ctl.offset as usize;
                if off > 0 {
                    bytes.drain(..off.min(bytes.len()));
                }
                if ctl.size > 0 {
                    bytes.truncate(ctl.size as usize);
                }
                bytes
            }
            _ => return Err("EINVAL:unsupported transmission medium"),
        };
        // 2. optional zlib
        let raw = if ctl.compressed { zlib_inflate(&raw, (max as usize).saturating_mul(4).saturating_add(64)).ok_or("EINVAL:bad zlib data")? } else { raw };
        // 3. pixels
        match ctl.format {
            100 => png_decode(&raw, max).map_err(|_| "EBADPNG:cannot decode PNG"),
            24 | 32 => {
                let (w, h) = (ctl.width, ctl.height);
                if w == 0 || h == 0 || w as u64 * h as u64 > max {
                    return Err("EINVAL:bad image dimensions");
                }
                let bpp = if ctl.format == 24 { 3 } else { 4 };
                if raw.len() != w as usize * h as usize * bpp {
                    return Err("EINVAL:payload size does not match dimensions");
                }
                if bpp == 4 {
                    Ok((w, h, raw))
                } else {
                    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
                    for px in raw.as_chunks::<3>().0 {
                        out.extend_from_slice(&[px[0], px[1], px[2], 255]);
                    }
                    Ok((w, h, out))
                }
            }
            _ => Err("EINVAL:unsupported format"),
        }
    }

    fn kitty_transmit(&mut self, ctl: Ctl, data: Vec<u8>) {
        if ctl.unicode {
            let id = ctl.id;
            return self.kitty_reply(&ctl, id, false, "ENOSYS:unicode placeholders are not supported");
        }
        let display = ctl.action == b'T';
        let (w, h, rgba) = match self.kitty_decode(&ctl, data) {
            Ok(v) => v,
            Err(m) => {
                let id = ctl.id;
                return self.kitty_reply(&ctl, id, false, m);
            }
        };
        let id = if ctl.id != 0 { ctl.id } else { self.images.alloc_id() };
        let used = self.in_use_fn();
        let Some(img) = self.images.insert(ImageData::new(id, w, h, rgba), &used) else {
            return self.kitty_reply(&ctl, id, false, "ENOSPC:image store is full");
        };
        // a re-sent image replaces the pixels behind its existing placements
        let a = self.use_alt as usize;
        #[allow(clippy::needless_range_loop)]
        for alt in 0..2 {
            for p in self.placements[alt].iter_mut().filter(|p| p.image.id == id) {
                p.image = img.clone();
            }
        }
        let _ = a;
        if display {
            self.transient_images.retain(|&x| x != id);
            if let Err(m) = self.place_at_cursor(img, &ctl, ctl.cursor_policy != 1, false) {
                return self.kitty_reply(&ctl, id, false, m);
            }
        } else {
            self.gfx_changed();
        }
        self.kitty_reply(&ctl, id, true, "OK");
        self.prune_placements();
    }

    fn kitty_put(&mut self, ctl: Ctl) {
        let id = if ctl.id != 0 {
            ctl.id
        } else {
            // image number: the most recently transmitted image with that number is not tracked; require an id
            return self.kitty_reply(&ctl, 0, false, "EINVAL:missing image id");
        };
        let Some(img) = self.images.get(id).cloned() else {
            return self.kitty_reply(&ctl, id, false, "ENOENT:image not found");
        };
        self.images.touch(id);
        match self.place_at_cursor(img, &ctl, ctl.cursor_policy != 1, false) {
            Ok(()) => self.kitty_reply(&ctl, id, true, "OK"),
            Err(m) => self.kitty_reply(&ctl, id, false, m),
        }
    }

    fn kitty_delete(&mut self, ctl: &Ctl) {
        let free = ctl.delete.is_ascii_uppercase();
        let what = ctl.delete.to_ascii_lowercase();
        let a = self.use_alt as usize;
        let top = self.scrolled[a];
        let rows = self.rows as i64;
        let (cur_line, cur_col) = (top + self.cur.row as i64, self.cur.col);
        let visible = |p: &Placement| p.line < top + rows && p.line + p.rows as i64 > top;
        let before = self.placements[a].len();
        match what {
            0 | b'a' => self.placements[a].retain(|p| !visible(p)),
            b'i' => {
                let (id, pid) = (ctl.id, ctl.placement);
                self.placements[a].retain(|p| !(p.image.id == id && (pid == 0 || p.placement_id == pid)));
            }
            b'n' => {} // by image number: not tracked
            b'c' => self.placements[a].retain(|p| !(p.line <= cur_line && cur_line < p.line + p.rows as i64 && p.col <= cur_col && cur_col < p.col + p.cols)),
            b'p' => {
                // cell given as x (1-based column) / y (1-based row) in the sx/sy fields
                let (x, y) = (ctl.sx.saturating_sub(1) as usize, top + ctl.sy.saturating_sub(1) as i64);
                self.placements[a].retain(|p| !(p.line <= y && y < p.line + p.rows as i64 && p.col <= x && x < p.col + p.cols));
            }
            b'q' => {
                let (x, y, z) = (ctl.sx.saturating_sub(1) as usize, top + ctl.sy.saturating_sub(1) as i64, ctl.z);
                self.placements[a].retain(|p| !(p.z == z && p.line <= y && y < p.line + p.rows as i64 && p.col <= x && x < p.col + p.cols));
            }
            b'x' => {
                let x = ctl.sx.saturating_sub(1) as usize;
                self.placements[a].retain(|p| !(p.col <= x && x < p.col + p.cols));
            }
            b'y' => {
                let y = top + ctl.sy.saturating_sub(1) as i64;
                self.placements[a].retain(|p| !(p.line <= y && y < p.line + p.rows as i64));
            }
            b'z' => {
                let z = ctl.z;
                self.placements[a].retain(|p| p.z != z);
            }
            _ => {}
        }
        if free {
            let used: std::collections::HashSet<u32> = self.placements.iter().flatten().map(|p| p.image.id).collect();
            let gone: Vec<u32> = match what {
                b'i' if !used.contains(&ctl.id) => vec![ctl.id],
                b'a' | b'0' | 0 => self.images_all_ids().into_iter().filter(|id| !used.contains(id)).collect(),
                _ => Vec::new(),
            };
            for id in gone {
                self.images.remove(id);
            }
        }
        if self.placements[a].len() != before || free {
            self.gfx_changed();
        }
        self.free_unreferenced();
    }

    fn images_all_ids(&self) -> Vec<u32> {
        self.images.ids()
    }
}
