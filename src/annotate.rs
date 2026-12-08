//! Drawings on charts

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

const HISTORY: usize = 50;

/// Fractions of chart width and height from the top-left corner.
pub type Pt = (f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Route,
    Pen,
    Highlighter,
    Eraser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Route,
    Pen,
    Highlighter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ink {
    Green,
    Blue,
    Orange,
    Red,
}

impl Ink {
    pub const ALL: [Ink; 4] = [Ink::Green, Ink::Blue, Ink::Orange, Ink::Red];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub kind: Kind,
    pub ink: Ink,
    /// Fraction of chart height. Routes ignore it: they keep a constant
    /// on-screen width.
    pub width: f32,
    pub points: Vec<Pt>,
}

impl Stroke {
    /// Whether `at` is within `radius` (fraction of chart height) of the ink.
    fn touches(&self, at: Pt, radius: f32, aspect: f32) -> bool {
        let reach = radius + self.width / 2.0;
        match self.points.as_slice() {
            [] => false,
            [only] => distance(*only, at, aspect) <= reach,
            points => points
                .windows(2)
                .any(|s| segment_distance(at, s[0], s[1], aspect) <= reach),
        }
    }
}

/// Distance in units of chart height.
fn distance(a: Pt, b: Pt, aspect: f32) -> f32 {
    ((a.0 - b.0) * aspect).hypot(a.1 - b.1)
}

fn segment_distance(p: Pt, a: Pt, b: Pt, aspect: f32) -> f32 {
    let (dx, dy) = ((b.0 - a.0) * aspect, b.1 - a.1);
    let (px, py) = ((p.0 - a.0) * aspect, p.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        ((px * dx + py * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - t * dx).hypot(py - t * dy)
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Page {
    strokes: Vec<Stroke>,
    /// The last stroke is a route still taking points.
    route_open: bool,
}

/// Every chart's drawings, plus the page being drawn on.
pub struct Book {
    pub tool: Option<Tool>,
    pub ink: Ink,
    chart: String,
    page: Page,
    undo: Vec<Page>,
    redo: Vec<Page>,
    saved: BTreeMap<String, Vec<Stroke>>,
    /// Bumped whenever the page may have changed, so the viewer knows when
    /// its cached drawing geometry is out of date.
    revision: u64,
}

impl Book {
    pub fn load() -> Self {
        let saved = std::fs::read_to_string(path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        Self::with(saved)
    }

    fn with(saved: BTreeMap<String, Vec<Stroke>>) -> Self {
        Self {
            tool: None,
            ink: Ink::Green,
            chart: String::new(),
            page: Page::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            saved,
            revision: 0,
        }
    }

    /// Writes every chart's drawings next to the config file.
    pub fn store(&mut self) -> Result<(), String> {
        if self.page.strokes.is_empty() {
            self.saved.remove(&self.chart);
        } else {
            self.saved
                .insert(self.chart.clone(), self.page.strokes.clone());
        }
        let path = path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string(&self.saved).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Turns to the page for `chart`. Undo history does not cross charts.
    pub fn open(&mut self, chart: &str) {
        self.touch();
        self.chart = chart.to_string();
        self.page = Page {
            strokes: self.saved.get(chart).cloned().unwrap_or_default(),
            route_open: false,
        };
        self.undo.clear();
        self.redo.clear();
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn strokes(&self) -> &[Stroke] {
        &self.page.strokes
    }

    pub fn route_open(&self) -> bool {
        self.page.route_open
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn pick(&mut self, tool: Option<Tool>) {
        self.finish_route();
        self.tool = tool;
    }

    fn remember(&mut self) {
        self.redo.clear();
        if self.undo.len() == HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(self.page.clone());
    }

    /// Adds a freehand stroke drawn on `chart`. Dropped when another chart
    /// finished loading while the stroke was being drawn.
    pub fn add(&mut self, chart: &str, stroke: Stroke) {
        self.touch();
        if chart != self.chart || stroke.points.is_empty() {
            return;
        }
        self.finish_route();
        self.remember();
        self.page.strokes.push(stroke);
    }

    /// Starts a route or extends the open one. A click on the last point
    /// (that is, a double-click) finishes it.
    pub fn route_point(&mut self, at: Pt, radius: f32, aspect: f32) {
        self.touch();
        if self.page.route_open {
            let last = self.page.strokes.last().and_then(|s| s.points.last());
            if last.is_some_and(|&p| distance(p, at, aspect) <= radius) {
                self.finish_route();
                return;
            }
        }
        self.remember();
        if self.page.route_open {
            if let Some(route) = self.page.strokes.last_mut() {
                route.points.push(at);
            }
        } else {
            self.page.strokes.push(Stroke {
                kind: Kind::Route,
                ink: self.ink,
                width: 0.0,
                points: vec![at],
            });
            self.page.route_open = true;
        }
    }

    pub fn finish_route(&mut self) {
        self.touch();
        if !std::mem::take(&mut self.page.route_open) {
            return;
        }
        // A single click is not a route.
        if self.page.strokes.last().is_some_and(|s| s.points.len() < 2) {
            self.page.strokes.pop();
            self.undo.pop();
        }
    }

    /// Removes the topmost stroke under `at`.
    pub fn erase(&mut self, at: Pt, radius: f32, aspect: f32) -> bool {
        self.touch();
        // Undo can reopen a route while the eraser is picked.
        self.finish_route();
        let hit = self
            .page
            .strokes
            .iter()
            .rposition(|s| s.touches(at, radius, aspect));
        if let Some(i) = hit {
            self.remember();
            self.page.strokes.remove(i);
        }
        hit.is_some()
    }

    pub fn clear(&mut self) {
        self.touch();
        self.finish_route();
        if !self.page.strokes.is_empty() {
            self.remember();
            self.page = Page::default();
        }
    }

    pub fn undo(&mut self) {
        self.touch();
        if let Some(page) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.page, page));
        }
    }

    pub fn redo(&mut self) {
        self.touch();
        if let Some(page) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.page, page));
        }
    }
}

fn path() -> PathBuf {
    crate::config::config_path().with_file_name("chart_drawings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Book {
        let mut book = Book::with(BTreeMap::new());
        book.open("a");
        book
    }

    fn pen(points: &[Pt]) -> Stroke {
        Stroke {
            kind: Kind::Pen,
            ink: Ink::Red,
            width: 0.0,
            points: points.to_vec(),
        }
    }

    #[test]
    fn route_grows_by_click_and_ends_on_double_click() {
        let mut b = book();
        for p in [(0.1, 0.1), (0.5, 0.1), (0.5, 0.5), (0.5, 0.501)] {
            b.route_point(p, 0.01, 1.0);
        }
        assert!(!b.route_open());
        assert_eq!(b.strokes()[0].points.len(), 3);
        b.route_point((0.9, 0.9), 0.01, 1.0);
        assert_eq!(b.strokes().len(), 2);
        // The lone click is dropped along with its undo step.
        b.finish_route();
        assert_eq!(b.strokes().len(), 1);
        b.undo();
        assert_eq!(b.strokes()[0].points.len(), 2);
        assert!(b.route_open());
    }

    #[test]
    fn undo_and_redo_cover_erase_and_clear() {
        let mut b = book();
        b.add("a", pen(&[(0.0, 0.0), (1.0, 0.0)]));
        b.add("a", pen(&[(0.0, 1.0), (1.0, 1.0)]));
        assert!(!b.erase((0.5, 0.5), 0.01, 1.0));
        // Mid-segment, far from either end point.
        assert!(b.erase((0.5, 0.005), 0.01, 1.0));
        assert_eq!(b.strokes().len(), 1);
        b.clear();
        assert!(b.strokes().is_empty());
        b.undo();
        b.undo();
        assert_eq!(b.strokes().len(), 2);
        b.redo();
        assert_eq!(b.strokes().len(), 1);
    }

    #[test]
    fn erasing_a_reopened_route_leaves_others_closed() {
        let mut b = book();
        b.add("a", pen(&[(0.0, 0.9), (1.0, 0.9)]));
        for x in [0.1, 0.5, 0.9] {
            b.route_point((x, 0.1), 0.01, 1.0);
        }
        b.pick(Some(Tool::Eraser));
        b.undo();
        assert!(b.route_open());
        assert!(b.erase((0.3, 0.1), 0.01, 1.0));
        assert!(!b.route_open());
        assert_eq!(b.strokes().len(), 1);
    }

    #[test]
    fn hit_test_respects_aspect() {
        let s = pen(&[(0.5, 0.0), (0.5, 1.0)]);
        assert!(s.touches((0.51, 0.5), 0.015, 1.0));
        assert!(!s.touches((0.51, 0.5), 0.015, 2.0));
    }

    #[test]
    fn strokes_stay_with_their_chart() {
        let mut b = book();
        b.add("b", pen(&[(0.0, 0.0)]));
        assert!(b.strokes().is_empty());
        b.saved.insert("b".into(), vec![pen(&[(0.2, 0.2)])]);
        b.open("b");
        assert_eq!(b.strokes().len(), 1);
        assert!(!b.can_undo());
    }

    #[test]
    fn drawings_round_trip_through_json() {
        let stroke = pen(&[(0.25, 0.75)]);
        let json = serde_json::to_string(&stroke).unwrap();
        assert_eq!(serde_json::from_str::<Stroke>(&json).unwrap(), stroke);
    }
}
