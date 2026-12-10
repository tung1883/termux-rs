//! Key, mouse, paste and focus encoders (xterm-compatible). No dependencies, no allocation
//! beyond the returned `Vec<u8>`/`SmallBuf`.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Mods(pub u8);
impl Mods {
    pub const SHIFT: u8 = 1;
    pub const ALT: u8 = 2;
    pub const CTRL: u8 = 4;
    pub const META: u8 = 8;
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
}

/// Encode a key press to the bytes the application expects.
pub fn encode_key(key: Key, mods: Mods, modes: KeyModes) -> Vec<u8> {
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
    const K: KeyModes = KeyModes { app_cursor: false, app_keypad: false };
    const KA: KeyModes = KeyModes { app_cursor: true, app_keypad: false };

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
