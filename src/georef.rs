//! Placing a lat/lon on a ChartFox chart.
//!
//! ChartFox stores a georeference as a similarity transform between a point
//! on the chart and EPSG:3857 (web mercator) metres:
//!
//! ```text
//! [X]   [tx]       [ cos a   sin a ] [u]
//! [Y] = [ty] + k * [ sin a  -cos a ] [v]
//! ```
//!
//! where `u` and `v` are chart coordinates measured from the top-left corner
//! in units of the chart *height* (so `v` runs 0..1 top to bottom and `u`
//! runs 0..aspect left to right). The matrix is a reflection, so it is its
//! own inverse, which makes going back to the chart cheap.
//!
//! Two open-source clients agree on that matrix (AviTab's
//! `LinearEquation::initialiseFromChartfoxW2P` and Open Charts'
//! `GeoRef.ChartPoint`). They disagree on the unit of `transform_angle`:
//! AviTab, which has shipped this against real ChartFox georefs, reads it as
//! radians. We do the same, and only treat it as degrees when the value is
//! too large to be a sane radian count. If a real chart ever lands the
//! aircraft visibly rotated about the chart origin, this is the line to look
//! at.

use serde::Deserialize;

const EARTH_HALF_CIRCUMFERENCE: f64 = 20_037_508.34;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct GeoRef {
    pub tx: f64,
    pub ty: f64,
    pub k: f64,
    #[serde(default)]
    pub transform_angle: f64,
    #[serde(default)]
    pub page: u32,
    #[serde(default)]
    pub pdf_page_rotation: i32,
}

/// A position on the chart as fractions of its width and height, measured
/// from the top-left corner. Inside the chart both are in 0..=1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartPoint {
    pub x: f64,
    pub y: f64,
}

impl GeoRef {
    fn angle_radians(self) -> f64 {
        let a = self.transform_angle;
        if a.abs() > std::f64::consts::TAU {
            a.to_radians()
        } else {
            a
        }
    }

    pub fn is_usable(self) -> bool {
        self.tx.is_finite() && self.ty.is_finite() && self.k.is_finite() && self.k.abs() > 0.0
    }

    /// `aspect` is chart width divided by chart height, of the page as shown.
    pub fn to_chart(self, lat: f64, lon: f64, aspect: f64) -> ChartPoint {
        let (x, y) = to_web_mercator(lat, lon);
        let (s, c) = self.angle_radians().sin_cos();
        let dx = x - self.tx;
        let dy = y - self.ty;
        let u = (c * dx + s * dy) / self.k;
        let v = (s * dx - c * dy) / self.k;
        ChartPoint {
            x: u / aspect,
            y: v,
        }
    }

    pub fn to_world(self, point: ChartPoint, aspect: f64) -> (f64, f64) {
        let (s, c) = self.angle_radians().sin_cos();
        let u = point.x * aspect * self.k;
        let v = point.y * self.k;
        let x = self.tx + c * u + s * v;
        let y = self.ty + s * u - c * v;
        from_web_mercator(x, y)
    }
}

pub fn to_web_mercator(lat: f64, lon: f64) -> (f64, f64) {
    let lat = lat.clamp(-85.051_128_78, 85.051_128_78);
    let x = lon * EARTH_HALF_CIRCUMFERENCE / 180.0;
    let y = ((90.0 + lat).to_radians() / 2.0).tan().ln() / std::f64::consts::PI
        * EARTH_HALF_CIRCUMFERENCE;
    (x, y)
}

pub fn from_web_mercator(x: f64, y: f64) -> (f64, f64) {
    let lon = x * 180.0 / EARTH_HALF_CIRCUMFERENCE;
    let lat = (y * std::f64::consts::PI / EARTH_HALF_CIRCUMFERENCE)
        .exp()
        .atan()
        .to_degrees()
        * 2.0
        - 90.0;
    (lat, lon)
}

/// A point `metres` away from `lat, lon` along a true `heading`. Accurate
/// enough over the few dozen metres we use it for (drawing a nose arrow).
pub fn offset(lat: f64, lon: f64, heading_deg: f64, metres: f64) -> (f64, f64) {
    const EARTH_RADIUS: f64 = 6_371_000.0;
    let h = heading_deg.to_radians();
    let dlat = metres * h.cos() / EARTH_RADIUS;
    let dlon = metres * h.sin() / (EARTH_RADIUS * lat.to_radians().cos().max(1e-6));
    (lat + dlat.to_degrees(), lon + dlon.to_degrees())
}

/// Picks the georeference for the page we render. ChartFox returns a list;
/// in practice it holds one entry per georeferenced page.
pub fn for_page(georefs: &[GeoRef], page: u32) -> Option<GeoRef> {
    georefs
        .iter()
        .find(|g| g.page == page && g.is_usable())
        .or_else(|| georefs.iter().find(|g| g.is_usable()))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> GeoRef {
        // A chart roughly over EGLL, slightly rotated, 2 km tall.
        let (tx, ty) = to_web_mercator(51.485, -0.49);
        GeoRef {
            tx,
            ty,
            k: 3_200.0,
            transform_angle: 0.035,
            page: 0,
            pdf_page_rotation: 0,
        }
    }

    #[test]
    fn mercator_round_trip() {
        for &(lat, lon) in &[
            (51.47, -0.4543),
            (-33.94, 151.17),
            (0.0, 0.0),
            (64.8, -147.85),
        ] {
            let (x, y) = to_web_mercator(lat, lon);
            let (lat2, lon2) = from_web_mercator(x, y);
            assert!((lat - lat2).abs() < 1e-9, "{lat} vs {lat2}");
            assert!((lon - lon2).abs() < 1e-9, "{lon} vs {lon2}");
        }
    }

    #[test]
    fn chart_round_trip() {
        let g = sample();
        let aspect = 1.414;
        let p = g.to_chart(51.4700, -0.4543, aspect);
        let (lat, lon) = g.to_world(p, aspect);
        assert!((lat - 51.4700).abs() < 1e-9);
        assert!((lon + 0.4543).abs() < 1e-9);
    }

    #[test]
    fn origin_is_top_left_and_south_is_down() {
        let mut g = sample();
        g.transform_angle = 0.0;
        let aspect = 1.0;
        let (lat0, lon0) = from_web_mercator(g.tx, g.ty);
        let origin = g.to_chart(lat0, lon0, aspect);
        assert!(origin.x.abs() < 1e-9 && origin.y.abs() < 1e-9);

        let south = g.to_chart(lat0 - 0.01, lon0, aspect);
        assert!(south.y > 0.0, "moving south should move down the chart");
        let east = g.to_chart(lat0, lon0 + 0.01, aspect);
        assert!(east.x > 0.0, "moving east should move right on the chart");
    }

    #[test]
    fn degrees_are_tolerated() {
        let mut rad = sample();
        rad.transform_angle = 90f64.to_radians();
        let mut deg = sample();
        deg.transform_angle = 90.0 + 360.0; // unambiguously degrees
        let a = rad.to_chart(51.47, -0.45, 1.3);
        let b = deg.to_chart(51.47, -0.45, 1.3);
        assert!((a.x - b.x).abs() < 1e-9 && (a.y - b.y).abs() < 1e-9);
    }

    #[test]
    fn offset_moves_north() {
        let (lat, lon) = offset(51.0, 0.0, 0.0, 1000.0);
        assert!(lat > 51.0 && (lon - 0.0).abs() < 1e-9);
    }
}
