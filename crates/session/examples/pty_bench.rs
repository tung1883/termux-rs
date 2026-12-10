//! PTY end-to-end throughput + snapshot lock-hold benchmark (unix only).
//! usage: pty_bench <file> [runs=5] [cols=80] [rows=24]
#[cfg(not(unix))]
fn main() {
    eprintln!("unix only");
}

#[cfg(unix)]
fn main() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use termux_pty::Pty;
    use termux_session::{Session, Staging};

    let a: Vec<String> = std::env::args().collect();
    let file = a.get(1).expect("file").clone();
    let runs: usize = a.get(2).map_or(5, |s| s.parse().unwrap());
    let cols: usize = a.get(3).map_or(80, |s| s.parse().unwrap());
    let rows: usize = a.get(4).map_or(24, |s| s.parse().unwrap());
    let size = std::fs::metadata(&file).unwrap().len() as f64;
    let sh = if std::path::Path::new("/system/bin/sh").exists() { "/system/bin/sh" } else { "sh" };

    for with_renderer in [false, true] {
        let mut mbps = Vec::new();
        let mut holds: Vec<u64> = Vec::new();
        let mut all_waits: Vec<u64> = Vec::new();
        let mut frames = 0usize;
        for _ in 0..runs {
            let pty = Pty::spawn(sh, &["-c", &format!("cat {file}")], &[("TERM", "xterm-256color")], None, cols as u16, rows as u16).unwrap();
            let t0 = Instant::now();
            let mut s = Session::start(pty.reader().unwrap(), pty.writer().unwrap(), cols, rows, 2000, || {});
            let stop = Arc::new(AtomicBool::new(false));
            let sess = Arc::new(());
            let _ = sess;
            let shared = s.shared.clone();
            // renderer emulation: 60 Hz snapshot loop on its own thread
            let h = if with_renderer {
                let stop = stop.clone();
                let ses_ptr = &s as *const Session as usize;
                Some(std::thread::spawn(move || {
                    // SAFETY: Session outlives this thread (joined before `s` is dropped).
                    let ses: &Session = unsafe { &*(ses_ptr as *const Session) };
                    let mut st = Staging::default();
                    let mut holds = Vec::new();
                    let mut waits = Vec::new();
                    let mut frames = 0usize;
                    while !stop.load(Ordering::Acquire) {
                        if let Some(d) = ses.snapshot_timed(&mut st) {
                            holds.push(d.hold.as_nanos() as u64);
                            waits.push(d.wait.as_nanos() as u64);
                            frames += 1;
                        }
                        std::thread::sleep(Duration::from_micros(16_667));
                    }
                    (holds, waits, frames)
                }))
            } else {
                None
            };
            s.join();
            let el = t0.elapsed().as_secs_f64();
            stop.store(true, Ordering::Release);
            if let Some(h) = h {
                let (hd, wd, f) = h.join().unwrap();
                holds.extend(hd);
                all_waits.extend(wd);
                frames += f;
            }
            let _ = shared;
            mbps.push(size / 1e6 / el);
        }
        mbps.sort_by(|a, b| a.partial_cmp(b).unwrap());
        print!("renderer_polling={} runs={} median={:.1} MB/s min={:.1} max={:.1}", with_renderer, runs, mbps[mbps.len() / 2], mbps[0], mbps[mbps.len() - 1]);
        if with_renderer && !holds.is_empty() {
            holds.sort();
            let p = |q: f64| holds[((holds.len() - 1) as f64 * q) as usize] as f64 / 1000.0;
            print!(" | snapshots={} hold(copy) p50={:.1}us p99={:.1}us max={:.1}us", frames, p(0.5), p(0.99), p(1.0));
            all_waits.sort();
            let w = |q: f64| all_waits[((all_waits.len() - 1) as f64 * q) as usize] as f64 / 1000.0;
            print!(" wait p50={:.1}us p99={:.1}us max={:.1}us", w(0.5), w(0.99), w(1.0));
        }
        println!();
    }
}
