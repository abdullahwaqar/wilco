//! The airport layer of the Map tab: X-Plane's own ground layouts (see
//! `airport_layout`) for the airports in view once the map is zoomed in far
//! enough, with taxiway, runway and gate names as labels.
//!
//! What is in view is worked out on a timer from where two known points sit
//! in the view, so nothing here needs a hook into the map's panning.

use std::collections::HashMap;
use std::sync::Arc;

use iced::widget::image::Handle;
use iced::{Color, Task};
use map_iced::annotation_system::waypoint_system::{Bytes, WaypointKey, WaypointSymbol};
use map_iced::gui_system::image_overlay::ImageOverlay;
use map_iced::gui_system::map_widget_system::MapWidgetSystem;
use map_iced::gui_system::LatitudeLongitude;

use crate::airport_layout::{self, Index, Layout};
use crate::live_map::{MapStyle, Msg};

/// Layouts are drawn while the view is narrower than this...
const SHOW_BELOW_M: f64 = 80_000.0;
/// ...runway names below this, taxiway names below this, gate names below this.
const RUNWAY_LABELS_BELOW_M: f64 = 40_000.0;
const TAXIWAY_LABELS_BELOW_M: f64 = 10_000.0;
const GATE_LABELS_BELOW_M: f64 = 3_000.0;
/// At most this many airports at once, closest to the middle of the view.
const MAX_SHOWN: usize = 6;
/// Parsed layouts kept around for when the view comes back.
const MAX_CACHED: usize = 16;
/// The map's width in screen pixels is not known here; a typical one does
/// to pick the detail to draw at. Off by a factor of two only makes lines
/// a little thicker or thinner.
const ASSUMED_VIEW_PX: f64 = 1400.0;

const OPACITY: f32 = 0.95;
/// How often the view is checked for airports.
pub const TICK: std::time::Duration = std::time::Duration::from_millis(700);

/// What the view shows, as worked out from the map.
#[derive(Debug, Clone, Copy)]
pub struct View {
    /// Share of the view's width per degree of longitude, and the share at 0°.
    x: (f64, f64),
    /// Share of the view's height per Mercator unit, and the share at 0.
    y: (f64, f64),
    width_m: f64,
}

impl View {
    /// Where `(lat, lon)` sits in the view, 0..1 across both ways.
    fn share(&self, lat: f64, lon: f64) -> (f64, f64) {
        (self.x.1 + self.x.0 * lon, self.y.1 + self.y.0 * merc_y(lat))
    }
}

fn merc_y(lat: f64) -> f64 {
    let lat = lat.clamp(-85.0, 85.0);
    (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0)
        .tan()
        .ln()
}

fn inverse_merc_y(y: f64) -> f64 {
    (2.0 * y.exp().atan() - std::f64::consts::FRAC_PI_2).to_degrees()
}

/// The view of `widget`, `None` until it is laid out.
pub fn view_of(map: &MapWidgetSystem, widget: u32) -> Option<View> {
    // Shares are linear in longitude and in Mercator y; two points fix both.
    let (lat1, lon1, lat2, lon2) = (0.0, 0.0, 10.0, 10.0);
    let a = map.view_share(widget, LatitudeLongitude::new(lat1, lon1))?;
    let b = map.view_share(widget, LatitudeLongitude::new(lat2, lon2))?;
    let kx = (b.0 - a.0) / (lon2 - lon1);
    let ky = (b.1 - a.1) / (merc_y(lat2) - merc_y(lat1));
    if !kx.is_finite() || !ky.is_finite() || kx.abs() < 1e-12 || ky.abs() < 1e-12 {
        return None;
    }
    let x = (kx, a.0 - kx * lon1);
    let y = (ky, a.1 - ky * merc_y(lat1));
    let lat = inverse_merc_y((0.5 - y.1) / y.0);
    let width_m = (1.0 / kx).abs() * 111_320.0 * lat.to_radians().cos();
    Some(View { x, y, width_m })
}

/// A drawn layout ready for the map.
#[derive(Debug, Clone)]
pub struct Drawn {
    handle: Handle,
    north_west: (f64, f64),
    south_east: (f64, f64),
}

struct Shown {
    ident: String,
    layout: Arc<Layout>,
    /// What is on the map now, and for which level and style.
    drawn: Option<(i32, bool, Drawn)>,
    /// What is being drawn.
    drawing: Option<(i32, bool)>,
    labels: Vec<WaypointKey>,
    /// Which label groups are on: runways, taxiways, gates.
    tiers: (bool, bool, bool),
}

pub struct Layer {
    pub on: bool,
    root: String,
    index: Option<Arc<Index>>,
    pub loading: bool,
    pub error: Option<String>,
    layouts: HashMap<String, Arc<Layout>>,
    /// Most recently wanted last.
    recent: Vec<String>,
    reading: Vec<String>,
    shown: Vec<Shown>,
    blank: Option<Bytes>,
}

impl Layer {
    pub fn new(on: bool) -> Self {
        Self {
            on,
            root: String::new(),
            index: None,
            loading: false,
            error: None,
            layouts: HashMap::new(),
            recent: Vec::new(),
            reading: Vec::new(),
            shown: Vec::new(),
            blank: None,
        }
    }

    /// Idents of the airports drawn now.
    pub fn shown(&self) -> impl Iterator<Item = &str> {
        self.shown
            .iter()
            .filter(|s| s.drawn.is_some())
            .map(|s| s.ident.as_str())
    }

    /// The X-Plane folder changed: everything read from the old one goes.
    pub fn set_root(&mut self, map: Option<&mut MapWidgetSystem>, root: &str) {
        if root.trim() == self.root {
            return;
        }
        self.root = root.trim().to_string();
        self.index = None;
        self.error = None;
        self.layouts.clear();
        self.recent.clear();
        self.clear(map);
    }

    /// Takes every layout off the map.
    pub fn clear(&mut self, map: Option<&mut MapWidgetSystem>) {
        if let Some(map) = map {
            let waypoints = map.waypoints_mut();
            for shown in &mut self.shown {
                for key in shown.labels.drain(..) {
                    let _ = waypoints.delete_waypoint(key);
                }
            }
        }
        self.shown.clear();
    }

    /// The map was rebuilt: its labels went with it, and bitmaps were drawn
    /// for the old style.
    pub fn forget_keys(&mut self) {
        for shown in &mut self.shown {
            shown.labels.clear();
            shown.tiers = (false, false, false);
        }
    }

    /// Starts reading the index if it is wanted and not there yet.
    pub fn ensure_index(&mut self) -> Task<Msg> {
        if !self.on || self.index.is_some() || self.loading || self.error.is_some() {
            return Task::none();
        }
        if self.root.is_empty() {
            self.error = Some("Set the X-Plane folder in Settings to see airport layouts.".into());
            return Task::none();
        }
        self.loading = true;
        let root = crate::paths::expand(&self.root);
        let cache = crate::lookup::cache_dir()
            .parent()
            .map(|p| p.join("airports"))
            .unwrap_or_else(|| crate::lookup::cache_dir().join("airports"));
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || airport_layout::load_index(&root, &cache))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
                    .map(Arc::new)
            },
            Msg::AirportIndex,
        )
    }

    pub fn index_loaded(&mut self, result: Result<Arc<Index>, String>) {
        self.loading = false;
        match result {
            Ok(index) => {
                self.error = None;
                self.index = Some(index);
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn layout_loaded(&mut self, ident: String, result: Result<Arc<Layout>, String>) {
        self.reading.retain(|r| *r != ident);
        match result {
            Ok(layout) => {
                self.layouts.insert(ident.clone(), layout);
                self.touch(&ident);
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn drawn(&mut self, ident: &str, level: i32, dark: bool, drawn: Option<Drawn>) {
        let Some(shown) = self.shown.iter_mut().find(|s| s.ident == ident) else {
            return;
        };
        if shown.drawing == Some((level, dark)) {
            shown.drawing = None;
        }
        if let Some(drawn) = drawn {
            shown.drawn = Some((level, dark, drawn));
        }
    }

    fn touch(&mut self, ident: &str) {
        self.recent.retain(|r| r != ident);
        self.recent.push(ident.to_string());
        while self.recent.len() > MAX_CACHED {
            let old = self.recent.remove(0);
            self.layouts.remove(&old);
        }
    }

    /// The image overlays for the drawn layouts, to go under any charts.
    pub fn overlays(&self) -> Vec<ImageOverlay> {
        let at = |(lat, lon): (f64, f64)| LatitudeLongitude::new(lat, lon);
        self.shown
            .iter()
            .filter_map(|s| {
                let (_, _, d) = s.drawn.as_ref()?;
                Some(ImageOverlay {
                    handle: d.handle.clone(),
                    north_west: at(d.north_west),
                    south_east: at(d.south_east),
                    opacity: OPACITY,
                })
            })
            .collect()
    }

    /// Brings the layer in line with the view: picks the airports to show,
    /// starts reading and drawing what is missing and sets the labels for
    /// the zoom. Returns whether the overlays changed, and the work started.
    pub fn sync(
        &mut self,
        map: &mut MapWidgetSystem,
        widget: u32,
        style: MapStyle,
    ) -> (bool, Task<Msg>) {
        let view = if self.on { view_of(map, widget) } else { None };
        let wanted = match (&self.index, view) {
            (Some(index), Some(view)) if view.width_m < SHOW_BELOW_M => pick(index, &view),
            _ => Vec::new(),
        };

        // Drop what is no longer wanted.
        let before = self.shown.len();
        let mut changed = false;
        {
            let waypoints = map.waypoints_mut();
            self.shown.retain_mut(|s| {
                let keep = wanted.contains(&s.ident);
                if !keep {
                    for key in s.labels.drain(..) {
                        let _ = waypoints.delete_waypoint(key);
                    }
                }
                keep
            });
        }
        changed |= self.shown.len() != before;

        let mut tasks = Vec::new();
        let Some(view) = view else {
            return (changed, Task::none());
        };
        let index = self.index.clone();
        for ident in &wanted {
            if self.shown.iter().any(|s| s.ident == *ident) {
                continue;
            }
            match self.layouts.get(ident).cloned() {
                Some(layout) => {
                    self.shown.push(Shown {
                        ident: ident.clone(),
                        layout,
                        drawn: None,
                        drawing: None,
                        labels: Vec::new(),
                        tiers: (false, false, false),
                    });
                    self.touch(ident);
                }
                None if !self.reading.contains(ident) => {
                    let Some(index) = index.clone() else { continue };
                    let Some(entry) = index.airports.iter().find(|e| e.ident == *ident).cloned()
                    else {
                        continue;
                    };
                    self.reading.push(ident.clone());
                    let id = ident.clone();
                    tasks.push(Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || index.layout(&entry))
                                .await
                                .map_err(|e| e.to_string())
                                .and_then(|r| r)
                                .map(Arc::new)
                        },
                        move |result| Msg::AirportLoaded(id.clone(), result),
                    ));
                }
                None => {}
            }
        }

        let dark = style.is_dark();
        let screen_mpp = view.width_m / ASSUMED_VIEW_PX;
        let blank = self
            .blank
            .get_or_insert_with(|| Bytes::from(crate::radar_symbols::blank_png()))
            .clone();
        for shown in &mut self.shown {
            let level = shown.layout.level_for(screen_mpp);
            let current = shown.drawn.as_ref().map(|(l, d, _)| (*l, *d));
            if current != Some((level, dark)) && shown.drawing != Some((level, dark)) {
                shown.drawing = Some((level, dark));
                let layout = shown.layout.clone();
                let id = shown.ident.clone();
                tasks.push(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            airport_layout::render(&layout, level, dark)
                        })
                        .await
                        .ok()
                        .flatten()
                    },
                    move |raster| {
                        Msg::AirportDrawn(
                            id.clone(),
                            level,
                            dark,
                            raster.map(|r| Drawn {
                                handle: Handle::from_rgba(r.width, r.height, r.rgba),
                                north_west: r.north_west,
                                south_east: r.south_east,
                            }),
                        )
                    },
                ));
            }
            let tiers = (
                view.width_m < RUNWAY_LABELS_BELOW_M,
                view.width_m < TAXIWAY_LABELS_BELOW_M,
                view.width_m < GATE_LABELS_BELOW_M,
            );
            if tiers != shown.tiers {
                place_labels(map, shown, tiers, style, &blank);
            }
        }
        (changed, Task::batch(tasks))
    }
}

/// The airports to show: their reference point in or near the view,
/// closest to its middle first.
fn pick(index: &Index, view: &View) -> Vec<String> {
    let mut hits: Vec<(f64, &str)> = index
        .airports
        .iter()
        .filter_map(|e| {
            let (x, y) = view.share(e.lat, e.lon);
            let near = (-0.3..=1.3).contains(&x) && (-0.3..=1.3).contains(&y);
            near.then(|| ((x - 0.5).powi(2) + (y - 0.5).powi(2), e.ident.as_str()))
        })
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter()
        .take(MAX_SHOWN)
        .map(|(_, ident)| ident.to_string())
        .collect()
}

fn place_labels(
    map: &mut MapWidgetSystem,
    shown: &mut Shown,
    tiers: (bool, bool, bool),
    style: MapStyle,
    blank: &Bytes,
) {
    let waypoints = map.waypoints_mut();
    for key in shown.labels.drain(..) {
        let _ = waypoints.delete_waypoint(key);
    }
    shown.tiers = tiers;
    let dark = style.is_dark();
    let runway = if dark {
        Color::WHITE
    } else {
        iced::color!(0x1b, 0x26, 0x33)
    };
    let taxiway = if dark {
        iced::color!(0xf0, 0xc2, 0x3a)
    } else {
        iced::color!(0x7a, 0x52, 0x00)
    };
    let gate = if dark {
        iced::color!(0x8f, 0xb8, 0xe8)
    } else {
        iced::color!(0x2a, 0x5d, 0x9e)
    };
    let layout = &shown.layout;
    let mut add = |text: &str, lat: f64, lon: f64, colour: Color, description: String| {
        let key = waypoints.add_way_point(
            WaypointSymbol::image(blank.clone()),
            LatitudeLongitude::new(lat, lon),
            Some(description),
        );
        let _ = waypoints.set_label(key, Some(style.label(text, colour)));
        shown.labels.push(key);
    };
    // Labels placed earlier win where they would overlap.
    if tiers.0 {
        for r in &layout.runways {
            for (name, lat, lon) in &r.ends {
                if !name.is_empty() {
                    add(
                        name,
                        *lat,
                        *lon,
                        runway,
                        format!("{} runway {name}", layout.ident),
                    );
                }
            }
        }
    }
    if tiers.1 {
        for t in &layout.taxiways {
            add(
                &t.text,
                t.lat,
                t.lon,
                taxiway,
                format!("Taxiway {}", t.text),
            );
        }
    }
    if tiers.2 {
        for g in &layout.gates {
            add(
                &g.text,
                g.lat,
                g.lon,
                gate,
                format!("{} stand {}", layout.ident, g.text),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mercator_round_trips() {
        for lat in [-60.0, -12.5, 0.0, 33.3, 51.4775] {
            assert!((inverse_merc_y(merc_y(lat)) - lat).abs() < 1e-9);
        }
    }
}
