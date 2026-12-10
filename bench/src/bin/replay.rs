//! Feed a trace to a sink in fixed read sizes; report MB/s.
//! usage: replay <trace> [read_size_kib=64] [runs=10] [parse|screen=parse]
//! Sink: termux-core parser + counting Perform (parser-only throughput).
use std::time::Instant;

use termux_core::parser::{Params, Parser, Perform};
use termux_core::screen::Terminal;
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
    let chunk = a.get(2).map_or(64, |s| s.parse().unwrap()) * 1024;
    let runs: usize = a.get(3).map_or(10, |s| s.parse().unwrap());
    let screen_mode = a.get(4).map_or(false, |m| m == "screen");
    let mut mbps = Vec::new();
    let mut allocs_per_mib = 0.0;
    let mut check = 0usize;
    for _ in 0..runs + 1 {
        let mut parser = Parser::new();
        let mut sink = Count::default();
        let mut term = Terminal::new(80, 24, 2000);
        let a0 = ALLOCS.load(Ordering::Relaxed);
        let t = Instant::now();
        if screen_mode {
            for c in data.chunks(chunk) {
                term.feed(std::hint::black_box(c));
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
        data.len(), if screen_mode { "screen" } else { "parse" }, chunk / 1024, runs, med, p5, mbps[0], mbps[mbps.len() - 1], allocs_per_mib, check
    );
}
