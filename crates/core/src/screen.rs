//! Terminal screen state machine: consumes parser events, mutates the grid.
use crate::cell::*;
use crate::grid::Grid;
use crate::parser::{Params, Parser, Perform};

pub mod mode {
    pub const APP_CURSOR: u32 = 1 << 0;
    pub const ORIGIN: u32 = 1 << 1;
    pub const AUTOWRAP: u32 = 1 << 2;
    pub const CURSOR_VISIBLE: u32 = 1 << 3;
    pub const MOUSE_X10: u32 = 1 << 4;
    pub const MOUSE_BTN: u32 = 1 << 5; // 1000
    pub const MOUSE_DRAG: u32 = 1 << 6; // 1002
    pub const MOUSE_ANY: u32 = 1 << 7; // 1003
    pub const MOUSE_SGR: u32 = 1 << 8; // 1006
    pub const FOCUS: u32 = 1 << 9;
    pub const BRACKETED_PASTE: u32 = 1 << 10;
    pub const SYNC_OUTPUT: u32 = 1 << 11;
    pub const REVERSE_VIDEO: u32 = 1 << 12;
    pub const APP_KEYPAD: u32 = 1 << 13;
    pub const INSERT: u32 = 1 << 14;
    pub const LNM: u32 = 1 << 15;
    pub const CURSOR_BLINK: u32 = 1 << 16;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub col: usize,
    pub pending_wrap: bool,
}

#[derive(Clone, Copy)]
struct Saved {
    cur: Cursor,
    pen: Style,
    origin: bool,
    charsets: [u8; 2],
    gl: u8,
}

pub struct Screen {
    primary: Grid,
    alt: Grid,
    use_alt: bool,
    cols: usize,
    rows: usize,
    scrollback: usize,
    pub cur: Cursor,
    saved: Option<Saved>,
    saved_for_alt: Option<Saved>,
    pen: Style,
    pen_id: u16,
    blank_id: u16,
    top: usize,
    bottom: usize,
    tabs: Vec<bool>,
    pub modes: u32,
    pub styles: StyleTable,
    pub graphemes: GraphemeTable,
    dirty: Vec<bool>,
    pub any_dirty: bool,
    pub title: String,
    pub title_changed: bool,
    pub bell: bool,
    pub clipboard: Option<Vec<u8>>,
    /// bytes to write back to the PTY (DSR, DA...). Drain with `take_responses`.
    pub responses: Vec<u8>,
    pub cursor_style: u16,
    charsets: [u8; 2],
    gl: u8,
    last_char: Option<char>,
    /// rows scrolled into history since last `take_scroll_counter` (Termux auto-scroll semantics)
    scroll_counter: usize,
    /// authoritative 259-entry ARGB palette: 256 indexed + fg(256) + bg(257) + cursor(258)
    pub palette: Vec<u32>,
    default_palette: Vec<u32>,
    /// bumped whenever `palette` changes (renderer + Java facade resync on change)
    pub palette_gen: u32,
    /// OSC 8 hyperlink URIs; a style's `link` is index+1 into this table
    links: Vec<String>,
    /// set by OSC colour changes so the Java side can refresh its own copy; cleared by `take_colors_changed`
    colors_changed: bool,
}

pub const PALETTE_FG: usize = 256;
pub const PALETTE_BG: usize = 257;
pub const PALETTE_CURSOR: usize = 258;

/// Parse an X11 colour spec: `rgb:R/G/B` (1-4 hex digits per channel) or `#RGB`/`#RRGGBB`/`#RRRRGGGGBBBB`.
pub fn parse_color_spec(spec: &str) -> Option<u32> {
    let scale = |digits: &str| -> Option<u32> {
        if digits.is_empty() || digits.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(digits, 16).ok()?;
        let max = (1u32 << (4 * digits.len())) - 1;
        Some((v * 255 + max / 2) / max)
    };
    if let Some(rest) = spec.strip_prefix("rgb:") {
        let mut it = rest.split('/');
        let (r, g, b) = (scale(it.next()?)?, scale(it.next()?)?, scale(it.next()?)?);
        if it.next().is_some() {
            return None;
        }
        return Some(0xFF00_0000 | r << 16 | g << 8 | b);
    }
    if let Some(h) = spec.strip_prefix('#') {
        if h.len() % 3 != 0 || h.is_empty() || h.len() > 12 {
            return None;
        }
        let n = h.len() / 3;
        let (r, g, b) = (scale(&h[0..n])?, scale(&h[n..2 * n])?, scale(&h[2 * n..])?);
        return Some(0xFF00_0000 | r << 16 | g << 8 | b);
    }
    None
}

fn format_color_reply(c: u32) -> String {
    let (r, g, b) = ((c >> 16) & 0xFF, (c >> 8) & 0xFF, c & 0xFF);
    format!("rgb:{:04x}/{:04x}/{:04x}", r * 257, g * 257, b * 257)
}

fn default_palette() -> Vec<u32> {
    // sensible default until Java supplies the theme: xterm-ish 16 + cube + grays, white on black
    let base16: [u32; 16] = [
        0x000000, 0xcd0000, 0x00cd00, 0xcdcd00, 0x6495ed, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f, 0xff0000, 0x00ff00,
        0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
    ];
    let mut p = Vec::with_capacity(259);
    for c in base16 {
        p.push(0xFF00_0000 | c);
    }
    for i in 16..232u32 {
        let n = i - 16;
        let c = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
        p.push(0xFF00_0000 | c(n / 36) << 16 | c((n / 6) % 6) << 8 | c(n % 6));
    }
    for i in 232..256u32 {
        let v = 8 + 10 * (i - 232);
        p.push(0xFF00_0000 | v << 16 | v << 8 | v);
    }
    p.push(0xFFFF_FFFF); // fg
    p.push(0xFF00_0000); // bg
    p.push(0xFFFF_FFFF); // cursor
    p
}

fn default_tabs(cols: usize) -> Vec<bool> {
    (0..cols).map(|c| c % 8 == 0).collect()
}

impl Screen {
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Screen {
        let cols = cols.max(1);
        let rows = rows.max(1);
        Screen {
            primary: Grid::new(cols, rows, scrollback),
            alt: Grid::new(cols, rows, 0),
            use_alt: false,
            cols,
            rows,
            scrollback,
            cur: Cursor::default(),
            saved: None,
            saved_for_alt: None,
            pen: Style::default(),
            pen_id: 0,
            blank_id: 0,
            top: 0,
            bottom: rows - 1,
            tabs: default_tabs(cols),
            modes: mode::AUTOWRAP | mode::CURSOR_VISIBLE,
            styles: StyleTable::default(),
            graphemes: GraphemeTable::default(),
            dirty: vec![true; rows],
            any_dirty: true,
            title: String::new(),
            title_changed: false,
            bell: false,
            clipboard: None,
            responses: Vec::new(),
            cursor_style: 0,
            charsets: [b'B', b'B'],
            gl: 0,
            last_char: None,
            scroll_counter: 0,
            palette: default_palette(),
            default_palette: default_palette(),
            palette_gen: 1,
            links: Vec::new(),
            colors_changed: false,
        }
    }

    // ---- accessors ---------------------------------------------------------------------------
    pub fn cols(&self) -> usize {
        self.cols
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    pub fn is_alt(&self) -> bool {
        self.use_alt
    }
    #[inline]
    fn g(&mut self) -> &mut Grid {
        if self.use_alt { &mut self.alt } else { &mut self.primary }
    }
    #[inline]
    fn gr(&self) -> &Grid {
        if self.use_alt { &self.alt } else { &self.primary }
    }
    pub fn row(&self, r: usize) -> &[Cell] {
        self.gr().row(r)
    }
    pub fn scrollback_len(&self) -> usize {
        self.gr().scrollback_len()
    }
    pub fn scrollback_line(&self, l: usize) -> &[Cell] {
        self.gr().line(l)
    }
    /// Replace the palette (Java theme). Also becomes the reset target for OSC 104/110/111/112.
    pub fn set_palette(&mut self, argb: &[i32]) {
        for (i, c) in argb.iter().take(259).enumerate() {
            self.palette[i] = *c as u32 | 0xFF00_0000;
        }
        self.default_palette = self.palette.clone();
        self.palette_gen = self.palette_gen.wrapping_add(1);
        self.touch_all();
    }
    /// Hyperlink (OSC 8) under external row `y` (0 = first screen row, negative = history), column `x`.
    pub fn link_at(&self, y: i32, x: usize) -> Option<&str> {
        let l = self.ext_line(y)?;
        let cells = self.gr().line(l);
        let mut x = x.min(cells.len().saturating_sub(1));
        if cells[x].is_wide_tail() && x > 0 {
            x -= 1;
        }
        let id = self.styles.get(cells[x].style).link;
        if id == 0 { None } else { self.links.get(id as usize - 1).map(|s| s.as_str()) }
    }
    fn set_link(&mut self, uri: &str) {
        const MAX_LINKS: usize = 4096;
        if uri.is_empty() {
            self.pen.link = 0;
        } else if uri.len() <= 2048 {
            let id = match self.links.iter().position(|l| l == uri) {
                Some(i) => i + 1,
                None if self.links.len() < MAX_LINKS => {
                    self.links.push(uri.to_string());
                    self.links.len()
                }
                None => 0, // table full: drop the link rather than grow without bound
            };
            self.pen.link = id as u32;
        }
        self.update_pen();
    }
    pub fn take_colors_changed(&mut self) -> bool {
        core::mem::take(&mut self.colors_changed)
    }
    fn palette_changed(&mut self) {
        self.palette_gen = self.palette_gen.wrapping_add(1);
        self.colors_changed = true;
        self.touch_all();
    }
    pub fn take_scroll_counter(&mut self) -> usize {
        core::mem::take(&mut self.scroll_counter)
    }
    /// Row `r` of the viewport scrolled `top_row` (<= 0) lines into history.
    pub fn view_row(&self, top_row: i32, r: usize) -> &[Cell] {
        let g = self.gr();
        let l = (g.scrollback_len() as i64 + top_row.min(0) as i64 + r as i64).max(0) as usize;
        g.line(l.min(g.total_lines() - 1))
    }
    /// Number of history rows available above the active screen.
    pub fn transcript_rows(&self) -> usize {
        self.gr().scrollback_len()
    }
    fn ext_line(&self, y: i32) -> Option<usize> {
        let g = self.gr();
        let l = g.scrollback_len() as i64 + y as i64;
        if l < 0 || l >= g.total_lines() as i64 { None } else { Some(l as usize) }
    }
    /// Text in the rectangle-ish selection (Termux semantics: rows are "external" rows, 0 = first
    /// active row, negative = history; x2 inclusive on the last row). Wrapped lines are joined.
    pub fn text_range(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> String {
        let mut out = String::new();
        let cols = self.cols as i32;
        for y in y1..=y2 {
            let Some(l) = self.ext_line(y) else { continue };
            let from = if y == y1 { x1.max(0) } else { 0 };
            let to = if y == y2 { (x2 + 1).min(cols) } else { cols };
            let cells = self.gr().line(l);
            let mut s = String::new();
            for c in &cells[(from as usize).min(cells.len())..(to.max(from) as usize).min(cells.len())] {
                if c.is_wide_tail() {
                    continue;
                }
                if c.content == 0 {
                    s.push(' ');
                } else if c.content & GRAPHEME_BIT != 0 {
                    s.push_str(self.graphemes.get(c.content).unwrap_or(""));
                } else {
                    s.push(char::from_u32(c.content).unwrap_or('\u{FFFD}'));
                }
            }
            let wrapped = self.gr().line_wrapped(l);
            if !wrapped || y == y2 {
                s.truncate(s.trim_end().len());
            }
            out.push_str(&s);
            if y != y2 && !wrapped {
                out.push('\n');
            }
        }
        out
    }
    /// All history + screen as text (trailing blank lines trimmed).
    pub fn transcript_text(&self) -> String {
        let g = self.gr();
        let first = -(g.scrollback_len() as i32);
        let mut t = self.text_range(0, first, self.cols as i32 - 1, self.rows as i32 - 1);
        t.truncate(t.trim_end().len());
        t
    }
    /// Start/end columns of the word around (x, y) (external row), for double-tap select.
    pub fn word_at(&self, x: i32, y: i32) -> (i32, i32) {
        let Some(l) = self.ext_line(y) else { return (x, x) };
        let cells = self.gr().line(l);
        let is_sep = |c: &Cell| c.content == 0 || c.content == ' ' as u32;
        let x = (x.max(0) as usize).min(cells.len() - 1);
        if is_sep(&cells[x]) {
            return (x as i32, x as i32);
        }
        let (mut a, mut b) = (x, x);
        while a > 0 && !is_sep(&cells[a - 1]) {
            a -= 1;
        }
        while b + 1 < cells.len() && !is_sep(&cells[b + 1]) {
            b += 1;
        }
        (a as i32, b as i32)
    }
    pub fn memory_bytes(&self) -> usize {
        self.primary.bytes() + self.alt.bytes()
    }
    pub fn row_text(&self, r: usize) -> String {
        self.cells_text(self.row(r))
    }
    fn cells_text(&self, cells: &[Cell]) -> String {
        let mut s = String::new();
        for c in cells {
            if c.is_wide_tail() {
                continue;
            }
            if c.content == 0 {
                s.push(' ');
            } else if c.content & GRAPHEME_BIT != 0 {
                s.push_str(self.graphemes.get(c.content).unwrap_or("?"));
            } else {
                s.push(char::from_u32(c.content).unwrap_or('\u{FFFD}'));
            }
        }
        s.trim_end().to_string()
    }
    pub fn visible_text(&self) -> Vec<String> {
        (0..self.rows).map(|r| self.row_text(r)).collect()
    }
    pub fn take_responses(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.responses)
    }
    /// Collect dirty visible rows and clear the flags.
    pub fn take_dirty(&mut self, out: &mut Vec<usize>) {
        out.clear();
        if !self.any_dirty {
            return;
        }
        for (i, d) in self.dirty.iter_mut().enumerate() {
            if *d {
                out.push(i);
                *d = false;
            }
        }
        self.any_dirty = false;
    }
    fn touch(&mut self, r: usize) {
        self.dirty[r] = true;
        self.any_dirty = true;
    }
    pub fn mark_all_dirty(&mut self) {
        self.touch_all();
    }
    fn touch_all(&mut self) {
        self.dirty.fill(true);
        self.any_dirty = true;
    }
    fn has(&self, m: u32) -> bool {
        self.modes & m != 0
    }

    // ---- pen / blank -------------------------------------------------------------------------
    fn update_pen(&mut self) {
        self.pen_id = self.styles.intern(self.pen);
        let b = Style { bg: self.pen.bg, ..Style::default() };
        self.blank_id = self.styles.intern(b);
    }
    fn blank(&self) -> Cell {
        Cell { content: 0, style: self.blank_id, flags: 0 }
    }

    // ---- cursor ------------------------------------------------------------------------------
    fn move_to(&mut self, row: usize, col: usize) {
        self.cur.row = row.min(self.rows - 1);
        self.cur.col = col.min(self.cols - 1);
        self.cur.pending_wrap = false;
    }
    fn region(&self) -> (usize, usize) {
        if self.has(mode::ORIGIN) { (self.top, self.bottom) } else { (0, self.rows - 1) }
    }

    // ---- scrolling ---------------------------------------------------------------------------
    fn scroll_up(&mut self, n: usize) {
        let (top, bottom) = (self.top, self.bottom);
        let h = bottom - top + 1;
        let n = n.min(h);
        let blank = self.blank();
        if top == 0 && bottom == self.rows - 1 {
            for _ in 0..n {
                self.g().scroll_up_full(blank);
            }
            if !self.use_alt {
                self.scroll_counter += n;
            }
        } else {
            self.g().move_rows(top + n, top, h - n);
            for r in bottom + 1 - n..=bottom {
                self.g().clear_row(r, blank);
            }
        }
        self.touch_all();
    }
    fn scroll_down(&mut self, n: usize) {
        let (top, bottom) = (self.top, self.bottom);
        let h = bottom - top + 1;
        let n = n.min(h);
        let blank = self.blank();
        self.g().move_rows(top, top + n, h - n);
        for r in top..top + n {
            self.g().clear_row(r, blank);
        }
        self.touch_all();
    }
    fn index(&mut self) {
        if self.cur.row == self.bottom {
            self.scroll_up(1);
        } else if self.cur.row < self.rows - 1 {
            self.cur.row += 1;
        }
        self.cur.pending_wrap = false;
    }
    fn reverse_index(&mut self) {
        if self.cur.row == self.top {
            self.scroll_down(1);
        } else if self.cur.row > 0 {
            self.cur.row -= 1;
        }
        self.cur.pending_wrap = false;
    }
    fn wrap_line(&mut self) {
        let r = self.cur.row;
        self.g().set_wrapped(r, true);
        self.index();
        self.cur.col = 0;
        self.cur.pending_wrap = false;
    }

    // ---- writing cells -----------------------------------------------------------------------
    /// If overwriting cell `col` would split a wide char, blank the other half.
    fn fix_wide_at(&mut self, row: usize, col: usize) {
        let blank = self.blank();
        let cols = self.cols;
        let cells = self.g().row_mut(row);
        let f = cells[col].flags;
        if f & flags::WIDE_TAIL != 0 && col > 0 {
            cells[col - 1] = blank;
        }
        if f & flags::WIDE != 0 && col + 1 < cols {
            cells[col + 1] = blank;
        }
    }

    fn print_ascii(&mut self, mut b: &[u8]) {
        while !b.is_empty() {
            if self.cur.pending_wrap {
                self.wrap_line();
            }
            let (row, col) = (self.cur.row, self.cur.col);
            let n = b.len().min(self.cols - col);
            let style = self.pen_id;
            self.fix_wide_at(row, col);
            self.fix_wide_at(row, col + n - 1);
            let cells = &mut self.g().row_mut(row)[col..col + n];
            for (c, &x) in cells.iter_mut().zip(b) {
                *c = Cell { content: x as u32, style, flags: 0 };
            }
            self.last_char = Some(b[n - 1] as char);
            self.touch(row);
            if col + n >= self.cols {
                self.cur.col = self.cols - 1;
                self.cur.pending_wrap = self.has(mode::AUTOWRAP);
            } else {
                self.cur.col = col + n;
            }
            b = &b[n..];
        }
    }

    fn map_charset(&self, c: char) -> char {
        if self.charsets[self.gl as usize] == b'0' {
            // DEC special graphics
            return match c {
                '`' => '◆', 'a' => '▒', 'b' => '␉', 'c' => '␌', 'd' => '␍', 'e' => '␊', 'h' => '␤', 'i' => '␋', '_' => ' ', 'f' => '°', 'g' => '±', 'j' => '┘', 'k' => '┐', 'l' => '┌',
                'm' => '└', 'n' => '┼', 'o' => '⎺', 'p' => '⎻', 'q' => '─', 'r' => '⎼', 's' => '⎽',
                't' => '├', 'u' => '┤', 'v' => '┴', 'w' => '┬', 'x' => '│', 'y' => '≤', 'z' => '≥',
                '{' => 'π', '|' => '≠', '}' => '£', '~' => '·', _ => c,
            };
        }
        c
    }

    fn print_char(&mut self, c: char) {
        let c = self.map_charset(c);
        let w = char_width(c);
        self.last_char = Some(c);
        if w == 0 {
            // combine with previous cell
            let (row, mut col) = (self.cur.row, self.cur.col);
            if !self.cur.pending_wrap {
                if col == 0 {
                    return;
                }
                col -= 1;
            }
            let cells = self.gr().row(row);
            if cells[col].is_wide_tail() && col > 0 {
                col -= 1;
            }
            let prev = cells[col];
            if prev.content == 0 {
                return;
            }
            let mut s = if prev.content & GRAPHEME_BIT != 0 {
                self.graphemes.get(prev.content).unwrap_or("").to_string()
            } else {
                char::from_u32(prev.content).map(String::from).unwrap_or_default()
            };
            s.push(c);
            let id = self.graphemes.intern(&s);
            self.g().row_mut(row)[col].content = id;
            self.touch(row);
            return;
        }
        let w = (w as usize).min(self.cols); // 1-column terminals: wide chars degrade to narrow
        if self.cur.pending_wrap {
            self.wrap_line();
        }
        if self.cur.col + w > self.cols {
            if self.has(mode::AUTOWRAP) {
                let (r, cc) = (self.cur.row, self.cur.col);
                let blank = self.blank();
                self.g().row_mut(r)[cc] = blank;
                self.wrap_line();
            } else {
                return;
            }
        }
        let (row, col) = (self.cur.row, self.cur.col);
        if self.has(mode::INSERT) {
            let blank = self.blank();
            let cols = self.cols;
            let cells = self.g().row_mut(row);
            cells.copy_within(col..cols - w, col + w);
            cells[col..col + w].fill(blank);
        }
        let style = self.pen_id;
        self.fix_wide_at(row, col);
        if w == 2 {
            self.fix_wide_at(row, col + 1);
        }
        let cells = self.g().row_mut(row);
        if w == 2 {
            cells[col] = Cell { content: c as u32, style, flags: flags::WIDE };
            cells[col + 1] = Cell { content: 0, style, flags: flags::WIDE_TAIL };
        } else {
            cells[col] = Cell { content: c as u32, style, flags: 0 };
        }
        self.touch(row);
        if col + w >= self.cols {
            self.cur.col = self.cols - 1;
            self.cur.pending_wrap = self.has(mode::AUTOWRAP);
        } else {
            self.cur.col = col + w;
        }
    }

    // ---- erase / insert / delete -------------------------------------------------------------
    fn erase_cells(&mut self, row: usize, from: usize, to: usize) {
        if from >= to {
            return;
        }
        let blank = self.blank();
        self.fix_wide_at(row, from);
        self.fix_wide_at(row, to - 1);
        self.g().row_mut(row)[from..to].fill(blank);
        self.touch(row);
    }
    fn erase_rows(&mut self, from: usize, to: usize) {
        let blank = self.blank();
        for r in from..to {
            self.g().clear_row(r, blank);
            self.touch(r);
        }
    }
    fn erase_display(&mut self, m: u16) {
        let (row, col, cols, rows) = (self.cur.row, self.cur.col, self.cols, self.rows);
        match m {
            0 => {
                self.erase_cells(row, col, cols);
                self.erase_rows(row + 1, rows);
            }
            1 => {
                self.erase_rows(0, row);
                self.erase_cells(row, 0, col + 1);
            }
            2 => self.erase_rows(0, rows),
            3 => {
                if !self.use_alt {
                    self.primary.drop_scrollback();
                }
            }
            _ => {}
        }
    }
    fn erase_line(&mut self, m: u16) {
        let (row, col, cols) = (self.cur.row, self.cur.col, self.cols);
        match m {
            0 => self.erase_cells(row, col, cols),
            1 => self.erase_cells(row, 0, col + 1),
            2 => self.erase_cells(row, 0, cols),
            _ => {}
        }
    }
    fn insert_chars(&mut self, n: usize) {
        let (row, col, cols) = (self.cur.row, self.cur.col, self.cols);
        let n = n.min(cols - col);
        let blank = self.blank();
        self.fix_wide_at(row, col);
        let cells = self.g().row_mut(row);
        cells.copy_within(col..cols - n, col + n);
        cells[col..col + n].fill(blank);
        self.touch(row);
        self.cur.pending_wrap = false;
    }
    fn delete_chars(&mut self, n: usize) {
        let (row, col, cols) = (self.cur.row, self.cur.col, self.cols);
        let n = n.min(cols - col);
        let blank = self.blank();
        self.fix_wide_at(row, col);
        let cells = self.g().row_mut(row);
        cells.copy_within(col + n..cols, col);
        cells[cols - n..].fill(blank);
        self.touch(row);
        self.cur.pending_wrap = false;
    }
    fn insert_lines(&mut self, n: usize) {
        let row = self.cur.row;
        if row < self.top || row > self.bottom {
            return;
        }
        let n = n.min(self.bottom - row + 1);
        let blank = self.blank();
        let bottom = self.bottom;
        self.g().move_rows(row, row + n, bottom - row + 1 - n);
        for r in row..row + n {
            self.g().clear_row(r, blank);
        }
        self.touch_all();
        self.cur.col = 0;
        self.cur.pending_wrap = false;
    }
    fn delete_lines(&mut self, n: usize) {
        let row = self.cur.row;
        if row < self.top || row > self.bottom {
            return;
        }
        let n = n.min(self.bottom - row + 1);
        let blank = self.blank();
        let bottom = self.bottom;
        self.g().move_rows(row + n, row, bottom - row + 1 - n);
        for r in bottom + 1 - n..=bottom {
            self.g().clear_row(r, blank);
        }
        self.touch_all();
        self.cur.col = 0;
        self.cur.pending_wrap = false;
    }

    // ---- tabs --------------------------------------------------------------------------------
    fn tab_forward(&mut self, n: usize) {
        let mut c = self.cur.col;
        for _ in 0..n {
            c += 1;
            while c < self.cols - 1 && !self.tabs[c] {
                c += 1;
            }
            if c >= self.cols - 1 {
                c = self.cols - 1;
                break;
            }
        }
        self.cur.col = c;
        self.cur.pending_wrap = false;
    }
    fn tab_back(&mut self, n: usize) {
        let mut c = self.cur.col;
        for _ in 0..n {
            if c == 0 {
                break;
            }
            c -= 1;
            while c > 0 && !self.tabs[c] {
                c -= 1;
            }
        }
        self.cur.col = c;
        self.cur.pending_wrap = false;
    }

    // ---- save / restore / reset --------------------------------------------------------------
    fn save(&self) -> Saved {
        Saved { cur: self.cur, pen: self.pen, origin: self.has(mode::ORIGIN), charsets: self.charsets, gl: self.gl }
    }
    fn restore(&mut self, s: Saved) {
        self.cur = s.cur;
        self.cur.row = self.cur.row.min(self.rows - 1);
        self.cur.col = self.cur.col.min(self.cols - 1);
        self.pen = s.pen;
        self.update_pen();
        if s.origin { self.modes |= mode::ORIGIN } else { self.modes &= !mode::ORIGIN }
        self.charsets = s.charsets;
        self.gl = s.gl;
    }
    pub fn reset(&mut self) {
        let (c, r, s) = (self.cols, self.rows, self.scrollback);
        let styles = core::mem::take(&mut self.styles);
        let graphemes = core::mem::take(&mut self.graphemes);
        *self = Screen::new(c, r, s);
        self.styles = styles;
        self.graphemes = graphemes;
    }

    fn set_alt(&mut self, on: bool, clear: bool) {
        if on == self.use_alt {
            return;
        }
        self.use_alt = on;
        if on && clear {
            let blank = self.blank();
            for r in 0..self.rows {
                self.alt.clear_row(r, blank);
            }
        }
        self.touch_all();
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        // reflow the primary screen (wrapped lines re-wrap to the new width); the alternate screen is just cleared
        let cursor_line = self.primary.scrollback_len() + self.cur.row;
        let (g, row, col) = self.primary.reflow(cols, rows, self.scrollback, cursor_line, self.cur.col + self.cur.pending_wrap as usize);
        self.primary = g;
        self.cur.row = row;
        self.cur.col = col;
        self.alt = Grid::new(cols, rows, 0);
        self.cols = cols;
        self.rows = rows;
        self.top = 0;
        self.bottom = rows - 1;
        self.tabs = default_tabs(cols);
        self.cur.row = self.cur.row.min(rows - 1);
        self.cur.col = self.cur.col.min(cols - 1);
        self.cur.pending_wrap = false;
        self.saved = None;
        self.saved_for_alt = None;
        self.dirty = vec![true; rows];
        self.any_dirty = true;
    }

    // ---- SGR ---------------------------------------------------------------------------------
    fn sgr(&mut self, p: &Params) {
        if p.is_empty() {
            self.pen = Style::default();
            self.update_pen();
            return;
        }
        let mut i = 0;
        let n = p.len();
        while i < n {
            let code = p.raw(i);
            i += 1;
            match code {
                0 => self.pen = Style::default(),
                1 => self.pen.attrs |= attr::BOLD,
                2 => self.pen.attrs |= attr::DIM,
                3 => self.pen.attrs |= attr::ITALIC,
                4 => {
                    if i < n && p.is_sub(i) {
                        let s = p.raw(i);
                        i += 1;
                        self.pen.attrs &= !(attr::UNDERLINE | attr::DBL_UNDERLINE | attr::CURLY_UNDERLINE);
                        match s {
                            0 => {}
                            2 => self.pen.attrs |= attr::DBL_UNDERLINE,
                            3 => self.pen.attrs |= attr::CURLY_UNDERLINE,
                            _ => self.pen.attrs |= attr::UNDERLINE,
                        }
                    } else {
                        self.pen.attrs |= attr::UNDERLINE;
                    }
                }
                5 | 6 => self.pen.attrs |= attr::BLINK,
                7 => self.pen.attrs |= attr::INVERSE,
                8 => self.pen.attrs |= attr::HIDDEN,
                9 => self.pen.attrs |= attr::STRIKE,
                21 => self.pen.attrs |= attr::DBL_UNDERLINE,
                22 => self.pen.attrs &= !(attr::BOLD | attr::DIM),
                23 => self.pen.attrs &= !attr::ITALIC,
                24 => self.pen.attrs &= !(attr::UNDERLINE | attr::DBL_UNDERLINE | attr::CURLY_UNDERLINE),
                25 => self.pen.attrs &= !attr::BLINK,
                27 => self.pen.attrs &= !attr::INVERSE,
                28 => self.pen.attrs &= !attr::HIDDEN,
                29 => self.pen.attrs &= !attr::STRIKE,
                30..=37 => self.pen.fg = Color::indexed((code - 30) as u8),
                38 | 48 | 58 => {
                    let (color, used) = parse_extended_color(p, i);
                    i += used;
                    if let Some(c) = color {
                        match code {
                            38 => self.pen.fg = c,
                            48 => self.pen.bg = c,
                            _ => self.pen.ul = c,
                        }
                    }
                }
                39 => self.pen.fg = Color::DEFAULT,
                40..=47 => self.pen.bg = Color::indexed((code - 40) as u8),
                49 => self.pen.bg = Color::DEFAULT,
                53 => self.pen.attrs |= attr::OVERLINE,
                55 => self.pen.attrs &= !attr::OVERLINE,
                59 => self.pen.ul = Color::DEFAULT,
                90..=97 => self.pen.fg = Color::indexed((code - 90 + 8) as u8),
                100..=107 => self.pen.bg = Color::indexed((code - 100 + 8) as u8),
                _ => {}
            }
        }
        self.update_pen();
    }

    // ---- modes -------------------------------------------------------------------------------
    fn set_dec_mode(&mut self, m: u16, on: bool) {
        let bit = match m {
            1 => mode::APP_CURSOR,
            5 => mode::REVERSE_VIDEO,
            6 => {
                if on {
                    self.modes |= mode::ORIGIN;
                    self.move_to(self.top, 0);
                } else {
                    self.modes &= !mode::ORIGIN;
                    self.move_to(0, 0);
                }
                return;
            }
            3 => {
                // DECCOLM: the window size is the host's business (we don't resize), but the side effects
                // are required by vttest/xterm: clear the screen, home the cursor, reset the scroll region.
                let blank = self.blank();
                for r in 0..self.rows {
                    self.g().clear_row(r, blank);
                }
                self.top = 0;
                self.bottom = self.rows - 1;
                self.modes &= !mode::ORIGIN;
                self.move_to(0, 0);
                self.touch_all();
                return;
            }
            7 => mode::AUTOWRAP,
            9 => mode::MOUSE_X10,
            12 => mode::CURSOR_BLINK,
            25 => mode::CURSOR_VISIBLE,
            1000 => mode::MOUSE_BTN,
            1002 => mode::MOUSE_DRAG,
            1003 => mode::MOUSE_ANY,
            1004 => mode::FOCUS,
            1006 => mode::MOUSE_SGR,
            2004 => mode::BRACKETED_PASTE,
            2026 => mode::SYNC_OUTPUT,
            47 | 1047 => {
                self.set_alt(on, on);
                return;
            }
            1049 => {
                if on {
                    self.saved_for_alt = Some(self.save());
                    self.set_alt(true, true);
                } else {
                    self.set_alt(false, false);
                    if let Some(s) = self.saved_for_alt.take() {
                        self.restore(s);
                    }
                }
                return;
            }
            _ => return,
        };
        if on { self.modes |= bit } else { self.modes &= !bit }
    }
    fn set_ansi_mode(&mut self, m: u16, on: bool) {
        let bit = match m {
            4 => mode::INSERT,
            20 => mode::LNM,
            _ => return,
        };
        if on { self.modes |= bit } else { self.modes &= !bit }
    }

    fn respond(&mut self, s: &str) {
        self.responses.extend_from_slice(s.as_bytes());
    }
}

fn parse_extended_color(p: &Params, i: usize) -> (Option<Color>, usize) {
    let n = p.len();
    if i >= n {
        return (None, 0);
    }
    if p.is_sub(i) {
        // colon form: the kind is the first sub-param; consume all following sub-params
        // (the kind param itself is flagged as sub of the 38/48/58 param)
        let mut j = i;
        while j < n && p.is_sub(j) {
            j += 1;
        }
        let list: Vec<u16> = (i..j).map(|k| p.raw(k)).collect();
        let used = j - i;
        let c = match list[0] {
            5 if list.len() >= 2 => Some(Color::indexed(list[1] as u8)),
            2 if list.len() >= 5 => Some(Color::rgb(list[2] as u8, list[3] as u8, list[4] as u8)),
            2 if list.len() == 4 => Some(Color::rgb(list[1] as u8, list[2] as u8, list[3] as u8)),
            _ => None,
        };
        return (c, used);
    }
    match p.raw(i) {
        5 if i + 1 < n => (Some(Color::indexed(p.raw(i + 1) as u8)), 2),
        2 if i + 3 < n => (Some(Color::rgb(p.raw(i + 1) as u8, p.raw(i + 2) as u8, p.raw(i + 3) as u8)), 4),
        _ => (None, n - i),
    }
}

impl Perform for Screen {
    fn print(&mut self, s: &str) {
        if s.is_ascii() && !self.has(mode::INSERT) && self.charsets[self.gl as usize] == b'B' {
            self.print_ascii(s.as_bytes());
        } else {
            for c in s.chars() {
                self.print_char(c);
            }
        }
    }

    fn execute(&mut self, b: u8) {
        match b {
            0x07 => self.bell = true,
            0x08 => {
                self.cur.col = self.cur.col.saturating_sub(1);
                self.cur.pending_wrap = false;
            }
            0x09 => self.tab_forward(1),
            0x0A | 0x0B | 0x0C => {
                self.index();
                if self.has(mode::LNM) {
                    self.cur.col = 0;
                }
            }
            0x0D => {
                self.cur.col = 0;
                self.cur.pending_wrap = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            _ => {}
        }
    }

    fn esc(&mut self, inter: &[u8], b: u8) {
        match (inter, b) {
            ([], b'7') => self.saved = Some(self.save()),
            ([], b'8') => {
                if let Some(s) = self.saved {
                    self.restore(s)
                }
            }
            ([], b'D') => self.index(),
            ([], b'E') => {
                self.index();
                self.cur.col = 0;
            }
            ([], b'M') => self.reverse_index(),
            ([], b'H') => self.tabs[self.cur.col] = true,
            ([], b'c') => self.reset(),
            ([], b'=') => self.modes |= mode::APP_KEYPAD,
            ([], b'>') => self.modes &= !mode::APP_KEYPAD,
            ([b'('], c) => self.charsets[0] = c,
            ([b')'], c) => self.charsets[1] = c,
            ([b'#'], b'8') => {
                let style = self.pen_id;
                for r in 0..self.rows {
                    self.g().row_mut(r).fill(Cell { content: 'E' as u32, style, flags: 0 });
                }
                self.touch_all();
            }
            _ => {}
        }
    }

    fn csi(&mut self, p: &Params, inter: &[u8], ignored: bool, action: u8) {
        if ignored {
            return;
        }
        let a = |i: usize| p.get(i, 1) as usize;
        let (row, col) = (self.cur.row, self.cur.col);
        match (inter, action) {
            ([], b'A') => {
                let top = if row >= self.top { self.top } else { 0 };
                self.move_to(row.saturating_sub(a(0)).max(top), col);
            }
            ([], b'B') => {
                let bot = if row <= self.bottom { self.bottom } else { self.rows - 1 };
                self.move_to((row + a(0)).min(bot), col);
            }
            ([], b'C') | ([], b'a') => self.move_to(row, col + a(0)),
            ([], b'D') => self.move_to(row, col.saturating_sub(a(0))),
            ([], b'E') => {
                let bot = if row <= self.bottom { self.bottom } else { self.rows - 1 };
                self.move_to((row + a(0)).min(bot), 0);
            }
            ([], b'F') => {
                let top = if row >= self.top { self.top } else { 0 };
                self.move_to(row.saturating_sub(a(0)).max(top), 0);
            }
            ([], b'G') | ([], b'`') => self.move_to(row, a(0) - 1),
            ([], b'H') | ([], b'f') => {
                let (t, b) = self.region();
                let r = (t + a(0) - 1).min(b);
                self.move_to(r, a(1) - 1);
            }
            ([], b'd') => {
                let (t, b) = self.region();
                self.move_to((t + a(0) - 1).min(b), col);
            }
            ([], b'e') => self.move_to((row + a(0)).min(self.rows - 1), col),
            ([], b'J') => self.erase_display(p.raw(0)),
            ([], b'K') => self.erase_line(p.raw(0)),
            ([], b'L') => self.insert_lines(a(0)),
            ([], b'M') => self.delete_lines(a(0)),
            ([], b'@') => self.insert_chars(a(0)),
            ([], b'P') => self.delete_chars(a(0)),
            ([], b'X') => {
                let n = a(0).min(self.cols - col);
                self.erase_cells(row, col, col + n);
            }
            ([], b'S') => self.scroll_up(a(0)),
            ([], b'T') => self.scroll_down(a(0)),
            ([], b'b') => {
                if let Some(c) = self.last_char {
                    let n = a(0).min(65535);
                    let s: String = core::iter::repeat(c).take(n).collect();
                    Perform::print(self, &s);
                }
            }
            ([], b'g') => match p.raw(0) {
                0 => self.tabs[col] = false,
                3 => self.tabs.fill(false),
                _ => {}
            },
            ([], b'I') => self.tab_forward(a(0)),
            ([], b'Z') => self.tab_back(a(0)),
            ([], b'm') => self.sgr(p),
            ([], b'r') => {
                let t = a(0) - 1;
                let b = if p.raw(1) == 0 { self.rows - 1 } else { (p.raw(1) as usize - 1).min(self.rows - 1) };
                if t < b {
                    self.top = t;
                    self.bottom = b;
                    let r = if self.has(mode::ORIGIN) { t } else { 0 };
                    self.move_to(r, 0);
                }
            }
            ([], b's') => self.saved = Some(self.save()),
            ([], b'u') => {
                if let Some(s) = self.saved {
                    self.restore(s)
                }
            }
            ([], b'n') => match p.raw(0) {
                5 => self.respond("\x1b[0n"),
                6 => {
                    let r = if self.has(mode::ORIGIN) { row.saturating_sub(self.top) } else { row };
                    let s = format!("\x1b[{};{}R", r + 1, col + 1);
                    self.respond(&s);
                }
                _ => {}
            },
            ([], b'c') => {
                if p.raw(0) == 0 {
                    self.respond("\x1b[?62;22c")
                }
            }
            ([b'>'], b'c') => self.respond("\x1b[>1;10;0c"),
            ([], b'h') => {
                for &m in p.as_slice() {
                    self.set_ansi_mode(m, true)
                }
            }
            ([], b'l') => {
                for &m in p.as_slice() {
                    self.set_ansi_mode(m, false)
                }
            }
            ([b'?'], b'h') => {
                for &m in p.as_slice() {
                    self.set_dec_mode(m, true)
                }
            }
            ([b'?'], b'l') => {
                for &m in p.as_slice() {
                    self.set_dec_mode(m, false)
                }
            }
            ([b' '], b'q') => self.cursor_style = p.raw(0),
            ([b'!'], b'p') => self.reset(),
            _ => {}
        }
    }

    fn osc(&mut self, payload: &[u8], bell: bool) {
        let mut it = payload.splitn(2, |&b| b == b';');
        let cmd = it.next().unwrap_or(&[]);
        let rest = it.next().unwrap_or(&[]);
        let st = if bell { "\x07" } else { "\x1b\\" };
        match cmd {
            b"0" | b"1" | b"2" => {
                self.title = String::from_utf8_lossy(rest).into_owned();
                self.title_changed = true;
            }
            b"52" => {
                // "<targets>;<base64>"
                if let Some(pos) = rest.iter().position(|&b| b == b';') {
                    self.clipboard = Some(rest[pos + 1..].to_vec());
                }
            }
            b"4" => {
                // idx;spec[;idx;spec...]  (spec "?" = query)
                let text = String::from_utf8_lossy(rest).into_owned();
                let mut parts = text.split(';');
                let mut changed = false;
                while let (Some(i), Some(spec)) = (parts.next(), parts.next()) {
                    let Ok(idx) = i.parse::<usize>() else { continue };
                    if idx > 255 {
                        continue;
                    }
                    if spec == "?" {
                        let r = format!("\x1b]4;{};{}{}", idx, format_color_reply(self.palette[idx]), st);
                        self.respond(&r);
                    } else if let Some(c) = parse_color_spec(spec) {
                        self.palette[idx] = c;
                        changed = true;
                    }
                }
                if changed {
                    self.palette_changed();
                }
            }
            b"10" | b"11" | b"12" => {
                // dynamic colours: fg, bg, cursor. xterm lets several specs cascade (10;fg;bg;cursor).
                let base = match cmd {
                    b"10" => PALETTE_FG,
                    b"11" => PALETTE_BG,
                    _ => PALETTE_CURSOR,
                };
                let text = String::from_utf8_lossy(rest).into_owned();
                let mut changed = false;
                for (k, spec) in text.split(';').enumerate() {
                    let idx = base + k;
                    if idx > PALETTE_CURSOR {
                        break;
                    }
                    if spec == "?" {
                        let code = 10 + (idx - PALETTE_FG);
                        let r = format!("\x1b]{};{}{}", code, format_color_reply(self.palette[idx]), st);
                        self.respond(&r);
                    } else if let Some(c) = parse_color_spec(spec) {
                        self.palette[idx] = c;
                        changed = true;
                    }
                }
                if changed {
                    self.palette_changed();
                }
            }
            b"104" => {
                if rest.is_empty() {
                    self.palette[..256].copy_from_slice(&self.default_palette[..256]);
                } else {
                    for i in String::from_utf8_lossy(rest).split(';') {
                        if let Ok(idx) = i.parse::<usize>() {
                            if idx < 256 {
                                self.palette[idx] = self.default_palette[idx];
                            }
                        }
                    }
                }
                self.palette_changed();
            }
            b"110" | b"111" | b"112" => {
                let idx = PALETTE_FG + (cmd[2] - b'0') as usize;
                self.palette[idx] = self.default_palette[idx];
                self.palette_changed();
            }
            b"8" => {
                // OSC 8 ; params ; URI   (empty URI ends the link)
                let text = String::from_utf8_lossy(rest).into_owned();
                let uri = text.splitn(2, ';').nth(1).unwrap_or("");
                self.set_link(uri);
            }
            _ => {}
        }
    }
}

/// Parser + screen bundled for convenience.
pub struct Terminal {
    pub parser: Parser,
    pub screen: Screen,
}
impl Terminal {
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Terminal {
        Terminal { parser: Parser::new(), screen: Screen::new(cols, rows, scrollback) }
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.feed(&mut self.screen, bytes);
    }
    /// Identity helper so call sites read `st.sync_from(t.screen_term())`.
    pub fn screen_term(&mut self) -> &mut Terminal {
        self
    }
}
