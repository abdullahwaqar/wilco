//! Bitmaps for the VATSIM layer, drawn the way VATSIM radar sites draw
//! them: a silhouette per kind of aircraft, sized by kind, and airport
//! badges with a coloured tile per staffed position (D G T A).
//!
//! Everything is rasterised here into small PNGs that map_iced draws 24 px
//! wide; nothing is loaded from files.

use iced::Color;

/// Side of every rendered bitmap. Drawn 24 px wide, so twice that keeps
/// them crisp on high-DPI screens.
pub const SYMBOL_PX: u32 = 48;

/// What an aircraft is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Class {
    /// Wide-bodies and anything filed as heavy or super.
    Heavy,
    /// Narrow-body airliners, and the default for an unknown medium type.
    Jet,
    /// Regional and business jets.
    SmallJet,
    Turboprop,
    /// Piston singles and twins.
    Light,
    Helicopter,
}

impl Class {
    /// How much of the bitmap the silhouette spans, nose to tail.
    pub fn size(self) -> f64 {
        match self {
            Class::Heavy => 0.86,
            Class::Jet => 0.7,
            Class::SmallJet => 0.56,
            Class::Turboprop => 0.6,
            Class::Light => 0.48,
            Class::Helicopter => 0.56,
        }
    }

    /// The outline in icon space: 24×24, nose up, centred on (12, 12).
    fn shapes(self) -> Vec<Vec<(f64, f64)>> {
        match self {
            Class::Heavy => vec![HEAVY.to_vec()],
            Class::Jet | Class::SmallJet => vec![JET.to_vec()],
            Class::Turboprop => vec![TURBOPROP.to_vec()],
            Class::Light => vec![LIGHT.to_vec()],
            Class::Helicopter => {
                // Fuselage and boom, and the two blades crossed over the hub.
                let blade = |angle: f64| {
                    let (s, c) = angle.to_radians().sin_cos();
                    let (half_len, half_w) = (10.0, 0.75);
                    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                        .map(|(u, v)| {
                            let (x, y) = (u * half_len, v * half_w);
                            (12.0 + x * c - y * s, 10.0 + x * s + y * c)
                        })
                        .to_vec()
                };
                vec![HELICOPTER.to_vec(), blade(45.0), blade(-45.0)]
            }
        }
    }
}

/// The class a filed type is drawn as. The wake category settles heavies
/// and lights the table doesn't know.
pub fn classify(icao_type: &str, wake: Option<char>) -> Class {
    let t = icao_type.trim();
    let any = |list: &[&str]| {
        list.iter().any(|entry| match entry.strip_suffix('*') {
            Some(family) => t.starts_with(family),
            None => t == *entry,
        })
    };
    if any(HELICOPTERS) {
        return Class::Helicopter;
    }
    if matches!(wake, Some('H' | 'J')) || any(HEAVIES) {
        return Class::Heavy;
    }
    if any(TURBOPROPS) {
        return Class::Turboprop;
    }
    if any(LIGHTS) {
        return Class::Light;
    }
    if any(SMALL_JETS) {
        return Class::SmallJet;
    }
    if wake == Some('L') {
        return Class::Light;
    }
    Class::Jet
}

/// Type designators: exact, or a family where they end in `*`.
const HELICOPTERS: &[&str] = &[
    "A109", "A119", "A129", "A139", "A149", "A169", "A189", "ALO*", "AS32", "AS3B", "AS50", "AS55",
    "AS65", "B06", "B105", "B212", "B222", "B230", "B407", "B412", "B427", "B429", "B430", "B505",
    "BK17", "EC20", "EC25", "EC30", "EC35", "EC45", "EC55", "EC75", "EH10", "EXPL", "H47", "H53",
    "H60", "H64", "MD52", "MD60", "MI8", "MI24", "NH90", "R22", "R44", "R66", "S61", "S76", "S92",
    "UH1", "V22",
];
const HEAVIES: &[&str] = &[
    "A30*", "A310", "A33*", "A34*", "A35*", "A388", "A3ST", "A124", "A225", "A400", "B74*", "B76*",
    "B77*", "B78*", "B52", "BLCF", "BSCA", "C5M", "C17", "DC10", "IL76", "IL86", "IL96", "KC10",
    "KC46", "L101", "MD11",
];
const TURBOPROPS: &[&str] = &[
    "AT4*", "AT7*", "ATP", "AN12", "AN24", "AN26", "AN30", "AN32", "B190", "B350", "BE20", "BE30",
    "BE9L", "BE9T", "C130", "C160", "C208", "C212", "C27J", "C295", "C30J", "CN35", "D228", "D328",
    "DH8*", "DHC6", "DHC7", "E110", "E120", "F27", "F406", "F50", "JS31", "JS32", "JS41", "KODI",
    "L410", "P180", "P3", "PAY*", "PC6T", "PC12", "PC21", "PC7", "PC9", "SB20", "SF34", "SH33",
    "SH36", "SW3", "SW4", "TBM*", "Y12",
];
const LIGHTS: &[&str] = &[
    "AA1", "AA5", "BE33", "BE35", "BE36", "BE55", "BE58", "BE76", "BE95", "BL8", "C150", "C152",
    "C162", "C170", "C172", "C175", "C177", "C180", "C182", "C185", "C195", "C206", "C207", "C210",
    "C303", "C310", "C320", "C335", "C337", "C340", "C402", "C414", "C421", "COL3", "COL4", "DA20",
    "DA40", "DA42", "DA50", "DA62", "DR40", "DV20", "G115", "J3", "M20*", "P28*", "P32*", "P46*",
    "PA1*", "PA2*", "PA3*", "PA4*", "PTS*", "RV*", "S22T", "SR20", "SR22", "TB20", "TB21", "TOBA",
    "TRIN",
];
const SMALL_JETS: &[&str] = &[
    "ASTR", "BE40", "C25*", "C500", "C501", "C510", "C525", "C526", "C55*", "C560", "C56X", "C650",
    "C680", "C68A", "C700", "C750", "CL30", "CL35", "CL60", "CRJ*", "E135", "E145", "E170", "E175",
    "E190", "E195", "E290", "E295", "E35L", "E50P", "E545", "E550", "E55P", "E75*", "EA50", "F2TH",
    "F900", "FA10", "FA20", "FA50", "FA7X", "FA8X", "G150", "G280", "GL5T", "GL7T", "GLEX", "GLF*",
    "H25*", "HDJT", "LJ*", "PC24", "PRM1", "SF50", "WW24",
];

// Silhouettes in icon space (24×24, nose up), clockwise from the nose.

const JET: [(f64, f64); 18] = [
    (12.0, 2.0),
    (13.1, 3.3),
    (13.1, 8.7),
    (21.0, 13.0),
    (21.0, 14.7),
    (13.1, 12.4),
    (13.1, 17.1),
    (15.6, 18.8),
    (15.6, 20.2),
    (12.0, 19.2),
    (8.4, 20.2),
    (8.4, 18.8),
    (10.9, 17.1),
    (10.9, 12.4),
    (3.0, 14.7),
    (3.0, 13.0),
    (10.9, 8.7),
    (10.9, 3.3),
];

/// Wider body, longer and further-swept wings, broad tailplane.
const HEAVY: [(f64, f64); 18] = [
    (12.0, 1.0),
    (13.4, 2.8),
    (13.4, 8.2),
    (23.0, 14.4),
    (23.0, 16.0),
    (13.4, 12.8),
    (13.4, 18.4),
    (17.0, 20.6),
    (17.0, 22.0),
    (12.0, 20.9),
    (7.0, 22.0),
    (7.0, 20.6),
    (10.6, 18.4),
    (10.6, 12.8),
    (1.0, 16.0),
    (1.0, 14.4),
    (10.6, 8.2),
    (10.6, 2.8),
];

/// Straight wings, a short nose and a plain tailplane.
const TURBOPROP: [(f64, f64); 18] = [
    (12.0, 2.5),
    (13.0, 3.8),
    (13.0, 8.8),
    (22.5, 9.4),
    (22.5, 11.6),
    (13.0, 12.0),
    (13.0, 17.4),
    (16.4, 18.4),
    (16.4, 20.0),
    (12.0, 19.6),
    (7.6, 20.0),
    (7.6, 18.4),
    (11.0, 17.4),
    (11.0, 12.0),
    (1.5, 11.6),
    (1.5, 9.4),
    (11.0, 8.8),
    (11.0, 3.8),
];

/// A light single: wing well forward, stubby body.
const LIGHT: [(f64, f64); 18] = [
    (12.0, 3.5),
    (13.1, 4.8),
    (13.1, 8.0),
    (22.5, 8.4),
    (22.5, 10.8),
    (13.1, 11.0),
    (12.8, 17.0),
    (16.0, 17.6),
    (16.0, 19.4),
    (12.0, 19.0),
    (8.0, 19.4),
    (8.0, 17.6),
    (11.2, 17.0),
    (10.9, 11.0),
    (1.5, 10.8),
    (1.5, 8.4),
    (10.9, 8.0),
    (10.9, 4.8),
];

/// Cabin, tail boom and tail rotor bar; the blades are added separately.
const HELICOPTER: [(f64, f64); 15] = [
    (12.0, 5.5),
    (14.2, 7.0),
    (14.8, 10.0),
    (14.2, 13.0),
    (12.7, 14.6),
    (12.7, 20.2),
    (15.0, 20.2),
    (15.0, 21.6),
    (9.0, 21.6),
    (9.0, 20.2),
    (11.3, 20.2),
    (11.3, 14.6),
    (9.8, 13.0),
    (9.2, 10.0),
    (9.8, 7.0),
];

/// An aircraft of `class` rotated to `heading`, `fill` body with a `rim`
/// of `rim_px` screen pixels. `grow` scales it up, for the selected one.
pub fn aircraft_png(
    class: Class,
    heading: f64,
    fill: Color,
    rim: Color,
    rim_px: f64,
    grow: f64,
) -> Vec<u8> {
    let (s, c) = heading.to_radians().sin_cos();
    // Icon space to the unit square; the shapes span ~20 of their 24 units.
    let k = class.size() * grow * 2.0 / 20.0;
    let polys: Vec<Vec<(f64, f64)>> = class
        .shapes()
        .into_iter()
        .map(|shape| {
            shape
                .into_iter()
                .map(|(x, y)| {
                    let (dx, dy) = ((x - 12.0) * k, (y - 12.0) * k);
                    (dx * c - dy * s, dx * s + dy * c)
                })
                .collect()
        })
        .collect();
    raster(&polys, 0.5, fill, rim, rim_px)
}

/// A fully transparent symbol: for labels that stand on their own, like a
/// sector's name.
pub fn blank_png() -> Vec<u8> {
    encode(&vec![0; (SYMBOL_PX * SYMBOL_PX * 4) as usize])
}

/// Airport positions in badge order, with their colours as VATSIM radar
/// sites use them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Delivery,
    Ground,
    Tower,
    Atis,
}

impl Tile {
    pub const ALL: [Tile; 4] = [Tile::Delivery, Tile::Ground, Tile::Tower, Tile::Atis];

    pub fn colour(self) -> Color {
        match self {
            Tile::Delivery => iced::color!(0x3b, 0x7d, 0xd8),
            Tile::Ground => iced::color!(0x2e, 0x9e, 0x5b),
            Tile::Tower => iced::color!(0xd9, 0x4a, 0x4a),
            Tile::Atis => iced::color!(0xd6, 0xa3, 0x1e),
        }
    }

    fn glyph(self) -> &'static [u8; 7] {
        match self {
            Tile::Delivery => &GLYPH_D,
            Tile::Ground => &GLYPH_G,
            Tile::Tower => &GLYPH_T,
            Tile::Atis => &GLYPH_A,
        }
    }

    pub fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

// 5×7 glyphs, a row per byte, bit 4 the leftmost column.
const GLYPH_D: [u8; 7] = [
    0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
];
const GLYPH_G: [u8; 7] = [
    0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
];
const GLYPH_T: [u8; 7] = [
    0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
];
const GLYPH_A: [u8; 7] = [
    0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
];

/// An airport badge: a lettered tile for each staffed position in `mask`
/// (bits from [`Tile::bit`]), in a 2×2 grid (D G over T A) so a position
/// always sits in the same place. No tiles is a plain dot, for an airport
/// with only approach online.
pub fn badge_png(mask: u8) -> Vec<u8> {
    let n = SYMBOL_PX as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let mut put = |x: usize, y: usize, c: Color, a: f32| {
        let i = (y * n + x) * 4;
        rgba[i..i + 4].copy_from_slice(&[
            (c.r * 255.0) as u8,
            (c.g * 255.0) as u8,
            (c.b * 255.0) as u8,
            (a * 255.0) as u8,
        ]);
    };
    if mask == 0 {
        let centre = (n as f64 - 1.0) / 2.0;
        for y in 0..n {
            for x in 0..n {
                let d = ((x as f64 - centre).powi(2) + (y as f64 - centre).powi(2)).sqrt();
                if d <= 5.0 {
                    put(x, y, iced::color!(0xdc, 0xe6, 0xf0), 1.0);
                } else if d <= 7.0 {
                    put(x, y, iced::color!(0x0a, 0x0f, 0x14), 1.0);
                }
            }
        }
        return encode(&rgba);
    }
    // Two 22 px tiles a side with a 2 px gap, 1 px margin.
    let (tile, gap, margin) = (22usize, 2usize, 1usize);
    for (index, t) in Tile::ALL.into_iter().enumerate() {
        if mask & t.bit() == 0 {
            continue;
        }
        let (ox, oy) = (
            margin + (index % 2) * (tile + gap),
            margin + (index / 2) * (tile + gap),
        );
        for y in 0..tile {
            for x in 0..tile {
                // Corners clipped by one pixel for a softer tile.
                let corner = (x == 0 || x == tile - 1) && (y == 0 || y == tile - 1);
                if !corner {
                    put(ox + x, oy + y, t.colour(), 1.0);
                }
            }
        }
        // The letter at 3× (15×21 px), centred.
        let (lx, ly) = (ox + (tile - 15) / 2, oy + (tile - 21) / 2);
        for (row, bits) in t.glyph().iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    for dy in 0..3 {
                        for dx in 0..3 {
                            put(lx + col * 3 + dx, ly + row * 3 + dy, Color::WHITE, 1.0);
                        }
                    }
                }
            }
        }
    }
    encode(&rgba)
}

/// Rasterises `unit` polygons (coordinates in −1..1, y down, all one body)
/// scaled by `size` (1.0 fills the bitmap) with a `rim` of `rim_px` screen
/// pixels around a `fill` body.
pub fn raster(
    unit: &[Vec<(f64, f64)>],
    size: f64,
    fill: Color,
    rim: Color,
    rim_px: f64,
) -> Vec<u8> {
    let n = SYMBOL_PX as f64;
    let polys: Vec<Vec<(f64, f64)>> = unit
        .iter()
        .map(|p| {
            p.iter()
                .map(|&(x, y)| (n / 2.0 + x * size * n, n / 2.0 + y * size * n))
                .collect()
        })
        .collect();
    // The bitmap is drawn 24 px wide.
    let halo = n / 24.0 * rim_px;

    const SS: usize = 4;
    let mut rgba = Vec::with_capacity((SYMBOL_PX * SYMBOL_PX * 4) as usize);
    for py in 0..SYMBOL_PX {
        for px in 0..SYMBOL_PX {
            let (mut body, mut ring) = (0usize, 0usize);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f64 + (sx as f64 + 0.5) / SS as f64;
                    let y = py as f64 + (sy as f64 + 0.5) / SS as f64;
                    if polys.iter().any(|p| inside(p, x, y)) {
                        body += 1;
                    } else if polys.iter().any(|p| edge_distance(p, x, y) <= halo) {
                        ring += 1;
                    }
                }
            }
            let total = (SS * SS) as f64;
            let (b, r) = (body as f64 / total, ring as f64 / total);
            let a = b + r;
            let mix = |f: f32, h: f32| {
                if a == 0.0 {
                    0
                } else {
                    ((f as f64 * b + h as f64 * r) / a * 255.0).round() as u8
                }
            };
            rgba.extend_from_slice(&[
                mix(fill.r, rim.r),
                mix(fill.g, rim.g),
                mix(fill.b, rim.b),
                (255.0 * (fill.a as f64 * b + rim.a as f64 * r)).round() as u8,
            ]);
        }
    }
    encode(&rgba)
}

fn encode(rgba: &[u8]) -> Vec<u8> {
    let mut png = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(rgba, SYMBOL_PX, SYMBOL_PX, image::ExtendedColorType::Rgba8)
        .expect("encoding an in-memory PNG cannot fail");
    png
}

fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ((xi, yi), (xj, yj)) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            hit = !hit;
        }
        j = i;
    }
    hit
}

fn edge_distance(poly: &[(f64, f64)], x: f64, y: f64) -> f64 {
    let mut best = f64::INFINITY;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ((ax, ay), (bx, by)) = (poly[j], poly[i]);
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let (cx, cy) = (ax + t * dx - x, ay + t * dy - y);
        best = best.min((cx * cx + cy * cy).sqrt());
        j = i;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> image::RgbaImage {
        image::load_from_memory(png).unwrap().to_rgba8()
    }

    #[test]
    fn classes_from_types_and_wake() {
        assert_eq!(classify("B77W", Some('H')), Class::Heavy);
        assert_eq!(classify("A388", None), Class::Heavy);
        assert_eq!(classify("A320", Some('M')), Class::Jet);
        assert_eq!(classify("B738", None), Class::Jet);
        assert_eq!(classify("CRJ9", Some('M')), Class::SmallJet);
        assert_eq!(classify("C25C", Some('L')), Class::SmallJet);
        assert_eq!(classify("DH8D", Some('M')), Class::Turboprop);
        assert_eq!(classify("C172", Some('L')), Class::Light);
        // Not the C-17 because it starts the same.
        assert_eq!(classify("C172", None), Class::Light);
        assert_eq!(classify("C17", None), Class::Heavy);
        assert_eq!(classify("P32R", None), Class::Light);
        assert_eq!(classify("C560", None), Class::SmallJet);
        assert_eq!(classify("EC35", Some('L')), Class::Helicopter);
        assert_eq!(classify("ZZZZ", Some('L')), Class::Light);
        assert_eq!(classify("", None), Class::Jet);
    }

    #[test]
    fn heavies_draw_bigger_than_lights() {
        let opaque = |class| {
            decode(&aircraft_png(
                class,
                0.0,
                Color::WHITE,
                Color::BLACK,
                0.7,
                1.0,
            ))
            .pixels()
            .filter(|p| p[3] > 128)
            .count()
        };
        assert!(opaque(Class::Heavy) > opaque(Class::Jet));
        assert!(opaque(Class::Jet) > opaque(Class::Light));
        assert!(opaque(Class::Helicopter) > 0);
    }

    #[test]
    fn badge_tiles_sit_in_fixed_places() {
        let img = decode(&badge_png(Tile::Ground.bit() | Tile::Atis.bit()));
        assert_eq!(img.dimensions(), (SYMBOL_PX, SYMBOL_PX));
        // Top left (D) empty, top right (G) green, bottom right (A) amber.
        assert_eq!(img.get_pixel(3, 3)[3], 0);
        let g = img.get_pixel(SYMBOL_PX - 4, 3);
        assert!(g[3] == 255 && g[1] > g[0]);
        let a = img.get_pixel(SYMBOL_PX - 4, SYMBOL_PX - 4);
        assert!(a[3] == 255 && a[0] > a[2]);
        // A dot when only approach is on.
        let dot = decode(&badge_png(0));
        assert_eq!(dot.get_pixel(SYMBOL_PX / 2, SYMBOL_PX / 2)[3], 255);
        assert_eq!(dot.get_pixel(0, 0)[3], 0);
        assert!(decode(&blank_png()).pixels().all(|p| p[3] == 0));
    }
}
