//! Spawn an interactive shell on a PTY, send lines, dump raw output escaped + final screen.
//! usage: pty_dump <cols> <rows> <line>...
#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
fn main() {
    use std::io::{Read, Write};
    use std::time::{Duration, Instant};
    use termux_core::screen::Terminal;
    use termux_pty::Pty;

    let a: Vec<String> = std::env::args().collect();
    let (cols, rows): (usize, usize) = (a[1].parse().unwrap(), a[2].parse().unwrap());
    let sh = if std::path::Path::new("/system/bin/sh").exists() { "/system/bin/sh" } else { "sh" };
    let pty = Pty::spawn(sh, &["-i"], &[("TERM", "xterm-256color")], Some("/data/local/tmp"), cols as u16, rows as u16).unwrap();
    let mut r = pty.reader().unwrap();
    let mut w = pty.writer().unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut b = [0u8; 4096];
        while let Ok(n) = r.read(&mut b) {
            if n == 0 {
                break;
            }
            let _ = tx.send(b[..n].to_vec());
        }
    });
    let drain = |ms: u64, all: &mut Vec<u8>| {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            if let Ok(c) = rx.recv_timeout(Duration::from_millis(20)) {
                all.extend_from_slice(&c);
            }
        }
    };
    let mut all = Vec::new();
    drain(600, &mut all);
    for line in &a[3..] {
        w.write_all(line.as_bytes()).unwrap();
        w.write_all(b"\r").unwrap();
        drain(500, &mut all);
    }
    let mut esc = String::new();
    for &b in &all {
        match b {
            0x1b => esc.push_str("<ESC>"),
            b'\r' => esc.push_str("<CR>"),
            b'\n' => esc.push_str("<LF>\n"),
            0x20..=0x7e => esc.push(b as char),
            _ => esc.push_str(&format!("<{:02x}>", b)),
        }
    }
    println!("--- raw ---\n{esc}\n--- screen ({cols}x{rows}) ---");
    let mut t = Terminal::new(cols, rows, 100);
    t.feed(&all);
    for (i, l) in t.screen.visible_text().iter().enumerate() {
        println!("{:2}| {}", i, l);
    }
    println!("cursor row={} col={} pending_wrap={}", t.screen.cur.row, t.screen.cur.col, t.screen.cur.pending_wrap);
}
