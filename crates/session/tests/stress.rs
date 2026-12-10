//! Concurrency stress: one thread parses (feed), one takes renderer snapshots, one resizes and changes the viewport.
//! Run normally for logic bugs/deadlocks and under ThreadSanitizer (`-Zsanitizer=thread`) for data races.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use termux_session::{Shared, Staging};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
}

fn noise(r: &mut Rng, buf: &mut Vec<u8>) {
    buf.clear();
    const POOL: &[&[u8]] = &[
        b"hello world ", b"\x1b[31m", b"\x1b[0m", b"\x1b[2J", b"\x1b[H", b"\r\n", b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[3;7r",
        "日本語".as_bytes(), b"\x1b[K", b"\x1b[10;5H", b"\x1b[L", b"\x1b[M", b"\x1b]0;title\x07", b"\x1b[6n", b"\t", b"\x1b[38;2;1;2;3m",
    ];
    for _ in 0..(1 + r.next() % 40) {
        buf.extend_from_slice(POOL[(r.next() as usize) % POOL.len()]);
    }
}

#[test]
fn parse_snapshot_resize_in_parallel() {
    let shared = Arc::new(Shared::new(80, 24, 500));
    let stop = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + Duration::from_millis(1500);

    let feeder = {
        let (sh, stop) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let (mut r, mut buf, mut fed) = (Rng(1), Vec::new(), 0u64);
            while !stop.load(Ordering::Relaxed) {
                noise(&mut r, &mut buf);
                let _ = sh.feed(&buf, &|| {});
                fed += buf.len() as u64;
            }
            fed
        })
    };
    let snapper = {
        let (sh, stop) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let (mut st, mut snaps) = (Staging::default(), 0u64);
            let mut r = Rng(7);
            while !stop.load(Ordering::Relaxed) {
                st.top_row = -((r.next() % 8) as i32);
                if sh.snapshot_timed(&mut st).is_some() {
                    snaps += 1;
                    // invariants a renderer relies on
                    assert_eq!(st.cells.len(), st.cols * st.rows);
                    assert!(st.cursor.col < st.cols && st.cursor.row < st.rows);
                    assert!(st.dirty_rows.iter().all(|&d| d < st.rows));
                }
                sh.mark_dirty();
            }
            snaps
        })
    };
    let resizer = {
        let (sh, stop) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let mut r = Rng(99);
            while !stop.load(Ordering::Relaxed) {
                let (c, rows) = (2 + (r.next() % 120) as usize, 2 + (r.next() % 60) as usize);
                sh.term.lock().unwrap().screen.resize(c, rows);
                sh.mark_dirty();
                std::thread::sleep(Duration::from_micros(200));
            }
        })
    };
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    stop.store(true, Ordering::Relaxed);
    let fed = feeder.join().expect("feeder panicked");
    let snaps = snapper.join().expect("snapshotter panicked");
    resizer.join().expect("resizer panicked");
    assert!(fed > 0 && snaps > 0, "fed={fed} snaps={snaps}");
}
