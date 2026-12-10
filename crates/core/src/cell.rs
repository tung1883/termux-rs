//! 8-byte cell, interned styles, character width.
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// FxHash-style multiplicative hasher: style/grapheme keys are tiny and trusted, SipHash was ~40% of SGR-heavy parsing.
#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);
const K: u64 = 0x517c_c1b7_2722_0a95;
impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) { self.write_u64(i as u64) }
    #[inline]
    fn write_u16(&mut self, i: u16) { self.write_u64(i as u64) }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.write_u64(i as u64) }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(K);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.write_u64(i as u64) }
    #[inline]
    fn finish(&self) -> u64 { self.0 }
}
pub type FastBuild = BuildHasherDefault<FastHasher>;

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
    map: HashMap<Style, u16, FastBuild>,
}
impl Default for StyleTable {
    fn default() -> Self {
        let mut t = StyleTable { styles: vec![Style::default()], map: HashMap::default() };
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
/// Large contiguous runs of Emoji_Presentation=Yes characters (always two columns). The gaps between them hold
/// text-presentation symbols that are one column, so those fall through to the full tables.
#[inline]
fn is_emoji_presentation_block(u: u32) -> bool {
    (0x1F300..=0x1F320).contains(&u)
        || (0x1F337..=0x1F37C).contains(&u)
        || (0x1F37E..=0x1F393).contains(&u)
        || (0x1F3A0..=0x1F3CA).contains(&u)
        || (0x1F3F8..=0x1F43E).contains(&u)
        || (0x1F442..=0x1F4FC).contains(&u)
        || (0x1F4FF..=0x1F53D).contains(&u)
        || (0x1F5FB..=0x1F64F).contains(&u)
}

pub fn char_width(c: char) -> u8 {
    let u = c as u32;
    if u < 0x300 {
        return 1;
    }
    // hot ranges first, ordered so the common text (CJK, Hangul, emoji) resolves in one or two compares:
    // ideographs and Hangul syllables are wide without exception; the emoji blocks mix wide emoji with
    // text-presentation symbols, so only their large all-wide runs short-circuit
    if u < 0xA000 {
        if u >= 0x4E00 {
            return 2;
        }
    } else if u >= 0x1F1E6 {
        if u <= 0x1F1FF || ((0x1F300..=0x1F64F).contains(&u) && is_emoji_presentation_block(u)) {
            return 2;
        }
    } else if (0xAC00..=0xD7A3).contains(&u) {
        return 2;
    }
    // everything else from the Unicode tables (Mn/Me/Cf and Hangul V/T jamo are 0, East Asian Wide/Fullwidth and emoji are 2)
    unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) as u8
}
