//! I/O thread + shared terminal state + dirty-row snapshot hand-off.
//!
//! Threads: the I/O thread reads the PTY and parses (holding the terminal lock once per read
//! buffer); the renderer calls [`Session::snapshot`], which holds the lock only long enough to
//! memcpy the dirty rows into a [`Staging`] buffer.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use termux_core::cell::{Cell, Style};
use termux_core::screen::{Cursor, Terminal};

pub struct Shared {
    pub term: Mutex<Terminal>,
    dirty: AtomicBool,
    pub eof: AtomicBool,
    pub bytes_read: AtomicU64,
    /// total ns the I/O thread spent parsing under the lock (for benchmarks)
    pub parse_ns: AtomicU64,
    /// set by the renderer while it waits for the lock; the parser yields between slices
    want_snapshot: AtomicBool,
}


impl Shared {
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Shared {
        Shared {
            term: Mutex::new(Terminal::new(cols, rows, scrollback)),
            dirty: AtomicBool::new(true),
            eof: AtomicBool::new(false),
            bytes_read: AtomicU64::new(0),
            parse_ns: AtomicU64::new(0),
            want_snapshot: AtomicBool::new(false),
        }
    }

    /// Parse `data` in short lock-holding slices. Returns terminal-generated replies (DSR/DA...)
    /// that the caller must write back to the child. `on_dirty` fires on the clean->dirty edge.
    pub fn feed(&self, data: &[u8], on_dirty: &dyn Fn()) -> Vec<u8> {
        let t0 = Instant::now();
        let mut responses = Vec::new();
        let mut any_dirty = false;
        for slice in data.chunks(PARSE_SLICE) {
            {
                let mut t = self.term.lock().unwrap();
                let before = (t.screen.cur.row, t.screen.cur.col, t.screen.modes, t.screen.cursor_style);
                t.feed(slice);
                // a cursor move or a cursor mode/style change dirties no row, but it must still be redrawn
                if t.screen.any_dirty || before != (t.screen.cur.row, t.screen.cur.col, t.screen.modes, t.screen.cursor_style) {
                    any_dirty = true;
                }
                if !t.screen.responses.is_empty() {
                    responses.extend_from_slice(&t.screen.take_responses());
                }
            }
            // let a waiting renderer in (std Mutex is not fair)
            let mut spins = 0;
            while self.want_snapshot.load(Ordering::Acquire) && spins < 1000 {
                std::thread::yield_now();
                spins += 1;
            }
        }
        self.parse_ns.fetch_add(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
        self.bytes_read.fetch_add(data.len() as u64, Ordering::Relaxed);
        if any_dirty && !self.dirty.swap(true, Ordering::AcqRel) {
            on_dirty();
        }
        responses
    }

    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    pub fn snapshot_timed(&self, st: &mut Staging) -> Option<SnapshotTiming> {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return None;
        }
        let t_req = Instant::now();
        self.want_snapshot.store(true, Ordering::Release);
        let mut t = self.term.lock().unwrap();
        self.want_snapshot.store(false, Ordering::Release);
        let t0 = Instant::now();
        st.sync_from(&mut t);
        drop(t);
        Some(SnapshotTiming { wait: t0.duration_since(t_req), hold: t0.elapsed() })
    }
}

/// Parse in slices so the renderer never waits behind a whole 64 KiB read.
const PARSE_SLICE: usize = 4096;

#[derive(Clone, Copy, Debug)]
pub struct SnapshotTiming {
    pub wait: Duration,
    pub hold: Duration,
}

pub struct Session {
    pub shared: Arc<Shared>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    /// `on_dirty` is called (from the I/O thread) when the screen goes from clean to dirty;
    /// it must be cheap (e.g. post a vsync request).
    pub fn start<R, W>(mut reader: R, writer: W, cols: usize, rows: usize, scrollback: usize, on_dirty: impl Fn() + Send + 'static) -> Session
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let shared = Arc::new(Shared::new(cols, rows, scrollback));
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(writer)));
        let sh = shared.clone();
        let wr = writer.clone();
        let thread = std::thread::Builder::new()
            .name("termux-io".into())
            .spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    let n = match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    let responses = sh.feed(&buf[..n], &on_dirty);
                    if !responses.is_empty() {
                        // terminal-generated replies (DSR/DA...) go straight back to the child
                        let mut w = wr.lock().unwrap();
                        let _ = w.write_all(&responses);
                        let _ = w.flush();
                    }
                }
                sh.eof.store(true, Ordering::Release);
                if !sh.dirty.swap(true, Ordering::AcqRel) {
                    on_dirty();
                }
            })
            .expect("spawn io thread");
        Session { shared, writer, thread: Some(thread) }
    }

    /// Send user input (already encoded) to the child.
    pub fn write_input(&self, bytes: &[u8]) -> std::io::Result<()> {
        let mut w = self.writer.lock().unwrap();
        w.write_all(bytes)?;
        w.flush()
    }

    pub fn resize(&self, cols: usize, rows: usize) {
        self.shared.term.lock().unwrap().screen.resize(cols, rows);
        self.shared.dirty.store(true, Ordering::Release);
    }

    /// Force the next snapshot to include every row (e.g. after the surface was recreated).
    pub fn resize_noop_mark_dirty(&self) {
        self.shared.term.lock().unwrap().screen.mark_all_dirty();
        self.shared.dirty.store(true, Ordering::Release);
    }

    pub fn is_eof(&self) -> bool {
        self.shared.eof.load(Ordering::Acquire)
    }

    /// Wait for the I/O thread to see EOF (tests/benchmarks).
    pub fn join(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    /// Copy dirty rows into `st`. Returns false if nothing changed. Returns the time the lock
    /// was held in `lock_held` when provided.
    pub fn snapshot(&self, st: &mut Staging) -> bool {
        self.snapshot_timed(st).is_some()
    }

    pub fn snapshot_timed(&self, st: &mut Staging) -> Option<SnapshotTiming> {
        self.shared.snapshot_timed(st)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // I/O thread ends when the reader hits EOF/error (child exit or fd closed).
        if let Some(t) = self.thread.take() {
            if self.shared.eof.load(Ordering::Acquire) {
                let _ = t.join();
            }
        }
    }
}

/// Renderer-side copy of the visible screen.
#[derive(Default)]
pub struct Staging {
    pub cols: usize,
    pub rows: usize,
    pub cells: Vec<Cell>,
    pub dirty_rows: Vec<usize>,
    pub cursor: Cursor,
    pub modes: u32,
    pub is_alt: bool,
    pub styles: Vec<Style>,
    pub graphemes: Vec<String>,
    pub title: Option<String>,
    pub bell: bool,
    /// viewport scrolled this many rows into history (<= 0); 0 = live screen
    pub top_row: i32,
    last_top_row: i32,
    /// selection in external rows (Termux semantics), inclusive; set by the UI thread
    pub selection: Option<(i32, i32, i32, i32)>,
    /// 259 ARGB colours + generation (renderer re-resolves colours when it changes)
    pub palette: Vec<u32>,
    pub palette_gen: u32,
    pub cursor_style: u16,
    /// images (kitty graphics / sixel) intersecting the viewport, sorted by (z, creation order)
    pub placements: Vec<termux_core::screen::PlacementView>,
    /// changes whenever the placement set or any image behind it does
    pub gfx_gen: u64,
}


impl Staging {
    /// Copy dirty rows and small state from the terminal (caller holds the terminal lock).
    pub fn sync_from(&mut self, t: &mut Terminal) {
        let (cols, rows) = (t.screen.cols(), t.screen.rows());
        let resized = self.cols != cols || self.rows != rows;
        if resized {
            self.cols = cols;
            self.rows = rows;
            self.cells.clear();
            self.cells.resize(cols * rows, Cell::EMPTY);
            t.screen.mark_all_dirty();
        }
        t.screen.take_dirty(&mut self.dirty_rows);
        let top = self.top_row.min(0).max(-(t.screen.transcript_rows() as i32));
        if top != 0 || self.last_top_row != 0 {
            // scrolled back (or just returned): copy the whole viewport from history
            self.dirty_rows.clear();
            self.dirty_rows.extend(0..rows);
            for r in 0..rows {
                self.cells[r * cols..(r + 1) * cols].copy_from_slice(t.screen.view_row(top, r));
            }
        } else {
            for &r in &self.dirty_rows {
                self.cells[r * cols..(r + 1) * cols].copy_from_slice(t.screen.row(r));
            }
        }
        self.last_top_row = top;
        self.top_row = top;
        if t.screen.palette_gen != self.palette_gen {
            self.palette.clear();
            self.palette.extend_from_slice(&t.screen.palette);
            self.palette_gen = t.screen.palette_gen;
        }
        self.cursor_style = t.screen.cursor_style;
        // images: cheap when there are none (the common case)
        if t.screen.has_placements() || !self.placements.is_empty() {
            t.screen.placement_views(self.top_row, &mut self.placements);
        }
        self.gfx_gen = t.screen.graphics_gen();
        self.cursor = t.screen.cur;
        self.modes = t.screen.modes;
        self.is_alt = t.screen.is_alt();
        for id in self.styles.len()..t.screen.styles.len() {
            self.styles.push(t.screen.styles.get(id as u16));
        }
        for i in self.graphemes.len()..t.screen.graphemes.len() {
            self.graphemes.push(t.screen.graphemes.item(i).to_owned());
        }
        if t.screen.title_changed {
            self.title = Some(t.screen.title.clone());
            t.screen.title_changed = false;
        }
        if t.screen.bell {
            self.bell = true;
            t.screen.bell = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor as IoCursor;
    use std::sync::atomic::AtomicUsize;

    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn io_thread_parses_and_snapshot_copies_only_dirty_rows() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let w2 = wakes.clone();
        let data = b"hello\r\nworld".to_vec();
        let out = Arc::new(Mutex::new(Vec::new()));
        let mut s = Session::start(IoCursor::new(data), Sink(out), 10, 3, 10, move || {
            w2.fetch_add(1, Ordering::SeqCst);
        });
        s.join();
        assert!(s.is_eof());
        let mut st = Staging::default();
        assert!(s.snapshot(&mut st));
        assert_eq!(st.cols, 10);
        assert_eq!(&st.dirty_rows, &[0, 1, 2]); // first snapshot: everything
        assert_eq!(st.cells[0].content, 'h' as u32);
        assert_eq!(st.cells[10].content, 'w' as u32);
        // nothing changed => no snapshot
        assert!(!s.snapshot(&mut st));
    }

    #[test]
    fn cursor_only_move_wakes_the_renderer() {
        let s = Shared::new(10, 3, 10);
        s.feed(b"abc", &|| {});
        let mut st = Staging::default();
        assert!(s.snapshot_timed(&mut st).is_some());
        assert!(s.snapshot_timed(&mut st).is_none());
        let woke = std::cell::Cell::new(false);
        s.feed(b"", &|| woke.set(true)); // backspace: moves the cursor, changes no cell
        assert!(woke.get(), "cursor move must signal the renderer");
        assert!(s.snapshot_timed(&mut st).is_some());
        assert_eq!(st.cursor.col, 2);
    }

    #[test]
    fn responses_are_written_back() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let mut s = Session::start(IoCursor::new(b"\x1b[6n".to_vec()), Sink(out.clone()), 10, 3, 10, || {});
        s.join();
        assert_eq!(&*out.lock().unwrap(), b"\x1b[1;1R");
    }

    #[test]
    fn resize_makes_next_snapshot_full() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let mut s = Session::start(IoCursor::new(b"x".to_vec()), Sink(out), 10, 3, 10, || {});
        s.join();
        let mut st = Staging::default();
        s.snapshot(&mut st);
        s.resize(6, 2);
        assert!(s.snapshot(&mut st));
        assert_eq!((st.cols, st.rows), (6, 2));
        assert_eq!(st.dirty_rows, [0, 1]);
    }
}
