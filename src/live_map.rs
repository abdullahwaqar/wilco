//! State for the Map tab: a slippy map (via `map_iced`) with the X-Plane
//! aircraft, the track it has flown, the SimBrief route with its fixes, and
//! radio navaids around both, and live VATSIM traffic and ATC (see
//! `traffic`).
//!
//! The map system is booted the first time the tab is opened, so people who
//! never look at it never touch a tile server or the tile cache. Fixes and
//! the route are kept here regardless and pushed into the map once it exists.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use iced::{Color, Task};
use map_iced::annotation_system::annotation_support::{AnnotationKey, MercatorRectangle};
use map_iced::annotation_system::path_system::PathKey;
use map_iced::annotation_system::waypoint_system::{
    Bytes, WaypointKey, WaypointLabel, WaypointSymbol,
};
use map_iced::gui_system::image_overlay::ImageOverlay;
use map_iced::gui_system::map_widget_system::{
    FocusTarget, MapEvent, MapWidgetMessage, MapWidgetSystem,
};
use map_iced::gui_system::tile_cache_construction::{
    CachingDirectory, TileCacheConfig, TileSource,
};
use map_iced::gui_system::LatitudeLongitude;

use crate::airport_layout::{Index, Layout};
use crate::airport_map::{self, Drawn};
use crate::chart_overlay::{self, Corners};
use crate::lookup;
use crate::navaids::{self, Navaid};
use crate::style;
use crate::traffic::{self, Layer};
use crate::vatsim::{self, Traffic};
use crate::vatspy::{self, Spy};
use crate::xplane::Fix;

/// Tile servers ask for a user agent that names the application and a way to
/// reach its maintainers; the repository page serves as the contact.
const USER_AGENT: &str = concat!(
    "wilco/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/abdullahwaqar/wilco)"
);
/// Tile cache on disk per map style, in bytes.
const CACHE_BYTES: u64 = 512 * 1024 * 1024;

/// Spacing of track points. Tighter on the ground so taxi turns stay
/// readable, looser in the air where a long flight would otherwise pile up
/// tens of thousands of points.
const TRACK_SPACING_GROUND_M: f64 = 15.0;
const TRACK_SPACING_AIR_M: f64 = 300.0;
const TRACK_POINTS: usize = 20_000;

/// The aircraft symbol is pre-rotated in steps of this many degrees.
const HEADING_STEP: f64 = 5.0;

/// Radius shown around the aircraft when centring on it.
const AROUND_AIRCRAFT_M: f64 = 15_000.0;
/// ...or on the ground, close enough to read the taxiways.
const AROUND_AIRCRAFT_GROUND_M: f64 = 1_200.0;

/// Radius to show around the aircraft when centring on it.
fn around_aircraft(fix: Fix) -> f64 {
    if fix.on_ground {
        AROUND_AIRCRAFT_GROUND_M
    } else {
        AROUND_AIRCRAFT_M
    }
}

/// While following, the view stays put until the aircraft comes within this
/// share of the view's width or height of an edge...
const FOLLOW_EDGE: f64 = 0.15;
/// ...then moves so the aircraft sits this share of the view behind the
/// centre, with the room ahead of it.
const FOLLOW_LEAD: f64 = 0.25;
/// A re-centring under way is left alone this long before another may start.
const FOLLOW_SETTLE: Duration = Duration::from_millis(1500);

/// Navaids are shown within this many NM of the route...
const NAVAID_CORRIDOR_NM: f64 = 40.0;
/// ...and of the aircraft,
const NAVAID_AROUND_NM: f64 = 80.0;
/// re-picked once the aircraft has moved this far from the last pick.
const NAVAID_REPICK_NM: f64 = 20.0;
/// Upper bound, so a transatlantic corridor can't flood the map.
const NAVAID_MAX: usize = 1500;

pub const ROUTE_COLOUR: Color = style::CYAN;
pub const TRACK_COLOUR: Color = style::OWNSHIP;
const VOR_COLOUR: Color = iced::color!(0x2f, 0x7d, 0xd8);
const NDB_COLOUR: Color = iced::color!(0x9b, 0x59, 0xb6);
const HALO: Color = Color::WHITE;

/// Most charts kept on the map at once; adding one more drops the oldest.
/// Each costs two full-size RGBA copies (raw and prepared).
const MAX_CHARTS: usize = 4;
/// Starting opacity of chart overlays.
const CHART_OPACITY: f32 = 0.85;

/// A ChartFox chart laid on the map.
struct ChartOnMap {
    id: String,
    name: String,
    corners: Corners,
    width: u32,
    height: u32,
    /// As rendered for the Charts tab.
    raw: Handle,
    /// Prepared for the map, and whether for a dark style.
    shown: Option<(bool, PreparedChart)>,
}

/// A chart made see-through and turned north-up, with where it lies.
#[derive(Debug, Clone)]
pub struct PreparedChart {
    handle: Handle,
    north_west: (f64, f64),
    south_east: (f64, f64),
}

/// Map styles from tile sources that need no API key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapStyle {
    Standard,
    /// Default: matches the app's dark UI and keeps the overlays in front.
    #[default]
    Dark,
    Light,
    Topographic,
}

impl MapStyle {
    pub const ALL: [MapStyle; 4] = [
        MapStyle::Standard,
        MapStyle::Dark,
        MapStyle::Light,
        MapStyle::Topographic,
    ];

    /// Stable name for the config file.
    pub fn key(self) -> &'static str {
        match self {
            MapStyle::Standard => "osm",
            MapStyle::Dark => "osm-dark",
            MapStyle::Light => "osm-light",
            MapStyle::Topographic => "opentopomap",
        }
    }

    /// Dark basemaps want light labels with a dark outline.
    pub fn is_dark(self) -> bool {
        self == MapStyle::Dark
    }

    /// An always-visible label in `colour`, outlined to read on this style.
    pub(crate) fn label(self, text: &str, colour: Color) -> WaypointLabel {
        let halo = if self.is_dark() {
            Color::from_rgba(0.0, 0.0, 0.0, 0.75)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.9)
        };
        WaypointLabel {
            text: text.to_string(),
            color: colour,
            halo,
        }
    }

    /// Text colour for fix names: near-white on dark maps, ink on light ones.
    fn ink(self) -> Color {
        if self.is_dark() {
            style::TEXT
        } else {
            iced::color!(0x1b, 0x26, 0x33)
        }
    }

    pub fn from_key(key: &str) -> Self {
        match key {
            // The CARTO styles these replace; they now need an API key.
            "carto-dark" => MapStyle::Dark,
            "carto-light" => MapStyle::Light,
            "carto-voyager" => MapStyle::Standard,
            _ => Self::ALL
                .into_iter()
                .find(|s| s.key() == key)
                .unwrap_or_default(),
        }
    }

    fn config(self) -> TileCacheConfig {
        let osm = || TileSource::OpenStreetMap {
            user_agent: USER_AGENT.to_string(),
        };
        let (source, folder) = match self {
            // Recoloured as they are decoded, so all three share OSM's tiles.
            MapStyle::Standard | MapStyle::Dark | MapStyle::Light => (osm(), "osm"),
            MapStyle::Topographic => (
                TileSource::FullyConstructed {
                    start_url: "https://tile.opentopomap.org/".to_string(),
                    end_url: String::new(),
                    user_agent: USER_AGENT.to_string(),
                    copyright_text: "© OpenStreetMap contributors, SRTM · © OpenTopoMap (CC-BY-SA)"
                        .to_string(),
                },
                "opentopomap",
            ),
        };
        let dir = ["wilco", "tiles", folder].iter().collect();
        let config =
            TileCacheConfig::new(source, CachingDirectory::CacheDirectory(dir), CACHE_BYTES);
        match self {
            MapStyle::Dark => config.with_pixel_filter(crate::tile_style::dark),
            MapStyle::Light => config.with_pixel_filter(crate::tile_style::light),
            _ => config,
        }
    }
}

/// Deletes the tile folders of the retired CARTO styles: since CARTO wants
/// an API key, all they hold is its "API KEY REQUIRED" placeholder.
fn forget_carto_tiles() {
    let Some(cache) = dirs::cache_dir() else {
        return;
    };
    for style in ["carto-dark", "carto-light", "carto-voyager"] {
        let _ = std::fs::remove_dir_all(cache.join("wilco").join("tiles").join(style));
    }
}

impl fmt::Display for MapStyle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MapStyle::Standard => "Standard (OSM)",
            MapStyle::Dark => "Dark",
            MapStyle::Light => "Light",
            MapStyle::Topographic => "Topographic",
        })
    }
}

/// One point of the SimBrief route.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutePoint {
    pub ident: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Tagged with the map generation it came from: after a style change the
    /// old tile stream can still deliver, and those tiles must not land in
    /// the new map. Boxed: tile results are large.
    Map(u64, Box<MapWidgetMessage>),
    Follow(bool),
    CenterAircraft,
    ShowRoute,
    ClearTrack,
    Style(MapStyle),
    ShowFixes(bool),
    ShowNavaids(bool),
    NavaidsLoaded(Result<Arc<Vec<Navaid>>, String>),
    /// A chart's pixels prepared for a light (`dark: false`) or dark map.
    ChartPrepared {
        id: String,
        dark: bool,
        chart: PreparedChart,
    },
    RemoveChart(String),
    FocusChart(String),
    ChartOpacity(f32),
    ShowVatsim(bool),
    /// Time for a fresh VATSIM feed.
    VatsimRefresh,
    VatsimLoaded(Result<Arc<Traffic>, String>),
    /// FIR, UIR and approach boundaries for the VATSIM layer.
    SpyLoaded(Result<Arc<Spy>, String>),
    /// Colour VATSIM aircraft by flight phase.
    PhaseColours(bool),
    /// Move the VATSIM aircraft on to where they should be by now.
    VatsimTick,
    /// Open the info panel on something (from a list in the panel).
    Select(traffic::Selection),
    CloseInfo,
    /// Fly the map to what the info panel shows.
    FocusSelection,
    ShowAirports(bool),
    AirportIndex(Result<Arc<Index>, String>),
    AirportLoaded(String, Result<Arc<Layout>, String>),
    /// An airport layout drawn at a detail level for a dark or light map.
    AirportDrawn(String, i32, bool, Option<Drawn>),
    /// Time to check which airports are in view.
    AirportTick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SymbolId {
    Aircraft(u16),
    RouteFix,
    Vor,
    Dme,
    Ndb,
}

pub struct State {
    map: Option<MapWidgetSystem>,
    widget: u32,
    generation: u64,
    pub style: MapStyle,
    pub error: Option<String>,
    symbols: HashMap<SymbolId, Bytes>,

    pub follow: bool,
    /// When the view last moved to keep up with the aircraft.
    recentred: Option<Instant>,
    pub fix: Option<Fix>,
    aircraft: Option<WaypointKey>,
    heading_bucket: Option<u16>,

    track: Vec<LatitudeLongitude>,
    track_key: Option<PathKey>,

    route: Vec<RoutePoint>,
    pub route_label: Option<String>,
    route_key: Option<PathKey>,
    /// Frame the route once, the first time the map shows with one loaded.
    route_framed: bool,

    pub show_fixes: bool,
    fix_keys: Vec<WaypointKey>,

    pub show_navaids: bool,
    navaids: Option<Arc<Vec<Navaid>>>,
    pub navaids_loading: bool,
    pub navaid_error: Option<String>,
    /// Index into `navaids` → its marker on the map.
    navaid_keys: HashMap<usize, WaypointKey>,
    /// Where the aircraft was at the last navaid pick.
    navaid_anchor: Option<(f64, f64)>,
    pub navaid_count: usize,

    charts: Vec<ChartOnMap>,
    pub chart_opacity: f32,

    pub traffic: Layer,
    pub airports: airport_map::Layer,
}

impl State {
    pub fn new(
        style: MapStyle,
        show_fixes: bool,
        show_navaids: bool,
        show_vatsim: bool,
        phase_colours: bool,
        show_airports: bool,
    ) -> Self {
        Self {
            map: None,
            widget: 0,
            generation: 0,
            style,
            error: None,
            symbols: HashMap::new(),
            follow: true,
            recentred: None,
            fix: None,
            aircraft: None,
            heading_bucket: None,
            track: Vec::new(),
            track_key: None,
            route: Vec::new(),
            route_label: None,
            route_key: None,
            route_framed: false,
            show_fixes,
            fix_keys: Vec::new(),
            show_navaids,
            navaids: None,
            navaids_loading: false,
            navaid_error: None,
            navaid_keys: HashMap::new(),
            navaid_anchor: None,
            navaid_count: 0,
            charts: Vec::new(),
            chart_opacity: CHART_OPACITY,
            traffic: Layer::new(show_vatsim, phase_colours),
            airports: airport_map::Layer::new(show_airports),
        }
    }

    /// The map system, its widget id and generation once booted.
    pub fn map(&self) -> Option<(&MapWidgetSystem, u32, u64)> {
        self.map.as_ref().map(|m| (m, self.widget, self.generation))
    }

    pub fn has_route(&self) -> bool {
        self.route.len() >= 2
    }

    pub fn has_track(&self) -> bool {
        !self.track.is_empty()
    }

    /// Called when the tab is shown. Boots the map on first use; the
    /// returned task feeds tile downloads back as messages.
    pub fn shown(&mut self) -> Task<Msg> {
        let vatsim = self.fetch_vatsim(false);
        if self.map.is_some() || self.error.is_some() {
            return vatsim;
        }
        Task::batch([
            self.boot(),
            self.ensure_navaids(),
            self.airports.ensure_index(),
            vatsim,
        ])
    }

    /// The X-Plane folder, where airport layouts are read from.
    pub fn set_xplane_root(&mut self, root: &str) -> Task<Msg> {
        self.airports.set_root(self.map.as_mut(), root);
        self.sync_overlays();
        if self.map.is_some() {
            self.airports.ensure_index()
        } else {
            Task::none()
        }
    }

    /// Whether the airport layer should check the view on a timer.
    pub fn wants_airports(&self) -> bool {
        self.airports.on && self.map.is_some()
    }

    fn sync_airports(&mut self) -> Task<Msg> {
        let Some(map) = self.map.as_mut() else {
            return Task::none();
        };
        let (changed, task) = self.airports.sync(map, self.widget, self.style);
        if changed {
            self.sync_overlays();
        }
        task
    }

    /// Whether the VATSIM feed should be polled right now.
    pub fn wants_vatsim(&self) -> bool {
        self.traffic.on && self.map.is_some()
    }

    /// The code lookup database arrived (or went away). Staffed airports and
    /// flight phases are worked out with it.
    pub fn set_airports(&mut self, db: Option<Arc<lookup::Db>>) {
        if self.traffic.set_airports(db) {
            self.sync_traffic();
        }
    }

    fn fetch_vatsim(&mut self, force: bool) -> Task<Msg> {
        let spy = if self.traffic.start_spy() {
            Task::perform(vatspy::load(), Msg::SpyLoaded)
        } else {
            Task::none()
        };
        let feed = if self.traffic.start_fetch(force) {
            Task::perform(vatsim::fetch(), Msg::VatsimLoaded)
        } else {
            Task::none()
        };
        Task::batch([spy, feed])
    }

    fn sync_traffic(&mut self) {
        let own = self.fix.map(|f| (f.lat, f.lon));
        if let Some(map) = self.map.as_mut() {
            self.traffic.sync(map, self.style, own);
        }
    }

    fn boot(&mut self) -> Task<Msg> {
        if self.generation == 0 {
            // Off the UI thread; best effort, the folders are tiny.
            std::thread::spawn(forget_carto_tiles);
        }
        match MapWidgetSystem::boot(self.style.config()) {
            Ok((mut map, task)) => {
                // Map labels are idents, callsigns and distances: the data face.
                map.set_font(style::NUMERIC);
                self.generation += 1;
                self.widget = map.request_new_widget();
                // Somewhere sensible until there is an aircraft or a route.
                map.jump_to(self.widget, FocusTarget::CompleteMap);
                self.map = Some(map);
                // Every key belonged to the previous map system.
                self.aircraft = None;
                self.heading_bucket = None;
                self.track_key = None;
                self.route_key = None;
                self.fix_keys.clear();
                self.navaid_keys.clear();
                self.navaid_anchor = None;
                self.traffic.forget_keys();
                self.airports.forget_keys();

                self.sync_route();
                self.sync_track();
                self.sync_fixes();
                self.sync_navaids(true);
                self.sync_overlays();
                self.sync_traffic();
                if let Some(fix) = self.fix {
                    self.place_aircraft(fix);
                }
                match self.fix {
                    Some(fix) => {
                        let at = LatitudeLongitude::new(fix.lat, fix.lon);
                        if let Some(map) = self.map.as_mut() {
                            map.jump_to(self.widget, FocusTarget::around(at, around_aircraft(fix)));
                        }
                    }
                    None => match self.charts.last().map(|c| c.id.clone()) {
                        // A chart sent to the map is what the user wants to see.
                        Some(id) => self.focus_chart(&id, false),
                        None => {
                            self.route_framed = false;
                            self.initial_focus();
                        }
                    },
                }
                let generation = self.generation;
                Task::batch([
                    task.map(move |m| Msg::Map(generation, Box::new(m))),
                    self.prepare_charts(),
                ])
            }
            Err(e) => {
                self.map = None;
                self.error = Some(format!("Map could not start: {e}"));
                Task::none()
            }
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Map(generation, message) => {
                if generation != self.generation {
                    return Task::none();
                }
                let Some(map) = self.map.as_mut() else {
                    return Task::none();
                };
                match map.process_message(*message) {
                    Some(MapEvent::Error(text)) => self.error = Some(text),
                    // Dragging the map means looking somewhere else.
                    Some(MapEvent::UserPanned { .. }) => self.follow = false,
                    Some(MapEvent::AnnotationSelected { key, .. })
                        if self.traffic.select_key(key) =>
                    {
                        self.sync_traffic();
                    }
                    _ => {}
                }
            }
            Msg::Follow(on) => {
                self.follow = on;
                if on {
                    self.focus_aircraft(false);
                }
            }
            Msg::CenterAircraft => self.focus_aircraft(true),
            Msg::ShowRoute => self.focus_route(),
            Msg::ClearTrack => {
                self.track.clear();
                self.sync_track();
            }
            Msg::Style(style) => {
                if style == self.style {
                    return Task::none();
                }
                self.style = style;
                self.error = None;
                if self.map.take().is_some() {
                    return self.boot();
                }
            }
            Msg::ShowFixes(on) => {
                self.show_fixes = on;
                self.sync_fixes();
            }
            Msg::ShowNavaids(on) => {
                self.show_navaids = on;
                self.sync_navaids(true);
                return self.ensure_navaids();
            }
            Msg::ChartPrepared {
                id,
                dark,
                chart: prepared,
            } => {
                if let Some(chart) = self.charts.iter_mut().find(|c| c.id == id) {
                    chart.shown = Some((dark, prepared));
                    self.sync_overlays();
                }
            }
            Msg::RemoveChart(id) => {
                self.charts.retain(|c| c.id != id);
                self.sync_overlays();
            }
            Msg::FocusChart(id) => {
                // Looking at a chart means not being dragged back to the aircraft.
                self.follow = false;
                self.focus_chart(&id, true);
            }
            Msg::ChartOpacity(opacity) => {
                self.chart_opacity = opacity.clamp(0.1, 1.0);
                self.sync_overlays();
            }
            Msg::ShowVatsim(on) => {
                self.traffic.on = on;
                self.traffic.error = None;
                if !on {
                    self.traffic.selection = None;
                }
                self.sync_traffic();
                return self.fetch_vatsim(false);
            }
            Msg::VatsimRefresh => return self.fetch_vatsim(true),
            Msg::VatsimLoaded(result) => {
                self.traffic.loaded(result);
                self.sync_traffic();
            }
            Msg::SpyLoaded(result) => {
                self.traffic.spy_loaded(result);
                self.sync_traffic();
            }
            Msg::PhaseColours(on) => {
                self.traffic.phase_colours = on;
                self.sync_traffic();
            }
            Msg::VatsimTick => {
                if let Some(map) = self.map.as_mut() {
                    self.traffic.tick(map);
                }
            }
            Msg::Select(selection) => {
                self.traffic.selection = Some(selection);
                self.sync_traffic();
                if matches!(self.traffic.selection, Some(traffic::Selection::Pilot(_))) {
                    return self.update(Msg::FocusSelection);
                }
            }
            Msg::CloseInfo => {
                self.traffic.selection = None;
                self.sync_traffic();
            }
            Msg::FocusSelection => {
                // Looking at someone else means not being dragged back to the aircraft.
                if let Some(target) = self.traffic.focus_target() {
                    self.follow = false;
                    if let Some(map) = self.map.as_mut() {
                        map.animate_to(self.widget, target);
                    }
                }
            }
            Msg::ShowAirports(on) => {
                self.airports.on = on;
                self.airports.error = None;
                let task = self.airports.ensure_index();
                return Task::batch([task, self.sync_airports()]);
            }
            Msg::AirportIndex(result) => {
                self.airports.index_loaded(result);
                return self.sync_airports();
            }
            Msg::AirportLoaded(ident, result) => {
                self.airports.layout_loaded(ident, result);
                return self.sync_airports();
            }
            Msg::AirportDrawn(ident, level, dark, drawn) => {
                // A bitmap for the style the map has left is no use.
                if dark == self.style.is_dark() {
                    self.airports.drawn(&ident, level, dark, drawn);
                    self.sync_overlays();
                }
            }
            Msg::AirportTick => return self.sync_airports(),
            Msg::NavaidsLoaded(result) => {
                self.navaids_loading = false;
                match result {
                    Ok(list) => {
                        self.navaid_error = None;
                        self.navaids = Some(list);
                        self.sync_navaids(true);
                    }
                    Err(e) => self.navaid_error = Some(e),
                }
            }
        }
        Task::none()
    }

    pub fn has_chart(&self, id: &str) -> bool {
        self.charts.iter().any(|c| c.id == id)
    }

    /// The charts on the map as (id, name, still preparing), oldest first.
    pub fn charts(&self) -> impl Iterator<Item = (&str, &str, bool)> {
        self.charts
            .iter()
            .map(|c| (c.id.as_str(), c.name.as_str(), c.shown.is_none()))
    }

    /// Puts a chart on the map, or takes it off if it is already there.
    pub fn toggle_chart(&mut self, source: chart_overlay::Source) -> Task<Msg> {
        if self.has_chart(&source.id) {
            return self.update(Msg::RemoveChart(source.id));
        }
        if self.charts.len() >= MAX_CHARTS {
            self.charts.remove(0);
        }
        let id = source.id.clone();
        self.charts.push(ChartOnMap {
            id: source.id,
            name: source.name,
            corners: source.corners,
            width: source.width,
            height: source.height,
            raw: source.handle,
            shown: None,
        });
        if self.fix.is_none() || !self.follow {
            self.focus_chart(&id, false);
        }
        self.sync_overlays();
        self.prepare_charts()
    }

    /// Prepares every chart not yet prepared for the current style.
    fn prepare_charts(&mut self) -> Task<Msg> {
        let dark = self.style.is_dark();
        let tasks = self
            .charts
            .iter()
            .filter(|c| c.shown.as_ref().is_none_or(|(d, _)| *d != dark))
            .filter_map(|c| {
                let pixels = chart_overlay::pixels(&c.raw)?.to_vec();
                let (id, width, height, corners) = (c.id.clone(), c.width, c.height, c.corners);
                Some(Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let rgba = chart_overlay::prepare(&pixels, dark);
                            chart_overlay::north_up(&rgba, width, height, &corners)
                        })
                        .await
                        .ok()
                    },
                    move |chart| match chart {
                        Some(n) => Msg::ChartPrepared {
                            id: id.clone(),
                            dark,
                            chart: PreparedChart {
                                handle: Handle::from_rgba(n.width, n.height, n.rgba),
                                north_west: n.north_west,
                                south_east: n.south_east,
                            },
                        },
                        None => Msg::RemoveChart(id.clone()),
                    },
                ))
            })
            .collect::<Vec<_>>();
        Task::batch(tasks)
    }

    /// Hands the prepared charts to the map. A chart still being prepared
    /// for a new style keeps showing its old version meanwhile.
    /// Airport layouts underneath, charts on top of them.
    fn sync_overlays(&mut self) {
        let Some(map) = self.map.as_mut() else {
            return;
        };
        let at = |(lat, lon): (f64, f64)| LatitudeLongitude::new(lat, lon);
        let mut overlays = self.airports.overlays();
        let charts = self.charts.iter().filter_map(|c| {
            let (_, chart) = c.shown.as_ref()?;
            Some(ImageOverlay {
                handle: chart.handle.clone(),
                north_west: at(chart.north_west),
                south_east: at(chart.south_east),
                opacity: self.chart_opacity,
            })
        });
        overlays.extend(charts);
        map.set_image_overlays(overlays);
    }

    fn focus_chart(&mut self, id: &str, animate: bool) {
        let Some(chart) = self.charts.iter().find(|c| c.id == id) else {
            return;
        };
        let c = chart.corners;
        let corners = [c.top_left, c.top_right, c.bottom_left, c.bottom_right()]
            .map(|(lat, lon)| LatitudeLongitude::new(lat, lon));
        let (Some(map), Some(target)) = (self.map.as_mut(), route_target(&corners)) else {
            return;
        };
        if animate {
            map.animate_to(self.widget, target);
        } else {
            map.jump_to(self.widget, target);
        }
    }

    /// Starts loading the navaid database if it is wanted and not there yet.
    fn ensure_navaids(&mut self) -> Task<Msg> {
        if !self.show_navaids || self.navaids.is_some() || self.navaids_loading {
            return Task::none();
        }
        self.navaids_loading = true;
        Task::perform(navaids::load(), Msg::NavaidsLoaded)
    }

    /// Debug builds only: a route from London to Amsterdam and an aircraft
    /// partway along it, with a short track behind it.
    #[cfg(debug_assertions)]
    pub fn demo(&mut self) {
        self.show_navaids = true;
        self.traffic.on = true;
        let point = |ident: &str, lat, lon| RoutePoint {
            ident: ident.to_string(),
            lat,
            lon,
        };
        let route = vec![
            point("EGLL", 51.4700, -0.4543),
            point("BPK", 51.7497, -0.1067),
            point("TOTRI", 51.7836, 0.2450),
            point("MATCH", 51.7797, 1.1636),
            point("REDFA", 51.9314, 2.6508),
            point("SUGOL", 52.5250, 3.9672),
            point("EHAM", 52.3086, 4.7639),
        ];
        self.set_route(Some(("EGLL → EHAM".to_string(), route)));
        for i in 0..=20 {
            let t = i as f64 / 20.0;
            self.on_fix(Fix {
                lat: 51.78 + 0.0 * t,
                lon: 0.25 + 0.9 * t,
                heading: 90.0,
                ground_speed: 310.0,
                on_ground: false,
            });
        }
        // WILCO_DEMO_AT="lat,lon" parks the aircraft there instead, e.g. on
        // an apron for airport layout work.
        let parked = std::env::var("WILCO_DEMO_AT").ok().and_then(|v| {
            let (lat, lon) = v.split_once(',')?;
            Some((lat.trim().parse().ok()?, lon.trim().parse().ok()?))
        });
        if let Some((lat, lon)) = parked {
            self.track.clear();
            self.on_fix(Fix {
                lat,
                lon,
                heading: 270.0,
                ground_speed: 0.0,
                on_ground: true,
            });
        }
    }

    /// A new position from X-Plane.
    pub fn on_fix(&mut self, fix: Fix) {
        let first = self.fix.is_none();
        self.fix = Some(fix);
        if self.push_track(fix) {
            self.sync_track();
        }
        self.place_aircraft(fix);
        if self.follow {
            if first {
                self.focus_aircraft(true);
            } else {
                self.keep_aircraft_in_view(fix);
            }
        }
        self.sync_navaids(false);
    }

    /// The X-Plane feed went off; the aircraft leaves the map, its track stays.
    pub fn feed_off(&mut self) {
        self.fix = None;
        self.heading_bucket = None;
        if let (Some(map), Some(key)) = (self.map.as_mut(), self.aircraft.take()) {
            let _ = map.waypoints_mut().delete_waypoint(key);
        }
        self.sync_navaids(true);
    }

    /// The SimBrief route: airport, navlog fixes, airport. `None` clears it.
    pub fn set_route(&mut self, route: Option<(String, Vec<RoutePoint>)>) {
        let (label, points) = route.unwrap_or_default();
        let changed = points != self.route;
        self.route = points;
        self.route_label = (!label.is_empty()).then_some(label);
        if changed {
            self.route_framed = false;
            self.sync_route();
            self.sync_fixes();
            self.sync_navaids(true);
            if self.fix.is_none() {
                self.initial_focus();
            }
        }
    }

    fn route_positions(&self) -> Vec<LatitudeLongitude> {
        self.route
            .iter()
            .map(|p| LatitudeLongitude::new(p.lat, p.lon))
            .collect()
    }

    fn initial_focus(&mut self) {
        if self.map.is_none() || self.route_framed || self.fix.is_some() {
            return;
        }
        if let Some(target) = route_target(&self.route_positions()) {
            self.route_framed = true;
            if let Some(map) = self.map.as_mut() {
                map.jump_to(self.widget, target);
            }
        }
    }

    fn focus_aircraft(&mut self, zoom: bool) {
        let (Some(map), Some(fix)) = (self.map.as_mut(), self.fix) else {
            return;
        };
        let at = LatitudeLongitude::new(fix.lat, fix.lon);
        if zoom {
            map.animate_to(self.widget, FocusTarget::around(at, around_aircraft(fix)));
        } else {
            // A bare position keeps whatever zoom the user picked.
            map.jump_to(self.widget, at);
        }
    }

    /// Following: leaves the view alone while the aircraft is well inside
    /// it, and moves it on once the aircraft nears an edge.
    fn keep_aircraft_in_view(&mut self, fix: Fix) {
        if self.recentred.is_some_and(|t| t.elapsed() < FOLLOW_SETTLE) {
            return;
        }
        let Some(map) = self.map.as_mut() else {
            return;
        };
        let at = LatitudeLongitude::new(fix.lat, fix.lon);
        let Some((x, y)) = map.view_share(self.widget, at) else {
            // Not laid out yet: nothing to measure against.
            map.jump_to(self.widget, at);
            return;
        };
        let inside = |share: f64| (FOLLOW_EDGE..=1.0 - FOLLOW_EDGE).contains(&share);
        if inside(x) && inside(y) {
            return;
        }
        let centre = lead_centre(map, self.widget, fix).unwrap_or(at);
        self.recentred = Some(Instant::now());
        map.animate_to(self.widget, centre);
    }

    fn focus_route(&mut self) {
        // Looking at the route means not being dragged back to the aircraft.
        self.follow = false;
        if let Some(target) = route_target(&self.route_positions()) {
            if let Some(map) = self.map.as_mut() {
                map.animate_to(self.widget, target);
            }
        }
    }

    fn symbol(&mut self, id: SymbolId) -> WaypointSymbol {
        let bytes = self
            .symbols
            .entry(id)
            .or_insert_with(|| Bytes::from(render_symbol(id)))
            .clone();
        WaypointSymbol::image(bytes)
    }

    fn place_aircraft(&mut self, fix: Fix) {
        if self.map.is_none() {
            return;
        }
        let at = LatitudeLongitude::new(fix.lat, fix.lon);
        let bucket = heading_bucket(fix.heading);
        let description = Some(format!(
            "GS {:.0} kt · HDG {:03.0}°{}",
            fix.ground_speed,
            fix.heading.rem_euclid(360.0),
            if fix.on_ground { " · on ground" } else { "" }
        ));
        let symbol =
            (self.heading_bucket != Some(bucket)).then(|| self.symbol(SymbolId::Aircraft(bucket)));
        let Some(map) = self.map.as_mut() else {
            return;
        };

        match (self.aircraft, symbol) {
            (Some(key), symbol) => {
                let waypoints = map.waypoints_mut();
                let _ = waypoints.update_waypoint_position(key, at);
                if let Some(symbol) = symbol {
                    let _ = waypoints.update_waypoint_symbol(key, symbol);
                }
                let _ = map.update_description(AnnotationKey::Waypoint(key), description);
            }
            (None, Some(symbol)) => {
                self.aircraft = Some(map.waypoints_mut().add_way_point(symbol, at, description));
            }
            // A new key always comes with a fresh bucket, so a symbol.
            (None, None) => {}
        }
        self.heading_bucket = Some(bucket);
    }

    /// Adds `fix` to the track if it moved far enough; true when it did.
    fn push_track(&mut self, fix: Fix) -> bool {
        let at = LatitudeLongitude::new(fix.lat, fix.lon);
        let spacing = if fix.on_ground {
            TRACK_SPACING_GROUND_M
        } else {
            TRACK_SPACING_AIR_M
        };
        let far_enough = self
            .track
            .last()
            .is_none_or(|last| last.get_distance_to(at) >= spacing);
        if !far_enough {
            return false;
        }
        self.track.push(at);
        if self.track.len() > TRACK_POINTS {
            let excess = self.track.len() - TRACK_POINTS;
            self.track.drain(..excess);
        }
        true
    }

    fn sync_track(&mut self) {
        sync_path(
            self.map.as_mut(),
            &mut self.track_key,
            &self.track,
            TRACK_COLOUR,
            Some("Flown track".to_string()),
        );
    }

    fn sync_route(&mut self) {
        let positions = self.route_positions();
        sync_path(
            self.map.as_mut(),
            &mut self.route_key,
            &positions,
            ROUTE_COLOUR,
            self.route_label.clone(),
        );
    }

    /// Markers on the route's fixes, when turned on.
    fn sync_fixes(&mut self) {
        if self.map.is_none() {
            return;
        }
        let symbol = self.symbol(SymbolId::RouteFix);
        let Some(map) = self.map.as_mut() else {
            return;
        };
        let waypoints = map.waypoints_mut();
        for key in self.fix_keys.drain(..) {
            let _ = waypoints.delete_waypoint(key);
        }
        if !self.show_fixes {
            return;
        }
        // The first and last points are the airports; the route line ends
        // there and the aircraft usually sits on one, so no marker.
        let inner = self.route.len().saturating_sub(1);
        for point in self.route.iter().take(inner).skip(1) {
            let at = LatitudeLongitude::new(point.lat, point.lon);
            let key = waypoints.add_way_point(symbol.clone(), at, Some(point.ident.clone()));
            let label = self.style.label(&point.ident, self.style.ink());
            let _ = waypoints.set_label(key, Some(label));
            self.fix_keys.push(key);
        }
    }

    /// Shows the navaids near the route and the aircraft. `force` re-picks
    /// even if the aircraft has not moved far since the last pick.
    fn sync_navaids(&mut self, force: bool) {
        if self.map.is_none() {
            return;
        }
        let here = self.fix.map(|f| (f.lat, f.lon));
        if !force {
            let moved = match (self.navaid_anchor, here) {
                (Some(a), Some(b)) => distance_nm(a, b) > NAVAID_REPICK_NM,
                (None, Some(_)) => true,
                _ => false,
            };
            if !moved {
                return;
            }
        }
        self.navaid_anchor = here;

        let wanted: HashSet<usize> = match (&self.navaids, self.show_navaids) {
            (Some(all), true) => {
                let route: Vec<(f64, f64)> = self.route.iter().map(|p| (p.lat, p.lon)).collect();
                pick_navaids(all, &route, here)
            }
            _ => HashSet::new(),
        };
        let current: HashSet<usize> = self.navaid_keys.keys().copied().collect();
        if wanted == current {
            return;
        }

        let fresh: Vec<usize> = wanted.difference(&current).copied().collect();
        let mut symbols = HashMap::new();
        for id in [SymbolId::Vor, SymbolId::Dme, SymbolId::Ndb] {
            symbols.insert(id, self.symbol(id));
        }
        let (Some(map), Some(all)) = (self.map.as_mut(), self.navaids.clone()) else {
            // Turned off with nothing loaded: just drop what is shown.
            if let Some(map) = self.map.as_mut() {
                let waypoints = map.waypoints_mut();
                for (_, key) in self.navaid_keys.drain() {
                    let _ = waypoints.delete_waypoint(key);
                }
            }
            self.navaid_count = 0;
            return;
        };
        let waypoints = map.waypoints_mut();
        self.navaid_keys.retain(|index, key| {
            let keep = wanted.contains(index);
            if !keep {
                let _ = waypoints.delete_waypoint(*key);
            }
            keep
        });
        for index in fresh {
            let aid = &all[index];
            let id = match aid.kind {
                k if k.is_ndb() => SymbolId::Ndb,
                navaids::Kind::Dme => SymbolId::Dme,
                _ => SymbolId::Vor,
            };
            let key = waypoints.add_way_point(
                symbols[&id].clone(),
                LatitudeLongitude::new(aid.lat, aid.lon),
                Some(aid.describe()),
            );
            let colour = if id == SymbolId::Ndb {
                NDB_COLOUR
            } else {
                VOR_COLOUR
            };
            let _ = waypoints.set_label(key, Some(self.style.label(&aid.ident, colour)));
            self.navaid_keys.insert(index, key);
        }
        self.navaid_count = self.navaid_keys.len();
    }
}

/// Navaids within the corridor around `route` and the circle around `here`,
/// closest-to-the-path first if there are more than `NAVAID_MAX`.
fn pick_navaids(all: &[Navaid], route: &[(f64, f64)], here: Option<(f64, f64)>) -> HashSet<usize> {
    let mut hits: Vec<(f64, usize)> = Vec::new();
    for (index, aid) in all.iter().enumerate() {
        let p = (aid.lat, aid.lon);
        let mut best = f64::INFINITY;
        if let Some(h) = here {
            let d = distance_nm(p, h);
            if d <= NAVAID_AROUND_NM {
                best = d;
            }
        }
        if route.len() >= 2 {
            for leg in route.windows(2) {
                let d = segment_distance_nm(p, leg[0], leg[1]);
                if d <= NAVAID_CORRIDOR_NM {
                    best = best.min(d);
                }
            }
        }
        if best.is_finite() {
            hits.push((best, index));
        }
    }
    if hits.len() > NAVAID_MAX {
        hits.select_nth_unstable_by(NAVAID_MAX, |a, b| a.0.total_cmp(&b.0));
        hits.truncate(NAVAID_MAX);
    }
    hits.into_iter().map(|(_, i)| i).collect()
}

/// Local flat-earth projection in NM around `origin`. Plenty for corridor
/// widths of tens of miles.
fn project(p: (f64, f64), origin: (f64, f64)) -> (f64, f64) {
    let mut dlon = p.1 - origin.1;
    if dlon > 180.0 {
        dlon -= 360.0;
    } else if dlon < -180.0 {
        dlon += 360.0;
    }
    (
        dlon * 60.0 * origin.0.to_radians().cos(),
        (p.0 - origin.0) * 60.0,
    )
}

fn distance_nm(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (x, y) = project(a, b);
    x.hypot(y)
}

fn segment_distance_nm(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (px, py) = project(p, a);
    let (bx, by) = project(b, a);
    let len2 = bx * bx + by * by;
    let t = if len2 == 0.0 {
        0.0
    } else {
        ((px * bx + py * by) / len2).clamp(0.0, 1.0)
    };
    (px - t * bx).hypot(py - t * by)
}

/// Creates, updates or removes the path behind `key` to match `points`.
fn sync_path(
    map: Option<&mut MapWidgetSystem>,
    key: &mut Option<PathKey>,
    points: &[LatitudeLongitude],
    colour: Color,
    description: Option<String>,
) {
    let Some(map) = map else {
        return;
    };
    let paths = map.paths_mut();
    if points.len() < 2 {
        if let Some(old) = key.take() {
            let _ = paths.delete_path(old);
        }
        return;
    }
    match *key {
        Some(existing) => {
            if paths.update_positions(existing, points.to_vec()).is_err() {
                *key = None;
            }
        }
        None => *key = paths.add_path(points.to_vec(), colour, description).ok(),
    }
}

/// The centre that puts the aircraft `FOLLOW_LEAD` of the view behind it,
/// measured from the current view. Over the span of one view Mercator is
/// close enough to linear for this.
fn lead_centre(map: &MapWidgetSystem, widget: u32, fix: Fix) -> Option<LatitudeLongitude> {
    let share = |lat: f64, lon: f64| map.view_share(widget, LatitudeLongitude::new(lat, lon));
    let (x0, y0) = share(fix.lat, fix.lon)?;
    // Shares per degree, from points a small step away.
    const STEP: f64 = 0.01;
    let per_lon = (share(fix.lat, fix.lon + STEP)?.0 - x0) / STEP;
    let per_lat = (share(fix.lat + STEP, fix.lon)?.1 - y0) / STEP;
    if per_lon == 0.0 || per_lat == 0.0 {
        return None;
    }
    // Screen y grows southwards; a heading of 0 means up.
    let heading = fix.heading.to_radians();
    let (dx, dy) = (FOLLOW_LEAD * heading.sin(), -FOLLOW_LEAD * heading.cos());
    let lat = (fix.lat + dy / per_lat).clamp(-85.0, 85.0);
    Some(LatitudeLongitude::new(lat, fix.lon + dx / per_lon))
}

fn route_target(route: &[LatitudeLongitude]) -> Option<FocusTarget> {
    if route.len() < 2 {
        return None;
    }
    let bounds = MercatorRectangle::create_from_position_array(route.iter().copied(), 0.0)?;
    Some(FocusTarget::Area {
        bounds,
        fill: MapWidgetSystem::DEFAULT_FOCUS_FILL,
    })
}

fn heading_bucket(heading: f64) -> u16 {
    let steps = (360.0 / HEADING_STEP) as u16;
    ((heading.rem_euclid(360.0) / HEADING_STEP).round() as u16) % steps
}

// --- Symbols ----------------------------------------------------------------

/// The same aircraft silhouette the chart viewer draws, in icon space
/// (24×24, nose up, centred on (12, 11)).
const AIRCRAFT: [(f64, f64); 18] = [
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

/// A regular polygon with `sides` corners on the unit circle, first corner
/// at `start` degrees clockwise from up.
fn regular(sides: usize, start: f64) -> Vec<(f64, f64)> {
    (0..sides)
        .map(|i| {
            let a = (start + 360.0 * i as f64 / sides as f64).to_radians();
            (a.sin(), -a.cos())
        })
        .collect()
}

fn render_symbol(id: SymbolId) -> Vec<u8> {
    match id {
        SymbolId::Aircraft(bucket) => aircraft_png(bucket as f64 * HEADING_STEP),
        // Symbols other than the aircraft stay small inside the 24 px slot,
        // so dense areas remain readable.
        // Light bodies with a coloured outline, the way charts draw them.
        SymbolId::RouteFix => polygon_png(&regular(3, 0.0), 0.17, HALO, ROUTE_COLOUR, 1.1),
        SymbolId::Vor => polygon_png(&regular(6, 30.0), 0.16, HALO, VOR_COLOUR, 1.1),
        SymbolId::Dme => polygon_png(&regular(4, 45.0), 0.15, HALO, VOR_COLOUR, 1.1),
        SymbolId::Ndb => polygon_png(&regular(24, 0.0), 0.13, HALO, NDB_COLOUR, 1.1),
    }
}

/// A PNG of the aircraft rotated to `heading` (degrees true, clockwise from
/// north): ownship fill with a white halo so it reads on any map colour.
pub fn aircraft_png(heading: f64) -> Vec<u8> {
    let (s, c) = heading.to_radians().sin_cos();
    // Icon space to the unit square, nose to tail spanning ~0.85 of the side.
    let k = 0.85 * 2.0 / 18.2;
    let poly: Vec<(f64, f64)> = AIRCRAFT
        .iter()
        .map(|&(x, y)| {
            let (dx, dy) = ((x - 12.0) * k, (y - 11.0) * k);
            (dx * c - dy * s, dx * s + dy * c)
        })
        .collect();
    polygon_png(&poly, 0.5, style::OWNSHIP, HALO, 1.6)
}

/// Rasterises `unit` (coordinates in −1..1, y down) scaled by `size` (1.0
/// fills the bitmap) with a `rim` of `rim_px` screen pixels around a `fill`
/// body.
fn polygon_png(unit: &[(f64, f64)], size: f64, fill: Color, rim: Color, rim_px: f64) -> Vec<u8> {
    crate::radar_symbols::raster(&[unit.to_vec()], size, fill, rim, rim_px)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radar_symbols::SYMBOL_PX;

    #[test]
    fn heading_buckets_wrap() {
        assert_eq!(heading_bucket(0.0), 0);
        assert_eq!(heading_bucket(358.0), 0);
        assert_eq!(heading_bucket(-5.0), 71);
        assert_eq!(heading_bucket(92.4), 18);
    }

    #[test]
    fn aircraft_png_decodes_with_nose_up() {
        let png = aircraft_png(0.0);
        let img = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(img.dimensions(), (SYMBOL_PX, SYMBOL_PX));
        // Centre is opaque body, corners are clear.
        assert_eq!(img.get_pixel(SYMBOL_PX / 2, SYMBOL_PX / 2)[3], 255);
        assert_eq!(img.get_pixel(0, 0)[3], 0);
        assert!(img.get_pixel(SYMBOL_PX / 2, SYMBOL_PX / 6)[3] > 0);
    }

    #[test]
    fn rotated_aircraft_points_east() {
        let img = image::load_from_memory(&aircraft_png(90.0))
            .unwrap()
            .to_rgba8();
        let (n, c) = (SYMBOL_PX, SYMBOL_PX / 2);
        // Nose now on the right of centre, nothing at the old nose spot.
        assert!(img.get_pixel(n - n / 6, c)[3] > 0);
        assert_eq!(img.get_pixel(c, n / 12)[3], 0);
    }

    #[test]
    fn map_style_keys_round_trip() {
        for style in MapStyle::ALL {
            assert_eq!(MapStyle::from_key(style.key()), style);
        }
        assert_eq!(MapStyle::from_key("nonsense"), MapStyle::Dark);
        // Configs saved with the retired CARTO styles.
        assert_eq!(MapStyle::from_key("carto-dark"), MapStyle::Dark);
        assert_eq!(MapStyle::from_key("carto-voyager"), MapStyle::Standard);
    }

    fn aid(ident: &str, lat: f64, lon: f64) -> Navaid {
        Navaid {
            ident: ident.into(),
            name: String::new(),
            kind: navaids::Kind::Vor,
            frequency_khz: None,
            lat,
            lon,
        }
    }

    #[test]
    fn picks_navaids_along_route_and_near_aircraft() {
        let all = vec![
            aid("ONLEG", 51.0, 1.0),    // on the leg
            aid("NEAR", 51.5, 1.0),     // 30 NM off the leg
            aid("FAR", 53.0, 1.0),      // 120 NM off
            aid("PLANE", 40.0, -70.0),  // by the aircraft only
            aid("ACROSS", 51.0, 179.9), // other side of the antimeridian
        ];
        let route = [(51.0, 0.0), (51.0, 2.0)];
        let picked = pick_navaids(&all, &route, Some((40.2, -70.0)));
        let mut names: Vec<_> = picked.iter().map(|&i| all[i].ident.as_str()).collect();
        names.sort();
        assert_eq!(names, ["NEAR", "ONLEG", "PLANE"]);
    }

    #[test]
    fn segment_distance_handles_antimeridian() {
        let d = segment_distance_nm((0.0, 179.9), (0.0, 179.0), (0.0, -179.0));
        assert!(d < 1.0, "{d}");
    }
}
