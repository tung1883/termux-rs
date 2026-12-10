//! Procedural glyphs for box drawing (U+2500..257F), block elements (U+2580..259F) and a few Powerline
//! separators, drawn at exactly the cell size so adjacent cells join without seams regardless of the font.
//! Output is an 8-bit coverage bitmap of `w` x `h` (row-major, top row first).

/// weight per arm: 0 none, 1 light, 2 heavy, 3 double
#[derive(Clone, Copy)]
struct Arms {
    l: u8,
    r: u8,
    u: u8,
    d: u8,
}
const fn a(l: u8, r: u8, u: u8, d: u8) -> Arms {
    Arms { l, r, u, d }
}

fn arms(c: u32) -> Option<Arms> {
    Some(match c {
        0x2500 | 0x2504 | 0x2508 | 0x254C => a(1, 1, 0, 0),
        0x2501 | 0x2505 | 0x2509 | 0x254D => a(2, 2, 0, 0),
        0x2502 | 0x2506 | 0x250A | 0x254E => a(0, 0, 1, 1),
        0x2503 | 0x2507 | 0x250B | 0x254F => a(0, 0, 2, 2),
        0x250C => a(0, 1, 0, 1),
        0x250D => a(0, 2, 0, 1),
        0x250E => a(0, 1, 0, 2),
        0x250F => a(0, 2, 0, 2),
        0x2510 => a(1, 0, 0, 1),
        0x2511 => a(2, 0, 0, 1),
        0x2512 => a(1, 0, 0, 2),
        0x2513 => a(2, 0, 0, 2),
        0x2514 => a(0, 1, 1, 0),
        0x2515 => a(0, 2, 1, 0),
        0x2516 => a(0, 1, 2, 0),
        0x2517 => a(0, 2, 2, 0),
        0x2518 => a(1, 0, 1, 0),
        0x2519 => a(2, 0, 1, 0),
        0x251A => a(1, 0, 2, 0),
        0x251B => a(2, 0, 2, 0),
        0x251C => a(0, 1, 1, 1),
        0x251D => a(0, 2, 1, 1),
        0x251E => a(0, 1, 2, 1),
        0x251F => a(0, 1, 1, 2),
        0x2520 => a(0, 1, 2, 2),
        0x2521 => a(0, 2, 2, 1),
        0x2522 => a(0, 2, 1, 2),
        0x2523 => a(0, 2, 2, 2),
        0x2524 => a(1, 0, 1, 1),
        0x2525 => a(2, 0, 1, 1),
        0x2526 => a(1, 0, 2, 1),
        0x2527 => a(1, 0, 1, 2),
        0x2528 => a(1, 0, 2, 2),
        0x2529 => a(2, 0, 2, 1),
        0x252A => a(2, 0, 1, 2),
        0x252B => a(2, 0, 2, 2),
        0x252C => a(1, 1, 0, 1),
        0x252D => a(2, 1, 0, 1),
        0x252E => a(1, 2, 0, 1),
        0x252F => a(2, 2, 0, 1),
        0x2530 => a(1, 1, 0, 2),
        0x2531 => a(2, 1, 0, 2),
        0x2532 => a(1, 2, 0, 2),
        0x2533 => a(2, 2, 0, 2),
        0x2534 => a(1, 1, 1, 0),
        0x2535 => a(2, 1, 1, 0),
        0x2536 => a(1, 2, 1, 0),
        0x2537 => a(2, 2, 1, 0),
        0x2538 => a(1, 1, 2, 0),
        0x2539 => a(2, 1, 2, 0),
        0x253A => a(1, 2, 2, 0),
        0x253B => a(2, 2, 2, 0),
        0x253C => a(1, 1, 1, 1),
        0x253D => a(2, 1, 1, 1),
        0x253E => a(1, 2, 1, 1),
        0x253F => a(2, 2, 1, 1),
        0x2540 => a(1, 1, 2, 1),
        0x2541 => a(1, 1, 1, 2),
        0x2542 => a(1, 1, 2, 2),
        0x2543 => a(2, 1, 2, 1),
        0x2544 => a(1, 2, 2, 1),
        0x2545 => a(2, 1, 1, 2),
        0x2546 => a(1, 2, 1, 2),
        0x2547 => a(2, 2, 2, 1),
        0x2548 => a(2, 2, 1, 2),
        0x2549 => a(2, 1, 2, 2),
        0x254A => a(1, 2, 2, 2),
        0x254B => a(2, 2, 2, 2),
        0x2550 => a(3, 3, 0, 0),
        0x2551 => a(0, 0, 3, 3),
        0x2552 => a(0, 3, 0, 1),
        0x2553 => a(0, 1, 0, 3),
        0x2554 => a(0, 3, 0, 3),
        0x2555 => a(3, 0, 0, 1),
        0x2556 => a(1, 0, 0, 3),
        0x2557 => a(3, 0, 0, 3),
        0x2558 => a(0, 3, 1, 0),
        0x2559 => a(0, 1, 3, 0),
        0x255A => a(0, 3, 3, 0),
        0x255B => a(3, 0, 1, 0),
        0x255C => a(1, 0, 3, 0),
        0x255D => a(3, 0, 3, 0),
        0x255E => a(0, 3, 1, 1),
        0x255F => a(0, 1, 3, 3),
        0x2560 => a(0, 3, 3, 3),
        0x2561 => a(3, 0, 1, 1),
        0x2562 => a(1, 0, 3, 3),
        0x2563 => a(3, 0, 3, 3),
        0x2564 => a(3, 3, 0, 1),
        0x2565 => a(1, 1, 0, 3),
        0x2566 => a(3, 3, 0, 3),
        0x2567 => a(3, 3, 1, 0),
        0x2568 => a(1, 1, 3, 0),
        0x2569 => a(3, 3, 3, 0),
        0x256A => a(3, 3, 1, 1),
        0x256B => a(1, 1, 3, 3),
        0x256C => a(3, 3, 3, 3),
        0x256D => a(0, 1, 0, 1), // rounded corners drawn as square corners
        0x256E => a(1, 0, 0, 1),
        0x256F => a(1, 0, 1, 0),
        0x2570 => a(0, 1, 1, 0),
        0x2574 => a(1, 0, 0, 0),
        0x2575 => a(0, 0, 1, 0),
        0x2576 => a(0, 1, 0, 0),
        0x2577 => a(0, 0, 0, 1),
        0x2578 => a(2, 0, 0, 0),
        0x2579 => a(0, 0, 2, 0),
        0x257A => a(0, 2, 0, 0),
        0x257B => a(0, 0, 0, 2),
        0x257C => a(1, 2, 0, 0),
        0x257D => a(0, 0, 1, 2),
        0x257E => a(2, 1, 0, 0),
        0x257F => a(0, 0, 2, 1),
        _ => return None,
    })
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}
impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, px: vec![0; w * h] }
    }
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, v: u8) {
        let (x0, x1) = (x0.clamp(0, self.w as i32), x1.clamp(0, self.w as i32));
        let (y0, y1) = (y0.clamp(0, self.h as i32), y1.clamp(0, self.h as i32));
        for y in y0..y1 {
            for x in x0..x1 {
                self.px[y as usize * self.w + x as usize] = v;
            }
        }
    }
}

fn draw_lines(w: usize, h: usize, ar: Arms) -> Vec<u8> {
    let mut c = Canvas::new(w, h);
    let light = ((h as f32 / 16.0).round() as i32).max(1);
    let heavy = light * 2;
    let (wi, hi) = (w as i32, h as i32);
    let (cx, cy) = (wi / 2, hi / 2);
    // thickness of one stroke for a weight; double = two light strokes separated by one light gap
    let th = |wt: u8| if wt == 2 { heavy } else { light };
    // arm geometry: returns list of (offset_from_center, thickness) strokes across the arm
    let strokes = |wt: u8| -> Vec<(i32, i32)> {
        match wt {
            1 | 2 => vec![(0, th(wt))],
            3 => vec![(-light, light), (light, light)],
            _ => vec![],
        }
    };
    let ext = light.max(1); // arms extend slightly past the centre so corners are filled
    let max_t = [ar.l, ar.r, ar.u, ar.d].iter().map(|&x| if x == 3 { 3 * light } else { th(x) }).max().unwrap_or(light);
    let reach = max_t / 2 + ext;
    // horizontal arms (strokes are stacked vertically)
    for (wt, left) in [(ar.l, true), (ar.r, false)] {
        for (off, t) in strokes(wt) {
            let y0 = cy + off - t / 2;
            let (x0, x1) = if left { (0, cx + reach) } else { (cx - reach, wi) };
            c.rect(x0, y0, x1, y0 + t, 255);
        }
    }
    // vertical arms (strokes are side by side)
    for (wt, up) in [(ar.u, true), (ar.d, false)] {
        for (off, t) in strokes(wt) {
            let x0 = cx + off - t / 2;
            let (y0, y1) = if up { (0, cy + reach) } else { (cy - reach, hi) };
            c.rect(x0, y0, x0 + t, y1, 255);
        }
    }
    c.px
}

fn draw_blocks(w: usize, h: usize, cp: u32) -> Option<Vec<u8>> {
    let mut c = Canvas::new(w, h);
    let (wi, hi) = (w as i32, h as i32);
    let eighth_h = |n: i32| (hi * n + 4) / 8;
    let eighth_w = |n: i32| (wi * n + 4) / 8;
    match cp {
        0x2580 => c.rect(0, 0, wi, hi / 2, 255),
        0x2581..=0x2588 => {
            let n = (cp - 0x2580) as i32;
            c.rect(0, hi - eighth_h(n), wi, hi, 255)
        }
        0x2589..=0x258F => {
            let n = 8 - (cp - 0x2588) as i32; // 7/8 .. 1/8 from the left
            c.rect(0, 0, eighth_w(n), hi, 255)
        }
        0x2590 => c.rect(wi / 2, 0, wi, hi, 255),
        0x2591..=0x2593 => {
            let level = (cp - 0x2590) as usize; // 1,2,3 => 25%, 50%, 75%
            for y in 0..h {
                for x in 0..w {
                    let on = match level {
                        1 => x % 2 == 0 && y % 2 == 0,
                        2 => (x + y) % 2 == 0,
                        _ => !(x % 2 == 1 && y % 2 == 1),
                    };
                    c.px[y * w + x] = if on { 255 } else { 0 };
                }
            }
        }
        0x2594 => c.rect(0, 0, wi, eighth_h(1), 255),
        0x2595 => c.rect(wi - eighth_w(1), 0, wi, hi, 255),
        0x2596..=0x259F => {
            // quadrants: bits = UL, UR, LL, LR
            let q: u8 = match cp {
                0x2596 => 0b0010,
                0x2597 => 0b0001,
                0x2598 => 0b1000,
                0x2599 => 0b1011,
                0x259A => 0b1001,
                0x259B => 0b1110,
                0x259C => 0b1101,
                0x259D => 0b0100,
                0x259E => 0b0110,
                _ => 0b0111,
            };
            let (mx, my) = (wi / 2, hi / 2);
            if q & 0b1000 != 0 {
                c.rect(0, 0, mx, my, 255);
            }
            if q & 0b0100 != 0 {
                c.rect(mx, 0, wi, my, 255);
            }
            if q & 0b0010 != 0 {
                c.rect(0, my, mx, hi, 255);
            }
            if q & 0b0001 != 0 {
                c.rect(mx, my, wi, hi, 255);
            }
        }
        _ => return None,
    }
    Some(c.px)
}

fn draw_powerline(w: usize, h: usize, cp: u32) -> Option<Vec<u8>> {
    let mut c = Canvas::new(w, h);
    let (wf, hf) = (w as f32, h as f32);
    let stroke = (h as f32 / 14.0).max(1.0);
    for y in 0..h {
        let t = (y as f32 + 0.5) / hf; // 0..1
        let reach = (1.0 - (2.0 * t - 1.0).abs()) * wf; // triangle edge x at this row
        for x in 0..w {
            let xf = x as f32 + 0.5;
            let on = match cp {
                0xE0B0 => xf <= reach,
                0xE0B1 => (xf - reach).abs() <= stroke * 0.5 + 0.5,
                0xE0B2 => xf >= wf - reach,
                0xE0B3 => ((wf - xf) - reach).abs() <= stroke * 0.5 + 0.5,
                _ => return None,
            };
            if on {
                c.px[y * w + x] = 255;
            }
        }
    }
    Some(c.px)
}

/// Coverage bitmap (w x h) if `ch` is handled procedurally.
pub fn render(ch: char, w: usize, h: usize) -> Option<Vec<u8>> {
    let cp = ch as u32;
    if w == 0 || h == 0 {
        return None;
    }
    match cp {
        0x2500..=0x257F => arms(cp).map(|ar| draw_lines(w, h, ar)).or_else(|| diagonals(cp, w, h)),
        0x2580..=0x259F => draw_blocks(w, h, cp),
        0xE0B0..=0xE0B3 => draw_powerline(w, h, cp),
        0x25E2..=0x25E5 | 0x1FB00..=0x1FB6F | 0xE0B8..=0xE0BF => crate::legacy::render(cp, w, h),
        _ => None,
    }
}

fn diagonals(cp: u32, w: usize, h: usize) -> Option<Vec<u8>> {
    let (fwd, back) = match cp {
        0x2571 => (true, false),
        0x2572 => (false, true),
        0x2573 => (true, true),
        _ => return None,
    };
    let mut c = Canvas::new(w, h);
    let half = (h as f32 / 16.0).max(1.0) * 0.75;
    for y in 0..h {
        for x in 0..w {
            let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            // distance (in px, scaled by height) from the diagonals
            let d_fwd = ((u - (1.0 - v)) * w as f32).abs();
            let d_back = ((u - v) * w as f32).abs();
            if (fwd && d_fwd <= half) || (back && d_back <= half) {
                c.px[y * w + x] = 255;
            }
        }
    }
    Some(c.px)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(b: &[u8], w: usize, x: usize, y: usize) -> u8 {
        b[y * w + x]
    }

    #[test]
    fn horizontal_line_spans_full_cell_width_at_the_center_row() {
        let (w, h) = (19, 38);
        let b = render('─', w, h).unwrap();
        for x in 0..w {
            assert_eq!(at(&b, w, x, h / 2), 255, "x={x}: adjacent cells must join without a gap");
        }
        assert_eq!(at(&b, w, 5, 0), 0);
        assert_eq!(at(&b, w, 5, h - 1), 0);
    }

    #[test]
    fn vertical_line_spans_full_cell_height() {
        let (w, h) = (19, 38);
        let b = render('│', w, h).unwrap();
        for y in 0..h {
            assert_eq!(at(&b, w, w / 2, y), 255, "y={y}");
        }
    }

    #[test]
    fn corners_and_tees_have_the_right_arms() {
        let (w, h) = (20, 40);
        let tl = render('┌', w, h).unwrap(); // right + down
        assert_eq!(at(&tl, w, w - 1, h / 2), 255);
        assert_eq!(at(&tl, w, w / 2, h - 1), 255);
        assert_eq!(at(&tl, w, 0, h / 2), 0, "no left arm");
        assert_eq!(at(&tl, w, w / 2, 0), 0, "no up arm");
        let cross = render('┼', w, h).unwrap();
        for (x, y) in [(0, h / 2), (w - 1, h / 2), (w / 2, 0), (w / 2, h - 1)] {
            assert_eq!(at(&cross, w, x, y), 255);
        }
    }

    #[test]
    fn heavy_is_thicker_than_light_and_double_has_a_gap() {
        let (w, h) = (20, 48);
        let count_col = |b: &[u8]| (0..h).filter(|&y| at(b, w, 3, y) != 0).count();
        let light = count_col(&render('─', w, h).unwrap());
        let heavy = count_col(&render('━', w, h).unwrap());
        let double = render('═', w, h).unwrap();
        assert!(heavy > light);
        // double: two strokes with an empty row between them
        let rows: Vec<bool> = (0..h).map(|y| at(&double, w, 3, y) != 0).collect();
        let transitions = rows.windows(2).filter(|p| p[0] != p[1]).count();
        assert_eq!(transitions, 4, "two separate strokes => 4 edges, got {rows:?}");
    }

    #[test]
    fn blocks_cover_the_right_fractions() {
        let (w, h) = (16, 32);
        let full = render('█', w, h).unwrap();
        assert!(full.iter().all(|&p| p == 255));
        let lower_half = render('▄', w, h).unwrap();
        assert_eq!(at(&lower_half, w, 3, h - 1), 255);
        assert_eq!(at(&lower_half, w, 3, 0), 0);
        let left_half = render('▌', w, h).unwrap();
        assert_eq!(at(&left_half, w, 0, 3), 255);
        assert_eq!(at(&left_half, w, w - 1, 3), 0);
        let shade50 = render('▒', w, h).unwrap();
        let on = shade50.iter().filter(|&&p| p != 0).count();
        assert_eq!(on, w * h / 2);
        let quad = render('▛', w, h).unwrap(); // UL, UR, LL
        assert_eq!(at(&quad, w, w - 1, h - 1), 0);
        assert_eq!(at(&quad, w, 0, h - 1), 255);
    }

    #[test]
    fn powerline_triangle_points_right() {
        let (w, h) = (16, 32);
        let b = render('\u{E0B0}', w, h).unwrap();
        assert_eq!(at(&b, w, 0, 0), 255, "wide at the left of the top row");
        assert!(at(&b, w, w - 1, h / 2) == 255, "tip at the right of the middle row");
        assert_eq!(at(&b, w, w - 1, 0), 0);
    }

    #[test]
    fn unhandled_characters_return_none() {
        assert!(render('a', 10, 20).is_none());
        assert!(render('日', 10, 20).is_none());
    }
}
