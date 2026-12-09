//! ATIS & weather utility: the live ATIS, METAR and TAF for one airport,
//! fetched on demand and refreshed while the page is open.
//!
//! The weather in a SimBrief OFP is frozen at dispatch time, hours old by
//! the top of descent. This page asks again:
//!
//! - ATIS: the VATSIM data feed, when a controller is broadcasting one.
//! - METAR and TAF: aviationweather.gov, no key needed.
//!
//! Wind directions in a METAR are true, as are OurAirports runway headings,
//! so the windsock and runway components are worked out against true north.
//! (A spoken ATIS gives magnetic wind; the text one usually just quotes the
//! METAR group.)

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use chrono::{DateTime, Datelike, TimeZone, Utc};
use iced::Task;
use regex::Regex;
use serde_json::Value;

use crate::ofp::Wind;
use crate::planner::{self, valid_icao, Atis};

const TAF_URL: &str = "https://aviationweather.gov/api/data/taf";

/// How often the page wakes to update ages and maybe auto-refresh.
pub const TICK: Duration = Duration::from_secs(15);
/// Auto-refresh period. VATSIM's feed updates every 15 s; ATIS letters
/// change a few times an hour at most.
pub const AUTO_EVERY: Duration = Duration::from_secs(60);
/// A refresh opened by revisiting the page waits at least this long since
/// the last one.
const REVISIT_EVERY: Duration = Duration::from_secs(30);
/// METARs come every 30 or 60 minutes; past this one is overdue.
pub const METAR_STALE_MIN: i64 = 75;

/// ICAO windsock: five alternating bands, each band showing about 3 kt,
/// fully extended from 15 kt.
pub const BANDS: usize = 5;
pub const KT_PER_BAND: f64 = 3.0;
/// Below one band's worth the sock hangs limp: calm.
pub const CALM_KT: f64 = KT_PER_BAND;

#[derive(Debug, Clone)]
pub struct Report {
    pub icao: String,
    pub metar: Result<Option<String>, String>,
    pub taf: Result<Option<String>, String>,
    pub atis: Result<Vec<Atis>, String>,
    pub fetched: DateTime<Utc>,
}

impl Report {
    pub fn metar(&self) -> Option<&str> {
        self.metar.as_ref().ok().and_then(|m| m.as_deref())
    }

    pub fn wind(&self) -> Option<Wind> {
        self.metar().and_then(crate::ofp::wind)
    }

    pub fn atis(&self) -> &[Atis] {
        self.atis.as_deref().unwrap_or_default()
    }

    /// Runways any ATIS here names, for departure or arrival.
    pub fn atis_runways(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for rwy in self.atis().iter().flat_map(|a| a.dep.iter().chain(&a.arr)) {
            if !out.contains(rwy) {
                out.push(rwy.clone());
            }
        }
        out
    }
}

/// An ATIS whose information letter changed, or that came online, since
/// the previous refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub callsign: String,
    /// `None` when the ATIS wasn't online before.
    pub from: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Query(String),
    Submit,
    Pick(String),
    Refresh,
    Auto(bool),
    Tick,
    Fetched(Report),
}

pub struct State {
    /// The search box.
    pub query: String,
    /// The airport on show.
    pub icao: Option<String>,
    pub report: Option<Report>,
    pub loading: bool,
    pub input_error: Option<String>,
    pub auto: bool,
    /// Letters that changed on the last refresh that changed any.
    pub changes: Vec<Change>,
    /// A one-line summary of fresh changes, for the app to raise as a
    /// desktop notification. Taken (and cleared) by the app.
    pub news: Option<String>,
    last_fetch: Option<Instant>,
}

impl State {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            icao: None,
            report: None,
            loading: false,
            input_error: None,
            auto: true,
            changes: Vec::new(),
            news: None,
            last_fetch: None,
        }
    }

    /// The page came into view. Opens `default` when nothing is chosen yet,
    /// else refreshes a report that has gone a while unchecked.
    pub fn shown(&mut self, default: Option<String>) -> Task<Msg> {
        match (&self.icao, default) {
            (None, Some(icao)) => self.select(icao),
            (Some(_), _) if !self.loading && self.due(REVISIT_EVERY) => self.fetch(),
            _ => Task::none(),
        }
    }

    /// Whether the page wants ticks.
    pub fn active(&self) -> bool {
        self.icao.is_some()
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Query(q) => {
                self.query = q
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .take(4)
                    .collect::<String>()
                    .to_ascii_uppercase();
                self.input_error = None;
                Task::none()
            }
            Msg::Submit => {
                if valid_icao(&self.query) {
                    self.select(self.query.clone())
                } else {
                    self.input_error = Some("Enter a 4-letter ICAO code, like EGLL.".into());
                    Task::none()
                }
            }
            Msg::Pick(icao) => self.select(icao),
            Msg::Refresh => {
                if self.icao.is_some() && !self.loading {
                    self.fetch()
                } else {
                    Task::none()
                }
            }
            Msg::Auto(on) => {
                self.auto = on;
                if on && self.icao.is_some() && !self.loading && self.due(AUTO_EVERY) {
                    self.fetch()
                } else {
                    Task::none()
                }
            }
            // A tick with nothing to fetch still redraws the "x min ago" ages.
            Msg::Tick => {
                if self.auto && self.icao.is_some() && !self.loading && self.due(AUTO_EVERY) {
                    self.fetch()
                } else {
                    Task::none()
                }
            }
            Msg::Fetched(report) => {
                // A late answer for an airport no longer on show.
                if self.icao.as_deref() != Some(report.icao.as_str()) {
                    return Task::none();
                }
                self.loading = false;
                if let (Some(old), Ok(new)) = (&self.report, &report.atis) {
                    if old.atis.is_ok() {
                        let fresh = changes(old.atis(), new);
                        if !fresh.is_empty() {
                            self.news = Some(summary(&fresh, new));
                            self.changes = fresh;
                        }
                    }
                }
                self.report = Some(report);
                Task::none()
            }
        }
    }

    fn select(&mut self, icao: String) -> Task<Msg> {
        let icao = icao.trim().to_ascii_uppercase();
        self.query = icao.clone();
        self.input_error = None;
        if self.icao.as_deref() != Some(icao.as_str()) {
            self.report = None;
            self.changes.clear();
            self.icao = Some(icao);
        }
        self.fetch()
    }

    fn due(&self, every: Duration) -> bool {
        self.last_fetch.is_none_or(|t| t.elapsed() >= every)
    }

    fn fetch(&mut self) -> Task<Msg> {
        let Some(icao) = self.icao.clone() else {
            return Task::none();
        };
        self.loading = true;
        self.last_fetch = Some(Instant::now());
        Task::perform(fetch(icao), Msg::Fetched)
    }
}

fn changes(old: &[Atis], new: &[Atis]) -> Vec<Change> {
    new.iter()
        .filter_map(|n| {
            let before = old.iter().find(|o| o.callsign == n.callsign);
            match before {
                Some(o) if o.code != n.code && n.code.is_some() => Some(Change {
                    callsign: n.callsign.clone(),
                    from: o.code.clone(),
                }),
                None => Some(Change {
                    callsign: n.callsign.clone(),
                    from: None,
                }),
                _ => None,
            }
        })
        .collect()
}

fn summary(changes: &[Change], now: &[Atis]) -> String {
    changes
        .iter()
        .map(|c| {
            let letter = now
                .iter()
                .find(|a| a.callsign == c.callsign)
                .and_then(|a| a.code.clone())
                .unwrap_or_else(|| "?".into());
            match &c.from {
                Some(old) => format!(
                    "{}: information {letter} is current (was {old}).",
                    c.callsign
                ),
                None => format!("{}: online, information {letter}.", c.callsign),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// --- Fetching ---------------------------------------------------------------

async fn fetch(icao: String) -> Report {
    let fetched = Utc::now();
    let client = match planner::client() {
        Ok(c) => c,
        Err(e) => {
            return Report {
                icao,
                metar: Err(e.clone()),
                taf: Err(e.clone()),
                atis: Err(e),
                fetched,
            }
        }
    };
    let get_text = |url: &'static str, what: &'static str| {
        let client = client.clone();
        let icao = icao.clone();
        async move {
            let url = reqwest::Url::parse_with_params(url, &[("ids", icao.as_str())])
                .map_err(|e| e.to_string())?;
            let response = client
                .get(url)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|e| format!("{what}: {e}"))?;
            // 204 (empty body) means the station doesn't report one.
            response.text().await.map_err(|e| format!("{what}: {e}"))
        }
    };
    let metar = get_text(planner::METAR_URL, "METAR");
    let taf = get_text(TAF_URL, "TAF");
    let vatsim = async {
        let response = client
            .get(planner::VATSIM_DATA_URL)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| format!("VATSIM: {e}"))?;
        response
            .json::<Value>()
            .await
            .map_err(|e| format!("VATSIM: {e}"))
    };
    let (metar, taf, vatsim) = iced::futures::join!(metar, taf, vatsim);

    Report {
        metar: metar.map(|body| planner::parse_metars(&body).remove(&icao)),
        taf: taf.map(|body| parse_taf(&body, &icao)),
        atis: vatsim.map(|feed| atis_for(&feed, &icao)),
        icao,
        fetched,
    }
}

/// The ATIS stations of one airport: `EGLL_ATIS`, `KDEN_D_ATIS`, ...
fn atis_for(feed: &Value, icao: &str) -> Vec<Atis> {
    let mut out: Vec<Atis> = planner::parse_atis_feed(feed)
        .into_iter()
        .filter(|a| a.callsign.split('_').next() == Some(icao))
        .collect();
    out.sort_by(|a, b| a.callsign.cmp(&b.callsign));
    out
}

/// aviationweather.gov's raw TAF: the first line starts with "TAF", change
/// groups follow on indented lines. A lone "PROB30" line belongs with the
/// TEMPO under it. Returned one group per line.
pub fn parse_taf(body: &str, icao: &str) -> Option<String> {
    let mut tafs: Vec<Vec<String>> = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("TAF ") || tafs.is_empty() {
            tafs.push(vec![line.to_string()]);
            continue;
        }
        let Some(current) = tafs.last_mut() else {
            continue;
        };
        match current.last_mut() {
            Some(last) if is_lone_prob(last) => {
                last.push(' ');
                last.push_str(line);
            }
            _ => current.push(line.to_string()),
        }
    }
    tafs.into_iter()
        .find(|lines| {
            lines.first().is_some_and(|head| {
                head.split_whitespace()
                    .find(|w| !matches!(*w, "TAF" | "AMD" | "COR"))
                    == Some(icao)
            })
        })
        .map(|lines| lines.join("\n"))
}

fn is_lone_prob(line: &str) -> bool {
    line.len() == 6 && line.starts_with("PROB") && line[4..].chars().all(|c| c.is_ascii_digit())
}

// --- Decoding ---------------------------------------------------------------

fn time_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{2})(\d{2})(\d{2})Z\b").unwrap())
}

fn variable_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{3})V(\d{3})\b").unwrap())
}

/// The observation (METAR) or issue (TAF) time: the first `DDHHMMZ` group.
/// Only the day of month is given, so it is the latest such time not in
/// the future (a little slack for clock drift).
pub fn report_time(raw: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let caps = time_re().captures(raw)?;
    let day: u32 = caps[1].parse().ok()?;
    let hour: u32 = caps[2].parse().ok()?;
    let minute: u32 = caps[3].parse().ok()?;
    let limit = now + chrono::Duration::minutes(30);
    let (mut year, mut month) = (now.year(), now.month());
    for _ in 0..3 {
        if let Some(t) = Utc
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .single()
        {
            if t <= limit {
                return Some(t);
            }
        }
        (year, month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
    }
    None
}

/// "just now", "12 min ago", "2 h 05 min ago".
pub fn ago(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let minutes = (now - then).num_minutes().max(0);
    match minutes {
        0 => "just now".into(),
        1..=59 => format!("{minutes} min ago"),
        _ => format!("{} h {:02} min ago", minutes / 60, minutes % 60),
    }
}

/// The `dddVddd` group: the wind is varying between these two directions,
/// clockwise from the first. Only looks before the remarks.
pub fn variable_range(metar: &str) -> Option<(f64, f64)> {
    let body = metar.split(" RMK").next().unwrap_or(metar);
    let caps = variable_re().captures(body)?;
    Some((caps[1].parse().ok()?, caps[2].parse().ok()?))
}

/// Whether two METARs are the same report, ignoring the "METAR"/"SPECI"
/// prefix, spacing and a trailing "=".
pub fn same_metar(a: &str, b: &str) -> bool {
    fn norm(s: &str) -> String {
        let s = s.trim().trim_end_matches('=');
        let s = s
            .strip_prefix("METAR ")
            .or_else(|| s.strip_prefix("SPECI "))
            .unwrap_or(s);
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    norm(a) == norm(b)
}

/// How much of the windsock is out: 0 hanging limp, 1 all five bands.
pub fn inflation(speed_kt: f64) -> f64 {
    (speed_kt / (KT_PER_BAND * BANDS as f64)).clamp(0.0, 1.0)
}

/// The sock streams downwind, the reciprocal of where the wind blows from.
pub fn downwind(from_deg: f64) -> f64 {
    (from_deg + 180.0).rem_euclid(360.0)
}

/// Head- (negative: tail-) and crosswind (negative: from the left) on a
/// runway of `heading`, both in the units of `speed`.
pub fn components(from_deg: f64, speed: f64, heading: f64) -> (f64, f64) {
    let angle = (from_deg - heading).to_radians();
    (speed * angle.cos(), speed * angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
    }

    #[test]
    fn metar_time_in_this_month() {
        let now = at(2026, 12, 9, 22, 30);
        let t = report_time("EGLL 092150Z AUTO 28010KT", now).unwrap();
        assert_eq!(t, at(2026, 12, 9, 21, 50));
        assert_eq!(ago(t, now), "40 min ago");
    }

    #[test]
    fn metar_time_rolls_back_a_month() {
        // Issued on the 31st, read on the 1st of the next month.
        let now = at(2027, 1, 1, 0, 10);
        let t = report_time("KJFK 312351Z 23008KT", now).unwrap();
        assert_eq!(t, at(2026, 12, 31, 23, 51));
        // The 31st doesn't exist in November; skip to October.
        let now = at(2026, 12, 1, 0, 10);
        let t = report_time("KJFK 312351Z 23008KT", now).unwrap();
        assert_eq!(t, at(2026, 10, 31, 23, 51));
    }

    #[test]
    fn ages() {
        let now = at(2026, 12, 9, 22, 30);
        assert_eq!(ago(at(2026, 12, 9, 22, 30), now), "just now");
        assert_eq!(ago(at(2026, 12, 9, 20, 25), now), "2 h 05 min ago");
    }

    #[test]
    fn taf_groups_and_station() {
        let body = "TAF EGLL 091653Z 0918/1024 27009KT 9999 BKN018 \n  PROB30 \n  TEMPO 0918/1005 6000 -RADZ BKN014 \n  BECMG 1005/1008 30010KT\nTAF AMD KJFK 092059Z 0921/1024 25009KT P6SM FEW250 \n  FM092300 30007KT P6SM SCT250";
        assert_eq!(
            parse_taf(body, "EGLL").unwrap(),
            "TAF EGLL 091653Z 0918/1024 27009KT 9999 BKN018\nPROB30 TEMPO 0918/1005 6000 -RADZ BKN014\nBECMG 1005/1008 30010KT"
        );
        assert!(parse_taf(body, "KJFK").unwrap().starts_with("TAF AMD KJFK"));
        assert_eq!(parse_taf(body, "LFPG"), None);
        assert_eq!(parse_taf("", "EGLL"), None);
    }

    #[test]
    fn variable_wind_range() {
        assert_eq!(
            variable_range("EGLL 091250Z 27012KT 240V300 9999"),
            Some((240.0, 300.0))
        );
        assert_eq!(
            variable_range("EGLL 091250Z 27012KT 9999 RMK 240V300"),
            None
        );
        assert_eq!(variable_range("EGLL 091250Z 27012KT 9999"), None);
    }

    #[test]
    fn windsock_streams_downwind_and_fills_by_three_knots() {
        // From the west, the sock points east.
        assert_eq!(downwind(270.0), 90.0);
        assert_eq!(downwind(90.0), 270.0);
        assert_eq!(downwind(360.0), 180.0);
        assert_eq!(inflation(0.0), 0.0);
        assert!((inflation(3.0) - 0.2).abs() < 1e-9);
        assert!((inflation(9.0) - 0.6).abs() < 1e-9);
        assert_eq!(inflation(15.0), 1.0);
        assert_eq!(inflation(40.0), 1.0);
    }

    #[test]
    fn runway_components() {
        // Straight down runway 27.
        let (h, x) = components(270.0, 10.0, 270.0);
        assert!((h - 10.0).abs() < 1e-9 && x.abs() < 1e-9);
        // Wind from the right of runway 27 (from the north-west).
        let (h, x) = components(300.0, 20.0, 270.0);
        assert!((h - 17.32).abs() < 0.01 && (x - 10.0).abs() < 0.01);
        // From the left is negative.
        let (_, x) = components(240.0, 20.0, 270.0);
        assert!((x + 10.0).abs() < 0.01);
        // Behind is a tailwind.
        let (h, _) = components(90.0, 10.0, 270.0);
        assert!((h + 10.0).abs() < 1e-9);
    }

    #[test]
    fn metar_comparison_ignores_prefix_and_spacing() {
        assert!(same_metar(
            "METAR EGLL 092150Z 28010KT  9999=",
            "EGLL 092150Z 28010KT 9999"
        ));
        assert!(!same_metar("EGLL 092150Z 28010KT", "EGLL 092220Z 28010KT"));
    }

    fn atis(callsign: &str, code: &str) -> Atis {
        Atis {
            callsign: callsign.into(),
            frequency: None,
            code: Some(code.into()),
            text: String::new(),
            dep: Vec::new(),
            arr: Vec::new(),
            updated: None,
        }
    }

    #[test]
    fn letter_changes_are_spotted() {
        let old = [atis("EGLL_ATIS", "K")];
        let new = [atis("EGLL_ATIS", "L"), atis("EGLL_D_ATIS", "A")];
        let found = changes(&old, &new);
        assert_eq!(
            found,
            [
                Change {
                    callsign: "EGLL_ATIS".into(),
                    from: Some("K".into())
                },
                Change {
                    callsign: "EGLL_D_ATIS".into(),
                    from: None
                },
            ]
        );
        assert_eq!(
            summary(&found, &new),
            "EGLL_ATIS: information L is current (was K). EGLL_D_ATIS: online, information A."
        );
        assert!(changes(&new, &new).is_empty());
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "hits the network"]
    fn live_fetch() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        for icao in ["EGLL", "KDEN", "KJFK"] {
            let r = rt.block_on(super::fetch(icao.into()));
            println!(
                "{icao}\n METAR {:?}\n TAF {:?}\n wind {:?} var {:?}",
                r.metar,
                r.taf,
                r.wind(),
                r.metar().and_then(super::variable_range)
            );
            for a in r.atis.as_ref().unwrap() {
                println!(
                    " ATIS {} {:?} {:?} {:?} dep{:?} arr{:?}",
                    a.callsign, a.frequency, a.code, a.updated, a.dep, a.arr
                );
            }
        }
    }
}
