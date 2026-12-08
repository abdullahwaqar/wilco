//! Code lookup utility: find an airline's ICAO, IATA and ATC callsign, or an
//! airport's ICAO, IATA, GPS and local codes, by typing any of them or a name.
//!
//! Two free datasets back it, downloaded on demand and cached on disk:
//!
//! - Airports: OurAirports (public domain, rebuilt nightly).
//! - Airlines: OpenFlights `airlines.dat` (ODbL). It is community-maintained
//!   and no longer actively curated, so codes for new or renamed airlines can
//!   be missing or stale. The `active` flag is equally loose.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use iced::widget::scrollable;
use iced::Task;

const AIRPORTS_URL: &str = "https://davidmegginson.github.io/ourairports-data/airports.csv";
const COUNTRIES_URL: &str = "https://davidmegginson.github.io/ourairports-data/countries.csv";
const AIRLINES_URL: &str =
    "https://raw.githubusercontent.com/jpatokal/openflights/master/data/airlines.dat";
const RUNWAYS_URL: &str = "https://davidmegginson.github.io/ourairports-data/runways.csv";

const AIRPORTS_FILE: &str = "airports.csv";
const COUNTRIES_FILE: &str = "countries.csv";
const AIRLINES_FILE: &str = "airlines.dat";
/// Optional: caches from before runway suggestions existed don't have it,
/// and still load without it.
const RUNWAYS_FILE: &str = "runways.csv";

/// Rows shown at once. Anything past this is a sign the query is too loose,
/// and the count line says so.
pub const MAX_RESULTS: usize = 200;

/// Scroll id of the result list, so a new search starts at its top.
pub const LIST_ID: &str = "lookup-list";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Airlines,
    Airports,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AirportKind {
    Large,
    Medium,
    Small,
    Seaplane,
    Heliport,
    Balloon,
    Closed,
    Other,
}

impl AirportKind {
    fn parse(value: &str) -> Self {
        match value {
            "large_airport" => Self::Large,
            "medium_airport" => Self::Medium,
            "small_airport" => Self::Small,
            "seaplane_base" => Self::Seaplane,
            "heliport" => Self::Heliport,
            "balloonport" => Self::Balloon,
            "closed" => Self::Closed,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Large => "Large airport",
            Self::Medium => "Medium airport",
            Self::Small => "Small airport",
            Self::Seaplane => "Seaplane base",
            Self::Heliport => "Heliport",
            Self::Balloon => "Balloonport",
            Self::Closed => "Closed",
            Self::Other => "Other",
        }
    }

    /// Hidden unless "Show heliports & closed" is on.
    fn minor(self) -> bool {
        matches!(self, Self::Heliport | Self::Balloon | Self::Closed)
    }

    /// Tie-breaker so EGLL ranks above a farm strip with "Heathrow" in it.
    fn weight(self) -> i32 {
        match self {
            Self::Large => 8,
            Self::Medium => 5,
            Self::Small => 2,
            Self::Seaplane | Self::Heliport | Self::Balloon | Self::Other => 0,
            Self::Closed => -10,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Airline {
    pub name: String,
    pub alias: String,
    pub iata: String,
    pub icao: String,
    pub callsign: String,
    pub country: String,
    pub active: bool,
    name_upper: String,
    hay: String,
}

#[derive(Debug, Clone)]
pub struct Airport {
    pub ident: String,
    pub kind: AirportKind,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub elevation_ft: Option<i32>,
    pub country: String,
    pub region: String,
    pub municipality: String,
    pub scheduled: bool,
    pub icao: String,
    pub iata: String,
    pub gps: String,
    pub local: String,
    pub home_link: String,
    pub wikipedia: String,
    name_upper: String,
    city_upper: String,
    hay: String,
}

impl Airport {
    /// The code to show first: ICAO where one exists, else the OurAirports
    /// ident (which is the GPS or local code for small fields).
    pub fn primary(&self) -> &str {
        if self.icao.is_empty() {
            &self.ident
        } else {
            &self.icao
        }
    }

    /// Something ChartFox can look up: a 4-letter alphanumeric code.
    pub fn chart_code(&self) -> Option<&str> {
        [&self.icao, &self.gps, &self.ident]
            .into_iter()
            .map(String::as_str)
            .find(|c| c.len() == 4 && c.chars().all(|ch| ch.is_ascii_alphanumeric()))
    }
}

/// One usable end of a runway, e.g. 27L at EGLL.
#[derive(Debug, Clone)]
pub struct RunwayEnd {
    pub ident: String,
    /// True heading. Falls back to the reciprocal end or the runway number
    /// when OurAirports has no heading.
    pub heading: f64,
    pub length_ft: Option<u32>,
    pub surface: String,
    /// Asphalt, concrete and the like, as opposed to grass, gravel or water.
    pub hard: bool,
}

#[derive(Debug, Default)]
pub struct Db {
    pub airlines: Vec<Airline>,
    pub airports: Vec<Airport>,
    /// Open runway ends by OurAirports ident. `None` when the cache predates
    /// runway data.
    pub runways: Option<HashMap<String, Vec<RunwayEnd>>>,
    /// ICAO, GPS and ident codes to an index into `airports`.
    by_code: HashMap<String, usize>,
    /// When the cached files were downloaded.
    pub fetched: Option<SystemTime>,
}

impl Db {
    /// Exact lookup by ICAO, GPS code or OurAirports ident. Where codes
    /// collide, the bigger airport wins.
    pub fn airport_by_code(&self, code: &str) -> Option<&Airport> {
        let code = code.trim().to_ascii_uppercase();
        self.by_code.get(&code).and_then(|&i| self.airports.get(i))
    }

    /// Exact lookup by airline ICAO code, preferring an active airline.
    pub fn airline_by_icao(&self, icao: &str) -> Option<&Airline> {
        let icao = icao.trim().to_ascii_uppercase();
        if icao.is_empty() {
            return None;
        }
        let mut found = None;
        for a in self.airlines.iter().filter(|a| a.icao == icao) {
            if a.active {
                return Some(a);
            }
            found.get_or_insert(a);
        }
        found
    }

    pub fn runways_at(&self, airport: &Airport) -> Option<&[RunwayEnd]> {
        self.runways
            .as_ref()?
            .get(&airport.ident)
            .map(Vec::as_slice)
    }

    fn index(&mut self) {
        let mut by_code: HashMap<String, usize> = HashMap::new();
        for (i, a) in self.airports.iter().enumerate() {
            for code in [&a.icao, &a.gps, &a.ident] {
                if code.is_empty() {
                    continue;
                }
                let better = match by_code.get(code) {
                    Some(&j) => a.kind < self.airports[j].kind,
                    None => true,
                };
                if better {
                    by_code.insert(code.clone(), i);
                }
            }
        }
        self.by_code = by_code;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Load {
    /// Nothing tried yet; the tab triggers a cache load when first shown.
    Idle,
    Loading,
    Downloading,
    /// No cached data; the user has to download it.
    Missing,
    Ready,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The tab was shown.
    Shown,
    Loaded(Result<Option<Arc<Db>>, String>),
    Download,
    Downloaded(Result<Arc<Db>, String>),
    Mode(Mode),
    Query(String),
    /// Show heliports and closed fields, or inactive airlines.
    Broad(bool),
    Select(usize),
    Copy(String),
    OpenLink(String),
    /// Show the cache folder in the file manager.
    OpenFolder,
    /// First press of Delete; asks for a second press to confirm.
    AskDelete,
    CancelDelete,
    Delete,
    Deleted(Result<(), String>),
    /// Handled by the app: open this airport in the Charts tab.
    Charts(String),
    /// Handled by the app: put this code into a New flight field.
    Plan(crate::planner::Field, String),
}

pub struct State {
    pub load: Load,
    pub db: Option<Arc<Db>>,
    pub error: Option<String>,
    pub mode: Mode,
    pub query: String,
    pub broad: bool,
    /// Indices into the current mode's list, best match first.
    pub results: Vec<usize>,
    /// Total matches before the `MAX_RESULTS` cut.
    pub matched: usize,
    pub selected: Option<usize>,
    pub copied: Option<String>,
    /// Delete was pressed once and is waiting for confirmation.
    pub confirm_delete: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            load: Load::Idle,
            db: None,
            error: None,
            mode: Mode::Airlines,
            query: String::new(),
            broad: false,
            results: Vec::new(),
            matched: 0,
            selected: None,
            copied: None,
            confirm_delete: false,
        }
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Shown => {
                if self.load == Load::Idle {
                    self.load = Load::Loading;
                    return Task::perform(load_cached(), Msg::Loaded);
                }
                Task::none()
            }
            Msg::Loaded(outcome) => {
                match outcome {
                    Ok(Some(db)) => self.install(db),
                    Ok(None) => self.load = Load::Missing,
                    Err(e) => {
                        self.load = Load::Missing;
                        self.error = Some(format!("Could not read the cached codes: {e}"));
                    }
                }
                Task::none()
            }
            Msg::Download => {
                if matches!(self.load, Load::Downloading | Load::Loading) {
                    return Task::none();
                }
                self.load = Load::Downloading;
                self.error = None;
                Task::perform(download(), Msg::Downloaded)
            }
            Msg::Downloaded(outcome) => {
                match outcome {
                    Ok(db) => self.install(db),
                    Err(e) => {
                        self.load = if self.db.is_some() {
                            Load::Ready
                        } else {
                            Load::Missing
                        };
                        self.error = Some(format!("Download failed: {e}"));
                    }
                }
                Task::none()
            }
            Msg::Mode(mode) => {
                if self.mode != mode {
                    self.mode = mode;
                    self.selected = None;
                    return self.refresh();
                }
                Task::none()
            }
            Msg::Query(query) => {
                self.query = query;
                self.refresh()
            }
            Msg::Broad(on) => {
                self.broad = on;
                self.refresh()
            }
            Msg::Select(index) => {
                self.selected = Some(index);
                self.copied = None;
                Task::none()
            }
            Msg::Copy(value) => {
                self.copied = Some(value.clone());
                iced::clipboard::write(value)
            }
            Msg::OpenFolder => {
                let dir = cache_dir();
                if let Err(e) = std::fs::create_dir_all(&dir)
                    .map_err(|e| e.to_string())
                    .and_then(|_| open::that_detached(&dir).map_err(|e| e.to_string()))
                {
                    self.error = Some(format!("Could not open {}: {e}", dir.display()));
                }
                Task::none()
            }
            Msg::AskDelete => {
                self.confirm_delete = true;
                Task::none()
            }
            Msg::CancelDelete => {
                self.confirm_delete = false;
                Task::none()
            }
            Msg::Delete => {
                self.confirm_delete = false;
                if matches!(self.load, Load::Downloading | Load::Loading) {
                    return Task::none();
                }
                Task::perform(delete_cache(), Msg::Deleted)
            }
            Msg::Deleted(outcome) => {
                match outcome {
                    Ok(()) => {
                        self.db = None;
                        self.load = Load::Missing;
                        self.results.clear();
                        self.matched = 0;
                        self.selected = None;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(format!("Could not delete the codes: {e}")),
                }
                Task::none()
            }
            Msg::OpenLink(url) => {
                if let Err(e) = open::that_detached(&url) {
                    self.error = Some(format!("Could not open the browser: {e}"));
                }
                Task::none()
            }
            // The app intercepts these before they get here.
            Msg::Charts(_) | Msg::Plan(..) => Task::none(),
        }
    }

    fn install(&mut self, db: Arc<Db>) {
        self.db = Some(db);
        self.load = Load::Ready;
        self.selected = None;
        self.search();
    }

    fn refresh(&mut self) -> Task<Msg> {
        self.search();
        // Pick the top hit so the detail card fills as you type.
        self.selected = self.results.first().copied();
        self.copied = None;
        iced::widget::operation::snap_to(
            iced::widget::Id::new(LIST_ID),
            scrollable::RelativeOffset::START,
        )
    }

    fn search(&mut self) {
        let Some(db) = &self.db else {
            self.results.clear();
            self.matched = 0;
            return;
        };
        let q = self.query.trim().to_uppercase();
        let mut hits: Vec<(i32, usize)> = if q.is_empty() {
            Vec::new()
        } else {
            match self.mode {
                Mode::Airlines => db
                    .airlines
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| self.broad || a.active)
                    .filter_map(|(i, a)| score_airline(a, &q).map(|s| (s, i)))
                    .collect(),
                Mode::Airports => db
                    .airports
                    .iter()
                    .enumerate()
                    .filter(|(_, a)| self.broad || !a.kind.minor())
                    .filter_map(|(i, a)| score_airport(a, &q).map(|s| (s, i)))
                    .collect(),
            }
        };
        self.matched = hits.len();
        hits.sort_by_key(|&(score, i)| (Reverse(score), i));
        hits.truncate(MAX_RESULTS);
        self.results = hits.into_iter().map(|(_, i)| i).collect();
    }

    pub fn airline(&self, index: usize) -> Option<&Airline> {
        self.db.as_ref()?.airlines.get(index)
    }

    pub fn airport(&self, index: usize) -> Option<&Airport> {
        self.db.as_ref()?.airports.get(index)
    }
}

fn word_starts(text: &str, q: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(q))
}

fn score_airline(a: &Airline, q: &str) -> Option<i32> {
    let score = if a.icao == q {
        100
    } else if a.iata == q {
        90
    } else if a.callsign.eq_ignore_ascii_case(q) {
        85
    } else if a.name_upper.starts_with(q) {
        55
    } else if a.icao.starts_with(q) {
        50
    } else if word_starts(&a.name_upper, q) {
        45
    } else if a.hay.contains(q) {
        20
    } else {
        return None;
    };
    Some(score + if a.active { 5 } else { 0 })
}

fn score_airport(a: &Airport, q: &str) -> Option<i32> {
    let score = if a.icao == q || a.ident == q || a.gps == q {
        100
    } else if a.iata == q {
        95
    } else if a.local == q {
        70
    } else if a.city_upper == q {
        60
    } else if a.name_upper.starts_with(q) || a.city_upper.starts_with(q) {
        52
    } else if a.ident.starts_with(q) || a.icao.starts_with(q) {
        50
    } else if word_starts(&a.name_upper, q) || word_starts(&a.city_upper, q) {
        45
    } else if a.hay.contains(q) {
        20
    } else {
        return None;
    };
    Some(score + a.kind.weight())
}

// --- Data files -------------------------------------------------------------

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| crate::paths::home().join(".cache"))
        .join("wilco")
        .join("codes")
}

async fn delete_cache() -> Result<(), String> {
    let dir = cache_dir();
    match tokio::fs::remove_dir_all(&dir).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

async fn load_cached() -> Result<Option<Arc<Db>>, String> {
    tokio::task::spawn_blocking(|| {
        let dir = cache_dir();
        let present = [AIRPORTS_FILE, COUNTRIES_FILE, AIRLINES_FILE]
            .iter()
            .all(|f| dir.join(f).is_file());
        if !present {
            return Ok(None);
        }
        parse_dir(&dir).map(|db| Some(Arc::new(db)))
    })
    .await
    .map_err(|e| e.to_string())?
}

async fn download() -> Result<Arc<Db>, String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let dir = cache_dir();
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| format!("{}: {e}", dir.display()))?;

    // Fetch everything before touching the cache, so a failed refresh keeps
    // the old copy intact.
    let mut fetched = Vec::new();
    for (url, file) in [
        (AIRPORTS_URL, AIRPORTS_FILE),
        (COUNTRIES_URL, COUNTRIES_FILE),
        (AIRLINES_URL, AIRLINES_FILE),
        (RUNWAYS_URL, RUNWAYS_FILE),
    ] {
        let bytes = client
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("{file}: {e}"))?
            .bytes()
            .await
            .map_err(|e| format!("{file}: {e}"))?;
        fetched.push((file, bytes));
    }
    for (file, bytes) in fetched {
        let tmp = dir.join(format!("{file}.part"));
        tokio::fs::write(&tmp, &bytes)
            .await
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        tokio::fs::rename(&tmp, dir.join(file))
            .await
            .map_err(|e| format!("{file}: {e}"))?;
    }

    tokio::task::spawn_blocking(move || parse_dir(&dir).map(Arc::new))
        .await
        .map_err(|e| e.to_string())?
}

fn parse_dir(dir: &Path) -> Result<Db, String> {
    let countries = parse_countries(&dir.join(COUNTRIES_FILE))?;
    let airports = parse_airports(&dir.join(AIRPORTS_FILE), &countries)?;
    let airlines = parse_airlines(&dir.join(AIRLINES_FILE))?;
    let runways_path = dir.join(RUNWAYS_FILE);
    let runways = if runways_path.is_file() {
        Some(parse_runways(&runways_path)?)
    } else {
        None
    };
    let fetched = std::fs::metadata(dir.join(AIRPORTS_FILE))
        .and_then(|m| m.modified())
        .ok();
    let mut db = Db {
        airlines,
        airports,
        runways,
        by_code: HashMap::new(),
        fetched,
    };
    db.index();
    Ok(db)
}

fn is_hard_surface(surface: &str) -> bool {
    let s = surface.to_ascii_uppercase();
    ["ASP", "CON", "PEM", "BIT", "TAR", "PAV", "TARMAC", "MAC"]
        .iter()
        .any(|k| s.contains(k))
}

/// Heading from a runway number: "27L" is roughly 270°. Magnetic rather
/// than true, but close enough to judge the wind when nothing better exists.
fn heading_from_ident(ident: &str) -> Option<f64> {
    let digits: String = ident.chars().take_while(char::is_ascii_digit).collect();
    match digits.parse::<u32>() {
        Ok(n) if (1..=36).contains(&n) => Some(f64::from(n * 10 % 360)),
        _ => None,
    }
}

fn parse_runways(path: &Path) -> Result<HashMap<String, Vec<RunwayEnd>>, String> {
    let mut rdr = reader(path, true)?;
    let headers = rdr.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("runways.csv: no `{name}` column"))
    };
    let c_airport = col("airport_ident")?;
    let c_length = col("length_ft")?;
    let c_surface = col("surface")?;
    let c_closed = col("closed")?;
    let c_le = col("le_ident")?;
    let c_le_hdg = col("le_heading_degT")?;
    let c_he = col("he_ident")?;
    let c_he_hdg = col("he_heading_degT")?;

    let mut out: HashMap<String, Vec<RunwayEnd>> = HashMap::with_capacity(50_000);
    for record in rdr.records() {
        let Ok(r) = record else { continue };
        let get = |i: usize| r.get(i).unwrap_or("").trim();
        if get(c_closed) == "1" {
            continue;
        }
        let length_ft = get(c_length).parse::<u32>().ok().filter(|&l| l > 0);
        let surface = get(c_surface).to_string();
        let hard = is_hard_surface(&surface);
        let le_hdg = get(c_le_hdg).parse::<f64>().ok();
        let he_hdg = get(c_he_hdg).parse::<f64>().ok();
        let ends = [
            (
                get(c_le),
                le_hdg.or_else(|| he_hdg.map(|h| (h + 180.0) % 360.0)),
            ),
            (
                get(c_he),
                he_hdg.or_else(|| le_hdg.map(|h| (h + 180.0) % 360.0)),
            ),
        ];
        for (ident, heading) in ends {
            let ident = ident.to_ascii_uppercase();
            // Helipads ("H1") and lettered strips ("N") have no runway number.
            if !ident.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let Some(heading) = heading.or_else(|| heading_from_ident(&ident)) else {
                continue;
            };
            out.entry(get(c_airport).to_ascii_uppercase())
                .or_default()
                .push(RunwayEnd {
                    ident,
                    heading,
                    length_ft,
                    surface: surface.clone(),
                    hard,
                });
        }
    }
    Ok(out)
}

fn reader(path: &Path, headers: bool) -> Result<csv::Reader<std::fs::File>, String> {
    csv::ReaderBuilder::new()
        .has_headers(headers)
        .flexible(true)
        .from_path(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn parse_countries(path: &Path) -> Result<HashMap<String, String>, String> {
    let mut rdr = reader(path, true)?;
    let headers = rdr.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let (Some(code), Some(name)) = (col("code"), col("name")) else {
        return Err("countries.csv: unexpected columns".into());
    };
    Ok(rdr
        .records()
        .filter_map(Result::ok)
        .map(|r| (r[code].to_string(), r[name].to_string()))
        .collect())
}

fn parse_airports(
    path: &Path,
    countries: &HashMap<String, String>,
) -> Result<Vec<Airport>, String> {
    let mut rdr = reader(path, true)?;
    let headers = rdr.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("airports.csv: no `{name}` column"))
    };
    let c_ident = col("ident")?;
    let c_type = col("type")?;
    let c_name = col("name")?;
    let c_lat = col("latitude_deg")?;
    let c_lon = col("longitude_deg")?;
    let c_elev = col("elevation_ft")?;
    let c_country = col("iso_country")?;
    let c_region = col("iso_region")?;
    let c_city = col("municipality")?;
    let c_sched = col("scheduled_service")?;
    let c_gps = col("gps_code")?;
    let c_iata = col("iata_code")?;
    let c_local = col("local_code")?;
    let c_home = col("home_link")?;
    let c_wiki = col("wikipedia_link")?;
    let c_keywords = col("keywords")?;
    // Newer exports carry an explicit ICAO column; older ones only gps_code.
    let c_icao = headers.iter().position(|h| h == "icao_code");

    let mut out = Vec::with_capacity(90_000);
    for record in rdr.records() {
        let Ok(r) = record else { continue };
        let get = |i: usize| r.get(i).unwrap_or("").trim().to_string();
        let iso = get(c_country);
        let country = countries.get(&iso).cloned().unwrap_or_else(|| iso.clone());
        let name = get(c_name);
        let municipality = get(c_city);
        let ident = get(c_ident).to_uppercase();
        let icao = c_icao.map(get).unwrap_or_default().to_uppercase();
        let iata = get(c_iata).to_uppercase();
        let gps = get(c_gps).to_uppercase();
        let local = get(c_local).to_uppercase();
        let keywords = get(c_keywords);
        let hay = [
            &ident,
            &icao,
            &iata,
            &gps,
            &local,
            &name,
            &municipality,
            &country,
            &keywords,
        ]
        .map(|s| s.to_uppercase())
        .join("|");
        out.push(Airport {
            kind: AirportKind::parse(&get(c_type)),
            lat: get(c_lat).parse().unwrap_or(0.0),
            lon: get(c_lon).parse().unwrap_or(0.0),
            elevation_ft: get(c_elev).parse().ok(),
            region: get(c_region),
            scheduled: get(c_sched) == "yes",
            home_link: get(c_home),
            wikipedia: get(c_wiki),
            name_upper: name.to_uppercase(),
            city_upper: municipality.to_uppercase(),
            hay,
            ident,
            name,
            country,
            municipality,
            icao,
            iata,
            gps,
            local,
        });
    }
    Ok(out)
}

/// OpenFlights uses `\N` for null and has no header row:
/// id, name, alias, IATA, ICAO, callsign, country, active.
fn parse_airlines(path: &Path) -> Result<Vec<Airline>, String> {
    let mut rdr = reader(path, false)?;
    let mut out = Vec::with_capacity(6_500);
    for record in rdr.records() {
        let Ok(r) = record else { continue };
        let get = |i: usize| {
            let v = r.get(i).unwrap_or("").trim();
            match v {
                "\\N" | "-" | "N/A" => String::new(),
                _ => v.to_string(),
            }
        };
        let id: i64 = r.get(0).and_then(|v| v.parse().ok()).unwrap_or(-1);
        let name = get(1);
        // Rows -1 and 1 are placeholders ("Unknown", "Private flight").
        if id < 2 || name.is_empty() {
            continue;
        }
        let iata = get(3).to_uppercase();
        let icao = get(4).to_uppercase();
        if iata.is_empty() && icao.is_empty() {
            continue;
        }
        let alias = get(2);
        let callsign = get(5);
        let country = get(6);
        let hay = [&icao, &iata, &name, &alias, &callsign, &country]
            .map(|s| s.to_uppercase())
            .join("|");
        out.push(Airline {
            active: get(7) == "Y",
            name_upper: name.to_uppercase(),
            hay,
            name,
            alias,
            iata,
            icao,
            callsign,
            country,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn airline(name: &str, iata: &str, icao: &str, callsign: &str, active: bool) -> Airline {
        Airline {
            name: name.into(),
            alias: String::new(),
            iata: iata.into(),
            icao: icao.into(),
            callsign: callsign.into(),
            country: "X".into(),
            active,
            name_upper: name.to_uppercase(),
            hay: [icao, iata, name, callsign].join("|").to_uppercase(),
        }
    }

    #[test]
    fn exact_code_beats_name_match() {
        let ek = airline("Emirates", "EK", "UAE", "EMIRATES", true);
        let other = airline("UAE Express", "", "XYZ", "", true);
        assert!(score_airline(&ek, "UAE") > score_airline(&other, "UAE"));
        assert_eq!(score_airline(&ek, "ZZZ"), None);
        assert!(score_airline(&ek, "EMIRATES").is_some());
    }

    #[test]
    fn parses_openflights_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("airlines.dat");
        std::fs::write(
            &path,
            "-1,\"Unknown\",\\N,\"-\",\"N/A\",\\N,\\N,\"Y\"\n\
             324,\"All Nippon Airways\",\"ANA All Nippon Airways\",\"NH\",\"ANA\",\"ALL NIPPON\",\"Japan\",\"Y\"\n\
             2,\"135 Airways\",\\N,\"\",\"GNL\",\"GENERAL\",\"United States\",\"N\"\n",
        )
        .unwrap();
        let rows = parse_airlines(&path).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].icao, "ANA");
        assert_eq!(rows[0].callsign, "ALL NIPPON");
        assert!(rows[0].active);
        assert_eq!(rows[1].iata, "");
        assert!(!rows[1].active);
    }
}
