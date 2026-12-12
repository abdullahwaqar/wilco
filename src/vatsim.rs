//! Live VATSIM traffic and ATC from the network's public data feed: who is
//! flying where, and which positions are staffed. The same JSON every VATSIM
//! radar site reads; no account or key needed.
//!
//! The feed itself updates every 15 seconds; wilco only asks while the Map
//! tab is open with the VATSIM layer on, and moves aircraft along their
//! heading in between so they don't jump.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;

const DATA_URL: &str = "https://data.vatsim.net/v3/vatsim-data.json";

/// How often to refresh while the layer is on: the feed's own update rate.
pub const REFRESH: Duration = Duration::from_secs(15);
/// How often aircraft are moved along between refreshes: often enough to
/// glide rather than step.
pub const TICK: Duration = Duration::from_millis(100);

/// Never dead-reckon further than this past a pilot's last report, so a
/// stalled feed doesn't send aircraft off across the map.
const MAX_EXTRAPOLATE_S: f64 = 60.0;

const EARTH_RADIUS_NM: f64 = 3440.065;

#[derive(Debug, Clone, PartialEq)]
pub struct Pilot {
    pub cid: u64,
    pub name: String,
    pub callsign: String,
    pub lat: f64,
    pub lon: f64,
    pub altitude_ft: i32,
    pub ground_speed: u32,
    pub heading: f64,
    pub squawk: String,
    pub logon: Option<DateTime<Utc>>,
    /// When this position was reported.
    pub updated: Option<DateTime<Utc>>,
    /// From the filed plan; empty without one.
    pub aircraft: String,
    /// ICAO wake category from the filed equipment: L, M, H or J.
    pub wake: Option<char>,
    pub departure: String,
    pub arrival: String,
    pub alternate: String,
    pub rules: String,
    pub cruise: String,
    pub route: String,
}

impl Pilot {
    /// One line for the hover tooltip.
    pub fn describe(&self) -> String {
        let mut parts = vec![self.callsign.clone()];
        if !self.aircraft.is_empty() {
            parts.push(self.aircraft.clone());
        }
        if let Some(leg) = self.leg() {
            parts.push(leg);
        }
        parts.push(altitude(self.altitude_ft));
        parts.push(format!("{} kt", self.ground_speed));
        parts.join(" · ")
    }

    /// "EGLL → KJFK", or `None` without a plan.
    pub fn leg(&self) -> Option<String> {
        if self.departure.is_empty() && self.arrival.is_empty() {
            return None;
        }
        let or_dash = |s: &str| if s.is_empty() { "?" } else { s }.to_string();
        Some(format!(
            "{} → {}",
            or_dash(&self.departure),
            or_dash(&self.arrival)
        ))
    }

    /// Where the aircraft should be by `now` and its heading then, flown on
    /// from its last report at its ground speed, turning at `turn_dps`
    /// degrees a second (positive right) for at most [`TURN_FOR_S`].
    pub fn pose_at(&self, now: DateTime<Utc>, turn_dps: f64) -> ((f64, f64), f64) {
        if self.ground_speed < 5 {
            return ((self.lat, self.lon), self.heading);
        }
        let seconds = self
            .updated
            .map(|t| (now - t).num_milliseconds() as f64 / 1000.0)
            .unwrap_or(0.0)
            .clamp(0.0, MAX_EXTRAPOLATE_S);
        fly(
            (self.lat, self.lon),
            self.heading,
            self.ground_speed as f64,
            turn_dps,
            seconds,
        )
    }

    /// Where the aircraft should be by `now`, flown on from its last report
    /// at its reported heading and ground speed.
    pub fn position_at(&self, now: DateTime<Utc>) -> (f64, f64) {
        if self.ground_speed < 5 {
            return (self.lat, self.lon);
        }
        let seconds = self
            .updated
            .map(|t| (now - t).num_milliseconds() as f64 / 1000.0)
            .unwrap_or(0.0)
            .clamp(0.0, MAX_EXTRAPOLATE_S);
        destination(
            (self.lat, self.lon),
            self.heading,
            self.ground_speed as f64 * seconds / 3600.0,
        )
    }
}

/// "FL350" at and above the transition, "4500 ft" below it.
pub fn altitude(ft: i32) -> String {
    if ft >= 18_000 {
        format!("FL{:03}", (ft + 50) / 100)
    } else {
        let digits = ft.unsigned_abs().to_string();
        let mut out = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(ch);
        }
        let sign = if ft < 0 { "\u{2212}" } else { "" };
        format!("{sign}{out} ft")
    }
}

/// What a controller position works, from the feed's `facility` number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Facility {
    // In the order badges list them: D G T P A.
    Delivery,
    Ground,
    Tower,
    Approach,
    Atis,
    Centre,
    Flight,
}

impl Facility {
    fn from_feed(n: u8) -> Option<Self> {
        match n {
            1 => Some(Self::Flight),
            2 => Some(Self::Delivery),
            3 => Some(Self::Ground),
            4 => Some(Self::Tower),
            5 => Some(Self::Approach),
            6 => Some(Self::Centre),
            // 0 is an observer: not controlling anything.
            _ => None,
        }
    }

    /// The letter radar sites use on airport badges.
    pub fn letter(self) -> char {
        match self {
            Self::Delivery => 'D',
            Self::Ground => 'G',
            Self::Tower => 'T',
            Self::Approach => 'P',
            Self::Atis => 'A',
            Self::Centre => 'C',
            Self::Flight => 'F',
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Delivery => "Delivery",
            Self::Ground => "Ground",
            Self::Tower => "Tower",
            Self::Approach => "Approach",
            Self::Atis => "ATIS",
            Self::Centre => "Centre",
            Self::Flight => "Flight service",
        }
    }

    /// Works an airport rather than an area.
    pub fn is_local(self) -> bool {
        !matches!(self, Self::Centre | Self::Flight)
    }
}

/// VATSIM controller rating names, from the feed's `rating` number.
pub fn rating(n: u8) -> &'static str {
    match n {
        1 => "OBS",
        2 => "S1",
        3 => "S2",
        4 => "S3",
        5 => "C1",
        6 => "C2",
        7 => "C3",
        8 => "I1",
        9 => "I2",
        10 => "I3",
        11 => "SUP",
        12 => "ADM",
        _ => "",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    pub cid: u64,
    pub name: String,
    pub callsign: String,
    pub frequency: String,
    pub facility: Facility,
    pub rating: u8,
    pub logon: Option<DateTime<Utc>>,
    pub atis_code: Option<String>,
    /// The controller info or ATIS text, a line per entry.
    pub text: Vec<String>,
}

impl Controller {
    /// The airport or area code the callsign starts with: `EGLL` in
    /// `EGLL_N_TWR`.
    pub fn prefix(&self) -> &str {
        self.callsign.split('_').next().unwrap_or("")
    }

    pub fn describe(&self) -> String {
        match &self.atis_code {
            Some(code) => format!("{} {} · info {code}", self.callsign, self.frequency),
            None => format!("{} {}", self.callsign, self.frequency),
        }
    }
}

#[derive(Debug, Default)]
pub struct Traffic {
    pub pilots: Vec<Pilot>,
    pub controllers: Vec<Controller>,
}

// --- Flight phase -------------------------------------------------------------

/// Below this an aircraft is taken to be on the ground. The feed has no
/// on-ground flag; takeoff and landing rolls read as departing and arriving.
const GROUND_KT: u32 = 40;
/// On the ground within this of an airport counts as at that airport.
const AT_FIELD_NM: f64 = 8.0;
/// Airborne within this of the departure or arrival counts as departing or
/// arriving rather than en route.
const TERMINAL_NM: f64 = 40.0;
/// Climbing or descending faster than this, in feet per minute.
const LEVEL_FPM: f64 = 400.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    AtGate,
    TaxiOut,
    Departing,
    Climbing,
    Cruising,
    Descending,
    Arriving,
    TaxiIn,
    Arrived,
    /// On the ground away from its planned airports, or without a plan.
    Parked,
    Taxiing,
}

/// What a phase is coloured by on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Ground,
    Departing,
    EnRoute,
    Arriving,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::AtGate => "At the gate",
            Self::TaxiOut => "Taxiing out",
            Self::Departing => "Departing",
            Self::Climbing => "Climbing",
            Self::Cruising => "En route",
            Self::Descending => "Descending",
            Self::Arriving => "Arriving",
            Self::TaxiIn => "Taxiing in",
            Self::Arrived => "Arrived",
            Self::Parked => "On the ground",
            Self::Taxiing => "Taxiing",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Self::AtGate | Self::TaxiOut | Self::TaxiIn | Self::Arrived => Group::Ground,
            Self::Parked | Self::Taxiing => Group::Ground,
            Self::Departing | Self::Climbing => Group::Departing,
            Self::Cruising => Group::EnRoute,
            Self::Descending | Self::Arriving => Group::Arriving,
        }
    }
}

/// Works out the phase from speed, vertical speed (if two reports are in)
/// and distance to the planned airports (if they are known).
pub fn phase(
    ground_speed: u32,
    vertical_fpm: Option<f64>,
    to_departure_nm: Option<f64>,
    to_arrival_nm: Option<f64>,
) -> Phase {
    // Nearer the arrival than the departure. A local flight (same field
    // both ends) counts as the departure side.
    let arrival_side = match (to_departure_nm, to_arrival_nm) {
        (Some(d), Some(a)) => a < d,
        (None, Some(_)) => true,
        _ => false,
    };
    let near = |d: Option<f64>, limit: f64| d.is_some_and(|d| d <= limit);
    let moving = ground_speed >= 5;

    if ground_speed < GROUND_KT {
        return if arrival_side && near(to_arrival_nm, AT_FIELD_NM) {
            if moving {
                Phase::TaxiIn
            } else {
                Phase::Arrived
            }
        } else if near(to_departure_nm, AT_FIELD_NM) {
            if moving {
                Phase::TaxiOut
            } else {
                Phase::AtGate
            }
        } else if moving {
            Phase::Taxiing
        } else {
            Phase::Parked
        };
    }

    if !arrival_side && near(to_departure_nm, TERMINAL_NM) {
        return Phase::Departing;
    }
    if arrival_side && near(to_arrival_nm, TERMINAL_NM) {
        return Phase::Arriving;
    }
    match vertical_fpm {
        Some(vs) if vs >= LEVEL_FPM => Phase::Climbing,
        Some(vs) if vs <= -LEVEL_FPM => Phase::Descending,
        _ => Phase::Cruising,
    }
}

// --- Geometry -----------------------------------------------------------------

/// Great-circle distance in nautical miles.
pub fn distance_nm(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dla = la2 - la1;
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_NM * h.sqrt().min(1.0).asin()
}

/// The point `nm` out from `from` on true bearing `bearing`.
pub fn destination(from: (f64, f64), bearing: f64, nm: f64) -> (f64, f64) {
    let d = nm / EARTH_RADIUS_NM;
    let (la, lo, b) = (
        from.0.to_radians(),
        from.1.to_radians(),
        bearing.to_radians(),
    );
    let la2 = (la.sin() * d.cos() + la.cos() * d.sin() * b.cos()).asin();
    let lo2 = lo + (b.sin() * d.sin() * la.cos()).atan2(d.cos() - la.sin() * la2.sin());
    (la2.to_degrees(), normalise_lon(lo2.to_degrees()))
}

/// A turn seen between two reports is assumed to go on this long at most;
/// most turns are over by then and the aircraft rolls out.
pub const TURN_FOR_S: f64 = 20.0;

/// Flies from `from` on `heading` at `speed_kt` for `seconds`, turning at
/// `turn_dps` degrees a second for the first [`TURN_FOR_S`] of them and
/// straight after. Returns the position and the heading there.
pub fn fly(
    from: (f64, f64),
    heading: f64,
    speed_kt: f64,
    turn_dps: f64,
    seconds: f64,
) -> ((f64, f64), f64) {
    let speed = speed_kt / 3600.0; // NM a second
    let turning = seconds.min(TURN_FOR_S);
    let (mut at, mut hdg) = (from, heading);
    if turn_dps.abs() > 0.05 && turning > 0.0 {
        // A constant-rate turn is an arc: integrate the velocity in closed form.
        let w = turn_dps.to_radians();
        let (h0, h1) = (hdg.to_radians(), (hdg + turn_dps * turning).to_radians());
        let east = speed / w * (h0.cos() - h1.cos());
        let north = speed / w * (h1.sin() - h0.sin());
        at = destination(at, east.atan2(north).to_degrees(), east.hypot(north));
        hdg += turn_dps * turning;
    } else {
        at = destination(at, hdg, speed * turning);
    }
    let straight = seconds - turning;
    if straight > 0.0 {
        at = destination(at, hdg, speed * straight);
    }
    (at, hdg.rem_euclid(360.0))
}

/// `steps + 1` points along the great circle from `a` to `b`.
pub fn great_circle(a: (f64, f64), b: (f64, f64), steps: usize) -> Vec<(f64, f64)> {
    let to_vec = |(la, lo): (f64, f64)| {
        let (la, lo) = (la.to_radians(), lo.to_radians());
        [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()]
    };
    let (p, q) = (to_vec(a), to_vec(b));
    let omega = distance_nm(a, b) / EARTH_RADIUS_NM;
    if omega < 1e-9 || steps == 0 {
        return vec![a, b];
    }
    (0..=steps)
        .map(|i| {
            let t = i as f64 / steps as f64;
            let (s0, s1) = (
                ((1.0 - t) * omega).sin() / omega.sin(),
                (t * omega).sin() / omega.sin(),
            );
            let v: Vec<f64> = (0..3).map(|k| s0 * p[k] + s1 * q[k]).collect();
            (
                v[2].atan2(v[0].hypot(v[1])).to_degrees(),
                v[1].atan2(v[0]).to_degrees(),
            )
        })
        .collect()
}

fn normalise_lon(lon: f64) -> f64 {
    (lon + 540.0).rem_euclid(360.0) - 180.0
}

// --- Feed --------------------------------------------------------------------

#[derive(Deserialize)]
struct Feed {
    #[serde(default)]
    pilots: Vec<FeedPilot>,
    #[serde(default)]
    controllers: Vec<FeedController>,
    #[serde(default)]
    atis: Vec<FeedController>,
}

#[derive(Deserialize)]
struct FeedPilot {
    #[serde(default)]
    cid: u64,
    #[serde(default)]
    name: String,
    callsign: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    altitude: f64,
    #[serde(default)]
    groundspeed: f64,
    #[serde(default)]
    heading: f64,
    #[serde(default)]
    transponder: Option<String>,
    #[serde(default)]
    logon_time: Option<String>,
    #[serde(default)]
    last_updated: Option<String>,
    #[serde(default)]
    flight_plan: Option<FeedPlan>,
}

#[derive(Deserialize, Default)]
struct FeedPlan {
    #[serde(default)]
    flight_rules: Option<String>,
    #[serde(default)]
    aircraft_short: Option<String>,
    /// ICAO form, e.g. `B738/M-SDE2FGIRWY/LB1`.
    #[serde(default)]
    aircraft: Option<String>,
    #[serde(default)]
    departure: Option<String>,
    #[serde(default)]
    arrival: Option<String>,
    #[serde(default)]
    alternate: Option<String>,
    #[serde(default)]
    altitude: Option<String>,
    #[serde(default)]
    route: Option<String>,
}

#[derive(Deserialize)]
struct FeedController {
    #[serde(default)]
    cid: u64,
    #[serde(default)]
    name: String,
    callsign: String,
    #[serde(default)]
    frequency: String,
    #[serde(default)]
    facility: u8,
    #[serde(default)]
    rating: u8,
    #[serde(default)]
    logon_time: Option<String>,
    #[serde(default)]
    atis_code: Option<String>,
    #[serde(default)]
    text_atis: Option<Vec<String>>,
}

pub async fn fetch() -> Result<Arc<Traffic>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let body = client
        .get(DATA_URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| format!("VATSIM: {e}"))?
        .bytes()
        .await
        .map_err(|e| format!("VATSIM: {e}"))?;
    // Parsing a few MB of JSON is worth keeping off the UI thread.
    tokio::task::spawn_blocking(move || parse(&body))
        .await
        .map_err(|e| e.to_string())?
        .map(Arc::new)
}

/// The wake category after the type in an ICAO equipment string.
fn wake(equipment: &str) -> Option<char> {
    let after = equipment.split('/').nth(1)?.trim_start();
    let c = after.chars().next()?.to_ascii_uppercase();
    matches!(c, 'L' | 'M' | 'H' | 'J').then_some(c)
}

fn time(s: Option<String>) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s?.trim())
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

fn parse(body: &[u8]) -> Result<Traffic, String> {
    let feed: Feed = serde_json::from_slice(body).map_err(|e| format!("VATSIM feed: {e}"))?;
    let code = |s: Option<String>| s.unwrap_or_default().trim().to_ascii_uppercase();
    let plain = |s: Option<String>| s.unwrap_or_default().trim().to_string();
    let pilots = feed
        .pilots
        .into_iter()
        .map(|p| {
            let plan = p.flight_plan.unwrap_or_default();
            Pilot {
                cid: p.cid,
                name: p.name.trim().to_string(),
                callsign: p.callsign,
                lat: p.latitude,
                lon: p.longitude,
                altitude_ft: p.altitude.round() as i32,
                ground_speed: p.groundspeed.max(0.0).round() as u32,
                heading: p.heading,
                squawk: plain(p.transponder),
                logon: time(p.logon_time),
                updated: time(p.last_updated),
                wake: plan.aircraft.as_deref().and_then(wake),
                aircraft: code(plan.aircraft_short),
                departure: code(plan.departure),
                arrival: code(plan.arrival),
                alternate: code(plan.alternate),
                rules: code(plan.flight_rules),
                cruise: plain(plan.altitude),
                route: plain(plan.route),
            }
        })
        .collect();
    let station = |c: FeedController, facility: Facility| Controller {
        cid: c.cid,
        name: c.name.trim().to_string(),
        callsign: c.callsign,
        frequency: c.frequency,
        facility,
        rating: c.rating,
        logon: time(c.logon_time),
        atis_code: c.atis_code.filter(|s| !s.trim().is_empty()),
        text: c
            .text_atis
            .unwrap_or_default()
            .into_iter()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect(),
    };
    let stations = feed
        .controllers
        .into_iter()
        .filter_map(|c| Facility::from_feed(c.facility).map(|f| station(c, f)));
    let atis = feed.atis.into_iter().map(|c| station(c, Facility::Atis));
    #[allow(unused_mut)]
    let mut traffic = Traffic {
        pilots,
        controllers: stations.chain(atis).collect(),
    };
    #[cfg(debug_assertions)]
    if std::env::var_os("WILCO_DEMO_ANONYMOUS").is_some() {
        anonymise(&mut traffic);
    }
    Ok(traffic)
}

/// Debug builds only: `WILCO_DEMO_ANONYMOUS=1` swaps every member's name and
/// CID for placeholders, and drops controller remarks (which often carry
/// feedback links or names), so screenshots of live traffic for the README
/// don't publish real people's details. ATIS text is kept.
#[cfg(debug_assertions)]
fn anonymise(traffic: &mut Traffic) {
    for (i, p) in traffic.pilots.iter_mut().enumerate() {
        p.name = "VATSIM pilot".into();
        p.cid = 1_000_000 + i as u64;
    }
    for (i, c) in traffic.controllers.iter_mut().enumerate() {
        c.name = "VATSIM controller".into();
        c.cid = 1_500_000 + i as u64;
        if c.facility != Facility::Atis {
            c.text.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "general": {"update_timestamp": "2026-12-09T12:00:00Z"},
        "pilots": [
            {"cid": 1, "name": "A Pilot", "callsign": "BAW123", "latitude": 51.47, "longitude": -0.45,
             "altitude": 35012, "groundspeed": 452, "heading": 270, "transponder": "2200",
             "last_updated": "2026-12-09T11:59:55.1234567Z",
             "flight_plan": {"aircraft_short": "a35k", "aircraft": "A35K/H-SDE3FGHIJ2J3J5M1RWXY/LB1D1", "departure": "EGLL", "arrival": "KJFK",
                             "flight_rules": "I", "altitude": "37000", "route": "CPT UL9 STU"}},
            {"callsign": "N123AB", "latitude": 40.0, "longitude": -74.0,
             "altitude": 2500, "groundspeed": 110, "heading": 90, "flight_plan": null}
        ],
        "controllers": [
            {"callsign": "EGLL_N_TWR", "frequency": "118.700", "facility": 4, "rating": 3,
             "text_atis": ["Heathrow Tower", " "]},
            {"callsign": "LON_S_CTR", "frequency": "129.425", "facility": 6},
            {"callsign": "JOHN_OBS", "frequency": "199.998", "facility": 0}
        ],
        "atis": [
            {"callsign": "EGLL_ATIS", "frequency": "128.075", "facility": 4, "atis_code": "K"}
        ]
    }"#;

    #[test]
    fn parses_pilots_and_stations() {
        let t = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(t.pilots.len(), 2);
        assert_eq!(t.pilots[0].aircraft, "A35K");
        assert_eq!(t.pilots[0].wake, Some('H'));
        assert_eq!(t.pilots[1].wake, None);
        assert_eq!(t.pilots[0].route, "CPT UL9 STU");
        assert!(t.pilots[0].updated.is_some());
        assert_eq!(
            t.pilots[0].describe(),
            "BAW123 · A35K · EGLL → KJFK · FL350 · 452 kt"
        );
        assert_eq!(t.pilots[1].describe(), "N123AB · 2,500 ft · 110 kt");

        // The observer is dropped; ATIS comes from its own list.
        let calls: Vec<_> = t.controllers.iter().map(|c| c.callsign.as_str()).collect();
        assert_eq!(calls, ["EGLL_N_TWR", "LON_S_CTR", "EGLL_ATIS"]);
        assert_eq!(t.controllers[0].prefix(), "EGLL");
        assert_eq!(t.controllers[0].text, ["Heathrow Tower"]);
        assert_eq!(rating(t.controllers[0].rating), "S2");
        assert_eq!(t.controllers[2].facility, Facility::Atis);
        assert_eq!(t.controllers[2].describe(), "EGLL_ATIS 128.075 · info K");
    }

    #[test]
    fn phases() {
        use Phase::*;
        // On the ground at either end.
        assert_eq!(phase(0, None, Some(0.5), Some(3000.0)), AtGate);
        assert_eq!(phase(15, None, Some(1.0), Some(3000.0)), TaxiOut);
        assert_eq!(phase(15, None, Some(3000.0), Some(1.0)), TaxiIn);
        assert_eq!(phase(0, None, Some(3000.0), Some(1.0)), Arrived);
        assert_eq!(phase(0, None, None, None), Parked);
        // A pattern flight: same field both ends reads as the departure.
        assert_eq!(phase(0, None, Some(0.2), Some(0.2)), AtGate);
        // Airborne near the ends.
        assert_eq!(
            phase(160, Some(2000.0), Some(10.0), Some(3000.0)),
            Departing
        );
        assert_eq!(phase(160, Some(-800.0), Some(3000.0), Some(20.0)), Arriving);
        // En route by vertical speed.
        assert_eq!(
            phase(450, Some(1500.0), Some(200.0), Some(2000.0)),
            Climbing
        );
        assert_eq!(
            phase(450, Some(-1500.0), Some(2000.0), Some(150.0)),
            Descending
        );
        assert_eq!(phase(450, Some(0.0), Some(1000.0), Some(1000.5)), Cruising);
        assert_eq!(phase(450, None, None, None), Cruising);
    }

    #[test]
    fn geometry() {
        // London to New York is about 3000 NM.
        let d = distance_nm((51.47, -0.45), (40.64, -73.78));
        assert!((2980.0..3010.0).contains(&d), "{d}");
        // 60 NM due north is one degree of latitude.
        let (lat, lon) = destination((10.0, 20.0), 0.0, 60.0);
        assert!((lat - 11.0).abs() < 0.01 && (lon - 20.0).abs() < 1e-9);
        // Across the antimeridian wraps.
        let (_, lon) = destination((0.0, 179.9), 90.0, 30.0);
        assert!(lon < -179.0, "{lon}");
        let arc = great_circle((51.47, -0.45), (40.64, -73.78), 10);
        assert_eq!(arc.len(), 11);
        assert!((arc[10].1 + 73.78).abs() < 1e-6);
        // The great circle bows north of both ends.
        assert!(arc[5].0 > 51.47);
    }

    #[test]
    fn dead_reckons_from_the_last_report() {
        let t = parse(SAMPLE.as_bytes()).unwrap();
        let p = &t.pilots[0];
        let later = p.updated.unwrap() + chrono::Duration::seconds(8);
        let (lat, lon) = p.position_at(later);
        // 452 kt west for 8 s is ~1 NM.
        let moved = distance_nm((p.lat, p.lon), (lat, lon));
        assert!((0.95..1.05).contains(&moved), "{moved}");
        assert!(lon < p.lon);
        // Capped for a stale report.
        let much_later = p.updated.unwrap() + chrono::Duration::seconds(3600);
        let capped = distance_nm((p.lat, p.lon), p.position_at(much_later));
        assert!(capped < 8.0, "{capped}");
    }

    #[test]
    fn flies_turns_as_arcs() {
        // Straight: 360 kt for 10 s is 1 NM.
        let (at, hdg) = fly((50.0, 0.0), 90.0, 360.0, 0.0, 10.0);
        assert!((distance_nm((50.0, 0.0), at) - 1.0).abs() < 1e-3);
        assert_eq!(hdg, 90.0);
        // A standard-rate (3°/s) half turn at 180 kt takes 60 s; only 20 s
        // of it are flown as a turn, then straight on the new heading.
        let (_, hdg) = fly((50.0, 0.0), 0.0, 180.0, 3.0, 60.0);
        assert!((hdg - 60.0).abs() < 1e-9);
        // A full 20 s at 9°/s is a half circle: back level, 2r across.
        let (at, hdg) = fly((0.0, 0.0), 0.0, 360.0, 9.0, 20.0);
        assert!((hdg - 180.0).abs() < 1e-9);
        let r = 0.1 / 9f64.to_radians(); // NM a second / rad a second
        assert!(at.0.abs() * 60.0 < 0.01, "{at:?}");
        assert!(
            (at.1 * 60.0 - 2.0 * r).abs() < 0.01,
            "{at:?} vs {}",
            2.0 * r
        );
        // Turning left wraps the heading.
        let (_, hdg) = fly((0.0, 0.0), 10.0, 200.0, -2.0, 10.0);
        assert!((hdg - 350.0).abs() < 1e-9);
    }

    /// `VATSIM_SAMPLE=/path/to/vatsim-data.json cargo test -- --ignored`
    #[test]
    #[ignore]
    fn parses_a_real_feed() {
        let path = std::env::var("VATSIM_SAMPLE").expect("VATSIM_SAMPLE");
        let t = parse(&std::fs::read(path).unwrap()).unwrap();
        assert!(!t.pilots.is_empty());
        assert!(t.pilots.iter().all(|p| p.updated.is_some()));
        eprintln!(
            "{} pilots, {} stations",
            t.pilots.len(),
            t.controllers.len()
        );
        eprintln!("{}", t.pilots[0].describe());
    }
}
