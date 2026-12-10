//! Procedural glyphs for the geometric shapes terminals are expected to draw themselves because no font does it
//! to the cell exactly: black triangles (U+25E2..25E5), "Symbols for Legacy Computing" sextants (U+1FB00..1FB3B),
//! smooth mosaics (U+1FB3C..1FB67) and triangular blocks (U+1FB68..1FB6F), and the Powerline extra triangles
//! (U+E0B8..E0BF). Everything is rasterised at the cell size with 4x4 supersampling, so edges are antialiased and
//! neighbouring cells meet without seams. Output is an 8-bit coverage bitmap of `w` x `h`.
use crate::legacy_data::{MOSAICS, SEXTANTS};

pub fn render(cp: u32, w: usize, h: usize) -> Option<Vec<u8>> {
    let shape: Box<dyn Fn(f32, f32) -> bool> = match cp {
        // black triangles: filled half of the cell, split by a diagonal
        0x25E2 | 0xE0BA => Box::new(|u, v| u + v >= 1.0), // lower right
        0x25E3 | 0xE0B8 => Box::new(|u, v| v >= u),       // lower left
        0x25E4 | 0xE0BC => Box::new(|u, v| u + v <= 1.0), // upper left
        0x25E5 | 0xE0BE => Box::new(|u, v| v <= u),       // upper right
        // Powerline extra diagonals
        0xE0B9 | 0xE0BF => return Some(diagonal(w, h, false)),
        0xE0BB | 0xE0BD => return Some(diagonal(w, h, true)),
        0x1FB00..=0x1FB3B => {
            let bits = SEXTANTS[(cp - 0x1FB00) as usize];
            Box::new(move |u, v| {
                let (col, row) = ((u >= 0.5) as usize, ((v * 3.0) as usize).min(2));
                bits & (1 << (row * 2 + col)) != 0
            })
        }
        0x1FB3C..=0x1FB67 => {
            let (_, line, corner) = MOSAICS[(cp - 0x1FB3C) as usize];
            let (x1, y1, x2, y2) = (line[0] as f32 / 6.0, line[1] as f32 / 6.0, line[2] as f32 / 6.0, line[3] as f32 / 6.0);
            let side = move |px: f32, py: f32| (x2 - x1) * (py - y1) - (y2 - y1) * (px - x1);
            let want = side(corner[0] as f32 / 6.0, corner[1] as f32 / 6.0);
            Box::new(move |u, v| side(u, v) * want >= 0.0)
        }
        0x1FB68..=0x1FB6F => {
            // the cell cut by both diagonals into four triangles: left, upper, right, lower
            let (l, t, r, b) = (
                |u: f32, v: f32| u < v && u < 1.0 - v,
                |u: f32, v: f32| v < u && v < 1.0 - u,
                |u: f32, v: f32| 1.0 - u < v && 1.0 - u < 1.0 - v,
                |u: f32, v: f32| 1.0 - v < u && 1.0 - v < 1.0 - u,
            );
            // which of (left, upper, right, lower) are filled
            let set: [bool; 4] = match cp {
                0x1FB68 => [false, true, true, true],  // upper + right + lower
                0x1FB69 => [true, false, true, true],  // left + lower + right
                0x1FB6A => [true, true, false, true],  // upper + left + lower
                0x1FB6B => [true, true, true, false],  // left + upper + right
                0x1FB6C => [true, false, false, false],
                0x1FB6D => [false, true, false, false],
                0x1FB6E => [false, false, true, false],
                _ => [false, false, false, true],
            };
            Box::new(move |u, v| (set[0] && l(u, v)) || (set[1] && t(u, v)) || (set[2] && r(u, v)) || (set[3] && b(u, v)))
        }
        _ => return None,
    };
    Some(rasterize(w, h, &*shape))
}

/// Coverage of `inside` over each pixel, 4x4 samples per pixel; (u, v) are cell coordinates in 0..1, top-left origin.
fn rasterize(w: usize, h: usize, inside: &dyn Fn(f32, f32) -> bool) -> Vec<u8> {
    let mut px = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut n = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = (x as f32 + (sx as f32 + 0.5) / 4.0) / w as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / 4.0) / h as f32;
                    n += inside(u, v) as u32;
                }
            }
            px[y * w + x] = (n * 255 / 16) as u8;
        }
    }
    px
}

/// A one-pixel-ish diagonal from corner to corner: `slash` = bottom-left to top-right.
fn diagonal(w: usize, h: usize, slash: bool) -> Vec<u8> {
    let half = (h as f32 / 16.0).max(1.0) * 0.75 / w as f32;
    rasterize(w, h, &move |u, v| {
        let d = if slash { u - (1.0 - v) } else { u - v };
        d.abs() <= half
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(bm: &[u8], w: usize, x: usize, y: usize) -> u8 {
        bm[y * w + x]
    }

    #[test]
    fn sextants_fill_their_cells() {
        let (w, h) = (12, 18);
        // BLOCK SEXTANT-1: top left only
        let bm = render(0x1FB00, w, h).unwrap();
        assert_eq!(at(&bm, w, 2, 2), 255);
        assert_eq!(at(&bm, w, 9, 2), 0);
        assert_eq!(at(&bm, w, 2, 9), 0);
        // BLOCK SEXTANT-123456 does not exist (that is the full block), but 23456 is everything but cell 1
        let bm = render(0x1FB3B, w, h).unwrap();
        assert_eq!(at(&bm, w, 2, 2), 0);
        assert_eq!(at(&bm, w, 9, 2), 255);
        assert_eq!(at(&bm, w, 2, 16), 255);
        // every sextant pattern is distinct and non-empty/non-full
        let mut seen = std::collections::HashSet::new();
        for cp in 0x1FB00..=0x1FB3B {
            let bm = render(cp, w, h).unwrap();
            let sum: u32 = bm.iter().map(|&p| p as u32).sum();
            assert!(sum > 0 && sum < 255 * (w * h) as u32, "U+{cp:X}");
            assert!(seen.insert(bm), "U+{cp:X} duplicates another sextant");
        }
    }

    #[test]
    fn black_triangles_split_the_cell_on_a_diagonal() {
        let (w, h) = (12, 24);
        let lr = render(0x25E2, w, h).unwrap(); // lower right
        assert_eq!(at(&lr, w, 11, 23), 255);
        assert_eq!(at(&lr, w, 0, 0), 0);
        assert_eq!(at(&lr, w, 5, 0), 0);
        let ul = render(0x25E4, w, h).unwrap();
        assert_eq!(at(&ul, w, 0, 0), 255);
        assert_eq!(at(&ul, w, 11, 23), 0);
        // the diagonal pixels are antialiased (partial coverage), the halves add up to the whole cell
        let ll = render(0x25E3, w, h).unwrap();
        let ur = render(0x25E5, w, h).unwrap();
        for i in 0..w * h {
            assert!((ll[i] as u32 + ur[i] as u32).abs_diff(255) <= 2, "pixel {i}");
        }
    }

    #[test]
    fn mosaics_cut_along_the_named_line() {
        let (w, h) = (12, 18);
        // LOWER LEFT BLOCK DIAGONAL LOWER MIDDLE LEFT TO LOWER CENTRE: a small triangle in the bottom left
        let bm = render(0x1FB3C, w, h).unwrap();
        assert_eq!(at(&bm, w, 0, 17), 255);
        assert_eq!(at(&bm, w, 11, 17), 0);
        assert_eq!(at(&bm, w, 0, 2), 0);
        // LOWER RIGHT BLOCK DIAGONAL UPPER MIDDLE LEFT TO UPPER RIGHT: nearly everything below the diagonal
        let bm = render(0x1FB42, w, h).unwrap();
        assert_eq!(at(&bm, w, 11, 17), 255);
        assert_eq!(at(&bm, w, 0, 0), 0);
        // all 44 render something that is neither empty nor the full cell
        for cp in 0x1FB3C..=0x1FB67 {
            let bm = render(cp, w, h).unwrap();
            let sum: u32 = bm.iter().map(|&p| p as u32).sum();
            assert!(sum > 0 && sum < 255 * (w * h) as u32, "U+{cp:X}");
        }
    }

    #[test]
    fn triangular_blocks_follow_the_diagonals() {
        let (w, h) = (12, 24);
        let left = render(0x1FB6C, w, h).unwrap();
        assert_eq!(at(&left, w, 0, 12), 255);
        assert_eq!(at(&left, w, 11, 12), 0);
        assert_eq!(at(&left, w, 6, 0), 0);
        let three = render(0x1FB68, w, h).unwrap(); // everything except the left triangle
        assert_eq!(at(&three, w, 0, 12), 0);
        assert_eq!(at(&three, w, 11, 12), 255);
        assert_eq!(at(&three, w, 6, 0), 255);
    }

    #[test]
    fn other_characters_are_left_to_the_font() {
        assert!(render('a' as u32, 8, 16).is_none());
        assert!(render(0x1FB70, 8, 16).is_none());
    }
}
