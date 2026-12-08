//! Turning a ChartFox chart into an image that sits on the live map.
//!
//! Charts are printed on white paper. Laid on a map as is, the paper hides
//! everything under it, so the white is made see-through: each pixel gets
//! the alpha and colour that, drawn over white, give back the original
//! (a "multiply" blend). Black ink stays opaque, light tints turn faint.
//!
//! On dark map styles black ink would vanish, so the lightness of the ink
//! is inverted, keeping its hue: black lines turn white, dark blue turns
//! light blue, the way night modes of chart apps work.

use iced::widget::image::Handle;

use crate::georef::{ChartPoint, GeoRef};

/// Where three corners of a chart lie, as (lat, lon).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corners {
    pub top_left: (f64, f64),
    pub top_right: (f64, f64),
    pub bottom_left: (f64, f64),
}

impl Corners {
    /// The corners of a `width` × `height` chart placed by `georef`.
    pub fn of(georef: GeoRef, width: u32, height: u32) -> Self {
        let aspect = width as f64 / height as f64;
        let at = |x, y| georef.to_world(ChartPoint { x, y }, aspect);
        Self {
            top_left: at(0.0, 0.0),
            top_right: at(1.0, 0.0),
            bottom_left: at(0.0, 1.0),
        }
    }

    /// The fourth corner, for framing the chart.
    pub fn bottom_right(&self) -> (f64, f64) {
        (
            self.top_right.0 + self.bottom_left.0 - self.top_left.0,
            self.top_right.1 + self.bottom_left.1 - self.top_left.1,
        )
    }
}

/// What the live map needs to place a chart.
#[derive(Debug, Clone)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub corners: Corners,
    pub width: u32,
    pub height: u32,
    /// The chart as rendered for the Charts tab, straight RGBA.
    pub handle: Handle,
}

/// The rendered chart's pixels, if the handle holds raw RGBA.
pub fn pixels(handle: &Handle) -> Option<&[u8]> {
    match handle {
        Handle::Rgba { pixels, .. } => Some(pixels),
        _ => None,
    }
}

/// A chart turned north-up, ready to lie on the map.
#[derive(Debug, Clone)]
pub struct NorthUp {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// (lat, lon) of the top-left pixel's corner.
    pub north_west: (f64, f64),
    /// (lat, lon) of the bottom-right pixel's corner.
    pub south_east: (f64, f64),
}

/// Longest side of a north-up chart; beyond this it is scaled down.
const MAX_SIDE: f64 = 6000.0;

/// Rotates a `width` × `height` chart (straight RGBA) placed at `corners`
/// so its rows run east–west, as the map draws images. The corners outside
/// the chart are see-through. Works in Web-Mercator metres, where the map
/// is flat, so the result lines up at every zoom.
pub fn north_up(rgba: &[u8], width: u32, height: u32, corners: &Corners) -> NorthUp {
    use crate::georef::{from_web_mercator, to_web_mercator};
    let merc = |(lat, lon): (f64, f64)| to_web_mercator(lat, lon);
    let o = merc(corners.top_left);
    let tr = merc(corners.top_right);
    let bl = merc(corners.bottom_left);
    // The chart's right and down edges, in metres.
    let u = (tr.0 - o.0, tr.1 - o.1);
    let v = (bl.0 - o.0, bl.1 - o.1);
    let xs = [o.0, tr.0, bl.0, o.0 + u.0 + v.0];
    let ys = [o.1, tr.1, bl.1, o.1 + u.1 + v.1];
    let fold = |a: [f64; 4], f: fn(f64, f64) -> f64| a.into_iter().reduce(f).unwrap();
    let (min_x, max_x) = (fold(xs, f64::min), fold(xs, f64::max));
    let (min_y, max_y) = (fold(ys, f64::min), fold(ys, f64::max));
    // Keep the chart's own sharpness, within the size limit.
    let mut metres = u.0.hypot(u.1) / width as f64;
    metres = metres.max((max_x - min_x).max(max_y - min_y) / MAX_SIDE);
    let out_w = ((max_x - min_x) / metres - 1e-6).ceil().max(1.0) as u32;
    let out_h = ((max_y - min_y) / metres - 1e-6).ceil().max(1.0) as u32;

    // Inverse of (a, b) -> o + a·u + b·v, a and b in 0..1 across the chart.
    let det = u.0 * v.1 - u.1 * v.0;
    let (w, h) = (width as usize, height as usize);
    let texel = |x: usize, y: usize| -> [f32; 4] {
        let i = (y * w + x) * 4;
        let a = rgba[i + 3] as f32;
        // Premultiplied, so see-through texels add no colour.
        [
            rgba[i] as f32 * a,
            rgba[i + 1] as f32 * a,
            rgba[i + 2] as f32 * a,
            a,
        ]
    };
    let mut out = vec![0u8; out_w as usize * out_h as usize * 4];
    if det.abs() < f64::EPSILON || w == 0 || h == 0 {
        return NorthUp {
            rgba: out,
            width: out_w,
            height: out_h,
            north_west: from_web_mercator(min_x, max_y),
            south_east: from_web_mercator(max_x, min_y),
        };
    }
    for (row, line) in out.chunks_exact_mut(out_w as usize * 4).enumerate() {
        let py = max_y - (row as f64 + 0.5) * metres - o.1;
        for (col, px) in line.chunks_exact_mut(4).enumerate() {
            let pxm = min_x + (col as f64 + 0.5) * metres - o.0;
            let a = (pxm * v.1 - py * v.0) / det;
            let b = (u.0 * py - u.1 * pxm) / det;
            // Texel centres sit at half steps.
            let sx = a * w as f64 - 0.5;
            let sy = b * h as f64 - 0.5;
            if sx < -0.5 || sy < -0.5 || sx > w as f64 - 0.5 || sy > h as f64 - 0.5 {
                continue;
            }
            let x0 = sx.floor().clamp(0.0, (w - 1) as f64) as usize;
            let y0 = sy.floor().clamp(0.0, (h - 1) as f64) as usize;
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let fx = (sx - x0 as f64).clamp(0.0, 1.0) as f32;
            let fy = (sy - y0 as f64).clamp(0.0, 1.0) as f32;
            let mut sum = [0f32; 4];
            for (t, wt) in [
                (texel(x0, y0), (1.0 - fx) * (1.0 - fy)),
                (texel(x1, y0), fx * (1.0 - fy)),
                (texel(x0, y1), (1.0 - fx) * fy),
                (texel(x1, y1), fx * fy),
            ] {
                for k in 0..4 {
                    sum[k] += t[k] * wt;
                }
            }
            if sum[3] < 0.5 {
                continue;
            }
            px.copy_from_slice(&[
                (sum[0] / sum[3]).round().clamp(0.0, 255.0) as u8,
                (sum[1] / sum[3]).round().clamp(0.0, 255.0) as u8,
                (sum[2] / sum[3]).round().clamp(0.0, 255.0) as u8,
                sum[3].round().clamp(0.0, 255.0) as u8,
            ]);
        }
    }
    NorthUp {
        rgba: out,
        width: out_w,
        height: out_h,
        north_west: from_web_mercator(min_x, max_y),
        south_east: from_web_mercator(min_x + out_w as f64 * metres, max_y - out_h as f64 * metres),
    }
}

/// See the module docs. `rgba` is straight (not premultiplied) RGBA.
pub fn prepare(rgba: &[u8], dark: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        let min = r.min(g).min(b);
        // Alpha of the ink over white paper.
        let ink = 255 - min as u32;
        let alpha = ink * a as u32 / 255;
        if alpha == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        // Colour that, at `ink` coverage over white, gives back the pixel.
        let un = |c: u8| ((c - min) as u32 * 255 / ink) as u8;
        let (mut r, mut g, mut b) = (un(r), un(g), un(b));
        if dark {
            // The smallest channel is now 0, so adding 255 - max flips
            // the HSL lightness and keeps hue and saturation.
            let lift = 255 - r.max(g).max(b);
            r += lift;
            g += lift;
            b += lift;
        }
        out.extend_from_slice(&[r, g, b, alpha as u8]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(px: [u8; 4], dark: bool) -> [u8; 4] {
        prepare(&px, dark).try_into().unwrap()
    }

    #[test]
    fn white_paper_disappears() {
        assert_eq!(one([255, 255, 255, 255], false)[3], 0);
        assert_eq!(one([255, 255, 255, 255], true)[3], 0);
    }

    #[test]
    fn black_ink_stays_black_on_light_and_turns_white_on_dark() {
        assert_eq!(one([0, 0, 0, 255], false), [0, 0, 0, 255]);
        assert_eq!(one([0, 0, 0, 255], true), [255, 255, 255, 255]);
    }

    #[test]
    fn grey_becomes_half_covered_black() {
        let [r, g, b, a] = one([128, 128, 128, 255], false);
        assert_eq!((r, g, b), (0, 0, 0));
        assert!((126..=128).contains(&a), "{a}");
    }

    #[test]
    fn tint_over_white_round_trips() {
        // A light blue apron fill: drawn back over white it must match.
        let src = [200, 220, 250, 255];
        let [r, g, b, a] = one(src, false);
        let over_white = |c: u8| (c as u32 * a as u32 + 255 * (255 - a as u32)) / 255;
        for (got, want) in [over_white(r), over_white(g), over_white(b)]
            .into_iter()
            .zip(src)
        {
            assert!(got.abs_diff(want as u32) <= 2, "{got} vs {want}");
        }
    }

    #[test]
    fn dark_mode_keeps_hue() {
        // Dark blue ink becomes light blue, still bluest in the blue channel.
        let [r, g, b, _] = one([0, 0, 128, 255], true);
        assert!(b > r && b > g && r > 100, "{r} {g} {b}");
    }

    #[test]
    fn corners_follow_the_georef() {
        // North-up chart (angle 0) whose top-left is at EGLL.
        let (tx, ty) = crate::georef::to_web_mercator(51.47, -0.45);
        let g = GeoRef {
            tx,
            ty,
            k: 3000.0,
            transform_angle: 0.0,
            page: 0,
            pdf_page_rotation: 0,
        };
        let c = Corners::of(g, 2000, 1000);
        assert!((c.top_left.0 - 51.47).abs() < 1e-9);
        // Right is east, down is south.
        assert!(c.top_right.1 > c.top_left.1 && (c.top_right.0 - c.top_left.0).abs() < 1e-9);
        assert!(c.bottom_left.0 < c.top_left.0);
    }

    /// A dot on a rotated chart must land where the georef puts it.
    #[test]
    fn north_up_keeps_points_in_place() {
        use crate::georef::{from_web_mercator, to_web_mercator};
        // Shaped like OMDB's AD chart: turned about 31°, wider than tall.
        let (tx, ty) = to_web_mercator(25.27, 55.33);
        let g = GeoRef {
            tx,
            ty,
            k: 4500.0,
            transform_angle: -0.549,
            page: 1,
            pdf_page_rotation: 0,
        };
        let (w, h) = (180u32, 100u32);
        let corners = Corners::of(g, w, h);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let (dx, dy) = (130u32, 30u32);
        let i = ((dy * w + dx) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);

        let n = north_up(&rgba, w, h, &corners);
        // Centroid of the dot after turning, by alpha.
        let (mut sx, mut sy, mut sa) = (0.0, 0.0, 0.0);
        for y in 0..n.height {
            for x in 0..n.width {
                let a = n.rgba[((y * n.width + x) * 4 + 3) as usize] as f64;
                sx += (x as f64 + 0.5) * a;
                sy += (y as f64 + 0.5) * a;
                sa += a;
            }
        }
        assert!(sa > 0.0);
        let (x0, y0) = to_web_mercator(n.north_west.0, n.north_west.1);
        let (x1, y1) = to_web_mercator(n.south_east.0, n.south_east.1);
        let got = from_web_mercator(
            x0 + sx / sa / n.width as f64 * (x1 - x0),
            y0 + sy / sa / n.height as f64 * (y1 - y0),
        );
        let want = g.to_world(
            ChartPoint {
                x: (dx as f64 + 0.5) / w as f64,
                y: (dy as f64 + 0.5) / h as f64,
            },
            w as f64 / h as f64,
        );
        // Within a chart pixel (k/h ≈ 45 m here, ~0.0004°).
        assert!((got.0 - want.0).abs() < 2e-4, "{got:?} vs {want:?}");
        assert!((got.1 - want.1).abs() < 2e-4, "{got:?} vs {want:?}");
        // Turned, so the box is bigger than the chart and its corners clear.
        assert!(n.width > w && n.height > h);
        assert_eq!(n.rgba[3], 0);
    }

    #[test]
    fn north_up_chart_stays_as_is() {
        let (tx, ty) = crate::georef::to_web_mercator(51.47, -0.45);
        let g = GeoRef {
            tx,
            ty,
            k: 3000.0,
            transform_angle: 0.0,
            page: 0,
            pdf_page_rotation: 0,
        };
        let rgba: Vec<u8> = (0..4 * 3 * 4).map(|i| (i * 5) as u8 | 1).collect();
        let n = north_up(&rgba, 4, 3, &Corners::of(g, 4, 3));
        assert_eq!((n.width, n.height), (4, 3));
        assert!((n.north_west.0 - 51.47).abs() < 1e-9);
        for (a, b) in n.rgba.chunks(4).zip(rgba.chunks(4)) {
            assert_eq!(a[3], b[3]);
        }
    }

    #[test]
    fn transparent_pixels_stay_transparent() {
        assert_eq!(one([0, 0, 0, 0], false), [0, 0, 0, 0]);
    }
}
