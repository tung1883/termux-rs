//! Terminal screen state machine: consumes parser events, mutates the grid.
use crate::cell::*;
use crate::grid::Grid;
use crate::image::{ImageStore, Placement};
use crate::parser::{Params, Parser, Perform};

#[path = "graphics.rs"]
mod graphics;
pub use graphics::PlacementView;
#[path = "marks.rs"]
mod marks;
pub use marks::Command;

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
    /// DEC private mode 40: honour DECCOLM (80/132 column switching)
    pub const ALLOW_COLM: u32 = 1 << 17;
    /// DEC private mode 2027: grapheme clustering (ZWJ sequences, flags, skin tones, Indic conjuncts) instead of
    /// per-code-point cells. Off by default like xterm/libghostty-vt; applications opt in (and may query with DECRQM).
    pub const GRAPHEME_CLUSTER: u32 = 1 << 18;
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
    pen_cache: [Option<(Style, u16, u16)>; PEN_CACHE],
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
    /// previous printed char was a ZWJ appended to a cell: the next emoji joins that cluster instead of taking a cell
    join_pending: bool,
    /// kitty keyboard protocol flag stacks, one per screen (primary, alternate); the top is the active flags
    kitty_kb: [Vec<u8>; 2],
    // ---- graphics (kitty protocol + sixel), see graphics.rs ----
    images: ImageStore,
    /// placements per screen (primary, alternate)
    placements: [Vec<Placement>; 2],
    /// images created by sixel: freed as soon as no placement references them
    transient_images: Vec<u32>,
    /// rows scrolled off the top of each screen so far; absolute line of screen row r = scrolled + r
    scrolled: [i64; 2],
    // ---- command marks (OSC 133) and the agent API, see marks.rs ----
    commands: std::collections::VecDeque<Command>,
    command_seq: u64,
    cwd: Option<String>,
    agent_api: bool,
    cell_px: (u32, u32),
    kitty_pending: Option<graphics::Pending>,
    sixel: Option<graphics::SixelAcc>,
    graphics_gen: u64,
    placement_seq: u64,
    allow_file_transfer: bool,
    /// DECCOLM asked for this many columns (80 or 132); the host decides whether to honour it (`take_resize_request`)
    resize_request: Option<(usize, usize)>,
    /// resize the grid ourselves on DECCOLM (headless hosts, tests); the Termux window is host-sized, so off by default
    pub deccolm_resize: bool,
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

/// Characters that can join the previous cluster although they are not zero-width: regional indicators, skin-tone
/// modifiers and the Indic / South-East Asian blocks with spacing marks and conjunct consonants. Everything else
/// is a cluster boundary, so the common path never runs Unicode segmentation. Dispatches on the high bits so CJK
/// and Latin text cost one compare.
#[inline(always)]
fn cluster_trigger(u: u32) -> bool {
    let hi = (u >> 8) as usize;
    if hi >= 0x200 {
        return false;
    }
    match TRIGGER_BLOCKS[hi] {
        0 => false,
        1 => true,
        2 => u <= 0x1F1FF && u >= 0x1F1E6,
        4 => is_prepend(u),
        _ => u >= 0x1F3FB,
    }
}

/// Per 256-code-point block: 0 never, 1 always, 2 regional indicators only, 3 skin-tone modifiers only.
static TRIGGER_BLOCKS: [u8; 0x200] = {
    let mut t = [0u8; 0x200];
    let mut i = 0x09;
    while i <= 0x1F {
        t[i] = 1;
        i += 1;
    }
    i = 0xA8;
    while i <= 0xAF {
        t[i] = 1;
        i += 1;
    }
    i = 0x110;
    while i <= 0x11F {
        t[i] = 1;
        i += 1;
    }
    t[0x1F1] = 2;
    t[0x1F3] = 3;
    t[0x06] = 4;
    t[0x07] = 4;
    t[0x08] = 4;
    t
};

/// Hangul leading consonants (GCB=L): a following syllable or vowel joins them (UAX #29 rule GB6).
fn is_hangul_leading(u: u32) -> bool {
    matches!(u, 0x1100..=0x115F | 0xA960..=0xA97C)
}

/// Grapheme_Cluster_Break=Prepend: joins to whatever follows it (UAX #29 rule GB9b).
fn is_prepend(u: u32) -> bool {
    matches!(u, 0x600..=0x605 | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0xD4E | 0x110BD | 0x110CD | 0x111C2..=0x111C3 | 0x1193F | 0x11941 | 0x11A3A | 0x11A84..=0x11A89 | 0x11D46 | 0x11F02)
}

/// Width (bits 0-1) and cluster-trigger flag (bit 2) of a non-ASCII character in one dispatch: the common text
/// (Latin, CJK ideographs, Hangul syllables) is decided by one or two compares, everything else by the tables.
#[inline(always)]
fn classify(u: u32, c: char) -> u32 {
    if u < 0x300 {
        return 1;
    }
    if u < 0xA000 {
        if u >= 0x4E00 {
            return 2;
        }
    } else if (0xAC00..=0xD7A3).contains(&u) {
        return 2;
    }
    char_width(c) as u32 | if cluster_trigger(u) { 4 } else { 0 }
}

const PEN_CACHE: usize = 1024;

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
            join_pending: false,
            pen_cache: [None; PEN_CACHE],
            kitty_kb: [Vec::new(), Vec::new()],
            images: ImageStore::default(),
            placements: [Vec::new(), Vec::new()],
            transient_images: Vec::new(),
            scrolled: [0, 0],
            commands: std::collections::VecDeque::new(),
            command_seq: 0,
            cwd: None,
            agent_api: false,
            cell_px: (10, 20),
            kitty_pending: None,
            sixel: None,
            graphics_gen: 0,
            placement_seq: 0,
            allow_file_transfer: false,
            resize_request: None,
            deccolm_resize: false,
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
    /// Active kitty keyboard protocol flags (0 = legacy encoding): 1 disambiguate, 2 event types,
    /// 4 alternate keys, 8 all keys as escape codes, 16 associated text.
    pub fn kitty_keyboard_flags(&self) -> u8 {
        self.kitty_kb[self.use_alt as usize].last().copied().unwrap_or(0)
    }

    fn kitty_keyboard(&mut self, inter: &[u8], p: &Params) {
        const MAX_DEPTH: usize = 32;
        let idx = self.use_alt as usize;
        let flags = (p.raw(0) & 0x1F) as u8;
        match inter {
            [b'?'] => {
                let f = self.kitty_keyboard_flags();
                self.respond(&format!("\x1b[?{f}u"));
            }
            [b'>'] => {
                let st = &mut self.kitty_kb[idx];
                if st.len() >= MAX_DEPTH {
                    st.remove(0); // spec: evict the oldest entry when the stack is full
                }
                st.push(flags);
            }
            [b'<'] => {
                let n = p.get(0, 1) as usize;
                let st = &mut self.kitty_kb[idx];
                let keep = st.len().saturating_sub(n);
                st.truncate(keep);
            }
            [b'='] => {
                let mode = p.get(1, 1);
                let st = &mut self.kitty_kb[idx];
                if st.is_empty() {
                    st.push(0);
                }
                let top = st.last_mut().unwrap();
                match mode {
                    1 => *top = flags,
                    2 => *top |= flags,
                    3 => *top &= !flags,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// A pending DECCOLM request (columns, rows), if the host has not applied it.
    pub fn take_resize_request(&mut self) -> Option<(usize, usize)> {
        self.resize_request.take()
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
        // small direct-mapped cache in front of the style table: SGR streams flip between a handful of pens
        let h = (self.pen.fg.0 ^ self.pen.bg.0.rotate_left(9) ^ (self.pen.attrs as u32) << 3 ^ self.pen.ul.0.rotate_left(17) ^ self.pen.link.rotate_left(5)) as usize;
        let slot = (h ^ h >> 7) & (PEN_CACHE - 1);
        if let Some((pen, id, blank)) = &self.pen_cache[slot] {
            if *pen == self.pen {
                self.pen_id = *id;
                self.blank_id = *blank;
                return;
            }
        }
        self.update_pen_slow();
        self.pen_cache[slot] = Some((self.pen, self.pen_id, self.blank_id));
    }
    fn update_pen_slow(&mut self) {
        // default pen / default background are by far the most common: skip the table lookup
        self.pen_id = if self.pen == Style::default() { 0 } else { self.styles.intern(self.pen) };
        self.blank_id = if self.pen.bg == Color::DEFAULT { 0 } else { self.styles.intern(Style { bg: self.pen.bg, ..Style::default() }) };
    }
    fn blank(&self) -> Cell {
        Cell { content: 0, style: self.blank_id, flags: 0 }
    }

    // ---- cursor ------------------------------------------------------------------------------
    fn move_to(&mut self, row: usize, col: usize) {
        self.join_pending = false;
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
            self.scrolled[self.use_alt as usize] += n as i64;
            if self.has_placements() {
                self.prune_placements();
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
        self.join_pending = false;
        while !b.is_empty() {
            if self.cur.pending_wrap {
                self.wrap_line();
            }
            let (row, col) = (self.cur.row, self.cur.col);
            let n = b.len().min(self.cols - col);
            let style = self.pen_id;
            let needs_fix = {
                let r = self.g().row_mut(row);
                (r[col].flags | r[col + n - 1].flags) != 0
            };
            if needs_fix {
                self.fix_wide_at(row, col);
                self.fix_wide_at(row, col + n - 1);
            }
            let cells = &mut self.g().row_mut(row)[col..col + n];
            #[cfg(target_endian = "little")]
            {
                // Cell { content: u32, style: u16, flags: u16 } is 8 bytes: one widening u64 store per byte,
                // which the compiler vectorises (u8 -> u64 lanes) where the struct form it did not.
                let hi = (style as u64) << 32;
                let dst = cells.as_mut_ptr() as *mut u64;
                for (i, &x) in b[..n].iter().enumerate() {
                    // SAFETY: cells has n elements of 8 bytes; Cell has align 4, so use unaligned stores.
                    unsafe { dst.add(i).write_unaligned(x as u64 | hi) };
                }
            }
            #[cfg(not(target_endian = "little"))]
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

    /// Text run with the default charset and no insert mode: write straight into the row slice,
    /// hoisting the row lookup, style, blank and cursor bookkeeping out of the per-char loop.
    /// Anything unusual (combining marks, a wide char that does not fit) goes through `print_char`.
    fn print_run(&mut self, s: &str) {
        let n = self.print_run_bytes(s.as_bytes());
        debug_assert_eq!(n, s.len());
    }

    /// Strict UTF-8 decode of one char at `b[0..]`; None for invalid or truncated input.
    #[inline(always)]
    fn decode_utf8(b: &[u8]) -> Option<(char, usize)> {
        // fast path: with 4 bytes available, load them once and validate with mask/compare on the code point
        // (no per-byte bounds checks, no byte-range tables)
        if let Some(&[b0, b1, b2, b3]) = b.first_chunk::<4>() {
            if b0 < 0x80 {
                return Some((b0 as char, 1));
            }
            let (c1, c2, c3) = (b1 as u32, b2 as u32, b3 as u32);
            if b0 < 0xE0 {
                if b0 < 0xC2 || c1 & 0xC0 != 0x80 {
                    return None;
                }
                let cp = ((b0 as u32 & 0x1F) << 6) | (c1 & 0x3F);
                // SAFETY: 0x80..=0x7FF is a valid scalar value
                return Some((unsafe { char::from_u32_unchecked(cp) }, 2));
            }
            if b0 < 0xF0 {
                if c1 & 0xC0 != 0x80 || c2 & 0xC0 != 0x80 {
                    return None;
                }
                let cp = ((b0 as u32 & 0x0F) << 12) | ((c1 & 0x3F) << 6) | (c2 & 0x3F);
                if cp < 0x800 || (0xD800..=0xDFFF).contains(&cp) {
                    return None; // overlong or surrogate
                }
                // SAFETY: checked above
                return Some((unsafe { char::from_u32_unchecked(cp) }, 3));
            }
            if b0 < 0xF5 {
                if c1 & 0xC0 != 0x80 || c2 & 0xC0 != 0x80 || c3 & 0xC0 != 0x80 {
                    return None;
                }
                let cp = ((b0 as u32 & 0x07) << 18) | ((c1 & 0x3F) << 12) | ((c2 & 0x3F) << 6) | (c3 & 0x3F);
                if !(0x10000..=0x10FFFF).contains(&cp) {
                    return None;
                }
                // SAFETY: checked above
                return Some((unsafe { char::from_u32_unchecked(cp) }, 4));
            }
            return None;
        }
        Self::decode_utf8_slow(b)
    }

    #[inline(never)]
    fn decode_utf8_slow(b: &[u8]) -> Option<(char, usize)> {
        let b0 = *b.first()?;
        if b0 < 0x80 {
            return Some((b0 as char, 1));
        }
        let cont = |i: usize, lo: u8, hi: u8| -> Option<u32> {
            let x = *b.get(i)?;
            if x >= lo && x <= hi { Some((x & 0x3F) as u32) } else { None }
        };
        let (cp, len) = match b0 {
            0xC2..=0xDF => (((b0 & 0x1F) as u32) << 6 | cont(1, 0x80, 0xBF)?, 2),
            0xE0..=0xEF => {
                let (lo, hi) = match b0 {
                    0xE0 => (0xA0, 0xBF),
                    0xED => (0x80, 0x9F),
                    _ => (0x80, 0xBF),
                };
                (((b0 & 0x0F) as u32) << 12 | cont(1, lo, hi)? << 6 | cont(2, 0x80, 0xBF)?, 3)
            }
            0xF0..=0xF4 => {
                let (lo, hi) = match b0 {
                    0xF0 => (0x90, 0xBF),
                    0xF4 => (0x80, 0x8F),
                    _ => (0x80, 0xBF),
                };
                (((b0 & 0x07) as u32) << 18 | cont(1, lo, hi)? << 12 | cont(2, 0x80, 0xBF)? << 6 | cont(3, 0x80, 0xBF)?, 4)
            }
            _ => return None,
        };
        // SAFETY: the ranges above exclude surrogates, overlongs and > U+10FFFF.
        Some((unsafe { char::from_u32_unchecked(cp) }, len))
    }

    /// Print the longest valid UTF-8 prefix of `b`; returns bytes consumed.
    fn print_run_bytes(&mut self, b: &[u8]) -> usize {
        if self.has(mode::INSERT) || self.charsets[self.gl as usize] != b'B' {
            let mut i = 0;
            while let Some((c, l)) = Self::decode_utf8(&b[i..]) {
                self.print_char(c);
                i += l;
            }
            return i;
        }
        let mut done = 0usize;
        let mut rest = b;
        while !rest.is_empty() {
            if self.cur.pending_wrap {
                // a zero-width char or cluster extender must join the cell at the margin, not wrap first
                match Self::decode_utf8(rest) {
                    Some((c, l)) if char_width(c) == 0 || self.join_pending || cluster_trigger(c as u32) => {
                        self.print_char(c);
                        done += l;
                        rest = &rest[l..];
                        continue;
                    }
                    Some(_) => self.wrap_line(),
                    None => break,
                }
            }
            let (row, mut col) = (self.cur.row, self.cur.col);
            let cols = self.cols;
            let (style, blank, jp) = (self.pen_id, self.blank(), self.join_pending);
            let cells = self.g().row_mut(row);
            let (mut consumed, mut last, mut slow, mut bad) = (0usize, 0u32, false, false);
            let mut i = 0usize;
            // a pending join sends the very first character through the full path; after that nothing in this
            // segment can be pending (a slow character ends the segment)
            if jp {
                slow = true;
            }
            while i < rest.len() && !slow {
                let b0 = rest[i];
                let (u, clen, w);
                if b0 < 0x80 {
                    // ASCII inside a mixed run: no decode, no width lookup, no cluster triggers
                    if col >= cols {
                        break;
                    }
                    u = b0 as u32;
                    clen = 1;
                    w = 1usize;
                } else {
                    let Some((c, l)) = Self::decode_utf8(&rest[i..]) else {
                        bad = true;
                        break;
                    };
                    u = c as u32;
                    clen = l;
                    let k = classify(u, c);
                    w = (k & 3) as usize;
                    if w == 0 || k & 4 != 0 || col + w > cols {
                        slow = true;
                        consumed = i;
                        break;
                    }
                }
                // overwriting half of an existing wide char blanks the other half (rare)
                // (one combined test: the destination cells are almost always plain)
                if (cells[col].flags | if w == 2 { cells[col + 1].flags } else { 0 }) != 0 {
                    for cc in col..col + w {
                        let f = cells[cc].flags;
                        if f & flags::WIDE_TAIL != 0 && cc > 0 {
                            cells[cc - 1] = blank;
                        }
                        if f & flags::WIDE != 0 && cc + 1 < cols {
                            cells[cc + 1] = blank;
                        }
                    }
                }
                if w == 2 {
                    cells[col] = Cell { content: u, style, flags: flags::WIDE };
                    cells[col + 1] = Cell { content: 0, style, flags: flags::WIDE_TAIL };
                } else {
                    cells[col] = Cell { content: u, style, flags: 0 };
                }
                col += w;
                last = u;
                i += clen;
                consumed = i;
                if col >= cols {
                    break;
                }
            }
            if slow && consumed == 0 && jp {
                consumed = 0;
            }
            if last != 0 {
                self.last_char = char::from_u32(last);
                self.touch(row);
                if col >= cols {
                    self.cur.col = cols - 1;
                    self.cur.pending_wrap = self.has(mode::AUTOWRAP);
                } else {
                    self.cur.col = col;
                }
            }
            done += consumed;
            rest = &rest[consumed..];
            if slow {
                // (with a pending join the first character was not decoded yet, so it may be invalid or truncated)
                match Self::decode_utf8(rest) {
                    Some((c, l)) => {
                        self.print_char(c);
                        done += l;
                        rest = &rest[l..];
                    }
                    None => bad = true,
                }
            }
            if bad {
                break;
            }
        }
        done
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

    /// Does `c` extend the grapheme cluster in the previous cell (UAX #29 subset: combining marks, variation
    /// selectors, ZWJ sequences, regional-indicator pairs, emoji skin-tone modifiers)?
    fn extends_cluster(&self, c: char, w: u8, prev: Cell) -> bool {
        if w == 0 {
            return true; // combining marks, ZWJ, variation selectors, tags, Hangul V/T: always attach
        }
        if self.modes & mode::GRAPHEME_CLUSTER == 0 {
            return false; // legacy: one code point, one cell
        }
        let u = c as u32;
        // only a few characters can join a cluster without being zero-width themselves; everything else is
        // a boundary, which keeps the common path free of Unicode segmentation
        let candidate = self.join_pending || cluster_trigger(u);
        if !candidate || prev.content == 0 {
            return false;
        }
        let mut s = if prev.content & GRAPHEME_BIT != 0 {
            self.graphemes.get(prev.content).unwrap_or("").to_string()
        } else {
            char::from_u32(prev.content).map(String::from).unwrap_or_default()
        };
        if (0x1F3FB..=0x1F3FF).contains(&u) {
            // a skin-tone modifier only attaches to an Emoji_Modifier_Base that has none yet
            let first = s.chars().next().map_or(0, |c| c as u32);
            if !crate::emoji_data::is_modifier_base(first) || s.chars().any(|c| (0x1F3FB..=0x1F3FF).contains(&(c as u32))) {
                return false;
            }
        }
        s.push(c);
        // UAX #29 extended grapheme clusters (incl. ZWJ emoji sequences, RI pairs, Indic conjuncts)
        unicode_segmentation::UnicodeSegmentation::graphemes(s.as_str(), true).count() == 1
    }

    /// Append `c` to the cluster in the previous cell. Returns false if there is no previous cell.
    fn join_to_prev(&mut self, c: char) -> bool {
        let (row, mut col) = (self.cur.row, self.cur.col);
        if !self.cur.pending_wrap {
            if col == 0 {
                return false;
            }
            col -= 1;
        }
        let cells = self.gr().row(row);
        if cells[col].is_wide_tail() && col > 0 {
            col -= 1;
        }
        let prev = cells[col];
        if prev.content == 0 {
            return false;
        }
        let mut s = if prev.content & GRAPHEME_BIT != 0 {
            self.graphemes.get(prev.content).unwrap_or("").to_string()
        } else {
            char::from_u32(prev.content).map(String::from).unwrap_or_default()
        };
        if s.len() > 64 {
            return true; // pathological cluster: drop further marks rather than grow without bound
        }
        let cu = c as u32;
        if self.modes & mode::GRAPHEME_CLUSTER != 0 && ((0x1160..=0x11FF).contains(&cu) || (0xD7B0..=0xD7FF).contains(&cu)) {
            let mut joined = s.clone();
            joined.push(c);
            if unicode_segmentation::UnicodeSegmentation::graphemes(joined.as_str(), true).count() != 1 {
                return true; // a stray vowel/final jamo with no leading consonant: nothing to attach to
            }
        }
        let is_vs = c == '\u{FE0E}' || c == '\u{FE0F}';
        if is_vs {
            // a selector only means something after a base that has an emoji variation sequence; elsewhere
            // (letters, CJK, flags, already-emoji-presentation emoji) it is dropped, as libghostty-vt does
            let base = s.chars().next().map_or(0, |c| c as u32);
            if !crate::emoji_data::has_variation_sequence(base) || s.contains(c) {
                return true;
            }
        }
        s.push(c);
        let id = self.graphemes.intern(&s);
        let cols = self.cols;
        let was_wide = prev.flags & flags::WIDE != 0;
        self.g().row_mut(row)[col].content = id;
        // with clustering on, a joined character that has its own width (Thai/Lao SARA AM and other spacing
        // marks) makes the cluster two cells wide, as libghostty-vt does
        if !is_vs && self.modes & mode::GRAPHEME_CLUSTER != 0 && !was_wide && col + 1 < cols && unicode_width::UnicodeWidthChar::width(c) == Some(1) {
            let style = self.g().row_mut(row)[col].style;
            let cells = self.g().row_mut(row);
            cells[col].flags |= flags::WIDE;
            cells[col + 1] = Cell { content: 0, style, flags: flags::WIDE_TAIL };
            if self.cur.col == col + 1 && !self.cur.pending_wrap {
                self.cur.col = (col + 2).min(cols - 1);
                self.cur.pending_wrap = col + 2 >= cols && self.has(mode::AUTOWRAP);
            }
        }
        // with clustering on, VS16 widens a narrow base to two cells and VS15 narrows a wide one
        if is_vs && self.modes & mode::GRAPHEME_CLUSTER != 0 {
            let style = self.g().row_mut(row)[col].style;
            if c == '\u{FE0F}' && !was_wide && col + 1 < cols {
                let cells = self.g().row_mut(row);
                cells[col].flags |= flags::WIDE;
                cells[col + 1] = Cell { content: 0, style, flags: flags::WIDE_TAIL };
                if self.cur.col == col + 1 && !self.cur.pending_wrap {
                    self.cur.col = (col + 2).min(cols - 1);
                    self.cur.pending_wrap = col + 2 >= cols && self.has(mode::AUTOWRAP);
                }
            } else if c == '\u{FE0E}' && was_wide && col + 1 < cols {
                let cells = self.g().row_mut(row);
                cells[col].flags &= !flags::WIDE;
                cells[col + 1] = Cell { content: 0, style, flags: 0 };
                if self.cur.pending_wrap || self.cur.col == col + 2 {
                    self.cur.col = col + 1;
                    self.cur.pending_wrap = false;
                }
            }
        }
        self.join_pending = c == '\u{200D}' && self.modes & mode::GRAPHEME_CLUSTER != 0;
        self.touch(row);
        true
    }

    fn print_char(&mut self, c: char) {
        let c = self.map_charset(c);
        let w = char_width(c);
        self.last_char = Some(c);
        let prev = {
            let row = self.cur.row;
            let col = if self.cur.pending_wrap { self.cur.col } else { self.cur.col.saturating_sub(1) };
            let cells = self.gr().row(row);
            let mut col = col.min(cells.len() - 1);
            if cells[col].is_wide_tail() && col > 0 {
                col -= 1;
            }
            cells[col]
        };
        if self.extends_cluster(c, w, prev) && (self.join_to_prev(c) || w == 0) {
            return;
        }
        self.join_pending = false;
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
        let blank = self.blank();
        let cols = self.cols;
        let cells = self.g().row_mut(row);
        // overwriting half of an existing wide char blanks the other half (rare: only when flags are set)
        if cells[col].flags != 0 || (w == 2 && cells[col + 1].flags != 0) {
            let tail_end = if w == 2 { col + 1 } else { col };
            for cc in col..=tail_end {
                let f = cells[cc].flags;
                if f & flags::WIDE_TAIL != 0 && cc > 0 {
                    cells[cc - 1] = blank;
                }
                if f & flags::WIDE != 0 && cc + 1 < cols {
                    cells[cc + 1] = blank;
                }
            }
        }
        if w == 2 {
            cells[col] = Cell { content: c as u32, style, flags: flags::WIDE };
            cells[col + 1] = Cell { content: 0, style, flags: flags::WIDE_TAIL };
        } else {
            cells[col] = Cell { content: c as u32, style, flags: 0 };
        }
        self.touch(row);
        self.join_pending = self.modes & mode::GRAPHEME_CLUSTER != 0 && (is_prepend(c as u32) || is_hangul_leading(c as u32));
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
            2 => {
                self.erase_rows(0, rows);
                self.clear_visible_placements();
            }
            3 => {
                if !self.use_alt {
                    self.primary.drop_scrollback();
                }
                self.clear_placements(self.use_alt);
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
        if !on || clear {
            self.clear_placements(true);
        }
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
        // lines that must follow the text through the re-wrap: command marks and image placements (absolute lines)
        let base = self.scrolled[0];
        let sb_old = self.primary.scrollback_len() as i64;
        let tracked = self.tracked_lines();
        let track: Vec<usize> = tracked.iter().map(|&a| if a == i64::MIN { usize::MAX } else { (a - base + sb_old).max(-1) as usize }).collect();
        let (g, row, col, moved) = self.primary.reflow(cols, rows, self.scrollback, cursor_line, self.cur.col + self.cur.pending_wrap as usize, &track);
        let sb_new = g.scrollback_len() as i64;
        let new_abs: Vec<Option<i64>> = moved.iter().map(|m| m.map(|j| base + j as i64 - sb_new)).collect();
        self.apply_tracked_lines(&new_abs);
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
        if p.is_empty() || (p.len() == 1 && p.raw(0) == 0) {
            // SGR 0 / bare `CSI m`: by far the most common sequence; id 0 is the default style by construction
            self.pen = Style::default();
            self.pen_id = 0;
            self.blank_id = 0;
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
                if self.modes & mode::ALLOW_COLM != 0 {
                    let (cols, rows) = (if on { 132 } else { 80 }, self.rows);
                    self.resize_request = Some((cols, rows));
                    if self.deccolm_resize {
                        self.resize(cols, rows);
                        self.resize_request = None;
                    }
                }
                return;
            }
            7 => mode::AUTOWRAP,
            9 => mode::MOUSE_X10,
            40 => mode::ALLOW_COLM,
            12 => mode::CURSOR_BLINK,
            25 => mode::CURSOR_VISIBLE,
            1000 => mode::MOUSE_BTN,
            1002 => mode::MOUSE_DRAG,
            1003 => mode::MOUSE_ANY,
            1004 => mode::FOCUS,
            1006 => mode::MOUSE_SGR,
            2004 => mode::BRACKETED_PASTE,
            2026 => mode::SYNC_OUTPUT,
            2027 => mode::GRAPHEME_CLUSTER,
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
    /// DECRQM status of a DEC private mode: 1 set, 2 reset, 0 not recognised.
    fn dec_mode_state(&self, m: u16) -> u8 {
        let bit = |b: u32| if self.modes & b != 0 { 1 } else { 2 };
        match m {
            1 => bit(mode::APP_CURSOR),
            3 => 2,
            5 => bit(mode::REVERSE_VIDEO),
            6 => bit(mode::ORIGIN),
            7 => bit(mode::AUTOWRAP),
            9 => bit(mode::MOUSE_X10),
            12 => bit(mode::CURSOR_BLINK),
            25 => bit(mode::CURSOR_VISIBLE),
            40 => bit(mode::ALLOW_COLM),
            47 | 1047 | 1049 => {
                if self.use_alt { 1 } else { 2 }
            }
            1000 => bit(mode::MOUSE_BTN),
            1002 => bit(mode::MOUSE_DRAG),
            1003 => bit(mode::MOUSE_ANY),
            1004 => bit(mode::FOCUS),
            1006 => bit(mode::MOUSE_SGR),
            2004 => bit(mode::BRACKETED_PASTE),
            2026 => bit(mode::SYNC_OUTPUT),
            2027 => bit(mode::GRAPHEME_CLUSTER),
            _ => 0,
        }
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
    #[inline]
    fn print_ascii(&mut self, mut b: &[u8]) {
        if self.join_pending && !b.is_empty() {
            // the previous character (a Prepend) joins whatever follows, even when a chunk boundary split them
            self.print_char(b[0] as char);
            b = &b[1..];
            if b.is_empty() {
                return;
            }
        }
        if !self.has(mode::INSERT) && self.charsets[self.gl as usize] == b'B' {
            self.print_ascii(b);
        } else {
            for &c in b {
                self.print_char(c as char);
            }
        }
    }

    fn print_utf8(&mut self, b: &[u8]) -> usize {
        self.print_run_bytes(b)
    }

    fn print(&mut self, s: &str) {
        self.print_run(s);
    }

    fn execute(&mut self, b: u8) {
        self.join_pending = false;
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

    #[inline]
    fn sgr(&mut self, p: &Params) {
        Screen::sgr(self, p);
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
            ([b'?'], b'u') | ([b'>'], b'u') | ([b'<'], b'u') | ([b'='], b'u') => self.kitty_keyboard(inter, p),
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
            // DECRQM: report the state of a DEC private mode (1 set, 2 reset, 0 unknown)
            ([b'?', b'$'], b'p') => {
                let m = p.raw(0);
                let st = self.dec_mode_state(m);
                self.respond(&format!("\x1b[?{m};{st}$y"));
            }
            _ => {}
        }
    }

    fn apc(&mut self, payload: &[u8]) {
        self.kitty_apc(payload);
    }

    fn dcs_hook(&mut self, p: &Params, inter: &[u8], action: u8) {
        self.sixel_hook(p, inter, action);
    }

    fn dcs_put(&mut self, b: u8) {
        self.sixel_put(b);
    }

    fn dcs_unhook(&mut self) {
        self.sixel_unhook();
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
            b"133" => self.semantic_prompt(rest),
            b"7" => self.set_cwd(rest),
            b"7770" => self.agent_query(rest, st),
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

#[cfg(test)]
mod utf8_tests {
    use super::*;

    /// The hand-written decoder must agree with std on exactly which prefix is valid.
    #[test]
    fn print_run_bytes_consumes_exactly_the_valid_prefix() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let alphabet: [u8; 16] = [0x41, 0x7F, 0x80, 0xBF, 0xC0, 0xC2, 0xDF, 0xE0, 0xED, 0xEF, 0xF0, 0xF4, 0xF5, 0xFF, 0xA0, 0x9F];
        let mut t = Screen::new(80, 24, 100);
        for _ in 0..20000 {
            let len = (rnd() % 12) as usize;
            let b: Vec<u8> = (0..len).map(|_| if rnd() % 4 == 0 { rnd() as u8 } else { alphabet[(rnd() % 16) as usize] }).collect();
            let want = match std::str::from_utf8(&b) {
                Ok(s) => s.len(),
                Err(e) => e.valid_up_to(),
            };
            assert_eq!(t.print_run_bytes(&b), want, "input {b:02x?}");
        }
        // every char, boundaries included
        for cp in [0x7Fu32, 0x80, 0x7FF, 0x800, 0xD7FF, 0xE000, 0xFFFF, 0x10000, 0x10FFFF] {
            let c = char::from_u32(cp).unwrap();
            let mut buf = [0u8; 4];
            let s = c.encode_utf8(&mut buf);
            assert_eq!(t.print_run_bytes(s.as_bytes()), s.len(), "U+{cp:X}");
        }
    }
}
