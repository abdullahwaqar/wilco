//! Dark and light versions of the OpenStreetMap tiles, recoloured as each
//! tile is decoded.
//!
//! The free dark and light basemaps (CARTO) now want an API key and serve
//! an "API KEY REQUIRED" tile without one. Recolouring OSM's own tiles needs
//! no key and no other provider, and since only the decoded pixels change,
//! Standard, Dark and Light share one cache of downloaded tiles.

/// The app's background, which dark tiles lean towards.
const BASE: [f32; 3] = [
    0x0a as f32 / 255.0,
    0x0f as f32 / 255.0,
    0x14 as f32 / 255.0,
];

/// OSM recoloured dark: land near the app's background, roads a step
/// lighter, water darker still, labels and outlines brought up light.
pub fn dark(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let [r, g, b] = [px[0], px[1], px[2]].map(|c| c as f32 / 255.0);
        let (h, l, s) = rgb_to_hls(r, g, b);
        let water = (0.47..=0.62).contains(&h) && s > 0.2 && l > 0.55;
        let (l, s) = if water {
            (0.055, s.min(0.5) * 0.45)
        } else if l > 0.95 {
            // Land sits just under white, roads are white: fold the top of
            // the range back up so roads stay lighter than the land.
            (0.10 + (l - 0.95) * 3.2, s * 0.45)
        } else {
            (0.06 + 0.70 * (1.0 - l), s * 0.45)
        };
        let rgb = hls_to_rgb(h, l, s);
        const PULL: f32 = 0.3;
        for i in 0..3 {
            px[i] = ((rgb[i] * (1.0 - PULL) + BASE[i] * PULL) * 255.0).round() as u8;
        }
    }
}

/// OSM washed out to a quiet grey, so traffic and airspace stand out.
pub fn light(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let [r, g, b] = [px[0], px[1], px[2]].map(|c| c as f32 / 255.0);
        let (h, l, s) = rgb_to_hls(r, g, b);
        let rgb = hls_to_rgb(h, 0.30 + 0.70 * l, s * 0.35);
        for i in 0..3 {
            px[i] = (rgb[i] * 255.0).round() as u8;
        }
    }
}

/// Hue (0..1), lightness and saturation, as Python's `colorsys` has them.
fn rgb_to_hls(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, l, 0.0);
    }
    let d = max - min;
    let s = if l <= 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if max == r {
        (g - b) / d
    } else if max == g {
        2.0 + (b - r) / d
    } else {
        4.0 + (r - g) / d
    };
    ((h / 6.0).rem_euclid(1.0), l, s)
}

fn hls_to_rgb(h: f32, l: f32, s: f32) -> [f32; 3] {
    if s == 0.0 {
        return [l; 3];
    }
    let m2 = if l <= 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let m1 = 2.0 * l - m2;
    let v = |hue: f32| {
        let hue = hue.rem_euclid(1.0);
        if hue < 1.0 / 6.0 {
            m1 + (m2 - m1) * hue * 6.0
        } else if hue < 0.5 {
            m2
        } else if hue < 2.0 / 3.0 {
            m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
        } else {
            m1
        }
    };
    [v(h + 1.0 / 3.0), v(h), v(h - 1.0 / 3.0)].map(|c| c.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(px: &[u8]) -> f32 {
        (px[0] as f32 + px[1] as f32 + px[2] as f32) / 3.0
    }

    fn run(filter: fn(&mut [u8]), rgb: [u8; 3]) -> [u8; 4] {
        let mut px = [rgb[0], rgb[1], rgb[2], 200];
        filter(&mut px);
        px
    }

    #[test]
    fn hls_round_trips() {
        for rgb in [
            [0.2, 0.4, 0.6],
            [0.9, 0.1, 0.1],
            [0.5, 0.5, 0.5],
            [0.95, 0.93, 0.91],
        ] {
            let (h, l, s) = rgb_to_hls(rgb[0], rgb[1], rgb[2]);
            let back = hls_to_rgb(h, l, s);
            for i in 0..3 {
                assert!((back[i] - rgb[i]).abs() < 1e-4, "{rgb:?} → {back:?}");
            }
        }
    }

    #[test]
    fn dark_keeps_osm_readable() {
        // OSM's land, road, water and label colours.
        let land = run(dark, [0xf2, 0xef, 0xe9]);
        let road = run(dark, [0xff, 0xff, 0xff]);
        let water = run(dark, [0xaa, 0xd3, 0xdf]);
        let label = run(dark, [0x00, 0x00, 0x00]);
        assert!(lum(&land) < 40.0, "{land:?}");
        assert!(lum(&road) > lum(&land));
        assert!(lum(&water) < lum(&land));
        assert!(water[2] >= water[0], "water stays blue-ish: {water:?}");
        assert!(lum(&label) > 120.0);
        // Alpha is left alone.
        assert_eq!(land[3], 200);
    }

    #[test]
    fn light_is_light_and_grey() {
        let park = run(light, [0xc8, 0xfa, 0xcc]);
        assert!(lum(&park) > 200.0);
        let spread = park[..3].iter().max().unwrap() - park[..3].iter().min().unwrap();
        assert!(spread < 40, "{park:?}");
        assert!(lum(&run(light, [0, 0, 0])) > 60.0);
    }
}
