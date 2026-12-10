//! Image placements -> screen-space quads, plus a CPU compositor that mirrors the GL path (used by golden tests
//! and the CPU fallback). The GL backend consumes the same `ImageQuad` list.
use std::sync::Arc;
use termux_core::image::ImageData;
use termux_core::screen::PlacementView;

#[derive(Clone, Debug)]
pub struct ImageQuad {
    pub image: Arc<ImageData>,
    /// destination rectangle in pixels (top-left origin)
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// source rectangle in normalised texture coordinates
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub z: i32,
}

/// Convert placements (viewport cells) to pixel quads. `origin_y` is the renderer's vertical text origin.
pub fn image_quads(views: &[PlacementView], cell_w: f32, cell_h: f32, origin_y: f32) -> Vec<ImageQuad> {
    views
        .iter()
        .map(|p| {
            let (sx, sy, sw, sh) = p.src;
            let (iw, ih) = (p.image.width.max(1) as f32, p.image.height.max(1) as f32);
            ImageQuad {
                image: p.image.clone(),
                x: p.col as f32 * cell_w + p.x_off as f32,
                y: p.row as f32 * cell_h + p.y_off as f32 + origin_y,
                w: p.dst.0 as f32,
                h: p.dst.1 as f32,
                u0: sx as f32 / iw,
                v0: sy as f32 / ih,
                u1: (sx + sw) as f32 / iw,
                v1: (sy + sh) as f32 / ih,
                z: p.z,
            }
        })
        .collect()
}

/// Do any quads draw below the text (z < 0)? Then default-background cells must be transparent.
pub fn has_below_text(q: &[ImageQuad]) -> bool {
    q.iter().any(|q| q.z < 0)
}

/// Alpha-blend `quads` (those below text if `below`, else the rest) into an RGBA8 frame, nearest-neighbour.
pub fn composite_cpu(out: &mut [u8], w: i32, h: i32, quads: &[ImageQuad], below: bool) {
    for q in quads.iter().filter(|q| (q.z < 0) == below) {
        let (x0, y0) = (q.x.floor() as i32, q.y.floor() as i32);
        let (x1, y1) = ((q.x + q.w).ceil() as i32, (q.y + q.h).ceil() as i32);
        let (iw, ih) = (q.image.width as i32, q.image.height as i32);
        for py in y0.max(0)..y1.min(h) {
            let v = q.v0 + (q.v1 - q.v0) * ((py as f32 + 0.5 - q.y) / q.h);
            let sy = ((v * ih as f32) as i32).clamp(0, ih - 1);
            for px in x0.max(0)..x1.min(w) {
                let u = q.u0 + (q.u1 - q.u0) * ((px as f32 + 0.5 - q.x) / q.w);
                let sx = ((u * iw as f32) as i32).clamp(0, iw - 1);
                let s = &q.image.rgba[((sy * iw + sx) * 4) as usize..][..4];
                let a = s[3] as u32;
                if a == 0 {
                    continue;
                }
                let d = &mut out[((py * w + px) * 4) as usize..][..4];
                for c in 0..3 {
                    d[c] = ((s[c] as u32 * a + d[c] as u32 * (255 - a) + 127) / 255) as u8;
                }
                d[3] = 255;
            }
        }
    }
}
