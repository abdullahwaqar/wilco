//! State and update logic for the Charts tab: ChartFox sign-in, the chart
//! list for an airport, the open chart, the camera and the live X-Plane
//! position drawn on top of it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Instant;

use iced::widget::{image, scrollable};
use iced::Task;

use crate::annotate::{self, Book, Ink, Pt, Tool};
use crate::chartfox::{self, Category, ChartEntry, ChartList, ChartLoad, LoadedChart, Token};
use crate::xplane::{self, Fix};

/// Longest taxi trail we keep, in points. At one point per ~3 m that is a
/// few kilometres of taxiway, which covers any airport.
const TRAIL_POINTS: usize = 1500;
const TRAIL_SPACING_M: f64 = 3.0;

pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 40.0;
const STEP: f32 = 1.4;

/// Scroll id of the chart list, so a new filter starts at its top.
pub const LIST_ID: &str = "chart-list";

/// What the chart list is narrowed to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub query: String,
    /// `None` shows every category.
    pub category: Option<Category>,
    pub geo_only: bool,
}

impl Filter {
    /// Query and GEO only; the category tabs use this for their counts.
    pub fn admits(&self, entry: &ChartEntry) -> bool {
        (!self.geo_only || entry.georeferenced) && entry.matches(&self.query)
    }
}

/// Where the viewer looks. `scale` is relative to "whole chart fits", so the
/// zoom buttons work without knowing the viewport size. `center` is in chart
/// pixels; `None` means the middle of the chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub scale: f32,
    pub center: Option<(f32, f32)>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            scale: 1.0,
            center: None,
        }
    }
}

/// A flight plan's SID or STAR to find and open, from the briefing.
#[derive(Debug, Clone, PartialEq)]
pub struct Procedure {
    pub icao: String,
    pub category: Category,
    pub ident: String,
    pub runway: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Off,
    Waiting,
    Live,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum Msg {
    ClientId(String),
    RedirectPort(String),
    OpenDevelopers,
    SignIn,
    SignedIn(Result<Token, String>),
    SignOut,

    Icao(String),
    Search,
    QuickAirport(String),
    Listed(Result<Arc<ChartList>, String>),
    Query(String),
    Category(Option<Category>),
    GeoOnly(bool),
    ClearFilter,
    /// Enter in the search box.
    OpenFirst,
    Select(ChartEntry),
    /// Lists the procedure's airport if needed, then opens its chart.
    /// Handled by the app first, which switches to this tab.
    Procedure(Procedure),
    Loaded(Result<Arc<ChartLoad>, String>),

    Camera(Camera),
    Follow(bool),
    Fit,
    ZoomIn,
    ZoomOut,

    /// Picks a drawing tool; `None` leaves drawing mode.
    Tool(Option<Tool>),
    Ink(Ink),
    /// A finished freehand stroke and the chart it was drawn on.
    Stroke(String, annotate::Stroke),
    /// `radius` is the pointer's reach as a fraction of chart height.
    RoutePoint {
        at: Pt,
        radius: f32,
    },
    FinishRoute,
    Erase {
        at: Pt,
        radius: f32,
    },
    ClearDrawings,
    Undo,
    Redo,

    /// Put the open chart on the live map, or take it off. Handled by the
    /// app, which owns both tabs.
    OverlayOnMap,

    Live(bool),
    XpHost(String),
    XpPort(String),
    Xp(xplane::Event),
    ClearTrail,
}

pub struct Open {
    pub chart: LoadedChart,
    pub handle: image::Handle,
}

pub struct State {
    pub client_id: String,
    pub redirect_port: String,
    pub token: Option<Token>,
    pub signing_in: bool,

    pub icao: String,
    pub list_icao: String,
    pub list: Vec<ChartEntry>,
    pub list_busy: bool,
    pub filter: Filter,

    pub selected: Option<String>,
    pub loading: Option<String>,
    /// Waiting on its airport's chart list.
    pending: Option<Procedure>,
    pub open: Option<Open>,

    pub camera: Camera,
    pub follow: bool,
    pub book: Book,

    pub live: bool,
    pub xp_host: String,
    pub xp_port: String,
    pub link: Link,
    pub fix: Option<Fix>,
    pub last_fix_at: Option<Instant>,
    pub trail: VecDeque<(f64, f64)>,

    pub error: Option<String>,
}

fn list_top() -> Task<Msg> {
    iced::widget::operation::scroll_to(
        iced::widget::Id::new(LIST_ID),
        scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

impl State {
    pub fn new(client_id: String, redirect_port: u16, xp_host: String, xp_port: u16) -> Self {
        let client_id = if client_id.trim().is_empty() {
            chartfox::builtin_client_id().to_string()
        } else {
            client_id
        };
        Self {
            client_id,
            redirect_port: redirect_port.to_string(),
            token: chartfox::load_token(),
            signing_in: false,
            icao: String::new(),
            list_icao: String::new(),
            list: Vec::new(),
            list_busy: false,
            filter: Filter::default(),
            selected: None,
            loading: None,
            pending: None,
            open: None,
            camera: Camera::default(),
            follow: false,
            book: Book::load(),
            live: false,
            xp_host,
            xp_port: xp_port.to_string(),
            link: Link::Off,
            fix: None,
            last_fix_at: None,
            trail: VecDeque::new(),
            error: None,
        }
    }

    /// Debug builds only: `WILCO_DEMO_CHART=<dir>` opens `chart.pdf` with the
    /// georef in `chart.json` and parks a fake aircraft on its first target,
    /// so the viewer can be worked on without a ChartFox account or a sim.
    #[cfg(debug_assertions)]
    pub fn demo(&mut self) -> bool {
        let Ok(dir) = std::env::var("WILCO_DEMO_CHART") else {
            return false;
        };
        let dir = std::path::PathBuf::from(dir);
        let (Ok(pdf), Ok(meta)) = (
            std::fs::read(dir.join("chart.pdf")),
            std::fs::read_to_string(dir.join("chart.json")),
        ) else {
            return false;
        };
        let Ok(meta) = serde_json::from_str::<serde_json::Value>(&meta) else {
            return false;
        };
        let Ok((width, height, rgba)) = chartfox::rasterize(pdf, 0) else {
            return false;
        };
        let georef = serde_json::from_value(meta["georef"].clone()).ok();
        let target = meta["targets"]
            .as_object()
            .and_then(|t| t.values().next())
            .and_then(|v| Some((v[0].as_f64()?, v[1].as_f64()?)));

        self.token = Some(Token {
            access: "demo".into(),
            ..Token::default()
        });
        self.icao = "EGLL".into();
        self.list_icao = "EGLL".into();
        let entry = |id: &str, name: &str, category, geo| {
            ChartEntry::new(id.into(), name.into(), String::new(), category, geo)
        };
        use chartfox::Category::*;
        self.list = vec![
            entry("demo", "Aerodrome chart", Ground, true),
            entry("2", "Aircraft parking / docking chart", Ground, true),
            entry("3", "Ground movement chart", Ground, false),
            entry("4", "SID BPK 7F, 7G", Departure, false),
            entry("5", "STAR BIG 2E", Arrival, false),
            entry("6", "ILS/DME RWY 27L", Approach, true),
            entry("7", "RNP RWY 09L", Approach, false),
            entry("8", "ILS/DME RWY 09L", Approach, true),
            entry("9", "RNP RWY 27L/R", Approach, false),
            entry("10", "Aerodrome obstacle chart", Reference, false),
        ];
        chartfox::sort_charts(&mut self.list);
        self.selected = Some("demo".into());
        self.book.open("demo");
        self.open = Some(Open {
            chart: LoadedChart {
                id: "demo".into(),
                name: "Aerodrome chart".into(),
                source: "Synthetic test chart".into(),
                width,
                height,
                rgba: Vec::new(),
                georef,
            },
            handle: image::Handle::from_rgba(width, height, rgba),
        });
        if let Some((lat, lon)) = target {
            self.live = true;
            self.link = Link::Live;
            for i in 0..40 {
                let (tlat, tlon) = crate::georef::offset(lat, lon, 250.0, (40 - i) as f64 * 12.0);
                self.trail.push_back((tlat, tlon));
            }
            self.fix = Some(Fix {
                lat,
                lon,
                heading: 70.0,
                ground_speed: 14.0,
                on_ground: true,
            });
        }
        self.camera = Camera {
            scale: 2.2,
            center: self.aircraft_on_chart(),
        };
        true
    }

    pub fn signed_in(&self) -> bool {
        self.token.as_ref().is_some_and(Token::is_present)
    }

    /// Charts that pass the filter, in list order.
    pub fn shown(&self) -> impl Iterator<Item = &ChartEntry> {
        self.list.iter().filter(|c| {
            self.filter
                .category
                .is_none_or(|wanted| wanted == c.category)
                && self.filter.admits(c)
        })
    }

    pub fn has_client_id(&self) -> bool {
        !self.client_id.trim().is_empty()
    }

    pub fn port(&self) -> u16 {
        self.redirect_port
            .trim()
            .parse()
            .ok()
            .filter(|p| *p >= 1024)
            .unwrap_or(chartfox::DEFAULT_REDIRECT_PORT)
    }

    pub fn xp_port_number(&self) -> u16 {
        self.xp_port.trim().parse().unwrap_or(xplane::DEFAULT_PORT)
    }

    pub fn xp_host_or_default(&self) -> String {
        let host = self.xp_host.trim();
        if host.is_empty() {
            xplane::DEFAULT_HOST.to_string()
        } else {
            host.to_string()
        }
    }

    /// The open chart, ready to lay on the live map, if it is georeferenced.
    pub fn overlay_source(&self) -> Option<crate::chart_overlay::Source> {
        let open = self.open.as_ref()?;
        let georef = open.chart.georef?;
        let (width, height) = (open.chart.width, open.chart.height);
        Some(crate::chart_overlay::Source {
            id: open.chart.id.clone(),
            name: open.chart.name.clone(),
            corners: crate::chart_overlay::Corners::of(georef, width, height),
            width,
            height,
            handle: open.handle.clone(),
        })
    }

    /// Chart pixel position of the aircraft, when the open chart can place it.
    pub fn aircraft_on_chart(&self) -> Option<(f32, f32)> {
        let open = self.open.as_ref()?;
        let georef = open.chart.georef?;
        let fix = self.fix?;
        let (w, h) = (open.chart.width as f64, open.chart.height as f64);
        let p = georef.to_chart(fix.lat, fix.lon, w / h);
        Some(((p.x * w) as f32, (p.y * h) as f32))
    }

    /// Settings that persist; read by `Wilco::snapshot`.
    pub fn persisted(&self) -> (String, u16, String, u16) {
        let builtin = chartfox::builtin_client_id();
        let id = if self.client_id.trim() == builtin {
            String::new()
        } else {
            self.client_id.trim().to_string()
        };
        (
            id,
            self.port(),
            self.xp_host_or_default(),
            self.xp_port_number(),
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::ClientId(value) => {
                self.client_id = value;
                Task::none()
            }
            Msg::RedirectPort(value) => {
                self.redirect_port = value.chars().filter(char::is_ascii_digit).take(5).collect();
                Task::none()
            }
            Msg::OpenDevelopers => {
                let _ = open::that_detached(chartfox::DEVELOPERS_URL);
                Task::none()
            }
            Msg::SignIn => {
                if self.signing_in {
                    return Task::none();
                }
                self.signing_in = true;
                self.error = None;
                Task::perform(
                    chartfox::sign_in(self.client_id.clone(), self.port()),
                    Msg::SignedIn,
                )
            }
            Msg::SignedIn(outcome) => {
                self.signing_in = false;
                match outcome {
                    Ok(token) => {
                        self.token = Some(token);
                        self.error = None;
                        if !self.icao.trim().is_empty() && self.list.is_empty() {
                            return self.update(Msg::Search);
                        }
                    }
                    Err(e) => self.error = Some(e),
                }
                Task::none()
            }
            Msg::SignOut => {
                chartfox::forget_token();
                self.token = None;
                self.list.clear();
                self.list_icao.clear();
                self.filter = Filter::default();
                self.open = None;
                self.selected = None;
                self.pending = None;
                Task::none()
            }

            Msg::Icao(value) => {
                // Typing another airport means the user moved on.
                self.pending = None;
                self.icao = value
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .take(4)
                    .collect::<String>()
                    .to_ascii_uppercase();
                Task::none()
            }
            Msg::QuickAirport(icao) => {
                self.icao = icao;
                self.update(Msg::Search)
            }
            Msg::Search => {
                let Some(token) = self.token.clone() else {
                    self.error = Some("Sign in to ChartFox first.".into());
                    return Task::none();
                };
                if self.list_busy {
                    return Task::none();
                }
                self.list_busy = true;
                self.error = None;
                Task::perform(
                    chartfox::list_charts(self.client_id.clone(), token, self.icao.clone()),
                    |r| Msg::Listed(r.map(Arc::new)),
                )
            }
            Msg::Listed(outcome) => {
                self.list_busy = false;
                match outcome {
                    Ok(list) => {
                        self.token = Some(list.token.clone());
                        // A filter belongs to the airport it was typed for.
                        if self.list_icao != list.icao {
                            self.filter = Filter::default();
                        }
                        self.list_icao = list.icao.clone();
                        self.list = list.charts.clone();
                        if self.list.is_empty() {
                            self.error = Some(format!("ChartFox has no charts for {}.", list.icao));
                        }
                        if let Some(wanted) = self.pending.take() {
                            if wanted.icao != list.icao {
                                // An older search finished first; ask again.
                                return self.update(Msg::Procedure(wanted));
                            }
                            return Task::batch([list_top(), self.open_procedure(wanted)]);
                        }
                        return list_top();
                    }
                    Err(e) => {
                        self.pending = None;
                        self.fail(e);
                    }
                }
                Task::none()
            }
            Msg::Query(value) => {
                self.filter.query = value;
                list_top()
            }
            Msg::Category(category) => {
                self.filter.category = category;
                list_top()
            }
            Msg::GeoOnly(on) => {
                self.filter.geo_only = on;
                list_top()
            }
            Msg::ClearFilter => {
                self.filter = Filter::default();
                list_top()
            }
            Msg::OpenFirst => {
                let first = self.shown().next().cloned();
                first.map_or_else(Task::none, |entry| self.update(Msg::Select(entry)))
            }
            Msg::Select(entry) => {
                let Some(token) = self.token.clone() else {
                    return Task::none();
                };
                if self.loading.as_deref() == Some(entry.id.as_str()) {
                    return Task::none();
                }
                self.selected = Some(entry.id.clone());
                self.loading = Some(entry.id.clone());
                self.error = None;
                Task::perform(
                    chartfox::load_chart(self.client_id.clone(), token, entry),
                    |r| Msg::Loaded(r.map(Arc::new)),
                )
            }
            Msg::Procedure(wanted) => {
                if self.list_icao == wanted.icao && !self.list.is_empty() {
                    return Task::batch([list_top(), self.open_procedure(wanted)]);
                }
                self.icao = wanted.icao.clone();
                self.pending = Some(wanted);
                // Busy: the running search's answer re-asks. Signed out:
                // signing in searches `icao`, which picks this up.
                if self.list_busy || !self.signed_in() {
                    if !self.signed_in() {
                        self.error = Some("Sign in to ChartFox first.".into());
                    }
                    return Task::none();
                }
                self.update(Msg::Search)
            }
            Msg::Loaded(outcome) => {
                match outcome {
                    Ok(load) => {
                        // A slower, earlier click can land after a newer one.
                        if self.loading.as_deref() != Some(load.chart.id.as_str()) {
                            return Task::none();
                        }
                        self.loading = None;
                        self.token = Some(load.token.clone());
                        let chart = load.chart.clone();
                        let handle =
                            image::Handle::from_rgba(chart.width, chart.height, chart.rgba.clone());
                        self.book.open(&chart.id);
                        self.open = Some(Open {
                            chart: LoadedChart {
                                rgba: Vec::new(),
                                ..chart
                            },
                            handle,
                        });
                        self.camera = Camera::default();
                        if self.follow && self.aircraft_on_chart().is_none() {
                            self.follow = false;
                        }
                    }
                    Err(e) => {
                        self.loading = None;
                        self.fail(e);
                    }
                }
                Task::none()
            }

            Msg::Camera(camera) => {
                self.camera = camera;
                self.follow = false;
                Task::none()
            }
            Msg::Follow(on) => {
                self.follow = on && self.aircraft_on_chart().is_some();
                if self.follow {
                    // A chart that moves under the pointer cannot be drawn on.
                    self.book.pick(None);
                    self.save_drawings();
                    if self.camera.scale < 3.0 {
                        self.camera.scale = 3.0;
                    }
                }
                Task::none()
            }
            Msg::Fit => {
                self.camera = Camera::default();
                self.follow = false;
                Task::none()
            }
            Msg::ZoomIn => {
                self.camera.scale = (self.camera.scale * STEP).min(MAX_SCALE);
                Task::none()
            }
            Msg::ZoomOut => {
                self.camera.scale = (self.camera.scale / STEP).max(MIN_SCALE);
                Task::none()
            }

            Msg::Tool(tool) => {
                self.book.pick(tool);
                if tool.is_some() {
                    self.follow = false;
                }
                self.save_drawings();
                Task::none()
            }
            Msg::Ink(ink) => {
                self.book.finish_route();
                self.book.ink = ink;
                self.save_drawings();
                Task::none()
            }
            Msg::Stroke(chart, stroke) => {
                self.book.add(&chart, stroke);
                self.save_drawings();
                Task::none()
            }
            Msg::RoutePoint { at, radius } => {
                if let Some(aspect) = self.chart_aspect() {
                    self.book.route_point(at, radius, aspect);
                    self.save_drawings();
                }
                Task::none()
            }
            Msg::FinishRoute => {
                self.book.finish_route();
                self.save_drawings();
                Task::none()
            }
            Msg::Erase { at, radius } => {
                if let Some(aspect) = self.chart_aspect() {
                    if self.book.erase(at, radius, aspect) {
                        self.save_drawings();
                    }
                }
                Task::none()
            }
            Msg::ClearDrawings => {
                self.book.clear();
                self.save_drawings();
                Task::none()
            }
            Msg::Undo => {
                self.book.undo();
                self.save_drawings();
                Task::none()
            }
            Msg::Redo => {
                self.book.redo();
                self.save_drawings();
                Task::none()
            }

            Msg::Live(on) => {
                self.live = on;
                self.link = if on { Link::Waiting } else { Link::Off };
                if !on {
                    self.fix = None;
                    self.follow = false;
                }
                Task::none()
            }
            Msg::XpHost(value) => {
                self.xp_host = value;
                Task::none()
            }
            Msg::XpPort(value) => {
                self.xp_port = value.chars().filter(char::is_ascii_digit).take(5).collect();
                Task::none()
            }
            Msg::Xp(event) => {
                if !self.live {
                    return Task::none();
                }
                match event {
                    xplane::Event::Waiting => self.link = Link::Waiting,
                    xplane::Event::Error(e) => self.link = Link::Error(e),
                    xplane::Event::Fix(fix) => {
                        self.link = Link::Live;
                        self.last_fix_at = Some(Instant::now());
                        self.push_trail(fix);
                        self.fix = Some(fix);
                        if self.follow {
                            if let Some(center) = self.aircraft_on_chart() {
                                self.camera.center = Some(center);
                            }
                        }
                    }
                }
                Task::none()
            }
            Msg::ClearTrail => {
                self.trail.clear();
                Task::none()
            }
            Msg::OverlayOnMap => Task::none(),
        }
    }

    /// Opens the procedure's chart from the current list and narrows the
    /// list to its kind, or says why it could not.
    fn open_procedure(&mut self, wanted: Procedure) -> Task<Msg> {
        self.filter = Filter {
            category: Some(wanted.category),
            ..Filter::default()
        };
        match chartfox::procedure_chart(&self.list, wanted.category, &wanted.ident, &wanted.runway)
        {
            Some(entry) => {
                let entry = entry.clone();
                self.update(Msg::Select(entry))
            }
            None => {
                self.error = Some(format!(
                    "No {} chart at {} matches {}. Pick it from the list.",
                    wanted.category.short(),
                    wanted.icao,
                    wanted.ident
                ));
                Task::none()
            }
        }
    }

    fn chart_aspect(&self) -> Option<f32> {
        let chart = &self.open.as_ref()?.chart;
        Some(chart.width as f32 / chart.height as f32)
    }

    fn save_drawings(&mut self) {
        if self.open.is_none() {
            return;
        }
        if let Err(e) = self.book.store() {
            self.error = Some(format!("Drawings were not saved: {e}"));
        }
    }

    fn push_trail(&mut self, fix: Fix) {
        let far_enough = self.trail.back().is_none_or(|&(lat, lon)| {
            let (dlat, dlon) = (fix.lat - lat, (fix.lon - lon) * lat.to_radians().cos());
            (dlat * dlat + dlon * dlon).sqrt() * 111_320.0 > TRAIL_SPACING_M
        });
        if far_enough {
            self.trail.push_back((fix.lat, fix.lon));
            while self.trail.len() > TRAIL_POINTS {
                self.trail.pop_front();
            }
        }
    }

    fn fail(&mut self, error: String) {
        if error == chartfox::SIGN_IN_AGAIN {
            chartfox::forget_token();
            self.token = None;
        }
        self.error = Some(error);
    }
}
