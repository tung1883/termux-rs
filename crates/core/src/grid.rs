//! Row storage: one contiguous slab of cells used as a ring of rows.
//! Full-screen scroll = advance the ring head and clear one row (O(cols)).
use crate::cell::Cell;

/// How many scrolls ahead to pull the recycled row into cache.
const PREFETCH_ROWS: usize = 16;

/// Hint that the cache line at `p` will be written soon (no-op on other targets).
#[inline(always)]
fn prefetch_write(p: *const Cell) {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        core::arch::asm!("prfm pstl1keep, [{0}]", in(reg) p, options(nostack, preserves_flags));
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_mm_prefetch(p as *const i8, core::arch::x86_64::_MM_HINT_T0);
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    let _ = p;
}

pub struct Grid {
    cols: usize,
    cap: usize,        // ring capacity in rows
    cells: Vec<Cell>,  // cap * cols
    wrapped: Vec<bool>, // row continues on next row
    head: usize,       // ring index of logical row 0 (oldest kept)
    len: usize,        // rows in use (<= cap)
    screen_rows: usize,
}

impl Grid {
    pub fn new(cols: usize, screen_rows: usize, scrollback: usize) -> Grid {
        let cap = screen_rows + scrollback;
        Grid {
            cols,
            cap,
            cells: vec![Cell::EMPTY; cap * cols],
            wrapped: vec![false; cap],
            head: 0,
            len: screen_rows,
            screen_rows,
        }
    }
    pub fn cols(&self) -> usize {
        self.cols
    }
    pub fn screen_rows(&self) -> usize {
        self.screen_rows
    }
    pub fn scrollback_len(&self) -> usize {
        self.len - self.screen_rows
    }
    pub fn total_lines(&self) -> usize {
        self.len
    }
    pub fn bytes(&self) -> usize {
        self.cells.len() * core::mem::size_of::<Cell>() + self.wrapped.len()
    }
    #[inline]
    fn phys(&self, logical: usize) -> usize {
        let p = self.head + logical;
        if p >= self.cap { p - self.cap } else { p }
    }
    /// Screen row `r` (0 = top of visible screen).
    #[inline]
    pub fn row(&self, r: usize) -> &[Cell] {
        self.line(self.scrollback_len() + r)
    }
    #[inline]
    pub fn row_mut(&mut self, r: usize) -> &mut [Cell] {
        let l = self.scrollback_len() + r;
        let p = self.phys(l) * self.cols;
        &mut self.cells[p..p + self.cols]
    }
    /// Logical line (0 = oldest scrollback line).
    #[inline]
    pub fn line(&self, l: usize) -> &[Cell] {
        let p = self.phys(l) * self.cols;
        &self.cells[p..p + self.cols]
    }
    pub fn line_wrapped(&self, l: usize) -> bool {
        self.wrapped[self.phys(l)]
    }
    pub fn wrapped(&self, r: usize) -> bool {
        self.wrapped[self.phys(self.scrollback_len() + r)]
    }
    pub fn set_wrapped(&mut self, r: usize, w: bool) {
        let p = self.phys(self.scrollback_len() + r);
        self.wrapped[p] = w;
    }

    /// Scroll the whole screen up one line; top line goes to scrollback.
    pub fn scroll_up_full(&mut self, blank: Cell) {
        if self.len < self.cap {
            self.len += 1;
        } else {
            self.head = if self.head + 1 == self.cap { 0 } else { self.head + 1 };
        }
        // bottom screen row is the newest logical line: one ring lookup for both the fill and the wrap flag
        let p = self.phys(self.len - 1);
        let cols = self.cols;
        self.cells[p * cols..(p + 1) * cols].fill(blank);
        self.wrapped[p] = false;
        // Once the ring is full each scroll recycles the oldest row, whose cache lines were last touched
        // `cap` rows ago and are long evicted. Pull in a row we will recycle a few scrolls from now so the
        // fill above does not stall on memory. (A load stands in for a prefetch: no stable intrinsic.)
        if self.len == self.cap {
            let ahead = (p + PREFETCH_ROWS) % self.cap;
            let base = ahead * cols;
            let mut c = 0;
            while c < cols {
                prefetch_write(unsafe { self.cells.as_ptr().add(base + c) });
                c += 8;
            }
        }
    }

    pub fn clear_row(&mut self, r: usize, blank: Cell) {
        self.row_mut(r).fill(blank);
        self.set_wrapped(r, false);
    }

    /// Move rows [from, from+n) to [to, to+n) within the screen (handles overlap).
    pub fn move_rows(&mut self, from: usize, to: usize, n: usize) {
        if from == to || n == 0 {
            return;
        }
        let cols = self.cols;
        let mut tmp = vec![Cell::EMPTY; cols];
        let mut step = |g: &mut Grid, s: usize, d: usize| {
            tmp.copy_from_slice(g.row(s));
            g.row_mut(d).copy_from_slice(&tmp);
            let w = g.wrapped(s);
            g.set_wrapped(d, w);
        };
        if to < from {
            for i in 0..n {
                step(self, from + i, to + i);
            }
        } else {
            for i in (0..n).rev() {
                step(self, from + i, to + i);
            }
        }
    }

    /// Reflowing resize. Logical lines (rows joined by their `wrapped` flag) are re-wrapped to `cols`; the cursor
    /// (`cursor_line` = absolute logical line index, `cursor_col`) is tracked through the re-wrap. Content stays
    /// anchored at the top when it is shorter than the screen, otherwise the screen shows the last `screen_rows` rows
    /// up to the cursor/content end, with older rows in scrollback. Returns the new grid, the cursor (row, col)
    /// within its screen, and where each line in `track` (physical line indices of `self`) went: the physical line
    /// of the new grid that holds the first cell of the old line, or None if it fell out of the window.
    pub fn reflow(&self, cols: usize, screen_rows: usize, scrollback: usize, cursor_line: usize, cursor_col: usize, track: &[usize]) -> (Grid, usize, usize, Vec<Option<usize>>) {
        let blank_default = |c: &Cell| c.content == 0 && c.style == 0 && c.flags == 0;
        // 1. gather logical lines
        let mut logical: Vec<Vec<Cell>> = Vec::new();
        let mut buf: Vec<Cell> = Vec::new();
        let (mut cur_l, mut cur_off) = (0usize, 0usize);
        let mut line_pos: Vec<(usize, usize)> = Vec::new(); // (logical line, offset in it) where each old line starts
        for l in 0..self.len {
            let row = self.line(l);
            if !track.is_empty() {
                line_pos.push((logical.len(), buf.len()));
            }
            if l == cursor_line {
                cur_l = logical.len();
                cur_off = buf.len() + cursor_col.min(self.cols);
            }
            if self.line_wrapped(l) {
                buf.extend(row.iter().filter(|c| c.flags & crate::cell::flags::PAD == 0));
            } else {
                let mut end = self.cols;
                while end > 0 && blank_default(&row[end - 1]) {
                    end -= 1;
                }
                if l == cursor_line {
                    end = end.max(cursor_col.min(self.cols));
                }
                buf.extend_from_slice(&row[..end]);
                logical.push(std::mem::take(&mut buf));
            }
        }
        if !buf.is_empty() {
            logical.push(buf);
        }
        // 2. re-wrap
        let mut out: Vec<(Vec<Cell>, bool)> = Vec::new();
        let (mut cur_row, mut cur_col) = (0usize, 0usize);
        // tracked lines: (logical line, offset) -> indices into `track`
        let mut points: std::collections::HashMap<(usize, usize), Vec<usize>> = std::collections::HashMap::new();
        for (k, &l) in track.iter().enumerate() {
            if let Some(&pos) = line_pos.get(l) {
                points.entry(pos).or_default().push(k);
            }
        }
        let mut tracked_row: Vec<Option<usize>> = vec![None; track.len()];
        for (li, cells) in logical.iter().enumerate() {
            let mut row: Vec<Cell> = Vec::with_capacity(cols);
            let mut i = 0;
            while i < cells.len() {
                let mut c = cells[i];
                if cols < 2 {
                    // a 1-column terminal cannot hold double-width cells
                    if c.flags & crate::cell::flags::WIDE_TAIL != 0 {
                        i += 1;
                        continue;
                    }
                    c.flags &= !crate::cell::flags::WIDE;
                }
                if row.len() == cols {
                    out.push((std::mem::replace(&mut row, Vec::with_capacity(cols)), true));
                }
                if c.flags & crate::cell::flags::WIDE != 0 && row.len() == cols - 1 {
                    row.push(Cell { flags: crate::cell::flags::PAD, ..Cell::EMPTY }); // pad: a wide head may not straddle the right edge
                    out.push((std::mem::replace(&mut row, Vec::with_capacity(cols)), true));
                }
                if li == cur_l && i == cur_off {
                    cur_row = out.len();
                    cur_col = row.len();
                }
                if !points.is_empty() {
                    if let Some(ks) = points.remove(&(li, i)) {
                        for k in ks {
                            tracked_row[k] = Some(out.len());
                        }
                    }
                }
                row.push(c);
                i += 1;
            }
            if !points.is_empty() {
                // lines that start at (or past) the end of this logical line: blank lines, or a line the cursor sits on
                let keys: Vec<(usize, usize)> = points.keys().filter(|k| k.0 == li && k.1 >= cells.len()).copied().collect();
                for key in keys {
                    for k in points.remove(&key).unwrap_or_default() {
                        tracked_row[k] = Some(out.len());
                    }
                }
            }
            if li == cur_l && cur_off >= cells.len() {
                if row.len() == cols {
                    cur_row = out.len();
                    cur_col = cols - 1;
                } else {
                    cur_row = out.len();
                    cur_col = row.len();
                }
            }
            out.push((row, false));
        }
        if logical.is_empty() {
            out.push((Vec::new(), false));
        }
        // 3. choose the visible window
        let last_content = out.iter().rposition(|(r, _)| r.iter().any(|c| !blank_default(c))).map_or(0, |i| i + 1);
        let end = last_content.max(cur_row + 1);
        // the window must contain the cursor: if there is content below it that does not fit, the bottom rows are dropped
        let start = end.saturating_sub(screen_rows).min(cur_row);
        let dropped = start.saturating_sub(scrollback);
        let mut g = Grid::new(cols, screen_rows, scrollback);
        g.len = (start - dropped) + screen_rows;
        #[allow(clippy::needless_range_loop)]
        for idx in dropped..(start + screen_rows).min(out.len()) {
            let j = idx - dropped;
            let (cells, wrapped) = &out[idx];
            let p = g.phys(j);
            let base = p * cols;
            g.cells[base..base + cells.len()].copy_from_slice(cells);
            g.wrapped[p] = *wrapped;
        }
        let new_lines = tracked_row
            .into_iter()
            .map(|r| r.and_then(|idx| if idx >= dropped && idx < start + screen_rows { Some(idx - dropped) } else { None }))
            .collect();
        (g, cur_row - start, cur_col.min(cols - 1), new_lines)
    }
}

impl Grid {
    /// Drop all scrollback, keeping the visible screen (ED 3).
    pub fn drop_scrollback(&mut self) {
        let mut g = Grid::new(self.cols, self.screen_rows, self.cap - self.screen_rows);
        for r in 0..self.screen_rows {
            g.row_mut(r).copy_from_slice(self.row(r));
            let w = self.wrapped(r);
            g.set_wrapped(r, w);
        }
        *self = g;
    }
}
