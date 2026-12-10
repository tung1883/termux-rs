//! Key, mouse, paste and focus encoders (xterm-compatible). No dependencies, no allocation
//! beyond the returned `Vec<u8>`/`SmallBuf`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods(pub u8);
impl Mods {
    pub const SHIFT: u8 = 1;
    pub const ALT: u8 = 2;
    pub const CTRL: u8 = 4;
    /// kitty names: bit 8 is Super; Meta keeps the same bit for xterm compatibility
    pub const META: u8 = 8;
    pub const SUPER: u8 = 8;
    pub const HYPER: u8 = 16;
    pub const KITTY_META: u8 = 32;
    pub const CAPS_LOCK: u8 = 64;
    pub const NUM_LOCK: u8 = 128;
    pub fn has(self, m: u8) -> bool {
        self.0 & m != 0
    }
    /// xterm modifier parameter: 1 + bitmask (shift=1, alt=2, ctrl=4, meta=8).
    fn param(self) -> u8 {
        1 + self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    BackTab,
    Backspace,
    Escape,
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8), // 1..=12
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KeyModes {
    pub app_cursor: bool,
    pub app_keypad: bool,
    /// active kitty keyboard protocol flags (0 = legacy): 1 disambiguate, 2 event types,
    /// 4 alternate keys, 8 all keys as escape codes, 16 associated text
    pub kitty: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KeyEvent {
    #[default]
    Press,
    Repeat,
    Release,
}

/// Extra information the host can supply for the kitty protocol.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyExtra<'a> {
    /// the key's shifted form (e.g. 'A' for the A key with shift), for flag 4
    pub shifted: Option<char>,
    /// the key on a standard PC-101 layout, for flag 4
    pub base: Option<char>,
    /// text the key event produces, for flag 16 (defaults to the char for `Key::Char`)
    pub text: Option<&'a str>,
}

/// Encode a key press to the bytes the application expects.
pub fn encode_key(key: Key, mods: Mods, modes: KeyModes) -> Vec<u8> {
    encode_key_event(key, mods, modes, KeyEvent::Press, &KeyExtra::default())
}

/// Encode a key event. With `modes.kitty == 0` this is the legacy xterm encoding (releases produce nothing);
/// otherwise the kitty keyboard protocol rules for the active flags apply.
pub fn encode_key_event(key: Key, mods: Mods, modes: KeyModes, event: KeyEvent, extra: &KeyExtra) -> Vec<u8> {
    if modes.kitty == 0 {
        if event == KeyEvent::Release {
            return Vec::new();
        }
        return encode_key_legacy(key, mods, modes);
    }
    encode_key_kitty(key, mods, modes, event, extra)
}

fn encode_key_kitty(key: Key, mods: Mods, modes: KeyModes, event: KeyEvent, extra: &KeyExtra) -> Vec<u8> {
    let flags = modes.kitty;
    let (dis, ev, alt_keys, all, text_flag) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0, flags & 16 != 0);
    let bits = mods.0;
    // lock modifiers are reported but never make a key count as "modified"
    let modified = bits & 0x3F != 0;
    let non_shift = bits & 0x3F & !Mods::SHIFT != 0;
    if event == KeyEvent::Release && !ev {
        return Vec::new();
    }
    let event_sub = if ev && event != KeyEvent::Press { Some(if event == KeyEvent::Repeat { 2 } else { 3 }) } else { None };
    // modifier field: omitted when nothing to say
    let mod_field = |out: &mut String| {
        if bits != 0 || event_sub.is_some() {
            out.push(';');
            out.push_str(&(1 + bits as u32).to_string());
            if let Some(e) = event_sub {
                out.push(':');
                out.push_str(&e.to_string());
            }
        }
    };
    // CSI number [: alternates] [; mods[:event]] [; text] u
    let u_form = |code: u32, alts: Option<(Option<char>, Option<char>)>, text: Option<String>| -> Vec<u8> {
        let mut out = format!("\x1b[{code}");
        if let Some((shifted, base)) = alts {
            if shifted.is_some() || base.is_some() {
                out.push(':');
                if let Some(c) = shifted {
                    out.push_str(&(c as u32).to_string());
                }
                if let Some(c) = base {
                    out.push(':');
                    out.push_str(&(c as u32).to_string());
                }
            }
        }
        let has_mod_field = bits != 0 || event_sub.is_some();
        mod_field(&mut out);
        if let Some(t) = text {
            if !t.is_empty() {
                if !has_mod_field {
                    out.push_str(";1");
                }
                out.push(';');
                let cps: Vec<String> = t.chars().map(|c| (c as u32).to_string()).collect();
                out.push_str(&cps.join(":"));
            }
        }
        out.push('u');
        out.into_bytes()
    };
    // legacy-shaped functional keys: CSI [1;mods] letter, or CSI n [;mods] ~
    let letter = |c: char| -> Vec<u8> {
        let mut out = String::from("\x1b[");
        if bits != 0 || event_sub.is_some() {
            out.push('1');
        }
        mod_field(&mut out);
        out.push(c);
        out.into_bytes()
    };
    let tilde = |n: u8| -> Vec<u8> {
        let mut out = format!("\x1b[{n}");
        mod_field(&mut out);
        out.push('~');
        out.into_bytes()
    };
    let functional = |key: Key| -> Option<Vec<u8>> {
        let plain_legacy = !modified && event_sub.is_none() && !all;
        match key {
            Key::Up | Key::Down | Key::Right | Key::Left | Key::Home | Key::End => {
                if plain_legacy {
                    return Some(encode_key_legacy(key, mods, modes));
                }
                let c = match key {
                    Key::Up => 'A',
                    Key::Down => 'B',
                    Key::Right => 'C',
                    Key::Left => 'D',
                    Key::Home => 'H',
                    _ => 'F',
                };
                Some(letter(c))
            }
            Key::F(n @ 1..=4) => {
                if plain_legacy {
                    return Some(encode_key_legacy(key, mods, modes));
                }
                Some(letter((b'P' + n - 1) as char))
            }
            Key::Insert => Some(tilde(2)),
            Key::Delete => Some(tilde(3)),
            Key::PageUp => Some(tilde(5)),
            Key::PageDown => Some(tilde(6)),
            Key::F(n) => match n {
                5 => Some(tilde(15)),
                6 => Some(tilde(17)),
                7 => Some(tilde(18)),
                8 => Some(tilde(19)),
                9 => Some(tilde(20)),
                10 => Some(tilde(21)),
                11 => Some(tilde(23)),
                12 => Some(tilde(24)),
                _ => Some(Vec::new()),
            },
            _ => None,
        }
    };
    if let Some(f) = functional(key) {
        // legacy-only keys without modifiers keep the exact xterm bytes when no event info is needed
        if f.is_empty() && event == KeyEvent::Release {
            return f;
        }
        let legacy_plain = matches!(key, Key::PageUp | Key::PageDown | Key::Insert | Key::Delete | Key::F(5..=12));
        if legacy_plain && !modified && event_sub.is_none() {
            return encode_key_legacy(key, mods, modes);
        }
        return f;
    }
    match key {
        Key::Escape => {
            if all || dis || modified || event_sub.is_some() {
                u_form(27, None, None)
            } else {
                encode_key_legacy(key, mods, modes)
            }
        }
        Key::Enter | Key::Tab | Key::Backspace | Key::BackTab => {
            let (code, mods2) = match key {
                Key::Enter => (13, mods),
                Key::Tab => (9, mods),
                Key::BackTab => (9, Mods(mods.0 | Mods::SHIFT)),
                _ => (127, mods),
            };
            let released = event == KeyEvent::Release;
            if released && !all {
                return Vec::new();
            }
            let modified2 = mods2.0 & 0x3F != 0;
            if all || modified2 || (key == Key::BackTab && dis) {
                // re-encode with the (possibly shifted) modifier set
                let bits2 = mods2.0;
                let mut out = format!("\x1b[{code}");
                if bits2 != 0 || event_sub.is_some() {
                    out.push(';');
                    out.push_str(&(1 + bits2 as u32).to_string());
                    if let Some(e) = event_sub {
                        out.push(':');
                        out.push_str(&e.to_string());
                    }
                }
                out.push('u');
                out.into_bytes()
            } else {
                encode_key_legacy(key, mods, modes)
            }
        }
        Key::Char(c) => {
            let released = event == KeyEvent::Release;
            if released && !all {
                return Vec::new();
            }
            let reportable = all || non_shift && dis;
            if !reportable {
                return encode_key_legacy(key, mods, modes);
            }
            let lower = c.to_lowercase().next().unwrap_or(c);
            let code_char = if mods.has(Mods::SHIFT) || c.is_uppercase() { lower } else { c };
            let alts = if alt_keys {
                let shifted = extra.shifted.or(if code_char != c && mods.has(Mods::SHIFT) { Some(c) } else { None });
                Some((shifted, extra.base))
            } else {
                None
            };
            let text = if text_flag && all && !released && !non_shift {
                Some(extra.text.map(str::to_owned).unwrap_or_else(|| c.to_string()))
            } else {
                None
            };
            u_form(code_char as u32, alts, text)
        }
        _ => Vec::new(),
    }
}

fn encode_key_legacy(key: Key, mods: Mods, modes: KeyModes) -> Vec<u8> {
    let m = mods.0 & (Mods::SHIFT | Mods::ALT | Mods::CTRL | Mods::META);
    let has_mod = m != 0;
    let csi_final = |c: u8| -> Vec<u8> {
        if has_mod {
            format!("\x1b[1;{}{}", mods.param(), c as char).into_bytes()
        } else if modes.app_cursor {
            vec![0x1b, b'O', c]
        } else {
            vec![0x1b, b'[', c]
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if has_mod {
            format!("\x1b[{};{}~", n, mods.param()).into_bytes()
        } else {
            format!("\x1b[{}~", n).into_bytes()
        }
    };
    match key {
        Key::Up => csi_final(b'A'),
        Key::Down => csi_final(b'B'),
        Key::Right => csi_final(b'C'),
        Key::Left => csi_final(b'D'),
        Key::Home => csi_final(b'H'),
        Key::End => csi_final(b'F'),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::F(n) => match n {
            1..=4 => {
                let c = b'P' + (n - 1);
                if has_mod {
                    format!("\x1b[1;{}{}", mods.param(), c as char).into_bytes()
                } else {
                    vec![0x1b, b'O', c]
                }
            }
            5 => tilde(15),
            6 => tilde(17),
            7 => tilde(18),
            8 => tilde(19),
            9 => tilde(20),
            10 => tilde(21),
            11 => tilde(23),
            12 => tilde(24),
            _ => vec![],
        },
        Key::Enter => alt_prefix(mods, vec![b'\r']),
        Key::Tab => alt_prefix(mods, vec![b'\t']),
        Key::BackTab => b"\x1b[Z".to_vec(),
        Key::Backspace => alt_prefix(mods, vec![if mods.has(Mods::CTRL) { 0x08 } else { 0x7f }]),
        Key::Escape => alt_prefix(mods, vec![0x1b]),
        Key::Char(c) => encode_char(c, mods),
    }
}

fn alt_prefix(mods: Mods, mut b: Vec<u8>) -> Vec<u8> {
    if mods.has(Mods::ALT) {
        b.insert(0, 0x1b);
    }
    b
}

fn encode_char(c: char, mods: Mods) -> Vec<u8> {
    let mut out = Vec::new();
    if mods.has(Mods::CTRL) {
        let b = match c {
            'a'..='z' => Some(c as u8 - b'a' + 1),
            'A'..='Z' => Some(c as u8 - b'A' + 1),
            '@' | ' ' | '2' => Some(0),
            '[' | '3' => Some(0x1b),
            '\\' | '4' => Some(0x1c),
            ']' | '5' => Some(0x1d),
            '^' | '6' => Some(0x1e),
            '_' | '7' | '/' => Some(0x1f),
            '8' | '?' => Some(0x7f),
            _ => None,
        };
        if let Some(b) = b {
            if mods.has(Mods::ALT) {
                out.push(0x1b);
            }
            out.push(b);
            return out;
        }
    }
    if mods.has(Mods::ALT) {
        out.push(0x1b);
    }
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    out
}

// ---- mouse ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    None, // motion with no button
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseKind {
    Press,
    Release,
    Motion,
}

/// `col`/`row` are 0-based cell coordinates. Returns None if the event can't be encoded.
pub fn encode_mouse(btn: MouseButton, kind: MouseKind, mods: Mods, col: u32, row: u32, sgr: bool) -> Option<Vec<u8>> {
    let mut cb: u32 = match btn {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::None => 3,
        MouseButton::WheelUp => 64,
        MouseButton::WheelDown => 65,
    };
    if mods.has(Mods::SHIFT) {
        cb += 4;
    }
    if mods.has(Mods::ALT) || mods.has(Mods::META) {
        cb += 8;
    }
    if mods.has(Mods::CTRL) {
        cb += 16;
    }
    if kind == MouseKind::Motion {
        cb += 32;
    }
    if sgr {
        let fin = if kind == MouseKind::Release { 'm' } else { 'M' };
        Some(format!("\x1b[<{};{};{}{}", cb, col + 1, row + 1, fin).into_bytes())
    } else {
        // legacy X10/normal: release is button 3; coordinates limited to 223
        if col > 222 || row > 222 {
            return None;
        }
        if kind == MouseKind::Release {
            cb = (cb & !3) | 3;
        }
        Some(vec![0x1b, b'[', b'M', (32 + cb) as u8, (33 + col) as u8, (33 + row) as u8])
    }
}

// ---- paste / focus -------------------------------------------------------------------------

/// Wrap pasted text for the application. When bracketed, strips any embedded end marker so the
/// pasted text cannot break out of the bracket. When not bracketed, newlines become CR.
pub fn encode_paste(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let clean = text.replace("\x1b[201~", "").replace("\x1b[200~", "");
        let mut v = Vec::with_capacity(clean.len() + 12);
        v.extend_from_slice(b"\x1b[200~");
        v.extend_from_slice(clean.as_bytes());
        v.extend_from_slice(b"\x1b[201~");
        v
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

pub fn encode_focus(focused: bool) -> &'static [u8] {
    if focused { b"\x1b[I" } else { b"\x1b[O" }
}

#[cfg(test)]
mod tests {
    use super::*;
    const N: Mods = Mods(0);
    const K: KeyModes = KeyModes { app_cursor: false, app_keypad: false, kitty: 0 };
    const KA: KeyModes = KeyModes { app_cursor: true, app_keypad: false, kitty: 0 };

    fn s(v: Vec<u8>) -> String {
        String::from_utf8(v).unwrap()
    }

    #[test]
    fn arrows_normal_and_application() {
        assert_eq!(s(encode_key(Key::Up, N, K)), "\x1b[A");
        assert_eq!(s(encode_key(Key::Up, N, KA)), "\x1bOA");
        assert_eq!(s(encode_key(Key::Left, Mods(Mods::CTRL), KA)), "\x1b[1;5D");
        assert_eq!(s(encode_key(Key::Right, Mods(Mods::SHIFT | Mods::ALT), K)), "\x1b[1;4C");
    }

    #[test]
    fn editing_and_function_keys() {
        assert_eq!(s(encode_key(Key::Delete, N, K)), "\x1b[3~");
        assert_eq!(s(encode_key(Key::PageUp, Mods(Mods::CTRL), K)), "\x1b[5;5~");
        assert_eq!(s(encode_key(Key::F(1), N, K)), "\x1bOP");
        assert_eq!(s(encode_key(Key::F(4), Mods(Mods::SHIFT), K)), "\x1b[1;2S");
        assert_eq!(s(encode_key(Key::F(5), N, K)), "\x1b[15~");
        assert_eq!(s(encode_key(Key::F(12), N, K)), "\x1b[24~");
        assert_eq!(s(encode_key(Key::BackTab, N, K)), "\x1b[Z");
    }

    #[test]
    fn ctrl_alt_chars() {
        assert_eq!(encode_key(Key::Char('c'), Mods(Mods::CTRL), K), [3]);
        assert_eq!(encode_key(Key::Char('C'), Mods(Mods::CTRL), K), [3]);
        assert_eq!(encode_key(Key::Char('['), Mods(Mods::CTRL), K), [0x1b]);
        assert_eq!(encode_key(Key::Char('x'), Mods(Mods::ALT), K), [0x1b, b'x']);
        assert_eq!(encode_key(Key::Char('d'), Mods(Mods::CTRL | Mods::ALT), K), [0x1b, 4]);
        assert_eq!(encode_key(Key::Char('é'), N, K), "é".as_bytes());
        assert_eq!(encode_key(Key::Backspace, N, K), [0x7f]);
        assert_eq!(encode_key(Key::Enter, N, K), [b'\r']);
        assert_eq!(encode_key(Key::Escape, Mods(Mods::ALT), K), [0x1b, 0x1b]);
    }

    #[test]
    fn mouse_sgr() {
        assert_eq!(s(encode_mouse(MouseButton::Left, MouseKind::Press, N, 0, 0, true).unwrap()), "\x1b[<0;1;1M");
        assert_eq!(s(encode_mouse(MouseButton::Left, MouseKind::Release, N, 9, 4, true).unwrap()), "\x1b[<0;10;5m");
        assert_eq!(s(encode_mouse(MouseButton::WheelUp, MouseKind::Press, N, 1, 1, true).unwrap()), "\x1b[<64;2;2M");
        assert_eq!(s(encode_mouse(MouseButton::Left, MouseKind::Motion, Mods(Mods::CTRL), 1, 1, true).unwrap()), "\x1b[<48;2;2M");
    }

    #[test]
    fn mouse_legacy() {
        assert_eq!(encode_mouse(MouseButton::Left, MouseKind::Press, N, 0, 0, false).unwrap(), [0x1b, b'[', b'M', 32, 33, 33]);
        assert_eq!(encode_mouse(MouseButton::Right, MouseKind::Release, N, 0, 0, false).unwrap()[3], 32 + 3);
        assert!(encode_mouse(MouseButton::Left, MouseKind::Press, N, 300, 0, false).is_none());
    }

    #[test]
    fn paste() {
        assert_eq!(s(encode_paste("a\nb", false)), "a\rb");
        assert_eq!(s(encode_paste("hi", true)), "\x1b[200~hi\x1b[201~");
        // injection attempt: embedded end marker must be stripped
        assert_eq!(s(encode_paste("x\x1b[201~rm -rf", true)), "\x1b[200~xrm -rf\x1b[201~");
    }

    #[test]
    fn focus() {
        assert_eq!(encode_focus(true), b"\x1b[I");
        assert_eq!(encode_focus(false), b"\x1b[O");
    }
}

#[cfg(test)]
mod kitty_tests {
    use super::*;
    const N: Mods = Mods(0);
    fn km(f: u8) -> KeyModes {
        KeyModes { kitty: f, ..KeyModes::default() }
    }
    fn enc(key: Key, mods: Mods, flags: u8, ev: KeyEvent) -> String {
        String::from_utf8(encode_key_event(key, mods, km(flags), ev, &KeyExtra::default())).unwrap()
    }
    use KeyEvent::*;

    #[test]
    fn disambiguate_escape_and_modified_text() {
        assert_eq!(enc(Key::Escape, N, 1, Press), "\x1b[27u");
        assert_eq!(enc(Key::Char('c'), Mods(Mods::CTRL), 1, Press), "\x1b[99;5u");
        assert_eq!(enc(Key::Char('x'), Mods(Mods::ALT), 1, Press), "\x1b[120;3u");
        assert_eq!(enc(Key::Char('C'), Mods(Mods::CTRL | Mods::SHIFT), 1, Press), "\x1b[99;6u");
        // plain and shift-only text stays text
        assert_eq!(enc(Key::Char('a'), N, 1, Press), "a");
        assert_eq!(enc(Key::Char('A'), Mods(Mods::SHIFT), 1, Press), "A");
        // enter/tab/backspace stay legacy unless modified
        assert_eq!(enc(Key::Enter, N, 1, Press), "\r");
        assert_eq!(enc(Key::Backspace, N, 1, Press), "\x7f");
        assert_eq!(enc(Key::Enter, Mods(Mods::CTRL), 1, Press), "\x1b[13;5u");
        assert_eq!(enc(Key::BackTab, N, 1, Press), "\x1b[9;2u");
    }

    #[test]
    fn functional_keys_keep_xterm_shape() {
        assert_eq!(enc(Key::Up, N, 1, Press), "\x1b[A");
        assert_eq!(enc(Key::Up, Mods(Mods::CTRL), 1, Press), "\x1b[1;5A");
        assert_eq!(enc(Key::F(1), N, 1, Press), "\x1bOP");
        assert_eq!(enc(Key::F(1), Mods(Mods::SHIFT), 1, Press), "\x1b[1;2P");
        assert_eq!(enc(Key::Delete, N, 1, Press), "\x1b[3~");
        assert_eq!(enc(Key::Delete, Mods(Mods::ALT), 1, Press), "\x1b[3;3~");
        assert_eq!(enc(Key::F(5), Mods(Mods::CTRL), 1, Press), "\x1b[15;5~");
    }

    #[test]
    fn event_types() {
        assert_eq!(enc(Key::Up, N, 3, Release), "\x1b[1;1:3A");
        assert_eq!(enc(Key::Up, Mods(Mods::CTRL), 3, Repeat), "\x1b[1;5:2A");
        assert_eq!(enc(Key::Delete, N, 3, Release), "\x1b[3;1:3~");
        assert_eq!(enc(Key::Escape, N, 3, Release), "\x1b[27;1:3u");
        // releases of text / enter / tab / backspace are not reported without flag 8
        assert_eq!(enc(Key::Char('a'), N, 3, Release), "");
        assert_eq!(enc(Key::Enter, N, 3, Release), "");
        // releases are never reported without flag 2
        assert_eq!(enc(Key::Up, N, 1, Release), "");
    }

    #[test]
    fn report_all_keys_as_escape_codes() {
        assert_eq!(enc(Key::Char('a'), N, 8, Press), "\x1b[97u");
        assert_eq!(enc(Key::Char('A'), Mods(Mods::SHIFT), 8, Press), "\x1b[97;2u");
        assert_eq!(enc(Key::Enter, N, 8, Press), "\x1b[13u");
        assert_eq!(enc(Key::Tab, N, 8, Press), "\x1b[9u");
        assert_eq!(enc(Key::Backspace, N, 8, Press), "\x1b[127u");
        assert_eq!(enc(Key::Char('a'), N, 10, Release), "\x1b[97;1:3u");
        assert_eq!(enc(Key::Enter, N, 10, Release), "\x1b[13;1:3u");
        assert_eq!(enc(Key::Char('a'), Mods(Mods::CAPS_LOCK), 8, Press), "\x1b[97;65u");
        assert_eq!(enc(Key::Up, N, 8, Press), "\x1b[A");
    }

    #[test]
    fn alternate_keys_and_text() {
        let extra = KeyExtra { shifted: Some('A'), base: Some('a'), text: Some("A") };
        let e = |flags: u8, mods: Mods| String::from_utf8(encode_key_event(Key::Char('A'), mods, km(flags), Press, &extra)).unwrap();
        assert_eq!(e(8 | 4, Mods(Mods::SHIFT)), "\x1b[97:65:97;2u");
        assert_eq!(e(8 | 16, Mods(Mods::SHIFT)), "\x1b[97;2;65u");
        assert_eq!(e(8 | 4 | 16, Mods(Mods::SHIFT)), "\x1b[97:65:97;2;65u");
        // text with no modifiers needs an explicit modifier field
        let extra = KeyExtra { text: Some("a"), ..Default::default() };
        assert_eq!(String::from_utf8(encode_key_event(Key::Char('a'), N, km(8 | 16), Press, &extra)).unwrap(), "\x1b[97;1;97u");
    }

    #[test]
    fn legacy_when_flags_zero_and_no_releases() {
        assert_eq!(encode_key_event(Key::Char('c'), Mods(Mods::CTRL), km(0), Press, &KeyExtra::default()), [3]);
        assert!(encode_key_event(Key::Up, N, km(0), Release, &KeyExtra::default()).is_empty());
    }
}
