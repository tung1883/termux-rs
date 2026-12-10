//! Feed a trace to a sink in fixed read sizes; report MB/s.
//! usage: replay <trace> [read_size_kib=64] [runs=10] [parse|screen=parse]
//! Sink: termux-core parser + counting Perform (parser-only throughput).
use std::time::Instant;

use termux_core::parser::{Params, Parser, Perform};
use termux_core::screen::Terminal;
#[cfg(feature = "ghostty")]
#[path = "../ghostty.rs"]
mod ghostty;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAlloc;
static ALLOCS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        System.realloc(p, l, n)
    }
}
#[global_allocator]
static A: CountingAlloc = CountingAlloc;

#[derive(Default)]
struct Count {
    printed: usize,
    execs: usize,
    csis: usize,
    other: usize,
}
impl Perform for Count {
    fn print(&mut self, s: &str) {
        self.printed += s.len();
    }
    fn execute(&mut self, _: u8) {
        self.execs += 1;
    }
    fn csi(&mut self, _: &Params, _: &[u8], _: bool, _: u8) {
        self.csis += 1;
    }
    fn esc(&mut self, _: &[u8], _: u8) {
        self.other += 1;
    }
    fn osc(&mut self, _: &[u8], _: bool) {
        self.other += 1;
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 2 {
        eprintln!("usage: replay <trace> [read_size_kib=64] [runs=10]");
        std::process::exit(2);
    }
    let data = std::fs::read(&a[1]).expect("read trace");
    if a.get(4).map_or(false, |m| m == "contend" || m == "solo") {
        contend(&a);
        return;
    }
    let chunk = a.get(2).map_or(64, |s| s.parse().unwrap()) * 1024;
    let runs: usize = a.get(3).map_or(10, |s| s.parse().unwrap());
    let mode = a.get(4).map_or("parse", |m| m.as_str());
    let screen_mode = mode == "screen" || mode == "screen-sync";
    let ghostty_mode = mode == "ghostty" || mode == "ghostty-sync";
    let sync = mode.ends_with("-sync");
    let mut st = termux_session::Staging::default();
    let mut mbps = Vec::new();
    let mut allocs_per_mib = 0.0;
    let mut check = 0usize;
    for _ in 0..runs + 1 {
        let mut parser = Parser::new();
        let mut sink = Count::default();
        let mut term = Terminal::new(80, 24, 2000);
        #[cfg(feature = "ghostty")]
        let mut gt = ghostty::Ghostty::new(80, 24);
        let a0 = ALLOCS.load(Ordering::Relaxed);
        let t = Instant::now();
        if ghostty_mode {
            #[cfg(feature = "ghostty")]
            {
                for c in data.chunks(chunk) {
                    gt.feed(std::hint::black_box(c));
                    if sync {
                        gt.sync(&mut st);
                    }
                }
                check += gt.cursor().0;
            }
            #[cfg(not(feature = "ghostty"))]
            panic!("built without --features ghostty");
        } else if screen_mode || sync {
            for c in data.chunks(chunk) {
                term.feed(std::hint::black_box(c));
                if sync {
                    st.sync_from(&mut term);
                }
            }
            check += term.screen.cur.row;
        } else {
            for c in data.chunks(chunk) {
                parser.feed(&mut sink, std::hint::black_box(c));
            }
            check += sink.printed + sink.execs + sink.csis + sink.other;
        }
        allocs_per_mib = (ALLOCS.load(Ordering::Relaxed) - a0) as f64 / (data.len() as f64 / 1048576.0);
        let s = t.elapsed().as_secs_f64();
        mbps.push(data.len() as f64 / 1e6 / s);
    }
    mbps.remove(0); // warm-up
    mbps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = mbps[mbps.len() / 2];
    let p5 = mbps[mbps.len() / 20];
    println!(
        "bytes={} mode={} chunk={}KiB runs={} median={:.1} MB/s p5={:.1} MB/s min={:.1} max={:.1} allocs/MiB={:.1} (check={})",
        data.len(), mode, chunk / 1024, runs, med, p5, mbps[0], mbps[mbps.len() - 1], allocs_per_mib, check
    );
}

/// Parse through `Shared::feed` (the real I/O-thread path: 4 KiB lock slices) while a renderer thread snapshots at
/// ~90 Hz (`contend`) or not at all (`solo`). The difference is the cost of the renderer hand-off.
fn contend(a: &[String]) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    let data = std::fs::read(&a[1]).expect("read trace");
    let chunk = a.get(2).map_or(64, |s| s.parse::<usize>().unwrap()) * 1024;
    let runs: usize = a.get(3).map_or(10, |s| s.parse().unwrap());
    let with_renderer = a[4] == "contend";
    let mut mbps = Vec::new();
    let (mut snaps, mut hold_max, mut hold_sum) = (0u64, 0u128, 0u128);
    for _ in 0..runs + 1 {
        let shared = Arc::new(termux_session::Shared::new(80, 24, 2000));
        let stop = Arc::new(AtomicBool::new(false));
        let r = if with_renderer {
            let (sh, st) = (shared.clone(), stop.clone());
            Some(std::thread::spawn(move || {
                let mut stg = termux_session::Staging::default();
                let (mut n, mut hmax, mut hsum) = (0u64, 0u128, 0u128);
                while !st.load(Ordering::Relaxed) {
                    std::thread::sleep(std::time::Duration::from_micros(11_000));
                    if let Some(t) = sh.snapshot_timed(&mut stg) {
                        n += 1;
                        hmax = hmax.max(t.hold.as_nanos());
                        hsum += t.hold.as_nanos();
                    }
                }
                (n, hmax, hsum)
            }))
        } else {
            None
        };
        let t = Instant::now();
        for c in data.chunks(chunk) {
            shared.feed(std::hint::black_box(c), &|| {});
            shared.mark_dirty();
        }
        let s = t.elapsed().as_secs_f64();
        stop.store(true, Ordering::Relaxed);
        if let Some(h) = r {
            let (n, hm, hs) = h.join().unwrap();
            snaps += n;
            hold_max = hold_max.max(hm);
            hold_sum += hs;
        }
        mbps.push(data.len() as f64 / 1e6 / s);
    }
    mbps.remove(0);
    mbps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "mode={} median={:.1} MB/s min={:.1} snapshots={} hold_avg={}ns hold_max={}ns",
        a[4], mbps[mbps.len() / 2], mbps[0], snaps, if snaps > 0 { hold_sum / snaps as u128 } else { 0 }, hold_max
    );
}
