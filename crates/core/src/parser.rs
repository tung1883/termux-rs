//! VT100/xterm escape-sequence parser (Paul Williams state machine) with a SIMD fast path
//! for runs of printable text. UTF-8 only: C1 8-bit controls are not recognised.

use termux_simd::{find_control, find_special};

pub const MAX_PARAMS: usize = 16;
pub const MAX_INTERMEDIATES: usize = 2;
const MAX_OSC: usize = 64 * 1024;
/// Largest APC payload delivered (kitty graphics chunks are normally <= 4 KiB of base64; be generous but bounded).
const MAX_APC: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    DcsEntry,
    DcsParam,
    DcsIntermediate,
    DcsPassthrough,
    DcsIgnore,
    OscString,
    SosPmApc,
    ApcString,
}

/// CSI/DCS numeric parameters. A `:` separator marks the parameter as a sub-parameter
/// of the previous one (`colon_mask` bit i set => param i follows a colon).
#[derive(Clone, Debug, Default)]
pub struct Params {
    vals: [u16; MAX_PARAMS],
    len: u8,
    colon_mask: u16,
    cur: u32,
    have_cur: bool,
    next_is_sub: bool,
}

impl Params {
    #[inline]
    fn clear(&mut self) {
        self.len = 0;
        self.cur = 0;
        self.have_cur = false;
        self.next_is_sub = false;
        self.colon_mask = 0;
    }
    fn digit(&mut self, d: u8) {
        self.cur = (self.cur * 10 + (d - b'0') as u32).min(u16::MAX as u32);
        self.have_cur = true;
    }
    fn finish(&mut self, colon: bool) {
        if (self.len as usize) < MAX_PARAMS {
            let i = self.len as usize;
            self.vals[i] = if self.have_cur { self.cur as u16 } else { 0 };
            if self.next_is_sub {
                self.colon_mask |= 1 << i;
            }
            self.len += 1;
        }
        self.cur = 0;
        self.have_cur = false;
        self.next_is_sub = colon;
    }
    fn flush(&mut self) {
        if self.have_cur || self.len > 0 || self.next_is_sub {
            self.finish(false);
        }
    }
    pub fn len(&self) -> usize {
        self.len as usize
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Param `i`, or `default` if missing or zero.
    pub fn get(&self, i: usize, default: u16) -> u16 {
        match self.vals.get(i) {
            Some(&v) if i < self.len as usize && v != 0 => v,
            _ => default,
        }
    }
    /// Raw value (0 if missing).
    pub fn raw(&self, i: usize) -> u16 {
        if i < self.len as usize { self.vals[i] } else { 0 }
    }
    pub fn is_sub(&self, i: usize) -> bool {
        i < MAX_PARAMS && self.colon_mask & (1 << i) != 0
    }
    pub fn as_slice(&self) -> &[u16] {
        &self.vals[..self.len as usize]
    }
}

/// Receiver of parsed events. All methods have empty defaults.
pub trait Perform {
    /// A run of printable characters (valid UTF-8, no controls).
    fn print(&mut self, _s: &str) {}
    /// A run of printable ASCII (0x20..0x7E) only; lets sinks skip re-validating. Defaults to `print`.
    #[inline]
    fn print_ascii(&mut self, b: &[u8]) {
        // SAFETY: callers pass only bytes in 0x20..0x7F.
        self.print(unsafe { core::str::from_utf8_unchecked(b) })
    }
    /// Text run that may contain multi-byte UTF-8. Consume the longest valid, char-aligned prefix and
    /// return its length; the parser handles whatever is left (invalid or truncated sequences).
    /// Defaults to validating with std and delegating to `print`.
    #[inline]
    fn print_utf8(&mut self, b: &[u8]) -> usize {
        let ok = match core::str::from_utf8(b) {
            Ok(s) => s.len(),
            Err(e) => e.valid_up_to(),
        };
        if ok > 0 {
            // SAFETY: validated above.
            self.print(unsafe { core::str::from_utf8_unchecked(&b[..ok]) });
        }
        ok
    }
    /// C0 control (and DEL is ignored by the parser).
    fn execute(&mut self, _byte: u8) {}
    fn csi(&mut self, _params: &Params, _intermediates: &[u8], _ignored: bool, _action: u8) {}
    /// `CSI Pm m` without intermediates (SGR): the most frequent sequence in coloured output gets its own entry
    /// point so sinks can skip the general dispatch. Defaults to `csi`.
    #[inline]
    fn sgr(&mut self, params: &Params) {
        self.csi(params, &[], false, b'm');
    }
    fn esc(&mut self, _intermediates: &[u8], _byte: u8) {}
    /// Full OSC payload (without the introducer and terminator).
    fn osc(&mut self, _payload: &[u8], _bell_terminated: bool) {}
    /// Full APC payload (`ESC _ ... ST`), e.g. the kitty graphics protocol.
    fn apc(&mut self, _payload: &[u8]) {}
    fn dcs_hook(&mut self, _params: &Params, _intermediates: &[u8], _action: u8) {}
    fn dcs_put(&mut self, _byte: u8) {}
    fn dcs_unhook(&mut self) {}
}

pub struct Parser {
    state: State,
    params: Params,
    inter: [u8; MAX_INTERMEDIATES],
    inter_len: u8,
    ignore: bool,
    osc: Vec<u8>,
    osc_overflow: bool,
    apc: Vec<u8>,
    apc_overflow: bool,
    /// partial UTF-8 sequence carried across feed() calls
    pend: [u8; 4],
    pend_len: u8,
    pend_need: u8,
    /// previous byte inside a string was ESC (waiting for '\\')
    str_esc: bool,
}

const REPLACEMENT: &str = "\u{FFFD}";

impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}

impl Parser {
    pub fn new() -> Self {
        Parser {
            state: State::Ground,
            params: Params::default(),
            inter: [0; MAX_INTERMEDIATES],
            inter_len: 0,
            ignore: false,
            osc: Vec::new(),
            osc_overflow: false,
            apc: Vec::new(),
            apc_overflow: false,
            pend: [0; 4],
            pend_len: 0,
            pend_need: 0,
            str_esc: false,
        }
    }

    fn clear(&mut self) {
        self.params.clear();
        self.inter_len = 0;
        self.ignore = false;
    }

    fn collect(&mut self, b: u8) {
        if (self.inter_len as usize) < MAX_INTERMEDIATES {
            self.inter[self.inter_len as usize] = b;
            self.inter_len += 1;
        } else {
            self.ignore = true;
        }
    }

    /// Feed a chunk of bytes. Chunks may split sequences anywhere.
    pub fn feed<P: Perform>(&mut self, p: &mut P, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            if self.state == State::Ground {
                // finish a UTF-8 sequence split by the previous chunk
                if self.pend_len > 0 {
                    let b = bytes[0];
                    if (0x80..0xC0).contains(&b) {
                        self.pend[self.pend_len as usize] = b;
                        self.pend_len += 1;
                        bytes = &bytes[1..];
                        if self.pend_len == self.pend_need {
                            let n = self.pend_len as usize;
                            match core::str::from_utf8(&self.pend[..n]) {
                                Ok(s) => p.print(s),
                                Err(_) => p.print(REPLACEMENT),
                            }
                            self.pend_len = 0;
                        }
                    } else {
                        p.print(REPLACEMENT);
                        self.pend_len = 0;
                    }
                    continue;
                }
                let n = if bytes[0] < 0x20 { 0 } else { find_special(bytes) };
                if n > 0 {
                    // SAFETY: bytes[..n] are all < 0x7F and >= 0x20 => ASCII.
                    p.print_ascii(&bytes[..n]);
                    bytes = &bytes[n..];
                    continue;
                }
                let b0 = bytes[0];
                if b0 < 0x20 && b0 != 0x1B && b0 != 0x18 && b0 != 0x1A {
                    // plain C0 control in Ground: no state change, skip the state machine
                    p.execute(b0);
                    bytes = &bytes[1..];
                    continue;
                }
                if bytes[0] == 0x1B && bytes.len() > 2 && bytes[1] == b'[' {
                    if let Some(k) = self.csi_fast(p, &bytes[2..]) {
                        bytes = &bytes[2 + k..];
                        continue;
                    }
                }
                if bytes[0] >= 0x80 {
                    let m = find_control(bytes);
                    let run = &bytes[..m];
                    bytes = &bytes[m..];
                    self.print_utf8_run(p, run, bytes.is_empty());
                    continue;
                }
            }
            let b = bytes[0];
            bytes = &bytes[1..];
            self.advance(p, b);
        }
    }

    /// Fast path for a complete `CSI [?<=>] params final` entirely inside `rest` (bytes after `ESC [`).
    /// Returns bytes consumed, or None (nothing consumed, parser state untouched) when the sequence has
    /// intermediates, sub-parameters, embedded controls, or is split by the end of the chunk.
    #[inline]
    fn csi_fast<P: Perform>(&mut self, p: &mut P, rest: &[u8]) -> Option<usize> {
        self.clear();
        let mut i = 0;
        if let Some(&m @ 0x3C..=0x3F) = rest.first() {
            self.collect(m);
            i = 1;
        }
        // parse into locals and publish once: far fewer stores than updating `self.params` per digit
        let mut vals = [0u16; MAX_PARAMS];
        let (mut len, mut cur, mut have) = (0usize, 0u32, false);
        while i < rest.len() {
            let b = rest[i];
            i += 1;
            match b {
                b'0'..=b'9' => {
                    cur = (cur * 10 + (b - b'0') as u32).min(u16::MAX as u32);
                    have = true;
                }
                b';' => {
                    if len < MAX_PARAMS {
                        vals[len] = cur as u16;
                        len += 1;
                    }
                    cur = 0;
                    have = false;
                }
                0x40..=0x7E => {
                    if have || len > 0 {
                        if len < MAX_PARAMS {
                            vals[len] = cur as u16;
                            len += 1;
                        }
                    }
                    self.params.vals = vals;
                    self.params.len = len as u8;
                    if b == b'm' && self.inter_len == 0 {
                        p.sgr(&self.params);
                        return Some(i);
                    }
                    p.csi(&self.params, &self.inter[..self.inter_len as usize], false, b);
                    return Some(i);
                }
                _ => return None,
            }
        }
        None
    }

    fn print_utf8_run<P: Perform>(&mut self, p: &mut P, mut run: &[u8], at_end: bool) {
        let k = p.print_utf8(run);
        run = &run[k..];
        if run.is_empty() {
            return;
        }
        loop {
            match core::str::from_utf8(run) {
                Ok(s) => {
                    if !s.is_empty() {
                        p.print(s);
                    }
                    return;
                }
                Err(e) => {
                    let ok = e.valid_up_to();
                    if ok > 0 {
                        p.print(unsafe { core::str::from_utf8_unchecked(&run[..ok]) });
                    }
                    match e.error_len() {
                        Some(l) => {
                            p.print(REPLACEMENT);
                            run = &run[ok + l..];
                        }
                        None => {
                            // truncated sequence at end of run
                            let tail = &run[ok..];
                            if at_end {
                                let need = match tail[0] {
                                    0xC2..=0xDF => 2,
                                    0xE0..=0xEF => 3,
                                    _ => 4,
                                };
                                self.pend[..tail.len()].copy_from_slice(tail);
                                self.pend_len = tail.len() as u8;
                                self.pend_need = need;
                            } else {
                                p.print(REPLACEMENT);
                            }
                            return;
                        }
                    }
                }
            }
        }
    }

    fn enter(&mut self, s: State) {
        self.state = s;
    }

    fn advance<P: Perform>(&mut self, p: &mut P, b: u8) {
        use State::*;
        // "anywhere" transitions (not inside strings, which have their own handling)
        match self.state {
            OscString | DcsPassthrough | SosPmApc | ApcString | DcsEntry | DcsParam | DcsIntermediate | DcsIgnore => {}
            _ => match b {
                0x18 | 0x1A => {
                    p.execute(b);
                    self.enter(Ground);
                    return;
                }
                0x1B => {
                    self.clear();
                    self.enter(Escape);
                    return;
                }
                _ => {}
            },
        }
        match self.state {
            Ground => match b {
                0x00..=0x1F => p.execute(b),
                0x7F => {}
                _ => {
                    // lone byte >= 0x80 reaching here begins a UTF-8 seq handled by feed(); stray => FFFD
                    p.print(REPLACEMENT)
                }
            },
            Escape => match b {
                0x00..=0x17 | 0x19 | 0x1C..=0x1F => p.execute(b),
                0x20..=0x2F => {
                    self.collect(b);
                    self.enter(EscapeIntermediate);
                }
                b'[' => {
                    self.clear();
                    self.enter(CsiEntry);
                }
                b']' => {
                    self.osc.clear();
                    self.osc_overflow = false;
                    self.str_esc = false;
                    self.enter(OscString);
                }
                b'P' => {
                    self.clear();
                    self.enter(DcsEntry);
                }
                b'_' => {
                    self.apc.clear();
                    self.apc_overflow = false;
                    self.str_esc = false;
                    self.enter(ApcString);
                }
                b'X' | b'^' => {
                    self.str_esc = false;
                    self.enter(SosPmApc);
                }
                0x30..=0x7E => {
                    p.esc(&self.inter[..self.inter_len as usize], b);
                    self.enter(Ground);
                }
                _ => {}
            },
            EscapeIntermediate => match b {
                0x00..=0x17 | 0x19 | 0x1C..=0x1F => p.execute(b),
                0x20..=0x2F => self.collect(b),
                0x30..=0x7E => {
                    p.esc(&self.inter[..self.inter_len as usize], b);
                    self.enter(Ground);
                }
                _ => {}
            },
            CsiEntry | CsiParam => match b {
                0x00..=0x17 | 0x19 | 0x1C..=0x1F => p.execute(b),
                b'0'..=b'9' => {
                    self.params.digit(b);
                    self.enter(CsiParam);
                }
                b';' => {
                    self.params.finish(false);
                    self.enter(CsiParam);
                }
                b':' => {
                    self.params.finish(true);
                    self.enter(CsiParam);
                }
                0x3C..=0x3F => {
                    if self.state == CsiEntry {
                        self.collect(b); // private marker < = > ?
                        self.enter(CsiParam);
                    } else {
                        self.enter(CsiIgnore);
                    }
                }
                0x20..=0x2F => {
                    self.params.flush();
                    self.collect(b);
                    self.enter(CsiIntermediate);
                }
                0x40..=0x7E => {
                    self.params.flush();
                    p.csi(&self.params, &self.inter[..self.inter_len as usize], self.ignore, b);
                    self.enter(Ground);
                }
                _ => {}
            },
            CsiIntermediate => match b {
                0x00..=0x17 | 0x19 | 0x1C..=0x1F => p.execute(b),
                0x20..=0x2F => self.collect(b),
                0x30..=0x3F => self.enter(CsiIgnore),
                0x40..=0x7E => {
                    p.csi(&self.params, &self.inter[..self.inter_len as usize], self.ignore, b);
                    self.enter(Ground);
                }
                _ => {}
            },
            CsiIgnore => match b {
                0x00..=0x17 | 0x19 | 0x1C..=0x1F => p.execute(b),
                0x40..=0x7E => self.enter(Ground),
                _ => {}
            },
            DcsEntry | DcsParam => match b {
                b'0'..=b'9' => {
                    self.params.digit(b);
                    self.enter(DcsParam);
                }
                b';' => {
                    self.params.finish(false);
                    self.enter(DcsParam);
                }
                b':' => self.enter(DcsIgnore),
                0x3C..=0x3F => {
                    if self.state == DcsEntry {
                        self.collect(b);
                        self.enter(DcsParam);
                    } else {
                        self.enter(DcsIgnore);
                    }
                }
                0x20..=0x2F => {
                    self.params.flush();
                    self.collect(b);
                    self.enter(DcsIntermediate);
                }
                0x40..=0x7E => {
                    self.params.flush();
                    p.dcs_hook(&self.params, &self.inter[..self.inter_len as usize], b);
                    self.str_esc = false;
                    self.enter(DcsPassthrough);
                }
                0x1B => self.enter(Escape),
                _ => {}
            },
            DcsIntermediate => match b {
                0x20..=0x2F => self.collect(b),
                0x30..=0x3F => self.enter(DcsIgnore),
                0x40..=0x7E => {
                    p.dcs_hook(&self.params, &self.inter[..self.inter_len as usize], b);
                    self.str_esc = false;
                    self.enter(DcsPassthrough);
                }
                0x1B => self.enter(Escape),
                _ => {}
            },
            DcsIgnore | SosPmApc => {
                if self.str_esc {
                    self.str_esc = false;
                    if b == b'\\' {
                        self.enter(Ground);
                    } else if b == 0x1B {
                        self.str_esc = true;
                    } else {
                        self.clear();
                        self.state = Escape;
                        self.advance(p, b);
                    }
                } else if b == 0x1B {
                    self.str_esc = true;
                } else if b == 0x18 || b == 0x1A {
                    self.enter(Ground);
                }
            }
            DcsPassthrough => {
                if self.str_esc {
                    self.str_esc = false;
                    p.dcs_unhook();
                    if b == b'\\' {
                        self.enter(Ground);
                    } else {
                        self.clear();
                        self.state = Escape;
                        self.advance(p, b);
                    }
                } else if b == 0x1B {
                    self.str_esc = true;
                } else if b == 0x18 || b == 0x1A {
                    p.dcs_unhook();
                    self.enter(Ground);
                } else if b != 0x7F {
                    p.dcs_put(b);
                }
            }
            ApcString => {
                if self.str_esc {
                    self.str_esc = false;
                    if b == b'\\' {
                        if !self.apc_overflow {
                            p.apc(&self.apc);
                        }
                        self.apc.clear();
                        self.enter(Ground);
                    } else {
                        // ESC inside APC aborts it and starts a new sequence
                        self.apc.clear();
                        self.clear();
                        self.state = Escape;
                        self.advance(p, b);
                    }
                } else {
                    match b {
                        0x1B => self.str_esc = true,
                        0x18 | 0x1A => {
                            self.apc.clear();
                            self.enter(Ground)
                        }
                        0x00..=0x1F => {}
                        _ => {
                            if self.apc.len() < MAX_APC {
                                self.apc.push(b);
                            } else {
                                self.apc_overflow = true;
                            }
                        }
                    }
                }
            }
            OscString => {
                if self.str_esc {
                    self.str_esc = false;
                    if b == b'\\' {
                        self.finish_osc(p, false);
                    } else {
                        // ESC inside OSC aborts it and starts a new sequence
                        self.clear();
                        self.state = Escape;
                        self.advance(p, b);
                    }
                } else {
                    match b {
                        0x07 => self.finish_osc(p, true),
                        0x1B => self.str_esc = true,
                        0x18 | 0x1A => self.enter(Ground),
                        0x00..=0x1F => {}
                        _ => {
                            if self.osc.len() < MAX_OSC {
                                self.osc.push(b);
                            } else {
                                self.osc_overflow = true;
                            }
                        }
                    }
                }
            }
        }
    }

    fn finish_osc<P: Perform>(&mut self, p: &mut P, bell: bool) {
        if !self.osc_overflow {
            p.osc(&self.osc, bell);
        }
        self.osc.clear();
        self.enter(State::Ground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Rec(Vec<String>);
    impl Perform for Rec {
        fn print(&mut self, s: &str) {
            // coalesce adjacent prints so chunking doesn't change the transcript
            if let Some(last) = self.0.last_mut() {
                if last.starts_with("P:") {
                    last.push_str(s);
                    return;
                }
            }
            self.0.push(format!("P:{s}"));
        }
        fn execute(&mut self, b: u8) {
            self.0.push(format!("X:{b:02x}"));
        }
        fn csi(&mut self, p: &Params, i: &[u8], ig: bool, a: u8) {
            let subs: String = (0..p.len()).map(|k| if p.is_sub(k) { ':' } else { ',' }).collect();
            self.0.push(format!("C:{:?}{}|{}|{}|{}", p.as_slice(), subs, String::from_utf8_lossy(i), ig, a as char));
        }
        fn esc(&mut self, i: &[u8], b: u8) {
            self.0.push(format!("E:{}{}", String::from_utf8_lossy(i), b as char));
        }
        fn osc(&mut self, d: &[u8], bell: bool) {
            self.0.push(format!("O:{}:{}", String::from_utf8_lossy(d), bell));
        }
        fn apc(&mut self, d: &[u8]) {
            self.0.push(format!("A:{}", String::from_utf8_lossy(d)));
        }
        fn dcs_hook(&mut self, p: &Params, i: &[u8], a: u8) {
            self.0.push(format!("H:{:?}|{}|{}", p.as_slice(), String::from_utf8_lossy(i), a as char));
        }
        fn dcs_put(&mut self, b: u8) {
            self.0.push(format!("D:{}", b as char));
        }
        fn dcs_unhook(&mut self) {
            self.0.push("U".into());
        }
    }

    fn run(chunks: &[&[u8]]) -> Vec<String> {
        let mut p = Parser::new();
        let mut r = Rec::default();
        for c in chunks {
            p.feed(&mut r, c);
        }
        r.0
    }
    fn one(b: &[u8]) -> Vec<String> {
        run(&[b])
    }

    #[test]
    fn plain_and_controls() {
        assert_eq!(one(b"hi\r\nyo"), ["P:hi", "X:0d", "X:0a", "P:yo"]);
    }

    #[test]
    fn csi_basic() {
        assert_eq!(one(b"[1;31mX"), ["C:[1, 31],,||false|m", "P:X"]);
        assert_eq!(one(b"[H"), ["C:[]||false|H"]);
        assert_eq!(one(b"[;5H"), ["C:[0, 5],,||false|H"]);
    }

    #[test]
    fn csi_private_and_intermediate() {
        assert_eq!(one(b"[?1049h"), ["C:[1049],|?|false|h"]);
        assert_eq!(one(b"[0 q"), ["C:[0],| |false|q"]);
    }

    #[test]
    fn csi_colon_subparams() {
        assert_eq!(
            one(b"[38:2::255:0:10m"),
            ["C:[38, 2, 0, 255, 0, 10],:::::||false|m"]
        );
    }

    #[test]
    fn esc_dispatch() {
        assert_eq!(one(b"\x1b7\x1b(B\x1bM"), ["E:7", "E:(B", "E:M"]);
    }

    #[test]
    fn osc_bel_and_st() {
        assert_eq!(one(b"\x1b]0;title\x07x"), ["O:0;title:true", "P:x"]);
        assert_eq!(one(b"\x1b]8;;http://a\x1b\\x"), ["O:8;;http://a:false", "P:x"]);
    }

    #[test]
    fn osc_utf8_title() {
        assert_eq!(one("\x1b]2;héllo\x07".as_bytes()), ["O:2;héllo:true"]);
    }

    #[test]
    fn dcs_passthrough() {
        assert_eq!(one(b"\x1bP1$rab\x1b\\"), ["H:[1]|$|r", "D:a", "D:b", "U"]);
    }

    #[test]
    fn can_sub_abort() {
        assert_eq!(one(b"\x1b[12\x18a"), ["X:18", "P:a"]);
        assert_eq!(one(b"\x1b[12\x1ba"), ["E:a"]);
    }

    #[test]
    fn utf8_run_and_invalid() {
        assert_eq!(one("日本語 ok".as_bytes()), ["P:日本語 ok"]);
        assert_eq!(one(b"a\xffb"), ["P:a\u{FFFD}b"]);
        assert_eq!(one(b"a\xe6\x97\n"), ["P:a\u{FFFD}", "X:0a"]); // truncated before control
    }

    #[test]
    fn every_split_point_gives_same_result() {
        let inputs: Vec<Vec<u8>> = vec![
            "日本語 hello \x1b[1;38:2::1:2:3m世界\x1b[0m\r\n\x1b]0;tïtle\x07é😀 end".as_bytes().to_vec(),
            b"\x1bP1;2$qm\x1b\\\x1b[?25l\x1b[2 q".to_vec(),
        ];
        for inp in inputs {
            let whole = one(&inp);
            for i in 0..=inp.len() {
                assert_eq!(run(&[&inp[..i], &inp[i..]]), whole, "split at {i}");
            }
            // byte by byte
            let singles: Vec<&[u8]> = inp.chunks(1).collect();
            assert_eq!(run(&singles), whole, "byte-by-byte");
        }
    }

    #[test]
    fn never_panics_on_random_bytes() {
        let mut s = 0x1234_5678_9abc_def0u64;
        let mut buf = vec![0u8; 1 << 16];
        for round in 0..64 {
            for b in buf.iter_mut() {
                s ^= s >> 12;
                s ^= s << 25;
                s ^= s >> 27;
                let v = s.wrapping_mul(0x2545F4914F6CDD1D) as u8;
                // bias towards escape-ish bytes
                *b = if round % 2 == 0 { v } else { b"\x1b[];:?0123456789mH\x07\\P]"[(v as usize) % 20] };
            }
            let mut p = Parser::new();
            let mut r = Rec::default();
            p.feed(&mut r, &buf);
        }
    }

    #[test]
    fn apc_payload_and_chunking() {
        let whole = run(&[b"a\x1b_Ga=q,i=1;AAAA\x1b\\b"]);
        assert_eq!(whole, vec!["P:a", "A:Ga=q,i=1;AAAA", "P:b"]);
        let bytes = b"a\x1b_Ga=q,i=1;AAAA\x1b\\b";
        for cut in 1..bytes.len() {
            assert_eq!(run(&[&bytes[..cut], &bytes[cut..]]), whole, "split at {cut}");
        }
    }

    #[test]
    fn apc_aborts_on_can_and_esc_restarts_and_oversize_is_dropped() {
        assert_eq!(run(&[b"\x1b_Gabc\x18x"]), vec!["P:x"]);
        assert_eq!(run(&[b"\x1b_Gabc\x1b[1mz"]), run(&[b"\x1b[1mz"]));
        let mut big = b"\x1b_G".to_vec();
        big.extend(std::iter::repeat(b'A').take(super::MAX_APC + 10));
        big.extend_from_slice(b"\x1b\\ok");
        assert_eq!(run(&[&big]), vec!["P:ok"]);
    }
}
