//! 8-byte cell, interned styles, character width.
use std::collections::HashMap;

pub const GRAPHEME_BIT: u32 = 0x8000_0000;

pub mod flags {
    pub const WIDE: u16 = 1; // left half of a double-width char
    pub const WIDE_TAIL: u16 = 2; // right half (content is 0)
    pub const HYPERLINK: u16 = 4;
    /// layout filler inserted by reflow so a double-width head never straddles the right edge; dropped on re-join
    pub const PAD: u16 = 8;
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    /// Unicode scalar, or `GRAPHEME_BIT | index` into the grapheme table. 0 = empty.
    pub content: u32,
    pub style: u16,
    pub flags: u16,
}
const _: () = assert!(core::mem::size_of::<Cell>() == 8);

impl Cell {
    pub const EMPTY: Cell = Cell { content: 0, style: 0, flags: 0 };
    #[inline]
    pub fn ch(c: char, style: u16) -> Cell {
        Cell { content: c as u32, style, flags: 0 }
    }
    pub fn is_wide_tail(&self) -> bool {
        self.flags & flags::WIDE_TAIL != 0
    }
}

/// Packed colour: 0 = default, `1<<24 | idx` = palette, `2<<24 | rgb` = truecolor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Color(pub u32);
impl Color {
    pub const DEFAULT: Color = Color(0);
    pub fn indexed(i: u8) -> Color {
        Color(1 << 24 | i as u32)
    }
    pub fn rgb(r: u8, g: u8, b: u8) -> Color {
        Color(2 << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
    }
}

pub mod attr {
    pub const BOLD: u16 = 1;
    pub const DIM: u16 = 2;
    pub const ITALIC: u16 = 4;
    pub const UNDERLINE: u16 = 8;
    pub const BLINK: u16 = 16;
    pub const INVERSE: u16 = 32;
    pub const HIDDEN: u16 = 64;
    pub const STRIKE: u16 = 128;
    pub const DBL_UNDERLINE: u16 = 256;
    pub const CURLY_UNDERLINE: u16 = 512;
    pub const OVERLINE: u16 = 1024;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub ul: Color,
    pub attrs: u16,
    /// OSC 8 hyperlink id (index+1 into the screen's link table); 0 = none
    pub link: u32,
}

/// Interned style table. Id 0 is always the default style.
pub struct StyleTable {
    styles: Vec<Style>,
    map: HashMap<Style, u16>,
}
impl Default for StyleTable {
    fn default() -> Self {
        let mut t = StyleTable { styles: vec![Style::default()], map: HashMap::new() };
        t.map.insert(Style::default(), 0);
        t
    }
}
impl StyleTable {
    pub fn intern(&mut self, s: Style) -> u16 {
        if let Some(&id) = self.map.get(&s) {
            return id;
        }
        if self.styles.len() >= u16::MAX as usize {
            return 0; // table full: degrade to default rather than allocate unboundedly
        }
        let id = self.styles.len() as u16;
        self.styles.push(s);
        self.map.insert(s, id);
        id
    }
    pub fn get(&self, id: u16) -> Style {
        self.styles.get(id as usize).copied().unwrap_or_default()
    }
    pub fn len(&self) -> usize {
        self.styles.len()
    }
    pub fn is_empty(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct GraphemeTable {
    items: Vec<String>,
    map: HashMap<String, u32>,
}
impl GraphemeTable {
    pub fn intern(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.map.get(s) {
            return GRAPHEME_BIT | i;
        }
        let i = self.items.len() as u32;
        self.items.push(s.to_owned());
        self.map.insert(s.to_owned(), i);
        GRAPHEME_BIT | i
    }
    pub fn get(&self, content: u32) -> Option<&str> {
        self.items.get((content & !GRAPHEME_BIT) as usize).map(|s| s.as_str())
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn item(&self, idx: usize) -> &str {
        &self.items[idx]
    }
}

/// Approximate East-Asian width: 0 (combining/zero-width), 1, or 2.
pub fn char_width(c: char) -> u8 {
    let u = c as u32;
    if u < 0x300 {
        return 1;
    }
    match u {
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x0610..=0x061A | 0x064B..=0x065F
        | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF
        | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0x20D0..=0x20FF
        | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xE0100..=0xE01EF | 0xFEFF => 0,
        0x1100..=0x115F | 0x231A..=0x231B | 0x23E9..=0x23EC | 0x25FD..=0x25FE | 0x2614..=0x2615
        | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA | 0x26FD
        | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757
        | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55
        | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0xA4CF | 0xA960..=0xA97F
        | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE6F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F900..=0x1F9FF | 0x1FA70..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}
