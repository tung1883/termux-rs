//! FFI to libghostty-vt (Ghostty's VT core, C API) used as a benchmark contender, a second conformance
//! oracle, and a prototype backend that fills our renderer-side `Staging` from ghostty's render state.
//! Enabled with `--features ghostty` and `GHOSTTY_LIB_DIR=<dir containing libghostty-vt.a>` (see build.rs).
#![allow(dead_code)]
use std::collections::HashMap;
use std::ffi::c_void;
use termux_core::cell::{attr, flags as cflags, Cell, Color, Style, GRAPHEME_BIT};
use termux_session::Staging;

#[repr(C)]
struct Point {
    tag: i32,
    value: [u64; 2], // union { coordinate{ u16 x; u32 y }; padding }
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct GridRef {
    node: usize,
    x: u16,
    y: u16,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct GStyle {
    fg: [u8; 4],
    bg: [u8; 4],
    ul: [u8; 4],
    flags: u16,
    reserved: u16,
}
#[repr(C)]
struct CellsView {
    ptr: *const u64,
    len: usize,
}
#[repr(C)]
struct CpBuf {
    ptr: *mut u32,
    cap: usize,
    len: usize,
}

extern "C" {
    fn ghostty_terminal_new(alloc: *const c_void, out: *mut *mut c_void, cols: u16, rows: u16) -> i32;
    fn ghostty_terminal_free(t: *mut c_void);
    fn ghostty_terminal_resize(t: *mut c_void, cols: u16, rows: u16, cw: u32, ch: u32) -> i32;
    fn ghostty_terminal_vt_write(t: *mut c_void, data: *const u8, len: usize);
    fn ghostty_terminal_get(t: *mut c_void, data: i32, out: *mut c_void) -> i32;
    fn ghostty_terminal_grid_ref(t: *mut c_void, p: Point, out: *mut GridRef) -> i32;
    fn ghostty_grid_ref_cell(r: *const GridRef, out: *mut u64) -> i32;
    fn ghostty_cell_get(cell: u64, data: i32, out: *mut c_void) -> i32;
    fn ghostty_grid_ref_graphemes(r: *const GridRef, buf: *mut u32, len: usize, written: *mut usize) -> i32;

    fn ghostty_render_state_new(a: *const c_void, out: *mut *mut c_void) -> i32;
    fn ghostty_render_state_free(s: *mut c_void);
    fn ghostty_render_state_update(s: *mut c_void, t: *mut c_void) -> i32;
    fn ghostty_render_state_get(s: *mut c_void, d: i32, out: *mut c_void) -> i32;
    fn ghostty_render_state_clean(s: *mut c_void) -> i32;
    fn ghostty_render_state_row_iterator_new(a: *const c_void, out: *mut *mut c_void) -> i32;
    fn ghostty_render_state_row_iterator_free(i: *mut c_void);
    fn ghostty_render_state_row_iterator_next_dirty(i: *mut c_void, y: *mut u16) -> bool;
    fn ghostty_render_state_row_get(i: *mut c_void, d: i32, out: *mut c_void) -> i32;
    fn ghostty_render_state_row_cells_new(a: *const c_void, out: *mut *mut c_void) -> i32;
    fn ghostty_render_state_row_cells_free(c: *mut c_void);
    fn ghostty_render_state_row_cells_select(c: *mut c_void, x: u16) -> i32;
    fn ghostty_render_state_row_cells_next(c: *mut c_void) -> bool;
    fn ghostty_render_state_row_cells_get(c: *mut c_void, d: i32, out: *mut c_void) -> i32;
}

const DATA_CURSOR_X: i32 = 3;
const DATA_CURSOR_Y: i32 = 4;
const CELL_DATA_WIDE: i32 = 3;
const WIDE_WIDE: i32 = 1;
const WIDE_SPACER_TAIL: i32 = 2;
const WIDE_SPACER_HEAD: i32 = 3;
const TAG_ACTIVE: i32 = 0;

const RS_ROW_ITER: i32 = 4;
const RS_CURSOR_HAS: i32 = 14;
const RS_CURSOR_X: i32 = 15;
const RS_CURSOR_Y: i32 = 16;
const ROW_CELLS: i32 = 3;
const ROW_CELLS_RAW: i32 = 5;
const RC_RAW: i32 = 1;
const RC_STYLE: i32 = 2;
const RC_GLEN: i32 = 3;
const RC_GBUF: i32 = 4;

pub struct Ghostty {
    t: *mut c_void,
    rs: *mut c_void,
    iter: *mut c_void,
    cells: *mut c_void,
    pub cols: usize,
    pub rows: usize,
    /// ghostty style -> our interned style id (ids are append-only, like `Staging.styles`)
    style_map: HashMap<Style, u16>,
}

impl Ghostty {
    pub fn new(cols: usize, rows: usize) -> Ghostty {
        let (mut t, mut rs, mut iter, mut cells) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        unsafe {
            let rc = ghostty_terminal_new(std::ptr::null(), &mut t, cols as u16, rows as u16);
            assert!(rc == 0 && !t.is_null(), "ghostty_terminal_new failed: {rc}");
            assert_eq!(ghostty_render_state_new(std::ptr::null(), &mut rs), 0);
            assert_eq!(ghostty_render_state_row_iterator_new(std::ptr::null(), &mut iter), 0);
            assert_eq!(ghostty_render_state_row_cells_new(std::ptr::null(), &mut cells), 0);
        }
        let g = Ghostty { t, rs, iter, cells, cols, rows, style_map: HashMap::new() };
        g.check_cell_layout();
        g
    }

    /// The packed-cell bit positions are not ABI-stable; verify them against `ghostty_cell_get` on a probe terminal.
    fn check_cell_layout(&self) {
        unsafe {
            let mut p = std::ptr::null_mut();
            assert_eq!(ghostty_terminal_new(std::ptr::null(), &mut p, 10, 2), 0);
            let msg = "\x1b[1;31mA\x1b[0m\u{4e2d}x";
            ghostty_terminal_vt_write(p, msg.as_ptr(), msg.len());
            for (x, want_cp, want_wide, want_style) in [(0u64, 'A' as u64, 0u64, true), (1, 0x4e2d, 1, false), (2, 0, 2, false), (3, 'x' as u64, 0, false)] {
                let pt = Point { tag: TAG_ACTIVE, value: [x, 0] };
                let mut r = GridRef::default();
                assert_eq!(ghostty_terminal_grid_ref(p, pt, &mut r), 0);
                let mut c = 0u64;
                ghostty_grid_ref_cell(&r, &mut c);
                let (cp, w, sid) = (((c >> 2) & 0x1F_FFFF), (c >> 42) & 3, (c >> 26) & 0xFFFF);
                assert!(c & 3 == 0 && cp == want_cp && w == want_wide && (sid != 0) == want_style, "libghostty cell layout changed: x={x} raw={c:#x}");
            }
            ghostty_terminal_free(p);
        }
    }
    pub fn feed(&mut self, data: &[u8]) {
        unsafe { ghostty_terminal_vt_write(self.t, data.as_ptr(), data.len()) }
    }
    pub fn resize(&mut self, cols: usize, rows: usize) {
        unsafe { ghostty_terminal_resize(self.t, cols as u16, rows as u16, 1, 1) };
        self.cols = cols;
        self.rows = rows;
    }
    pub fn cursor(&self) -> (usize, usize) {
        let (mut x, mut y) = (0u16, 0u16);
        unsafe {
            ghostty_terminal_get(self.t, DATA_CURSOR_X, &mut x as *mut u16 as *mut c_void);
            ghostty_terminal_get(self.t, DATA_CURSOR_Y, &mut y as *mut u16 as *mut c_void);
        }
        (y as usize, x as usize)
    }

    fn intern(&mut self, st: &mut Staging, s: Style) -> u16 {
        if let Some(&id) = self.style_map.get(&s) {
            return id;
        }
        if st.styles.len() >= u16::MAX as usize {
            return 0;
        }
        let id = st.styles.len() as u16;
        st.styles.push(s);
        self.style_map.insert(s, id);
        id
    }

    fn convert_style(&mut self, st: &mut Staging, gs: GStyle) -> u16 {
        let f = gs.flags;
        let mut a = 0u16;
        if f & 1 != 0 { a |= attr::BOLD }
        if f & 2 != 0 { a |= attr::ITALIC }
        if f & 4 != 0 { a |= attr::DIM }
        if f & 8 != 0 { a |= attr::BLINK }
        if f & 16 != 0 { a |= attr::INVERSE }
        if f & 32 != 0 { a |= attr::HIDDEN }
        if f & 64 != 0 { a |= attr::STRIKE }
        if f & 128 != 0 { a |= attr::OVERLINE }
        match (f >> 8) & 7 {
            0 => {}
            1 => a |= attr::UNDERLINE,
            2 => a |= attr::DBL_UNDERLINE,
            _ => a |= attr::CURLY_UNDERLINE,
        }
        let style = Style { fg: Self::color(gs.fg), bg: Self::color(gs.bg), ul: Self::color(gs.ul), attrs: a, link: 0 };
        if style == Style::default() { 0 } else { self.intern(st, style) }
    }

    fn color(c: [u8; 4]) -> Color {
        match c[0] {
            1 => Color::indexed(c[1]),
            2 => Color::rgb(c[1], c[2], c[3]),
            _ => Color::DEFAULT,
        }
    }

    /// Prototype of the backend swap: update ghostty's render state, then copy only dirty rows into the
    /// renderer-side `Staging` (cells, interned styles, graphemes, cursor). Same hand-off the real core uses.
    pub fn sync(&mut self, st: &mut Staging) {
        unsafe {
            if st.cols != self.cols || st.rows != self.rows {
                st.cols = self.cols;
                st.rows = self.rows;
                st.cells.clear();
                st.cells.resize(self.cols * self.rows, Cell::EMPTY);
            }
            st.dirty_rows.clear();
            if st.styles.is_empty() {
                st.styles.push(Style::default());
            }
            ghostty_render_state_update(self.rs, self.t);
            let mut iter = self.iter;
            ghostty_render_state_get(self.rs, RS_ROW_ITER, &mut iter as *mut _ as *mut c_void);
            let mut y = 0u16;
            let mut cps = [0u32; 16];
            while ghostty_render_state_row_iterator_next_dirty(self.iter, &mut y) {
                let y = y as usize;
                if y >= self.rows {
                    continue;
                }
                st.dirty_rows.push(y);
                let mut cells = self.cells;
                ghostty_render_state_row_get(self.iter, ROW_CELLS, &mut cells as *mut _ as *mut c_void);
                let mut view = CellsView { ptr: std::ptr::null(), len: 0 };
                ghostty_render_state_row_get(self.iter, ROW_CELLS_RAW, &mut view as *mut _ as *mut c_void);
                let raw = std::slice::from_raw_parts(view.ptr, view.len.min(self.cols));
                let base = y * self.cols;
                // per-row cache: ghostty style ids are page-local, so key on the id within this row only
                let mut cache: [(u16, u16); 8] = [(0, 0); 8];
                let mut ncache = 0usize;
                let mut prev = (u16::MAX, 0u16);
                for (x, &c) in raw.iter().enumerate() {
                    let tag = c & 3;
                    let content = ((c >> 2) & 0xFF_FFFF) as u32;
                    let style_id = ((c >> 26) & 0xFFFF) as u16;
                    let wide = ((c >> 42) & 3) as i32;
                    if wide == WIDE_SPACER_TAIL {
                        st.cells[base + x] = Cell { content: 0, style: 0, flags: cflags::WIDE_TAIL };
                        continue;
                    }
                    if wide == WIDE_SPACER_HEAD {
                        st.cells[base + x] = Cell::EMPTY;
                        continue;
                    }
                    let mut sid = 0u16;
                    let mut text = 0u32;
                    match tag {
                        0 => text = content & 0x1F_FFFF,
                        1 => {
                            ghostty_render_state_row_cells_select(self.cells, x as u16);
                            let mut b = CpBuf { ptr: cps.as_mut_ptr(), cap: 16, len: 0 };
                            ghostty_render_state_row_cells_get(self.cells, RC_GBUF, &mut b as *mut _ as *mut c_void);
                            let s: String = cps[..b.len.min(16)].iter().filter_map(|&c| char::from_u32(c)).collect();
                            let gi = match st.graphemes.iter().position(|g| *g == s) {
                                Some(i) => i,
                                None => {
                                    st.graphemes.push(s);
                                    st.graphemes.len() - 1
                                }
                            };
                            text = GRAPHEME_BIT | gi as u32;
                        }
                        2 | 3 => {
                            // no text, background colour carried in the cell itself
                            let bg = if tag == 2 { Color::indexed(content as u8) } else { Color::rgb(content as u8, (content >> 8) as u8, (content >> 16) as u8) };
                            sid = self.intern(st, Style { bg, ..Style::default() });
                        }
                        _ => {}
                    }
                    if style_id != 0 && tag < 2 {
                        if prev.0 == style_id {
                            sid = prev.1;
                        } else if let Some(&(_, o)) = cache[..ncache].iter().find(|e| e.0 == style_id) {
                            sid = o;
                            prev = (style_id, o);
                        } else {
                            ghostty_render_state_row_cells_select(self.cells, x as u16);
                            let mut gs = GStyle::default();
                            ghostty_render_state_row_cells_get(self.cells, RC_STYLE, &mut gs as *mut _ as *mut c_void);
                            let o = self.convert_style(st, gs);
                            if ncache < cache.len() {
                                cache[ncache] = (style_id, o);
                                ncache += 1;
                            }
                            sid = o;
                            prev = (style_id, o);
                        }
                    }
                    st.cells[base + x] = Cell { content: text, style: sid, flags: if wide == WIDE_WIDE { cflags::WIDE } else { 0 } };
                }
            }
            let (mut cx, mut cy, mut has) = (0u16, 0u16, false);
            ghostty_render_state_get(self.rs, RS_CURSOR_HAS, &mut has as *mut _ as *mut c_void);
            if has {
                ghostty_render_state_get(self.rs, RS_CURSOR_X, &mut cx as *mut _ as *mut c_void);
                ghostty_render_state_get(self.rs, RS_CURSOR_Y, &mut cy as *mut _ as *mut c_void);
                st.cursor.row = cy as usize;
                st.cursor.col = cx as usize;
            }
            ghostty_render_state_clean(self.rs);
        }
    }

    /// Visible (active) rows as text, trailing blanks trimmed, wide-char spacers skipped.
    pub fn rows_text(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.rows);
        for y in 0..self.rows {
            let mut s = String::new();
            for x in 0..self.cols {
                let p = Point { tag: TAG_ACTIVE, value: [(x as u64) | ((y as u64) << 32), 0] };
                let mut r = GridRef::default();
                if unsafe { ghostty_terminal_grid_ref(self.t, p, &mut r) } != 0 {
                    s.push(' ');
                    continue;
                }
                let mut cell = 0u64;
                unsafe { ghostty_grid_ref_cell(&r, &mut cell) };
                let mut wide = 0i32;
                unsafe { ghostty_cell_get(cell, CELL_DATA_WIDE, &mut wide as *mut i32 as *mut c_void) };
                if wide == WIDE_SPACER_TAIL || wide == WIDE_SPACER_HEAD {
                    continue;
                }
                let mut buf = [0u32; 16];
                let mut n = 0usize;
                let rc = unsafe { ghostty_grid_ref_graphemes(&r, buf.as_mut_ptr(), buf.len(), &mut n) };
                if rc == 0 && n > 0 {
                    for &cp in &buf[..n.min(16)] {
                        s.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                    }
                } else {
                    s.push(' ');
                }
            }
            out.push(s.trim_end().to_string());
        }
        out
    }
}

impl Drop for Ghostty {
    fn drop(&mut self) {
        unsafe {
            ghostty_render_state_row_cells_free(self.cells);
            ghostty_render_state_row_iterator_free(self.iter);
            ghostty_render_state_free(self.rs);
            ghostty_terminal_free(self.t)
        }
    }
}
