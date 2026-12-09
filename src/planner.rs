//! New flight: the handful of fields that change between flights, a look at
//! the weather and active runways, then a hand-off to SimBrief's own
//! dispatch page with everything filled in.
//!
//! wilco never generates the OFP itself. SimBrief's API for that needs a
//! secret developer key and a web server, neither of which fits a desktop
//! app. Instead the dispatch page opens pre-filled in the browser, the
//! pilot presses Generate there, and wilco polls the public fetcher until
//! the new OFP shows up.
//!
//! Weather comes from aviationweather.gov (METAR, no key). Active runways
//! come from VATSIM ATIS when a controller is online, else from the wind
//! against OurAirports runway data in the code lookup cache.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::Task;
use serde_json::Value;

use crate::lookup::{Db, RunwayEnd};
use crate::ofp::Wind;

const DISPATCH_URL: &str = "https://dispatch.simbrief.com/options/custom";
pub(crate) const METAR_URL: &str = "https://aviationweather.gov/api/data/metar";
pub(crate) const VATSIM_DATA_URL: &str = "https://data.vatsim.net/v3/vatsim-data.json";

/// How often to ask SimBrief whether the new OFP exists yet.
pub const WATCH_INTERVAL: Duration = Duration::from_secs(10);
/// Give up after this long; the pilot may have closed the tab.
pub const WATCH_LIMIT: Duration = Duration::from_secs(20 * 60);

/// Below this the wind says little about which way to take off.
const LIGHT_WIND_KT: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Airline,
    FlightNumber,
    Aircraft,
    Registration,
    Origin,
    Destination,
    Alternate,
    Remarks,
}

impl Field {
    pub fn label(self) -> &'static str {
        match self {
            Field::Airline => "Airline",
            Field::FlightNumber => "Flight number",
            Field::Aircraft => "Aircraft type",
            Field::Registration => "Registration",
            Field::Origin => "Origin",
            Field::Destination => "Destination",
            Field::Alternate => "Alternate",
            Field::Remarks => "Remarks",
        }
    }
}

/// Departure or arrival end of the trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    Dep,
    Arr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Vatsim,
    Ivao,
}

impl Network {
    pub fn label(self) -> &'static str {
        match self {
            Network::Vatsim => "VATSIM",
            Network::Ivao => "IVAO",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Form {
    pub airline: String,
    pub flight_number: String,
    pub aircraft: String,
    pub registration: String,
    pub origin: String,
    pub destination: String,
    /// Blank lets SimBrief pick.
    pub alternate: String,
    /// `None` lets SimBrief pick.
    pub dep_runway: Option<String>,
    pub arr_runway: Option<String>,
    /// ATC remarks (item 18 RMK/), so they reach the network flight plan.
    pub remarks: String,
}

impl Form {
    fn slot(&mut self, field: Field) -> &mut String {
        match field {
            Field::Airline => &mut self.airline,
            Field::FlightNumber => &mut self.flight_number,
            Field::Aircraft => &mut self.aircraft,
            Field::Registration => &mut self.registration,
            Field::Origin => &mut self.origin,
            Field::Destination => &mut self.destination,
            Field::Alternate => &mut self.alternate,
            Field::Remarks => &mut self.remarks,
        }
    }

    pub fn is_blank(&self) -> bool {
        [
            &self.airline,
            &self.flight_number,
            &self.aircraft,
            &self.registration,
            &self.origin,
            &self.destination,
            &self.alternate,
            &self.remarks,
        ]
        .iter()
        .all(|v| v.trim().is_empty())
    }
}

/// An ATIS a VATSIM controller is broadcasting.
#[derive(Debug, Clone)]
pub struct Atis {
    pub callsign: String,
    pub frequency: Option<String>,
    pub code: Option<String>,
    pub text: String,
    /// Runway numbers named for departure and arrival, normalised with
    /// leading zeros stripped ("3", "27L").
    pub dep: Vec<String>,
    pub arr: Vec<String>,
    /// When the controller last changed it.
    pub updated: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, Default)]
pub struct Station {
    pub metar: Option<String>,
    pub atis: Vec<Atis>,
}

impl Station {
    pub fn wind(&self) -> Option<Wind> {
        self.metar.as_deref().and_then(crate::ofp::wind)
    }

    /// Runways the ATIS gives for this leg, across every ATIS at the field.
    pub fn atis_runways(&self, leg: Leg) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for atis in &self.atis {
            let list = match leg {
                Leg::Dep => &atis.dep,
                Leg::Arr => &atis.arr,
            };
            for rwy in list {
                if !out.contains(rwy) {
                    out.push(rwy.clone());
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct WxReport {
    /// The ICAO codes asked for, so a stale answer can be told apart.
    pub asked: Vec<String>,
    pub stations: HashMap<String, Station>,
    /// VATSIM's feed is separate; a failure there still leaves the METARs.
    pub vatsim_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Watch {
    Off,
    /// The dispatch page is open; polling for an OFP newer than `baseline`.
    Waiting {
        started: Instant,
        baseline: Option<String>,
        checking: bool,
        error: Option<String>,
    },
    Found,
    TimedOut,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Edit(Field, String),
    Runway(Leg, Option<String>),
    Swap,
    /// Fill the origin with the last plan's destination.
    StartAt(String),
    Clear,
    RefreshWeather,
    Weather(Result<WxReport, String>),
    StopWatch,
    // Handled by the app.
    Open,
    Prefile(Network),
    DownloadCodes,
    FindCodes,
}

pub struct State {
    pub form: Form,
    pub stations: HashMap<String, Station>,
    /// Codes of the last weather request, in request order.
    pub wx_for: Vec<String>,
    pub wx_loading: bool,
    pub wx_error: Option<String>,
    pub vatsim_error: Option<String>,
    pub wx_at: Option<chrono::DateTime<chrono::Local>>,
    pub watch: Watch,
    prefilled: bool,
}

/// What the last OFP says, for filling a blank form.
#[derive(Debug, Clone, Default)]
pub struct Prefill {
    pub airline: String,
    pub aircraft: String,
    pub registration: String,
}

pub fn valid_icao(code: &str) -> bool {
    code.len() == 4 && code.chars().all(|c| c.is_ascii_alphanumeric())
}

impl State {
    pub fn new() -> Self {
        Self {
            form: Form::default(),
            stations: HashMap::new(),
            wx_for: Vec::new(),
            wx_loading: false,
            wx_error: None,
            vatsim_error: None,
            wx_at: None,
            watch: Watch::Off,
            prefilled: false,
        }
    }

    /// Once per session, a blank form takes the airline, type and
    /// registration of the last plan: the parts that rarely change.
    pub fn prefill(&mut self, from: Prefill) {
        if self.prefilled {
            return;
        }
        self.prefilled = true;
        if !self.form.is_blank() {
            return;
        }
        let clean = |v: String| {
            let v = v.trim().to_ascii_uppercase();
            if v.is_empty() || v == "—" || v == "N/A" || v == "PRIVATE CHARTER" {
                String::new()
            } else {
                v
            }
        };
        self.form.airline = clean(from.airline);
        self.form.aircraft = clean(from.aircraft);
        self.form.registration = clean(from.registration);
    }

    pub fn set(&mut self, field: Field, value: String) -> Task<Msg> {
        let value = match field {
            Field::Remarks => value,
            _ => value.to_ascii_uppercase(),
        };
        *self.form.slot(field) = value;
        match field {
            Field::Origin => self.form.dep_runway = None,
            Field::Destination => self.form.arr_runway = None,
            _ => {}
        }
        if matches!(field, Field::Origin | Field::Destination | Field::Alternate) {
            self.maybe_fetch_weather(false)
        } else {
            Task::none()
        }
    }

    pub fn station(&self, icao: &str) -> Option<&Station> {
        self.stations.get(icao.trim())
    }

    fn wanted(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for code in [
            &self.form.origin,
            &self.form.destination,
            &self.form.alternate,
        ] {
            let code = code.trim().to_ascii_uppercase();
            if valid_icao(&code) && !out.contains(&code) {
                out.push(code);
            }
        }
        out
    }

    /// Fetches weather when a new airport has been typed in full, or always
    /// when `force` is set.
    fn maybe_fetch_weather(&mut self, force: bool) -> Task<Msg> {
        if self.wx_loading {
            return Task::none();
        }
        let wanted = self.wanted();
        if wanted.is_empty() {
            return Task::none();
        }
        let fresh = wanted.iter().all(|c| self.wx_for.contains(c));
        if fresh && !force {
            return Task::none();
        }
        self.wx_loading = true;
        self.wx_error = None;
        Task::perform(fetch_weather(wanted), Msg::Weather)
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Edit(field, value) => self.set(field, value),
            Msg::Runway(leg, rwy) => {
                match leg {
                    Leg::Dep => self.form.dep_runway = rwy,
                    Leg::Arr => self.form.arr_runway = rwy,
                }
                Task::none()
            }
            Msg::Swap => {
                std::mem::swap(&mut self.form.origin, &mut self.form.destination);
                // A departure runway is rarely the right landing runway.
                self.form.dep_runway = None;
                self.form.arr_runway = None;
                Task::none()
            }
            Msg::StartAt(icao) => self.set(Field::Origin, icao),
            Msg::Clear => {
                self.form = Form::default();
                Task::none()
            }
            Msg::RefreshWeather => self.maybe_fetch_weather(true),
            Msg::Weather(outcome) => {
                self.wx_loading = false;
                match outcome {
                    Ok(report) => {
                        for code in &report.asked {
                            self.stations.remove(code);
                        }
                        self.stations.extend(report.stations);
                        self.wx_for = report.asked;
                        self.vatsim_error = report.vatsim_error;
                        self.wx_at = Some(chrono::Local::now());
                    }
                    Err(e) => self.wx_error = Some(e),
                }
                // The airports may have changed while this was in flight.
                self.maybe_fetch_weather(false)
            }
            Msg::StopWatch => {
                self.watch = Watch::Off;
                Task::none()
            }
            Msg::Open | Msg::Prefile(_) | Msg::DownloadCodes | Msg::FindCodes => Task::none(),
        }
    }

    pub fn watching(&self) -> bool {
        matches!(self.watch, Watch::Waiting { .. })
    }
}

// --- SimBrief hand-off ------------------------------------------------------

/// Splits "UAE1" typed into the flight number box into airline and number,
/// when no airline was given separately.
fn split_flight(airline: &str, number: &str) -> (String, String) {
    let airline = airline.trim().to_ascii_uppercase();
    let number = number.trim().to_ascii_uppercase();
    if airline.is_empty() {
        let prefix: String = number.chars().take(3).collect();
        let rest = &number[prefix.len()..];
        if prefix.len() == 3
            && prefix.chars().all(|c| c.is_ascii_alphabetic())
            && !rest.is_empty()
            && rest.starts_with(|c: char| c.is_ascii_digit())
        {
            return (prefix, rest.to_string());
        }
    }
    (airline, number)
}

/// The dispatch page URL with the form filled in. `Err` names what's
/// missing or wrong.
pub fn dispatch_url(form: &Form) -> Result<String, String> {
    let up = |v: &str| v.trim().to_ascii_uppercase();
    let aircraft = up(&form.aircraft);
    let origin = up(&form.origin);
    let destination = up(&form.destination);
    let alternate = up(&form.alternate);

    let mut missing = Vec::new();
    if origin.is_empty() {
        missing.push("origin");
    }
    if destination.is_empty() {
        missing.push("destination");
    }
    if aircraft.is_empty() {
        missing.push("aircraft type");
    }
    if form.flight_number.trim().is_empty() {
        missing.push("flight number");
    }
    if !missing.is_empty() {
        return Err(format!("Fill in the {}.", missing.join(", ")));
    }
    for (label, code) in [("Origin", &origin), ("Destination", &destination)] {
        if !valid_icao(code) {
            return Err(format!("{label} must be a 4-letter ICAO code."));
        }
    }
    if !alternate.is_empty() && alternate != "AUTO" && !valid_icao(&alternate) {
        return Err("Alternate must be a 4-letter ICAO code, or blank for auto.".into());
    }

    let (airline, number) = split_flight(&form.airline, &form.flight_number);
    let mut params: Vec<(&str, String)> =
        vec![("type", aircraft), ("orig", origin), ("dest", destination)];
    if !airline.is_empty() {
        params.push(("airline", airline));
    }
    params.push(("fltnum", number));
    let reg = up(&form.registration);
    if !reg.is_empty() {
        params.push(("reg", reg));
    }
    if !alternate.is_empty() && alternate != "AUTO" {
        params.push(("altn", alternate));
    }
    if let Some(rwy) = &form.dep_runway {
        params.push(("origrwy", rwy.clone()));
    }
    if let Some(rwy) = &form.arr_runway {
        params.push(("destrwy", rwy.clone()));
    }
    let remarks = form.remarks.trim();
    if !remarks.is_empty() {
        // Item 18 remarks go through `acdata`; `manualrmk` would only land
        // on the dispatch sheet. SimBrief honours acdata because `type` is
        // always sent along with it.
        let acdata = serde_json::json!({ "extrarmk": remarks.to_ascii_uppercase() });
        params.push(("acdata", acdata.to_string()));
    }
    reqwest::Url::parse_with_params(DISPATCH_URL, &params)
        .map(String::from)
        .map_err(|e| e.to_string())
}

// --- Weather ----------------------------------------------------------------

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

async fn fetch_weather(codes: Vec<String>) -> Result<WxReport, String> {
    let client = client()?;
    let metar = async {
        let url = reqwest::Url::parse_with_params(METAR_URL, &[("ids", codes.join(","))])
            .map_err(|e| e.to_string())?;
        let response = client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("METAR: {e}"))?;
        // 204 means none of the stations report METARs.
        response.text().await.map_err(|e| format!("METAR: {e}"))
    };
    let vatsim = async {
        let response = client
            .get(VATSIM_DATA_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("VATSIM: {e}"))?;
        response
            .json::<Value>()
            .await
            .map_err(|e| format!("VATSIM: {e}"))
    };
    let (metar, vatsim) = iced::futures::join!(metar, vatsim);
    let metars = parse_metars(&metar?);

    let mut stations: HashMap<String, Station> = HashMap::new();
    for code in &codes {
        stations.insert(
            code.clone(),
            Station {
                metar: metars.get(code).cloned(),
                atis: Vec::new(),
            },
        );
    }
    let vatsim_error = match vatsim {
        Ok(feed) => {
            for atis in parse_atis_feed(&feed) {
                let icao = atis.callsign.split('_').next().unwrap_or("").to_string();
                if let Some(station) = stations.get_mut(&icao) {
                    station.atis.push(atis);
                }
            }
            None
        }
        Err(e) => Some(e),
    };
    Ok(WxReport {
        asked: codes,
        stations,
        vatsim_error,
    })
}

/// aviationweather.gov's raw format: one report per line, each starting
/// with "METAR" or "SPECI" (sometimes omitted) and then the station.
pub(crate) fn parse_metars(body: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in body.lines() {
        let line = line.trim();
        let report = line
            .strip_prefix("METAR ")
            .or_else(|| line.strip_prefix("SPECI "))
            .unwrap_or(line)
            .trim();
        let Some(station) = report.split_whitespace().next() else {
            continue;
        };
        if valid_icao(station) {
            // The newest report comes first.
            out.entry(station.to_string())
                .or_insert_with(|| report.to_string());
        }
    }
    out
}

pub(crate) fn parse_atis_feed(feed: &Value) -> Vec<Atis> {
    let Some(list) = feed.get("atis").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let callsign = entry.get("callsign")?.as_str()?.to_ascii_uppercase();
            let text = match entry.get("text_atis") {
                Some(Value::Array(lines)) => lines
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let code = entry
                .get("atis_code")
                .and_then(Value::as_str)
                .filter(|c| !c.is_empty())
                .map(str::to_string);
            let (dep, arr) = atis_runways(&callsign, &text);
            let updated = entry
                .get("last_updated")
                .and_then(Value::as_str)
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.with_timezone(&chrono::Utc));
            let frequency = entry
                .get("frequency")
                .and_then(Value::as_str)
                .filter(|f| !f.is_empty() && *f != "199.998")
                .map(str::to_string);
            Some(Atis {
                callsign,
                frequency,
                code,
                text,
                dep,
                arr,
                updated,
            })
        })
        .collect()
}

/// "09" and "9" are the same runway; ATIS text often drops the zero.
pub fn normalise_runway(ident: &str) -> String {
    let ident = ident.trim().to_ascii_uppercase();
    let trimmed = ident.trim_start_matches('0');
    if trimmed.is_empty() || !trimmed.starts_with(|c: char| c.is_ascii_digit()) {
        ident
    } else {
        trimmed.to_string()
    }
}

fn runway_token(token: &str) -> Option<String> {
    let digits = token.chars().take_while(char::is_ascii_digit).count();
    let suffix = &token[digits..];
    let number: u32 = token[..digits].parse().ok()?;
    if (1..=36).contains(&number) && matches!(suffix, "" | "L" | "R" | "C") {
        Some(normalise_runway(token))
    } else {
        None
    }
}

/// Pulls runway numbers out of ATIS text and sorts them into departure and
/// arrival by the words around them. Sentences that say neither ("RWY 14
/// IN USE") count for both. A `_D_ATIS` or `_A_ATIS` callsign settles it.
pub fn atis_runways(callsign: &str, text: &str) -> (Vec<String>, Vec<String>) {
    let mut dep = Vec::new();
    let mut arr = Vec::new();
    let only_dep = callsign.contains("_D_");
    let only_arr = callsign.contains("_A_");
    let upper = text.to_ascii_uppercase();

    for sentence in upper.split(['.', ';']) {
        let tokens: Vec<&str> = sentence
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|t| !t.is_empty())
            .collect();
        let says = |words: &[&str]| {
            tokens
                .iter()
                .any(|t| words.iter().any(|w| t.starts_with(w)))
        };
        // Taxi cautions and closures name runways that aren't in use.
        if says(&[
            "CAUTION",
            "HOLD",
            "CLSD",
            "CLOSED",
            "EXITING",
            "INCURSION",
            "NOTAM",
            "WIP",
        ]) {
            continue;
        }
        let mut found = Vec::new();
        let mut capturing = false;
        for token in &tokens {
            // A runway list follows "RWY 27L" and also "VIS APCH 1L, 1R".
            if [
                "RUNWAYS",
                "RUNWAY",
                "RWYS",
                "RWY",
                "RY",
                "APCH",
                "APCHS",
                "APPROACH",
                "APPROACHES",
            ]
            .contains(token)
            {
                capturing = true;
                continue;
            }
            // "RWY27L" or "RY24R" written without a space.
            let glued = ["RWY", "RY"]
                .iter()
                .find_map(|k| token.strip_prefix(k))
                .and_then(runway_token);
            if let Some(r) = glued {
                capturing = true;
                found.push(r);
            } else if capturing {
                if let Some(r) = runway_token(token) {
                    found.push(r);
                } else if !matches!(*token, "AND" | "OR") {
                    capturing = false;
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        let mut is_dep = says(&["DEP", "TKOF", "TAKEOFF", "TAKE"]);
        let mut is_arr = says(&[
            "ARR", "LDG", "LAND", "APCH", "APP", "ILS", "RNAV", "RNP", "VOR",
        ]);
        if only_dep {
            (is_dep, is_arr) = (true, false);
        } else if only_arr {
            (is_dep, is_arr) = (false, true);
        } else if !is_dep && !is_arr {
            (is_dep, is_arr) = (true, true);
        }
        for r in found {
            if is_dep && !dep.contains(&r) {
                dep.push(r.clone());
            }
            if is_arr && !arr.contains(&r) {
                arr.push(r);
            }
        }
    }
    // A combined ATIS that only spells out one side ("SIMUL VIS APCH RWY
    // 35R IN USE") is still the best hint for the other.
    if !only_dep && !only_arr {
        if dep.is_empty() {
            dep = arr.clone();
        } else if arr.is_empty() {
            arr = dep.clone();
        }
    }
    (dep, arr)
}

// --- Runway suggestion ------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub ident: String,
    pub length_ft: Option<u32>,
    pub surface: String,
    /// Knots along the runway; negative is a tailwind.
    pub headwind: Option<f64>,
    pub crosswind: Option<f64>,
    /// Named in the ATIS for this leg.
    pub atis: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// A VATSIM controller's ATIS names it.
    Atis,
    /// Best headwind (ties go to the longer runway).
    Wind,
    /// Wind calm or variable: longest runway.
    Length,
}

/// Whether the ATIS list names this runway end. "RWYS 24 AND 25" at an
/// airport with only 24L/24R and 25L/25R means all four.
pub(crate) fn atis_names(atis: &[String], ends: &[RunwayEnd], ident: &str) -> bool {
    let n = normalise_runway(ident);
    if atis.contains(&n) {
        return true;
    }
    let number = n.trim_end_matches(['L', 'R', 'C']);
    atis.iter()
        .any(|a| a == number && !ends.iter().any(|e| normalise_runway(&e.ident) == *a))
}

/// Ranks the open runway ends, best first, and says why the first one won.
/// Hard runways only when the airport has any.
pub fn rank(ends: &[RunwayEnd], wind: Option<Wind>, atis: &[String]) -> (Vec<Candidate>, Basis) {
    let any_hard = ends.iter().any(|e| e.hard);
    let steady = wind.filter(|w| w.direction.is_some() && w.speed >= LIGHT_WIND_KT);

    let mut out: Vec<Candidate> = ends
        .iter()
        .filter(|e| e.hard || !any_hard)
        .map(|e| {
            let (headwind, crosswind) = match wind.and_then(|w| Some((w.direction?, w.speed))) {
                Some((dir, speed)) => {
                    let angle = (dir - e.heading).to_radians();
                    (Some(speed * angle.cos()), Some((speed * angle.sin()).abs()))
                }
                None => (None, None),
            };
            Candidate {
                atis: atis_names(atis, ends, &e.ident),
                ident: e.ident.clone(),
                length_ft: e.length_ft,
                surface: e.surface.clone(),
                headwind,
                crosswind,
            }
        })
        .collect();
    out.dedup_by(|a, b| a.ident == b.ident);

    // Headwind in 3 kt steps, so near-equal runways fall back to length.
    let bucket = |c: &Candidate| match (steady, c.headwind) {
        (Some(_), Some(h)) => (h / 3.0).floor() as i32,
        _ => 0,
    };
    out.sort_by(|a, b| {
        b.atis
            .cmp(&a.atis)
            .then_with(|| bucket(b).cmp(&bucket(a)))
            .then_with(|| b.length_ft.cmp(&a.length_ft))
            // Even a light wind should break a tie between the two ends.
            .then_with(|| {
                let h = |c: &Candidate| c.headwind.unwrap_or(0.0);
                h(b).total_cmp(&h(a))
            })
            .then_with(|| a.ident.cmp(&b.ident))
    });

    let basis = match out.first() {
        Some(c) if c.atis => Basis::Atis,
        _ if steady.is_some() => Basis::Wind,
        _ => Basis::Length,
    };
    (out, basis)
}

/// Runway suggestions for one leg, or `None` when the airport or its
/// runways aren't in the code database.
pub fn suggestions(
    db: &Db,
    icao: &str,
    station: Option<&Station>,
    leg: Leg,
) -> Option<(Vec<Candidate>, Basis)> {
    let airport = db.airport_by_code(icao)?;
    let ends = db.runways_at(airport)?;
    if ends.is_empty() {
        return None;
    }
    let wind = station.and_then(Station::wind);
    let atis = station.map(|s| s.atis_runways(leg)).unwrap_or_default();
    Some(rank(ends, wind, &atis))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(ident: &str, heading: f64, length: u32) -> RunwayEnd {
        RunwayEnd {
            ident: ident.into(),
            heading,
            length_ft: Some(length),
            surface: "ASP".into(),
            hard: true,
        }
    }

    fn heathrow() -> Vec<RunwayEnd> {
        vec![
            end("09L", 90.0, 12799),
            end("27R", 270.0, 12799),
            end("09R", 90.0, 12001),
            end("27L", 270.0, 12001),
        ]
    }

    #[test]
    fn headwind_wins_then_length() {
        let wind = crate::ofp::wind("EGLL 081320Z 25012KT 9999 SCT030 10/05 Q1012");
        let (ranked, basis) = rank(&heathrow(), wind, &[]);
        assert_eq!(basis, Basis::Wind);
        assert_eq!(ranked[0].ident, "27R");
        assert_eq!(ranked[1].ident, "27L");
        assert!(ranked[0].headwind.unwrap() > 11.0);
        assert!(ranked.last().unwrap().headwind.unwrap() < 0.0);
    }

    #[test]
    fn calm_wind_picks_longest() {
        let wind = crate::ofp::wind("EGLL 081320Z 00000KT CAVOK 10/05 Q1012");
        let (ranked, basis) = rank(&heathrow(), wind, &[]);
        assert_eq!(basis, Basis::Length);
        assert_eq!(ranked[0].length_ft, Some(12799));

        // Light wind: still the longest, but the end facing into it.
        let wind = crate::ofp::wind("EGLL 080120Z 29003KT 9999 OVC021 06/03 Q1037");
        let (ranked, basis) = rank(&heathrow(), wind, &[]);
        assert_eq!(basis, Basis::Length);
        assert_eq!(ranked[0].ident, "27R");
    }

    #[test]
    fn atis_beats_wind() {
        let wind = crate::ofp::wind("EGLL 081320Z 25012KT 9999 10/05 Q1012");
        let (ranked, basis) = rank(&heathrow(), wind, &["9L".to_string()]);
        assert_eq!(basis, Basis::Atis);
        assert_eq!(ranked[0].ident, "09L");
    }

    #[test]
    fn bare_atis_number_covers_parallels() {
        let (ranked, basis) = rank(&heathrow(), None, &["9".to_string()]);
        assert_eq!(basis, Basis::Atis);
        assert!(ranked[0].atis && ranked[1].atis);
        assert!(ranked[0].ident.starts_with("09") && ranked[1].ident.starts_with("09"));
        assert!(!ranked[2].atis);
    }

    #[test]
    fn soft_runways_dropped_when_hard_exist() {
        let mut ends = heathrow();
        ends.push(RunwayEnd {
            ident: "18".into(),
            heading: 180.0,
            length_ft: Some(20000),
            surface: "GRASS".into(),
            hard: false,
        });
        let (ranked, _) = rank(&ends, None, &[]);
        assert!(ranked.iter().all(|c| c.ident != "18"));
    }

    #[test]
    fn reads_atis_runways() {
        let (dep, arr) = atis_runways(
            "KPWA_ATIS",
            "KPWA ATIS INFO D 0053Z. 30003KT 10SM CLR 04/M02 A3027 (THREE ZERO TWO SEVEN). \
             VIS APPS RWY 35R, RWY 35L IN USE. DEPARTING RWY 35R. ...ADVS YOU HAVE INFO D.",
        );
        assert_eq!(dep, vec!["35R"]);
        assert_eq!(arr, vec!["35R", "35L"]);

        let (dep, arr) = atis_runways(
            "KOUN_ATIS",
            "KOUN ATIS INFO D 0045Z. 28004KT. VIS APPS IN USE. LANDING AND DEPARTING RWY 3 AND 36",
        );
        assert_eq!(dep, vec!["3", "36"]);
        assert_eq!(arr, vec!["3", "36"]);

        let (dep, arr) = atis_runways("EGLL_D_ATIS", "RWY 27R IN USE. QNH 1012");
        assert_eq!(dep, vec!["27R"]);
        assert!(arr.is_empty());

        // Combined ATIS that only names the approach still hints departures.
        let (dep, arr) = atis_runways(
            "KOKC_ATIS",
            "KOKC ARR/DEP INFO B 0052Z. SIMUL VIS APCH RWY 35R, 35R & RWY 31 IN USE.",
        );
        assert_eq!(arr, vec!["35R", "31"]);
        assert_eq!(dep, arr);

        // "RY", runway lists after APCH, and taxi cautions skipped.
        let (dep, arr) = atis_runways(
            "KLAX_ATIS",
            "INST APCHS AND RNAV RNP APCHS RY 24R AND 25L. SIMUL INSTR DEPARTURES IN PROG \
             RWYS 24 AND 25. USE CAUTION WHEN EXITING RY24R AT TWY V, TO HOLD SHORT OF RY24L.",
        );
        assert_eq!(arr, vec!["24R", "25L"]);
        assert_eq!(dep, vec!["24", "25"]);
        let (_, arr) = atis_runways(
            "KCLT_A_ATIS",
            "SIMUL APCHS IN USE, EXPECT VIS APCH 1L, 1R, 36.",
        );
        assert_eq!(arr, vec!["1L", "1R", "36"]);

        // Numbers outside a runway phrase are ignored.
        let (dep, _) = atis_runways("X_ATIS", "WIND 270 AT 12. TEMP 10. RWY 09L IN USE");
        assert_eq!(dep, vec!["9L"]);
    }

    #[test]
    fn metar_lines() {
        let m = parse_metars(
            "METAR EGLL 080120Z COR AUTO 29003KT 9999 OVC021 06/03 Q1037 NOSIG\n\
             SPECI KMKE 080052Z 22009KT 10SM CLR 02/M04 A3010\n",
        );
        assert!(m["EGLL"].starts_with("EGLL 080120Z"));
        assert!(m.contains_key("KMKE"));
    }

    #[test]
    fn builds_dispatch_url() {
        let form = Form {
            airline: "uae".into(),
            flight_number: "1".into(),
            aircraft: "b77w".into(),
            registration: "A6-EGO".into(),
            origin: "OMDB".into(),
            destination: "EGLL".into(),
            alternate: String::new(),
            dep_runway: Some("30R".into()),
            arr_runway: None,
            remarks: "new pilot".into(),
        };
        let url = dispatch_url(&form).unwrap();
        assert!(url.starts_with("https://dispatch.simbrief.com/options/custom?type=B77W"));
        assert!(url.contains("orig=OMDB&dest=EGLL&airline=UAE&fltnum=1&reg=A6-EGO"));
        assert!(url.contains("origrwy=30R"));
        assert!(!url.contains("altn="));
        assert!(!url.contains("destrwy="));
        assert!(url.contains("acdata=%7B%22extrarmk%22%3A%22NEW+PILOT%22%7D"));
    }

    #[test]
    fn dispatch_url_needs_the_basics() {
        assert!(dispatch_url(&Form::default())
            .unwrap_err()
            .contains("origin, destination, aircraft type, flight number"));
        let form = Form {
            flight_number: "123".into(),
            aircraft: "A320".into(),
            origin: "EGL".into(),
            destination: "EGCC".into(),
            ..Form::default()
        };
        assert!(dispatch_url(&form).unwrap_err().contains("Origin"));

        let form = Form {
            flight_number: "   ".into(),
            origin: "EGLL".into(),
            ..form
        };
        assert_eq!(
            dispatch_url(&form).unwrap_err(),
            "Fill in the flight number."
        );
    }

    #[test]
    fn splits_combined_flight_number() {
        assert_eq!(split_flight("", "UAE1"), ("UAE".into(), "1".into()));
        assert_eq!(split_flight("BAW", "UAE1"), ("BAW".into(), "UAE1".into()));
        assert_eq!(split_flight("", "123"), (String::new(), "123".into()));
    }
}
