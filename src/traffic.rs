//! The VATSIM layer of the Map tab, drawn the way VATSIM radar sites draw
//! it:
//!
//! - staffed FIRs filled in green (purple where an upper area or flight
//!   service covers them) with their name on, every other FIR a faint line;
//! - approach areas outlined in red, from SimAware's TRACON boundaries, or a
//!   circle round the airport where there is none;
//! - staffed airports as badges with a lettered tile per position (D G T A);
//! - every pilot as a silhouette of its kind of aircraft.
//!
//! All of it is click-to-inspect. The selected pilot also gets its flown and
//! remaining legs drawn. Between feed refreshes aircraft are moved along
//! their heading once a second, so the picture stays live without asking
//! VATSIM more often.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use iced::Color;
use map_iced::annotation_system::annotation_support::{AnnotationKey, MercatorRectangle};
use map_iced::annotation_system::path_system::{PathKey, PathSystem};
use map_iced::annotation_system::region_system::{RegionKey, RegionShape, RegionStyle};
use map_iced::annotation_system::waypoint_system::{Bytes, WaypointKey, WaypointSymbol};
use map_iced::gui_system::map_widget_system::{FocusTarget, MapWidgetSystem};
use map_iced::gui_system::LatitudeLongitude;

use crate::live_map::MapStyle;
use crate::lookup::{self, Db};
use crate::radar_symbols::{self, Class, Tile};
use crate::style;
use crate::vatsim::{self, Controller, Facility, Group, Phase, Pilot, Traffic};
use crate::vatspy::{self, Spy};

/// Traffic symbols are pre-rotated in steps of this many degrees.
const HEADING_STEP: f64 = 5.0;
/// Fastest turn read off two reports, degrees a second (twice standard rate).
const MAX_TURN_DPS: f64 = 6.0;
/// How long the jump to a new report is spread over.
const BLEND_S: f64 = 2.0;
/// A correction bigger than this is a reposition or a warp: jump.
const SNAP_NM: f64 = 8.0;
/// The selected pilot's legs are redrawn this often while moving.
const LEGS_EVERY: Duration = Duration::from_secs(1);
/// A VATSIM pilot this close to the X-Plane aircraft is taken to be you and
/// not drawn twice.
const OWNSHIP_MATCH_NM: f64 = 0.5;
/// Radius of the circle drawn for approach where no TRACON is on file.
const APPROACH_RING_NM: f64 = 30.0;
const ZOOM_PILOT_M: f64 = 60_000.0;
const ZOOM_AIRPORT_M: f64 = 40_000.0;
/// Controller frequencies outside the airband are observers and the like.
const AIRBAND_MHZ: std::ops::Range<f64> = 117.0..137.0;

/// Frequencies and the like in the info panel.
pub const ATC_COLOUR: Color = style::AMBER;
pub const FIR_COLOUR: Color = iced::color!(0x3f, 0xbf, 0x6f);
pub const UPPER_COLOUR: Color = iced::color!(0xa8, 0x7c, 0xe6);
pub const APPROACH_COLOUR: Color = iced::color!(0xe5, 0x73, 0x73);
pub const AIRBORNE_COLOUR: Color = iced::color!(0x7c, 0xa8, 0xff);
pub const GROUND_COLOUR: Color = iced::color!(0x9a, 0xa7, 0xb5);
pub const SELECTED_COLOUR: Color = iced::color!(0xff, 0xc8, 0x57);
/// Unstaffed FIR boundaries: there, but only just.
const OUTLINE_COLOUR: Color = Color::from_rgba(0.75, 0.82, 0.9, 0.12);
/// The selected pilot's leg still to fly.
const REMAINING_COLOUR: Color = Color::from_rgba(0.86, 0.9, 0.94, 0.6);

pub fn group_colour(group: Group) -> Color {
    match group {
        Group::Ground => GROUND_COLOUR,
        Group::Departing => style::GREEN,
        Group::EnRoute => iced::color!(0x5b, 0x8d, 0xef),
        Group::Arriving => iced::color!(0xf0, 0x88, 0x4b),
    }
}

/// What the info panel is showing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// By callsign.
    Pilot(String),
    /// By ICAO.
    Airport(String),
    /// A staffed FIR or approach area, by [`Area::key`].
    Area(String),
    /// Every centre and flight service position online.
    Centres,
}

/// The colour an aircraft is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tint {
    Airborne,
    Ground,
    Selected,
    Phase(Group),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Sym {
    Plane {
        bucket: u16,
        class: Class,
        tint: Tint,
    },
    Badge(u8),
    Blank,
}

/// What is known about a pilot beyond its latest report.
#[derive(Debug, Clone, Copy)]
pub struct Status {
    pub phase: Phase,
    /// Feet per minute, from the last two reports.
    pub vertical_fpm: Option<f64>,
    pub to_departure_nm: Option<f64>,
    pub to_arrival_nm: Option<f64>,
}

struct Tracked {
    key: Option<WaypointKey>,
    drawn: Option<Sym>,
    status: Status,
    class: Class,
    /// The previous report, for vertical speed.
    altitude_ft: i32,
    seen: Option<DateTime<Utc>>,
    /// Turn rate between the last two reports, degrees a second.
    turn_dps: f64,
    /// What was on screen minus the new prediction when the last report
    /// came in, faded out over [`BLEND_S`] so aircraft glide, not jump.
    offset: Option<Offset>,
}

#[derive(Clone, Copy)]
struct Offset {
    lat: f64,
    lon: f64,
    heading: f64,
    at: DateTime<Utc>,
}

impl Tracked {
    /// Where to draw the aircraft, and its heading, at `now`.
    fn pose(&self, p: &Pilot, now: DateTime<Utc>) -> ((f64, f64), f64) {
        let ((lat, lon), heading) = p.pose_at(now, self.turn_dps);
        let Some(o) = self.offset else {
            return ((lat, lon), heading);
        };
        let age = (now - o.at).num_milliseconds() as f64 / 1000.0;
        let k = (-age.max(0.0) / BLEND_S * 3.0).exp();
        if k < 0.01 {
            return ((lat, lon), heading);
        }
        (
            (lat + o.lat * k, wrap180(lon + o.lon * k)),
            (heading + o.heading * k).rem_euclid(360.0),
        )
    }
}

fn wrap180(degrees: f64) -> f64 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

/// An airport with ATC online.
pub struct StaffedAirport {
    pub code: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// "D G T A" style list of what is open.
    pub letters: String,
    /// Which badge tiles are lit.
    mask: u8,
    pub stations: Vec<Controller>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaKind {
    Fir,
    /// Part of an upper area, or worked by flight service.
    Upper,
    Approach,
    /// A tower's own area, where SimAware draws one.
    Tower,
}

impl AreaKind {
    pub fn label(self) -> &'static str {
        match self {
            AreaKind::Fir => "FIR",
            AreaKind::Upper => "Upper / FSS",
            AreaKind::Approach => "Approach",
            AreaKind::Tower => "Tower",
        }
    }

    pub fn colour(self) -> Color {
        match self {
            AreaKind::Fir => FIR_COLOUR,
            AreaKind::Upper => UPPER_COLOUR,
            AreaKind::Approach | AreaKind::Tower => APPROACH_COLOUR,
        }
    }

    fn style(self) -> RegionStyle {
        let c = self.colour();
        let (fill, border) = match self {
            AreaKind::Fir | AreaKind::Upper => (0.1, 0.75),
            AreaKind::Approach => (0.08, 0.9),
            AreaKind::Tower => (0.0, 0.7),
        };
        RegionStyle {
            fill: Color { a: fill, ..c },
            border: Color { a: border, ..c },
        }
    }
}

enum Shape {
    Rings(Vec<vatspy::Ring>),
    Circle((f64, f64)),
}

/// Staffed airspace: a FIR, or an approach or tower area.
pub struct Area {
    pub key: String,
    pub kind: AreaKind,
    pub code: String,
    pub name: String,
    /// The airport an approach area belongs to, by ICAO, if known.
    pub airport: Option<String>,
    label: (f64, f64),
    shape: Shape,
    pub stations: Vec<Controller>,
}

impl Area {
    fn positions(&self) -> Vec<Vec<LatitudeLongitude>> {
        let at = |(lat, lon): (f64, f64)| LatitudeLongitude::new(lat, lon);
        match &self.shape {
            Shape::Rings(rings) => rings
                .iter()
                .map(|r| r.iter().copied().map(at).collect())
                .collect(),
            Shape::Circle(centre) => vec![(0..48)
                .map(|i| {
                    at(vatsim::destination(
                        *centre,
                        i as f64 * 7.5,
                        APPROACH_RING_NM,
                    ))
                })
                .collect()],
        }
    }
}

/// Counts for the Map tab's VATSIM caption.
#[derive(Debug, Clone, Copy, Default)]
pub struct Summary {
    pub pilots: usize,
    pub airports: usize,
    /// Staffed FIRs and approach areas drawn.
    pub areas: usize,
    /// Centre and flight service positions.
    pub area: usize,
    /// Positions that could not be placed on the map.
    pub unplaced: usize,
}

pub struct Layer {
    pub on: bool,
    /// Colour aircraft by flight phase rather than air or ground.
    pub phase_colours: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub spy_loading: bool,
    pub spy_error: Option<String>,
    pub selection: Option<Selection>,
    pub summary: Summary,
    feed: Option<Arc<Traffic>>,
    fetched: Option<Instant>,
    db: Option<Arc<Db>>,
    spy: Option<Arc<Spy>>,
    tracked: HashMap<String, Tracked>,
    /// Markers of pilots who logged off, still to come off the map.
    stale: Vec<WaypointKey>,
    staffed: Vec<StaffedAirport>,
    areas: Vec<Area>,
    /// Airport badges and area labels, with what selecting them opens.
    marks: Vec<(WaypointKey, Selection)>,
    /// Staffed areas on the map, in the order they were added.
    regions: Vec<(RegionKey, Selection)>,
    outlines: Vec<RegionKey>,
    legs: Vec<PathKey>,
    legs_at: Option<Instant>,
    symbols: HashMap<Sym, WaypointSymbol>,
}

impl Layer {
    pub fn new(on: bool, phase_colours: bool) -> Self {
        Self {
            on,
            phase_colours,
            loading: false,
            error: None,
            spy_loading: false,
            spy_error: None,
            selection: None,
            summary: Summary::default(),
            feed: None,
            fetched: None,
            db: None,
            spy: None,
            tracked: HashMap::new(),
            stale: Vec::new(),
            staffed: Vec::new(),
            areas: Vec::new(),
            marks: Vec::new(),
            regions: Vec::new(),
            outlines: Vec::new(),
            legs: Vec::new(),
            legs_at: None,
            symbols: HashMap::new(),
        }
    }

    /// The map was rebuilt; every key belonged to the old one.
    pub fn forget_keys(&mut self) {
        for t in self.tracked.values_mut() {
            t.key = None;
            t.drawn = None;
        }
        self.stale.clear();
        self.marks.clear();
        self.regions.clear();
        self.outlines.clear();
        self.legs.clear();
    }

    /// True if a fetch should start now; marks one as under way.
    pub fn start_fetch(&mut self, force: bool) -> bool {
        if !self.on || self.loading {
            return false;
        }
        let fresh = self.fetched.is_some_and(|t| t.elapsed() < vatsim::REFRESH);
        if fresh && !force {
            return false;
        }
        self.loading = true;
        true
    }

    /// True if the sector data should start loading now.
    pub fn start_spy(&mut self) -> bool {
        if !self.on || self.spy.is_some() || self.spy_loading {
            return false;
        }
        self.spy_loading = true;
        true
    }

    pub fn loaded(&mut self, result: Result<Arc<Traffic>, String>) {
        self.loading = false;
        self.fetched = Some(Instant::now());
        match result {
            Ok(feed) => {
                self.error = None;
                self.ingest(feed);
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub fn spy_loaded(&mut self, result: Result<Arc<Spy>, String>) {
        self.spy_loading = false;
        match result {
            Ok(spy) => {
                self.spy_error = None;
                self.spy = Some(spy);
                self.classify();
            }
            Err(e) => self.spy_error = Some(e),
        }
    }

    pub fn has_spy(&self) -> bool {
        self.spy.is_some()
    }

    /// True if the database changed and the map needs redrawing.
    pub fn set_airports(&mut self, db: Option<Arc<Db>>) -> bool {
        let same = match (&db, &self.db) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        self.db = db;
        self.classify();
        true
    }

    pub fn feed(&self) -> Option<&Traffic> {
        self.feed.as_deref()
    }

    pub fn status(&self, callsign: &str) -> Option<Status> {
        self.tracked.get(callsign).map(|t| t.status)
    }

    pub fn pilot(&self, callsign: &str) -> Option<&Pilot> {
        self.feed()?.pilots.iter().find(|p| p.callsign == callsign)
    }

    pub fn staffed(&self, code: &str) -> Option<&StaffedAirport> {
        self.staffed.iter().find(|a| a.code == code)
    }

    pub fn area(&self, key: &str) -> Option<&Area> {
        self.areas.iter().find(|a| a.key == key)
    }

    pub fn centres(&self) -> Vec<&Controller> {
        let mut out: Vec<&Controller> = self
            .feed()
            .map(|f| {
                f.controllers
                    .iter()
                    .filter(|c| !c.facility.is_local())
                    .collect()
            })
            .unwrap_or_default();
        out.sort_by(|a, b| a.callsign.cmp(&b.callsign));
        out
    }

    /// The staffed area a centre position draws, for the list of centres.
    pub fn area_of(&self, callsign: &str) -> Option<&Area> {
        self.areas
            .iter()
            .find(|a| a.stations.iter().any(|c| c.callsign == callsign))
    }

    /// Where a flight plan airport is, by ICAO: from VATSpy, else the code
    /// database.
    fn locate(&self, icao: &str) -> Option<(f64, f64)> {
        locate(self.spy.as_deref(), self.db.as_deref(), icao)
    }

    /// An airport's name, if it is known.
    pub fn airport_name(&self, code: &str) -> Option<&str> {
        if let Some(a) = self.spy.as_deref().and_then(|s| s.airport_icao(code)) {
            return Some(a.name.as_str());
        }
        find(self.db.as_deref()?, code).map(|a| a.name.as_str())
    }

    /// Pilots leaving and heading for an airport: departures still on the
    /// ground or just airborne there, and every inbound arrival, nearest
    /// first.
    #[allow(clippy::type_complexity)]
    pub fn movements(&self, code: &str) -> (Vec<(&Pilot, Status)>, Vec<(&Pilot, Status)>) {
        let (mut out, mut inbound) = (Vec::new(), Vec::new());
        let Some(feed) = self.feed() else {
            return (out, inbound);
        };
        for p in &feed.pilots {
            let Some(status) = self.status(&p.callsign) else {
                continue;
            };
            let still_here = matches!(
                status.phase,
                Phase::AtGate | Phase::TaxiOut | Phase::Departing
            );
            if p.departure == code && still_here {
                out.push((p, status));
            } else if p.arrival == code && !still_here {
                inbound.push((p, status));
            }
        }
        out.sort_by(|a, b| a.0.callsign.cmp(&b.0.callsign));
        inbound.sort_by(|a, b| {
            let d = |s: &Status| s.to_arrival_nm.unwrap_or(f64::INFINITY);
            d(&a.1).total_cmp(&d(&b.1))
        });
        (out, inbound)
    }

    /// Picks whatever VATSIM marker `key` is. False if it is not one of ours.
    pub fn select_key(&mut self, key: AnnotationKey) -> bool {
        let found = match key {
            AnnotationKey::Waypoint(k) => self
                .tracked
                .iter()
                .find(|(_, t)| t.key == Some(k))
                .map(|(callsign, _)| Selection::Pilot(callsign.clone()))
                .or_else(|| {
                    self.marks
                        .iter()
                        .find(|(key, _)| *key == k)
                        .map(|(_, s)| s.clone())
                }),
            AnnotationKey::Region(k) => self
                .regions
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, s)| s.clone()),
            _ => None,
        };
        match found {
            Some(selection) => {
                self.selection = Some(selection);
                true
            }
            None => false,
        }
    }

    /// Where to fly the map to look at the selection.
    pub fn focus_target(&self) -> Option<FocusTarget> {
        let (at, radius) = match self.selection.as_ref()? {
            Selection::Pilot(callsign) => {
                let p = self.pilot(callsign)?;
                let at = match self.tracked.get(callsign) {
                    Some(t) => t.pose(p, Utc::now()).0,
                    None => p.position_at(Utc::now()),
                };
                (at, ZOOM_PILOT_M)
            }
            Selection::Airport(code) => {
                let a = self.staffed(code)?;
                ((a.lat, a.lon), ZOOM_AIRPORT_M)
            }
            Selection::Area(key) => {
                let bounds = MercatorRectangle::create_from_position_array(
                    self.area(key)?.positions().into_iter().flatten(),
                    0.0,
                )?;
                return Some(FocusTarget::Area {
                    bounds,
                    fill: MapWidgetSystem::DEFAULT_FOCUS_FILL,
                });
            }
            Selection::Centres => return None,
        };
        Some(FocusTarget::around(
            LatitudeLongitude::new(at.0, at.1),
            radius,
        ))
    }

    fn ingest(&mut self, feed: Arc<Traffic>) {
        let now = Utc::now();
        let before: HashMap<&str, &Pilot> = self
            .feed
            .iter()
            .flat_map(|f| f.pilots.iter())
            .map(|p| (p.callsign.as_str(), p))
            .collect();
        let mut next = HashMap::with_capacity(feed.pilots.len());
        for p in &feed.pilots {
            let mut t = self.tracked.remove(&p.callsign).unwrap_or(Tracked {
                key: None,
                drawn: None,
                status: Status {
                    phase: Phase::Cruising,
                    vertical_fpm: None,
                    to_departure_nm: None,
                    to_arrival_nm: None,
                },
                class: Class::Jet,
                altitude_ft: p.altitude_ft,
                seen: None,
                turn_dps: 0.0,
                offset: None,
            });
            t.class = radar_symbols::classify(&p.aircraft, p.wake);
            // Only a new report says anything about vertical speed.
            if p.updated != t.seen {
                let old = before.get(p.callsign.as_str()).copied();
                // Where it is drawn now, to glide from.
                let shown = old.filter(|_| t.key.is_some()).map(|o| t.pose(o, now));
                t.turn_dps = 0.0;
                if let (Some(then), Some(at)) = (t.seen, p.updated) {
                    let seconds = (at - then).num_milliseconds() as f64 / 1000.0;
                    if seconds > 3.0 {
                        t.status.vertical_fpm =
                            Some((p.altitude_ft - t.altitude_ft) as f64 / (seconds / 60.0));
                    }
                    if let Some(o) = old.filter(|o| {
                        (3.0..=90.0).contains(&seconds)
                            && o.ground_speed >= 50
                            && p.ground_speed >= 50
                    }) {
                        let turned = wrap180(p.heading - o.heading);
                        t.turn_dps = (turned / seconds).clamp(-MAX_TURN_DPS, MAX_TURN_DPS);
                    }
                }
                let ((lat, lon), heading) = p.pose_at(now, t.turn_dps);
                t.offset = shown
                    .filter(|&(at, _)| vatsim::distance_nm(at, (lat, lon)) < SNAP_NM)
                    .map(|((slat, slon), shdg)| Offset {
                        lat: slat - lat,
                        lon: wrap180(slon - lon),
                        heading: wrap180(shdg - heading),
                        at: now,
                    });
                t.altitude_ft = p.altitude_ft;
                t.seen = p.updated;
            }
            next.insert(p.callsign.clone(), t);
        }
        self.stale
            .extend(self.tracked.drain().filter_map(|(_, t)| t.key));
        self.tracked = next;
        self.feed = Some(feed);
        self.classify();
    }

    /// Phases, staffed airports and areas, from the feed, VATSpy and the
    /// code database.
    fn classify(&mut self) {
        let Some(feed) = self.feed.clone() else {
            return;
        };
        let (spy, db) = (self.spy.clone(), self.db.clone());
        for p in &feed.pilots {
            let Some(t) = self.tracked.get_mut(&p.callsign) else {
                continue;
            };
            let to = |code: &str| {
                let at = locate(spy.as_deref(), db.as_deref(), code)?;
                Some(vatsim::distance_nm((p.lat, p.lon), at))
            };
            t.status.to_departure_nm = to(&p.departure);
            t.status.to_arrival_nm = to(&p.arrival);
            t.status.phase = vatsim::phase(
                p.ground_speed,
                t.status.vertical_fpm,
                t.status.to_departure_nm,
                t.status.to_arrival_nm,
            );
        }
        let placed = place_controllers(&feed, spy.as_deref(), db.as_deref());
        self.staffed = placed.airports;
        self.areas = placed.areas;
        self.summary = Summary {
            pilots: self.summary.pilots,
            ..placed.summary
        };
        let gone = match &self.selection {
            Some(Selection::Airport(code)) => self.staffed(code).is_none(),
            Some(Selection::Area(key)) => self.area(key).is_none(),
            _ => false,
        };
        if gone {
            self.selection = None;
        }
    }

    /// Redraws the layer from the latest feed.
    pub fn sync(&mut self, map: &mut MapWidgetSystem, style: MapStyle, own: Option<(f64, f64)>) {
        let now = Utc::now();
        let selected = match &self.selection {
            Some(Selection::Pilot(c)) => Some(c.clone()),
            _ => None,
        };
        self.sync_regions(map, style);

        let feed = self.feed.clone();
        let waypoints = map.waypoints_mut();
        for key in self.stale.drain(..) {
            let _ = waypoints.delete_waypoint(key);
        }
        for (key, _) in self.marks.drain(..) {
            let _ = waypoints.delete_waypoint(key);
        }

        let mut shown = 0;
        for p in feed.iter().flat_map(|f| f.pilots.iter()) {
            let Some(t) = self.tracked.get_mut(&p.callsign) else {
                continue;
            };
            let hidden = !self.on
                || own.is_some_and(|o| vatsim::distance_nm((p.lat, p.lon), o) <= OWNSHIP_MATCH_NM);
            if hidden {
                if let Some(key) = t.key.take() {
                    let _ = waypoints.delete_waypoint(key);
                }
                t.drawn = None;
                continue;
            }
            shown += 1;
            let group = t.status.phase.group();
            let tint = if selected.as_deref() == Some(p.callsign.as_str()) {
                Tint::Selected
            } else if self.phase_colours {
                Tint::Phase(group)
            } else if group == Group::Ground {
                Tint::Ground
            } else {
                Tint::Airborne
            };
            let ((lat, lon), heading) = t.pose(p, now);
            let sym = Sym::Plane {
                bucket: heading_bucket(heading),
                class: t.class,
                tint,
            };
            let symbol = symbol(&mut self.symbols, sym);
            let at = LatitudeLongitude::new(lat, lon);
            let description = Some(format!("{} · {}", p.describe(), t.status.phase.label()));
            match t.key {
                Some(key) => {
                    let _ = waypoints.update_waypoint_position(key, at);
                    if t.drawn != Some(sym) {
                        let _ = waypoints.update_waypoint_symbol(key, symbol);
                    }
                    let _ = waypoints.update_waypoint_description(key, description);
                }
                None => t.key = Some(waypoints.add_way_point(symbol, at, description)),
            }
            t.drawn = Some(sym);
        }
        self.summary.pilots = shown;

        if self.on {
            let blank = symbol(&mut self.symbols, Sym::Blank);
            for area in &self.areas {
                let key = waypoints.add_way_point(
                    blank.clone(),
                    LatitudeLongitude::new(area.label.0, area.label.1),
                    Some(stations_line(&area.stations)),
                );
                let colour = legible(area.kind.colour(), style.is_dark());
                let _ = waypoints.set_label(key, Some(style.label(&area.code, colour)));
                self.marks.push((key, area_selection(area)));
            }
            for a in &self.staffed {
                let badge = symbol(&mut self.symbols, Sym::Badge(a.mask));
                let key = waypoints.add_way_point(
                    badge,
                    LatitudeLongitude::new(a.lat, a.lon),
                    Some(stations_line(&a.stations)),
                );
                let ink = if style.is_dark() {
                    style::TEXT
                } else {
                    iced::color!(0x1b, 0x26, 0x33)
                };
                let _ = waypoints.set_label(key, Some(style.label(&a.code, ink)));
                self.marks.push((key, Selection::Airport(a.code.clone())));
            }
        }
        self.sync_legs(map, now);
    }

    /// The faint grid of every FIR, then the staffed areas over it. Staffed
    /// areas come off in reverse and go back in order, so they reuse their
    /// slots bottom-up and approach areas stay drawn (and hit) above FIRs.
    fn sync_regions(&mut self, map: &mut MapWidgetSystem, style: MapStyle) {
        let regions = map.regions_mut();
        for (key, _) in self.regions.drain(..).rev() {
            let _ = regions.delete_region(key);
        }
        let want_outlines = self.on && self.spy.is_some();
        if !want_outlines {
            for key in self.outlines.drain(..) {
                let _ = regions.delete_region(key);
            }
        } else if self.outlines.is_empty() {
            let outline = RegionStyle {
                fill: Color::TRANSPARENT,
                border: if style.is_dark() {
                    OUTLINE_COLOUR
                } else {
                    Color::from_rgba(0.1, 0.15, 0.2, 0.15)
                },
            };
            for part in self.spy.iter().flat_map(|s| s.boundary_parts()) {
                for ring in &part.rings {
                    let positions = ring
                        .iter()
                        .map(|&(lat, lon)| LatitudeLongitude::new(lat, lon))
                        .collect();
                    if let Ok(key) =
                        regions.add_region(RegionShape::Polygon { positions }, outline, None)
                    {
                        let _ = regions.set_passive(key, true);
                        self.outlines.push(key);
                    }
                }
            }
        }
        if !self.on {
            return;
        }
        // FIRs at the bottom, approach on top of them, towers on top.
        let mut order: Vec<&Area> = self.areas.iter().collect();
        order.sort_by_key(|a| match a.kind {
            AreaKind::Fir | AreaKind::Upper => 0,
            AreaKind::Approach => 1,
            AreaKind::Tower => 2,
        });
        for area in order {
            let description = Some(stations_line(&area.stations));
            for positions in area.positions() {
                if let Ok(key) = regions.add_region(
                    RegionShape::Polygon { positions },
                    area.kind.style(),
                    description.clone(),
                ) {
                    self.regions.push((key, area_selection(area)));
                }
            }
        }
    }

    /// Moves every aircraft on to where it should be by now.
    pub fn tick(&mut self, map: &mut MapWidgetSystem) {
        let Some(feed) = self.feed.clone().filter(|_| self.on) else {
            return;
        };
        let now = Utc::now();
        let waypoints = map.waypoints_mut();
        for p in &feed.pilots {
            let Some(t) = self.tracked.get_mut(&p.callsign) else {
                continue;
            };
            let Some(key) = t.key else {
                continue;
            };
            // Parked and settled: nothing to move.
            if p.ground_speed < 5 && t.offset.is_none() {
                continue;
            }
            let ((lat, lon), heading) = t.pose(p, now);
            let _ = waypoints.update_waypoint_position(key, LatitudeLongitude::new(lat, lon));
            if let Some(Sym::Plane {
                bucket,
                class,
                tint,
            }) = t.drawn
            {
                let turned = heading_bucket(heading);
                if turned != bucket {
                    let sym = Sym::Plane {
                        bucket: turned,
                        class,
                        tint,
                    };
                    let _ = waypoints.update_waypoint_symbol(key, symbol(&mut self.symbols, sym));
                    t.drawn = Some(sym);
                }
            }
            if t.offset
                .is_some_and(|o| (now - o.at).num_milliseconds() as f64 > BLEND_S * 2000.0)
            {
                t.offset = None;
            }
        }
        // Legs are paths, and changing paths re-tessellates every outline.
        if self.legs_at.is_none_or(|at| at.elapsed() >= LEGS_EVERY) {
            self.sync_legs(map, now);
        }
    }

    /// The selected pilot's flown leg (departure to aircraft) and remaining
    /// leg (aircraft to arrival), as great circles.
    fn sync_legs(&mut self, map: &mut MapWidgetSystem, now: DateTime<Utc>) {
        self.legs_at = Some(Instant::now());
        if self.legs.is_empty() && !matches!(self.selection, Some(Selection::Pilot(_))) {
            return;
        }
        let paths = map.paths_mut();
        for key in self.legs.drain(..) {
            let _ = paths.delete_path(key);
        }
        let Some(Selection::Pilot(callsign)) = &self.selection else {
            return;
        };
        let Some(p) = self.pilot(callsign) else {
            return;
        };
        if !self.on {
            return;
        }
        let here = match self.tracked.get(callsign) {
            Some(t) => t.pose(p, now).0,
            None => p.position_at(now),
        };
        let mut legs = Vec::new();
        if let Some(dep) = self.locate(&p.departure) {
            add_arc(paths, dep, here, SELECTED_COLOUR, &mut legs);
        }
        if let Some(arr) = self.locate(&p.arrival) {
            add_arc(paths, here, arr, REMAINING_COLOUR, &mut legs);
        }
        self.legs = legs;
    }
}

fn area_selection(area: &Area) -> Selection {
    match &area.airport {
        // An approach area opens its airport, which lists approach too.
        Some(code) if area.kind == AreaKind::Approach || area.kind == AreaKind::Tower => {
            Selection::Airport(code.clone())
        }
        _ => Selection::Area(area.key.clone()),
    }
}

fn stations_line(stations: &[Controller]) -> String {
    stations
        .iter()
        .map(Controller::describe)
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A label in the colour of the area it names, pushed away from the map's
/// own brightness so it reads over the fill: lighter on dark maps, darker
/// on light ones.
fn legible(c: Color, dark_map: bool) -> Color {
    let shift = |v: f32| {
        if dark_map {
            v + (1.0 - v) * 0.35
        } else {
            v * 0.55
        }
    };
    Color::from_rgb(shift(c.r), shift(c.g), shift(c.b))
}

fn locate(spy: Option<&Spy>, db: Option<&Db>, icao: &str) -> Option<(f64, f64)> {
    if let Some(a) = spy.and_then(|s| s.airport_icao(icao)) {
        return Some((a.lat, a.lon));
    }
    find(db?, icao).map(|a| (a.lat, a.lon))
}

/// Finds an airport by its VATSIM code: ICAO, or a US three-letter code
/// (`JFK_TWR`) as its `K` ICAO.
fn find<'a>(db: &'a Db, code: &str) -> Option<&'a lookup::Airport> {
    if code.is_empty() {
        return None;
    }
    db.airport_by_code(code).or_else(|| {
        (code.len() == 3)
            .then(|| db.airport_by_code(&format!("K{code}")))
            .flatten()
    })
}

/// Draws the great circle from `a` to `b`, split where it crosses the
/// antimeridian so it doesn't streak across the whole map.
fn add_arc(
    paths: &mut PathSystem,
    a: (f64, f64),
    b: (f64, f64),
    colour: Color,
    out: &mut Vec<PathKey>,
) {
    let steps = (vatsim::distance_nm(a, b) / 50.0).ceil().clamp(1.0, 128.0) as usize;
    let mut run: Vec<LatitudeLongitude> = Vec::new();
    let mut flush = |run: &mut Vec<LatitudeLongitude>| {
        if run.len() >= 2 {
            if let Ok(key) = paths.add_path(std::mem::take(run), colour, None) {
                out.push(key);
            }
        }
        run.clear();
    };
    let mut last: Option<f64> = None;
    for (lat, lon) in vatsim::great_circle(a, b, steps) {
        if last.is_some_and(|l| (lon - l).abs() > 180.0) {
            flush(&mut run);
        }
        run.push(LatitudeLongitude::new(lat, lon));
        last = Some(lon);
    }
    flush(&mut run);
}

struct Placed {
    airports: Vec<StaffedAirport>,
    areas: Vec<Area>,
    summary: Summary,
}

/// A placed airport: (ICAO, name, lat, lon).
type Place = (String, String, f64, f64);

/// Where every controller goes: centre and flight service onto their FIRs,
/// approach onto its TRACON (or a circle round the airport), airport
/// positions onto the airport's badge.
fn place_controllers(traffic: &Traffic, spy: Option<&Spy>, db: Option<&Db>) -> Placed {
    let mut summary = Summary::default();
    let mut areas: BTreeMap<String, Area> = BTreeMap::new();
    let mut airports: BTreeMap<String, (Place, Vec<&Controller>)> = BTreeMap::new();

    let airport = |code: &str| -> Option<Place> {
        if let Some(a) = spy.and_then(|s| s.airport(code)) {
            return Some((a.icao.clone(), a.name.clone(), a.lat, a.lon));
        }
        let a = find(db?, code)?;
        Some((a.primary().to_string(), a.name.clone(), a.lat, a.lon))
    };

    for c in &traffic.controllers {
        let on_airband = c
            .frequency
            .trim()
            .parse::<f64>()
            .is_ok_and(|f| AIRBAND_MHZ.contains(&f));
        if !on_airband && c.facility != Facility::Atis {
            continue;
        }
        let callsign = vatspy::normalise(&c.callsign);
        let prefix = c.prefix();
        match c.facility {
            Facility::Centre | Facility::Flight => {
                summary.area += 1;
                let sectors = spy.map(|s| s.sectors_for(&callsign)).unwrap_or_default();
                if sectors.is_empty() {
                    summary.unplaced += 1;
                }
                for m in sectors {
                    let kind = if m.upper || c.facility == Facility::Flight {
                        AreaKind::Upper
                    } else {
                        AreaKind::Fir
                    };
                    let area = areas.entry(m.key.clone()).or_insert_with(|| Area {
                        key: m.key.clone(),
                        kind,
                        code: m.code.clone(),
                        name: m.name.clone(),
                        airport: None,
                        label: m
                            .parts
                            .iter()
                            .find_map(|b| b.label)
                            .unwrap_or_else(|| centroid(&m.parts[0].rings[0])),
                        shape: Shape::Rings(
                            m.parts
                                .iter()
                                .flat_map(|b| b.rings.iter().cloned())
                                .collect(),
                        ),
                        stations: Vec::new(),
                    });
                    // A FIR's own centre outranks the upper area over it.
                    if kind == AreaKind::Fir && area.kind == AreaKind::Upper {
                        area.kind = AreaKind::Fir;
                        area.code = m.code;
                        area.name = m.name;
                    }
                    area.stations.push(c.clone());
                }
            }
            Facility::Approach | Facility::Tower => {
                let approach = c.facility == Facility::Approach;
                let tracon = spy.and_then(|s| s.tracon_for(&callsign, approach));
                let place = airport(prefix).or_else(|| {
                    let a = spy?.tracon_airport(tracon?, &callsign)?;
                    Some((a.icao.clone(), a.name.clone(), a.lat, a.lon))
                });
                let shape = match (tracon, &place) {
                    (Some(t), _) => Some((
                        format!("T:{}:{}", t.id, approach),
                        t.id.clone(),
                        t.name.clone(),
                        t.label.unwrap_or_else(|| centroid(&t.rings[0])),
                        Shape::Rings(t.rings.clone()),
                    )),
                    (None, Some((icao, name, lat, lon))) if approach => Some((
                        format!("C:{icao}"),
                        icao.clone(),
                        format!("{name} Approach"),
                        vatsim::destination((*lat, *lon), 0.0, APPROACH_RING_NM),
                        Shape::Circle((*lat, *lon)),
                    )),
                    _ => None,
                };
                let drawn = shape.is_some();
                if let Some((key, code, name, label, shape)) = shape {
                    let area = areas.entry(key.clone()).or_insert_with(|| Area {
                        key,
                        kind: if approach {
                            AreaKind::Approach
                        } else {
                            AreaKind::Tower
                        },
                        code,
                        name,
                        airport: place.as_ref().map(|p| p.0.clone()),
                        label,
                        shape,
                        stations: Vec::new(),
                    });
                    area.stations.push(c.clone());
                }
                match place {
                    Some(place) => airports
                        .entry(place.0.clone())
                        .or_insert_with(|| (place, Vec::new()))
                        .1
                        .push(c),
                    None if !drawn => summary.unplaced += 1,
                    None => {}
                }
            }
            Facility::Delivery | Facility::Ground | Facility::Atis => match airport(prefix) {
                Some(place) => airports
                    .entry(place.0.clone())
                    .or_insert_with(|| (place, Vec::new()))
                    .1
                    .push(c),
                None => summary.unplaced += 1,
            },
        }
    }

    let airports: Vec<StaffedAirport> = airports
        .into_values()
        .map(|((code, name, lat, lon), mut stations)| {
            stations.sort_by(|a, b| {
                a.facility
                    .cmp(&b.facility)
                    .then(a.callsign.cmp(&b.callsign))
            });
            let mut letters: Vec<char> = stations.iter().map(|c| c.facility.letter()).collect();
            letters.dedup();
            let mask = stations
                .iter()
                .filter_map(|c| tile(c.facility))
                .fold(0, |m, t| m | t.bit());
            StaffedAirport {
                code,
                name,
                lat,
                lon,
                letters: letters
                    .iter()
                    .map(char::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
                mask,
                stations: stations.into_iter().cloned().collect(),
            }
        })
        .collect();
    let areas: Vec<Area> = areas.into_values().collect();
    summary.airports = airports.len();
    summary.areas = areas.len();
    Placed {
        airports,
        areas,
        summary,
    }
}

fn tile(facility: Facility) -> Option<Tile> {
    match facility {
        Facility::Delivery => Some(Tile::Delivery),
        Facility::Ground => Some(Tile::Ground),
        Facility::Tower => Some(Tile::Tower),
        Facility::Atis => Some(Tile::Atis),
        _ => None,
    }
}

/// The average of a ring's points: good enough to hang a label on.
fn centroid(ring: &[(f64, f64)]) -> (f64, f64) {
    let n = ring.len().max(1) as f64;
    let (lat, lon) = ring
        .iter()
        .fold((0.0, 0.0), |(a, b), &(la, lo)| (a + la, b + lo));
    (lat / n, lon / n)
}

fn heading_bucket(heading: f64) -> u16 {
    let steps = (360.0 / HEADING_STEP) as u16;
    ((heading.rem_euclid(360.0) / HEADING_STEP).round() as u16) % steps
}

fn symbol(cache: &mut HashMap<Sym, WaypointSymbol>, sym: Sym) -> WaypointSymbol {
    cache
        .entry(sym)
        .or_insert_with(|| WaypointSymbol::image(Bytes::from(render(sym))))
        .clone()
}

fn render(sym: Sym) -> Vec<u8> {
    match sym {
        // Flat silhouettes with a thin dark edge: readable in a crowd
        // without the halo that marks your own aircraft.
        Sym::Plane {
            bucket,
            class,
            tint,
        } => {
            let heading = bucket as f64 * HEADING_STEP;
            let (fill, grow, rim_px) = match tint {
                Tint::Airborne => (AIRBORNE_COLOUR, 1.0, 0.7),
                Tint::Ground => (GROUND_COLOUR, 0.9, 0.7),
                Tint::Phase(group) => (group_colour(group), 1.0, 0.7),
                Tint::Selected => (SELECTED_COLOUR, 1.2, 1.0),
            };
            radar_symbols::aircraft_png(class, heading, fill, style::BASE, rim_px, grow)
        }
        Sym::Badge(mask) => radar_symbols::badge_png(mask),
        Sym::Blank => radar_symbols::blank_png(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pilot(callsign: &str, gs: u32, alt: i32, dep: &str, arr: &str) -> Pilot {
        Pilot {
            cid: 0,
            name: String::new(),
            callsign: callsign.into(),
            lat: 51.47,
            lon: -0.45,
            altitude_ft: alt,
            ground_speed: gs,
            heading: 90.0,
            squawk: String::new(),
            logon: None,
            updated: Some(Utc::now()),
            aircraft: String::new(),
            wake: None,
            departure: dep.into(),
            arrival: arr.into(),
            alternate: String::new(),
            rules: String::new(),
            cruise: String::new(),
            route: String::new(),
        }
    }

    fn station(callsign: &str, facility: Facility, frequency: &str) -> Controller {
        Controller {
            cid: 0,
            name: String::new(),
            callsign: callsign.into(),
            frequency: frequency.into(),
            facility,
            rating: 0,
            logon: None,
            atis_code: None,
            text: Vec::new(),
        }
    }

    #[test]
    fn vertical_speed_from_successive_reports() {
        let mut layer = Layer::new(true, false);
        let mut p = pilot("BAW1", 300, 10_000, "", "");
        let t0 = Utc::now() - chrono::Duration::seconds(30);
        p.updated = Some(t0);
        layer.ingest(Arc::new(Traffic {
            pilots: vec![p.clone()],
            controllers: vec![],
        }));
        assert_eq!(layer.status("BAW1").unwrap().vertical_fpm, None);

        p.altitude_ft = 10_500;
        p.updated = Some(t0 + chrono::Duration::seconds(15));
        layer.ingest(Arc::new(Traffic {
            pilots: vec![p.clone()],
            controllers: vec![],
        }));
        let s = layer.status("BAW1").unwrap();
        assert_eq!(s.vertical_fpm.map(f64::round), Some(2000.0));
        assert_eq!(s.phase, Phase::Climbing);

        // The same report again changes nothing.
        layer.ingest(Arc::new(Traffic {
            pilots: vec![p],
            controllers: vec![],
        }));
        assert_eq!(
            layer.status("BAW1").unwrap().vertical_fpm.map(f64::round),
            Some(2000.0)
        );
    }

    #[test]
    fn new_reports_glide_and_carry_the_turn() {
        let mut layer = Layer::new(true, false);
        let mut p = pilot("BAW1", 360, 30_000, "", "");
        let t0 = Utc::now() - chrono::Duration::seconds(16);
        p.updated = Some(t0);
        let feed = |p: &Pilot| {
            Arc::new(Traffic {
                pilots: vec![p.clone()],
                controllers: vec![],
            })
        };
        layer.ingest(feed(&p));
        // Pretend it is drawn, as sync would have done.
        layer.tracked.get_mut("BAW1").unwrap().key = Some(WaypointKey::default());
        let now = Utc::now();
        let shown = layer.tracked["BAW1"].pose(&p, now);

        // Fifteen seconds on it reports 30° right and a little off track.
        p.heading = 120.0;
        p.lat += 0.01;
        p.updated = Some(t0 + chrono::Duration::seconds(15));
        layer.ingest(feed(&p));
        let t = &layer.tracked["BAW1"];
        assert!((t.turn_dps - 2.0).abs() < 1e-9, "{}", t.turn_dps);
        // Straight after the report it is still where it was drawn...
        let (at, heading) = t.pose(&p, now);
        assert!(vatsim::distance_nm(at, shown.0) < 0.05, "{at:?} {shown:?}");
        assert!(wrap180(heading - shown.1).abs() < 1.0);
        // ...and a few seconds later it is on the new prediction.
        let later = now + chrono::Duration::seconds(4);
        let (at, heading) = t.pose(&p, later);
        let (want, want_heading) = p.pose_at(later, t.turn_dps);
        assert!(vatsim::distance_nm(at, want) < 0.01);
        assert!(wrap180(heading - want_heading).abs() < 0.5);
    }

    #[test]
    fn controllers_without_sector_data_are_counted_not_drawn() {
        let traffic = Traffic {
            pilots: vec![],
            controllers: vec![
                station("LON_S_CTR", Facility::Centre, "129.425"),
                station("EGLL_TWR", Facility::Tower, "118.500"),
                // Off the airband: an observer-ish login, ignored.
                station("EGLL_GND", Facility::Ground, "199.998"),
            ],
        };
        let placed = place_controllers(&traffic, None, None);
        assert_eq!(placed.summary.area, 1);
        assert!(placed.areas.is_empty());
        assert!(placed.airports.is_empty());
        assert_eq!(placed.summary.unplaced, 2);
    }

    #[test]
    fn badge_tiles_follow_the_positions() {
        assert_eq!(tile(Facility::Tower), Some(Tile::Tower));
        assert_eq!(tile(Facility::Approach), None);
        assert_eq!(tile(Facility::Centre), None);
    }

    #[test]
    fn heading_buckets_wrap() {
        assert_eq!(heading_bucket(0.0), 0);
        assert_eq!(heading_bucket(358.0), 0);
        assert_eq!(heading_bucket(94.0), 19);
    }
}
