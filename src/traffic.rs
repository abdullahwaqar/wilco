//! The VATSIM layer of the Map tab, kept the way VATSpy draws it: every
//! pilot as a plain aircraft coloured by flight phase, staffed airports as
//! badges with a ring where approach is online, and click-to-inspect for
//! both. The selected pilot also gets its flown and remaining legs drawn.
//!
//! Between feed refreshes aircraft are moved along their heading once a
//! second, so the picture stays live without asking VATSIM more often.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use iced::Color;
use map_iced::annotation_system::annotation_support::AnnotationKey;
use map_iced::annotation_system::path_system::{PathKey, PathSystem};
use map_iced::annotation_system::waypoint_system::{Bytes, WaypointKey, WaypointSymbol};
use map_iced::gui_system::map_widget_system::{FocusTarget, MapWidgetSystem};
use map_iced::gui_system::LatitudeLongitude;

use crate::live_map::{self, MapStyle};
use crate::lookup::{Airport, Db};
use crate::style;
use crate::vatsim::{self, Controller, Facility, Group, Phase, Pilot, Traffic};

/// Traffic symbols are pre-rotated in steps of this many degrees.
const HEADING_STEP: f64 = 10.0;
/// A VATSIM pilot this close to the X-Plane aircraft is taken to be you and
/// not drawn twice.
const OWNSHIP_MATCH_NM: f64 = 0.5;
/// Radius of the ring drawn round an airport with approach online.
const APPROACH_RING_NM: f64 = 25.0;
const ZOOM_PILOT_M: f64 = 60_000.0;
const ZOOM_AIRPORT_M: f64 = 40_000.0;

pub const ATC_COLOUR: Color = style::AMBER;
/// The selected pilot's leg still to fly.
const REMAINING_COLOUR: Color = Color::from_rgba(0.86, 0.9, 0.94, 0.6);

pub fn group_colour(group: Group) -> Color {
    match group {
        Group::Ground => iced::color!(0x9a, 0xa7, 0xb5),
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
    /// By the callsign prefix the airport's stations share.
    Airport(String),
    /// Every centre and flight service position online.
    Centres,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Sym {
    Plane {
        bucket: u16,
        group: Group,
        selected: bool,
    },
    Airport,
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
    /// The previous report, for vertical speed.
    altitude_ft: i32,
    seen: Option<DateTime<Utc>>,
}

/// An airport with ATC online.
pub struct StaffedAirport {
    pub prefix: String,
    pub code: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// "D G T A" style list of what is open.
    pub letters: String,
    pub stations: Vec<Controller>,
}

/// Counts for the Map tab's VATSIM caption.
#[derive(Debug, Clone, Copy, Default)]
pub struct Summary {
    pub pilots: usize,
    pub airports: usize,
    /// Centre and flight service positions, which cover areas, not airports.
    pub area: usize,
    /// Airport positions that could not be placed (no codes, or unknown code).
    pub unplaced: usize,
}

pub struct Layer {
    pub on: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub selection: Option<Selection>,
    pub summary: Summary,
    feed: Option<Arc<Traffic>>,
    fetched: Option<Instant>,
    db: Option<Arc<Db>>,
    tracked: HashMap<String, Tracked>,
    /// Markers of pilots who logged off, still to come off the map.
    stale: Vec<WaypointKey>,
    staffed: Vec<StaffedAirport>,
    atc_keys: Vec<(WaypointKey, String)>,
    rings: Vec<(PathKey, String)>,
    legs: Vec<PathKey>,
    symbols: HashMap<Sym, WaypointSymbol>,
}

impl Layer {
    pub fn new(on: bool) -> Self {
        Self {
            on,
            loading: false,
            error: None,
            selection: None,
            summary: Summary::default(),
            feed: None,
            fetched: None,
            db: None,
            tracked: HashMap::new(),
            stale: Vec::new(),
            staffed: Vec::new(),
            atc_keys: Vec::new(),
            rings: Vec::new(),
            legs: Vec::new(),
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
        self.atc_keys.clear();
        self.rings.clear();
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

    pub fn staffed(&self, prefix: &str) -> Option<&StaffedAirport> {
        self.staffed.iter().find(|a| a.prefix == prefix)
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

    /// An airport's name from the code database, if it has one.
    pub fn airport_name(&self, code: &str) -> Option<&str> {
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
                    self.atc_keys
                        .iter()
                        .find(|(key, _)| *key == k)
                        .map(|(_, prefix)| Selection::Airport(prefix.clone()))
                }),
            AnnotationKey::Path(k) => self
                .rings
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, prefix)| Selection::Airport(prefix.clone())),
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
                (self.pilot(callsign)?.position_at(Utc::now()), ZOOM_PILOT_M)
            }
            Selection::Airport(prefix) => {
                let a = self.staffed(prefix)?;
                ((a.lat, a.lon), ZOOM_AIRPORT_M)
            }
            Selection::Centres => return None,
        };
        Some(FocusTarget::around(
            LatitudeLongitude::new(at.0, at.1),
            radius,
        ))
    }

    fn ingest(&mut self, feed: Arc<Traffic>) {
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
                altitude_ft: p.altitude_ft,
                seen: None,
            });
            // Only a new report says anything about vertical speed.
            if p.updated != t.seen {
                if let (Some(before), Some(now)) = (t.seen, p.updated) {
                    let minutes = (now - before).num_milliseconds() as f64 / 60_000.0;
                    if minutes > 0.05 {
                        t.status.vertical_fpm =
                            Some((p.altitude_ft - t.altitude_ft) as f64 / minutes);
                    }
                }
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

    /// Phases and staffed airports, from the feed and the code database.
    fn classify(&mut self) {
        let Some(feed) = self.feed.clone() else {
            return;
        };
        let db = self.db.as_deref();
        for p in &feed.pilots {
            let Some(t) = self.tracked.get_mut(&p.callsign) else {
                continue;
            };
            let to = |code: &str| {
                let a = find(db?, code)?;
                Some(vatsim::distance_nm((p.lat, p.lon), (a.lat, a.lon)))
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
        let (staffed, summary) = staffed_airports(&feed, db);
        self.staffed = staffed;
        self.summary = Summary {
            pilots: self.summary.pilots,
            ..summary
        };
        if let Some(Selection::Airport(prefix)) = &self.selection {
            if self.staffed(prefix).is_none() {
                self.selection = None;
            }
        }
    }

    /// Redraws the layer from the latest feed.
    pub fn sync(&mut self, map: &mut MapWidgetSystem, style: MapStyle, own: Option<(f64, f64)>) {
        let now = Utc::now();
        let selected = match &self.selection {
            Some(Selection::Pilot(c)) => Some(c.clone()),
            _ => None,
        };
        let feed = self.feed.clone();
        let waypoints = map.waypoints_mut();
        for key in self.stale.drain(..) {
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
            let sym = Sym::Plane {
                bucket: heading_bucket(p.heading),
                group: t.status.phase.group(),
                selected: selected.as_deref() == Some(p.callsign.as_str()),
            };
            let symbol = symbol(&mut self.symbols, sym);
            let (lat, lon) = p.position_at(now);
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

        for (key, _) in self.atc_keys.drain(..) {
            let _ = waypoints.delete_waypoint(key);
        }
        if self.on {
            let badge = symbol(&mut self.symbols, Sym::Airport);
            for a in &self.staffed {
                let key = waypoints.add_way_point(
                    badge.clone(),
                    LatitudeLongitude::new(a.lat, a.lon),
                    Some(
                        a.stations
                            .iter()
                            .map(Controller::describe)
                            .collect::<Vec<_>>()
                            .join(" · "),
                    ),
                );
                let text = format!("{} {}", a.code, a.letters);
                let _ = waypoints.set_label(key, Some(style.label(&text, ATC_COLOUR)));
                self.atc_keys.push((key, a.prefix.clone()));
            }
        }

        let paths = map.paths_mut();
        for (key, _) in self.rings.drain(..) {
            let _ = paths.delete_path(key);
        }
        if self.on {
            for a in &self.staffed {
                let approach: Vec<&Controller> = a
                    .stations
                    .iter()
                    .filter(|c| c.facility == Facility::Approach)
                    .collect();
                if approach.is_empty() {
                    continue;
                }
                let ring: Vec<LatitudeLongitude> = (0..=48)
                    .map(|i| {
                        let (lat, lon) =
                            vatsim::destination((a.lat, a.lon), i as f64 * 7.5, APPROACH_RING_NM);
                        LatitudeLongitude::new(lat, lon)
                    })
                    .collect();
                let description = approach
                    .iter()
                    .map(|c| c.describe())
                    .collect::<Vec<_>>()
                    .join(" · ");
                if let Ok(key) = paths.add_path(ring, ATC_COLOUR, Some(description)) {
                    self.rings.push((key, a.prefix.clone()));
                }
            }
        }
        self.sync_legs(map, now);
    }

    /// Moves every aircraft on to where it should be by now.
    pub fn tick(&mut self, map: &mut MapWidgetSystem) {
        let Some(feed) = self.feed.clone().filter(|_| self.on) else {
            return;
        };
        let now = Utc::now();
        let waypoints = map.waypoints_mut();
        for p in feed.pilots.iter().filter(|p| p.ground_speed >= 5) {
            if let Some(key) = self.tracked.get(&p.callsign).and_then(|t| t.key) {
                let (lat, lon) = p.position_at(now);
                let _ = waypoints.update_waypoint_position(key, LatitudeLongitude::new(lat, lon));
            }
        }
        self.sync_legs(map, now);
    }

    /// The selected pilot's flown leg (departure to aircraft) and remaining
    /// leg (aircraft to arrival), as great circles.
    fn sync_legs(&mut self, map: &mut MapWidgetSystem, now: DateTime<Utc>) {
        let paths = map.paths_mut();
        for key in self.legs.drain(..) {
            let _ = paths.delete_path(key);
        }
        let Some(Selection::Pilot(callsign)) = &self.selection else {
            return;
        };
        let (Some(p), Some(db)) = (self.pilot(callsign), self.db.as_deref()) else {
            return;
        };
        if !self.on {
            return;
        }
        let here = p.position_at(now);
        let flown = self
            .status(callsign)
            .map(|s| group_colour(s.phase.group()))
            .unwrap_or(style::TEXT);
        let mut legs = Vec::new();
        if let Some(dep) = find(db, &p.departure) {
            add_arc(paths, (dep.lat, dep.lon), here, flown, &mut legs);
        }
        if let Some(arr) = find(db, &p.arrival) {
            add_arc(paths, here, (arr.lat, arr.lon), REMAINING_COLOUR, &mut legs);
        }
        self.legs = legs;
    }
}

/// Finds an airport by its VATSIM code: ICAO, or a US three-letter code
/// (`JFK_TWR`) as its `K` ICAO.
fn find<'a>(db: &'a Db, code: &str) -> Option<&'a Airport> {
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

/// Groups the airport ATC positions by airport and places each with the
/// code database.
fn staffed_airports(traffic: &Traffic, db: Option<&Db>) -> (Vec<StaffedAirport>, Summary) {
    let mut summary = Summary::default();
    let mut by_prefix: BTreeMap<String, Vec<&Controller>> = BTreeMap::new();
    for c in &traffic.controllers {
        if c.facility.is_local() {
            by_prefix.entry(c.prefix().to_string()).or_default().push(c);
        } else {
            summary.area += 1;
        }
    }
    let mut out = Vec::new();
    for (prefix, mut stations) in by_prefix {
        let Some(airport) = db.and_then(|db| find(db, &prefix)) else {
            summary.unplaced += stations.len();
            continue;
        };
        stations.sort_by(|a, b| {
            a.facility
                .cmp(&b.facility)
                .then(a.callsign.cmp(&b.callsign))
        });
        let mut letters: Vec<char> = stations.iter().map(|c| c.facility.letter()).collect();
        letters.dedup();
        out.push(StaffedAirport {
            prefix,
            code: airport.primary().to_string(),
            name: airport.name.clone(),
            lat: airport.lat,
            lon: airport.lon,
            letters: letters
                .iter()
                .map(char::to_string)
                .collect::<Vec<_>>()
                .join(" "),
            stations: stations.into_iter().cloned().collect(),
        });
    }
    summary.airports = out.len();
    (out, summary)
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
        // Flat silhouettes with a thin dark edge, like VATSpy: readable in a
        // crowd without the halo that marks your own aircraft.
        Sym::Plane {
            bucket,
            group,
            selected,
        } => {
            let colour = group_colour(group);
            let (size, fill, rim, rim_px) = if selected {
                (0.82, Color::WHITE, colour, 2.0)
            } else {
                (0.62, colour, style::BASE, 0.7)
            };
            live_map::aircraft_shape_png(bucket as f64 * HEADING_STEP, size, fill, rim, rim_px)
        }
        Sym::Airport => live_map::square_png(0.2, ATC_COLOUR, style::BASE),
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
            departure: dep.into(),
            arrival: arr.into(),
            alternate: String::new(),
            rules: String::new(),
            cruise: String::new(),
            route: String::new(),
        }
    }

    #[test]
    fn vertical_speed_from_successive_reports() {
        let mut layer = Layer::new(true);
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
    fn heading_buckets_wrap() {
        assert_eq!(heading_bucket(0.0), 0);
        assert_eq!(heading_bucket(356.0), 0);
        assert_eq!(heading_bucket(94.0), 9);
    }
}
