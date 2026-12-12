//! Where VATSIM controllers work, for the Map tab: the same open data every
//! VATSIM radar site draws airspace from.
//!
//! - The VATSpy data project (`VATSpy.dat` and `Boundaries.geojson`), found
//!   through VATSIM's own `map_data` pointer: FIR and UIR boundaries with the
//!   callsign prefixes that staff them, and airports with the aliases their
//!   controllers log on under (`JFK_TWR`, `SOCAL_APP`).
//! - The SimAware TRACON project (`TRACONBoundaries.geojson`): approach
//!   areas, keyed by callsign prefix and, for some, suffix.
//!
//! Downloaded on first use, cached on disk and refreshed every few days. A
//! failed refresh falls back to the cached copy.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::Value;

const MAP_DATA_URL: &str = "https://api.vatsim.net/api/map_data/";
const TRACON_URL: &str = "https://github.com/vatsimnetwork/simaware-tracon-project/releases/latest/download/TRACONBoundaries.geojson";

const DAT_FILE: &str = "VATSpy.dat";
const FIR_FILE: &str = "Boundaries.geojson";
const TRACON_FILE: &str = "TRACONBoundaries.geojson";
/// Re-download cached copies older than this. The projects release every
/// few weeks; a stale copy only means a recently redrawn sector is off.
const MAX_AGE: Duration = Duration::from_secs(3 * 24 * 3600);

/// A ring of (lat, lon) points, open (the first point is not repeated).
pub type Ring = Vec<(f64, f64)>;

#[derive(Debug, Clone)]
pub struct Airport {
    pub icao: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// One drawn piece of a FIR: VATSpy splits some FIRs into several, and
/// keeps oceanic parts apart from land ones.
#[derive(Debug, Clone)]
pub struct Boundary {
    pub oceanic: bool,
    /// Where the name goes, (lat, lon).
    pub label: Option<(f64, f64)>,
    /// The outer ring of each polygon. Holes are left out: they are rare and
    /// a translucent fill over one does no harm.
    pub rings: Vec<Ring>,
}

#[derive(Debug, Clone)]
struct Fir {
    icao: String,
    name: String,
    /// Callsign prefix the FIR is staffed under, if it differs from `icao`.
    callsign: String,
    boundary: String,
}

#[derive(Debug, Clone)]
struct Uir {
    icao: String,
    name: String,
    firs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Tracon {
    pub id: String,
    pub name: String,
    prefixes: Vec<String>,
    /// Only callsigns ending in this match, e.g. `TWR` for tower areas.
    suffix: Option<String>,
    pub label: Option<(f64, f64)>,
    pub rings: Vec<Ring>,
}

/// The airspace a centre or flight service callsign covers.
#[derive(Debug, Clone)]
pub struct SectorMatch<'a> {
    /// Stable across feeds: boundary id plus oceanic flag.
    pub key: String,
    /// What the map labels it with: the FIR, or the UIR it is part of.
    pub code: String,
    pub name: String,
    /// Staffed as part of an upper area or by flight service.
    pub upper: bool,
    pub parts: Vec<&'a Boundary>,
}

#[derive(Debug, Default)]
pub struct Spy {
    airports: Vec<Airport>,
    /// By ICAO, real airports winning over pseudo ones.
    by_icao: HashMap<String, usize>,
    /// By alias (IATA, FAA or a facility name like SOCAL).
    by_alias: HashMap<String, usize>,
    firs: Vec<Fir>,
    /// FIR indices by the first callsign segment of their ICAO and callsign.
    firs_by_prefix: HashMap<String, Vec<usize>>,
    uirs: Vec<Uir>,
    uirs_by_prefix: HashMap<String, Vec<usize>>,
    boundaries: HashMap<String, Vec<Boundary>>,
    tracons: Vec<Tracon>,
    tracons_by_prefix: HashMap<String, Vec<usize>>,
}

/// The first segment of a callsign: `EDGG` in `EDGG_N_CTR`.
fn head(callsign: &str) -> &str {
    callsign.split('_').next().unwrap_or("")
}

/// `EDGG__N_CTR` → `EDGG_N_CTR`: relief and odd logins double underscores.
pub fn normalise(callsign: &str) -> String {
    callsign
        .split('_')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Everything but the position suffix: `EDGG_N` in `EDGG_N_CTR`.
fn middle(callsign: &str) -> String {
    let parts: Vec<&str> = callsign.split('_').collect();
    parts[..parts.len().saturating_sub(1)].join("_")
}

impl Spy {
    /// An airport by the code its controllers log on under, the way VATSIM
    /// radar sites resolve it: an alias first (so `JFK` is Kennedy rather than
    /// some JFK ICAO), then an ICAO.
    pub fn airport(&self, code: &str) -> Option<&Airport> {
        if code.is_empty() {
            return None;
        }
        self.by_alias
            .get(code)
            .or_else(|| self.by_icao.get(code))
            .map(|&i| &self.airports[i])
    }

    /// An airport by ICAO only, for flight plan airports.
    pub fn airport_icao(&self, icao: &str) -> Option<&Airport> {
        self.by_icao.get(icao).map(|&i| &self.airports[i])
    }

    pub fn boundary_parts(&self) -> impl Iterator<Item = &Boundary> {
        self.boundaries.values().flatten()
    }

    /// The FIRs a callsign covers. Among those whose ICAO or callsign
    /// prefix the callsign starts with, the longest wins, and one equal to
    /// the callsign without its position suffix beats any.
    fn firs_for(&self, callsign: &str) -> Vec<&Fir> {
        let Some(list) = self.firs_by_prefix.get(head(callsign)) else {
            return Vec::new();
        };
        let middle = middle(callsign);
        let mut best = 0;
        let mut out: Vec<&Fir> = Vec::new();
        for &i in list {
            let fir = &self.firs[i];
            let by_callsign = !fir.callsign.is_empty() && callsign.starts_with(&fir.callsign);
            let by_icao = callsign.starts_with(&fir.icao);
            if !by_callsign && !by_icao {
                continue;
            }
            // A FIR with a callsign prefix of its own is staffed under that
            // prefix; its ICAO alone only makes it a runner-up.
            let own = if fir.callsign.is_empty() {
                &fir.icao
            } else {
                &fir.callsign
            };
            let score = if *own == middle || *own == callsign {
                usize::MAX
            } else if fir.icao == middle {
                usize::MAX - 1
            } else if by_callsign {
                fir.callsign.len()
            } else {
                fir.icao.len()
            };
            if score > best {
                best = score;
                out.clear();
            }
            if score == best && !out.iter().any(|f| f.boundary == fir.boundary) {
                out.push(fir);
            }
        }
        out
    }

    fn parts(&self, fir: &Fir) -> Option<&Vec<Boundary>> {
        self.boundaries
            .get(&fir.boundary)
            .or_else(|| self.boundaries.get(&fir.icao))
    }

    fn sector<'a>(
        &'a self,
        fir: &'a Fir,
        oceanic: bool,
        upper: Option<&Uir>,
    ) -> Option<SectorMatch<'a>> {
        let all = self.parts(fir)?;
        // Flight service works the oceanic part where there is one.
        let wanted: Vec<&Boundary> = all.iter().filter(|b| b.oceanic == oceanic).collect();
        let parts = if wanted.is_empty() {
            all.iter().collect()
        } else {
            wanted
        };
        let oceanic = parts.iter().any(|b| b.oceanic);
        Some(SectorMatch {
            key: format!("{}{}", fir.boundary, if oceanic { "/O" } else { "" }),
            code: upper.map_or(fir.icao.clone(), |u| u.icao.clone()),
            name: upper.map_or(fir.name.clone(), |u| u.name.clone()),
            upper: upper.is_some(),
            parts,
        })
    }

    /// The airspace a centre or flight service callsign covers: every FIR of
    /// an upper area it staffs, otherwise its own FIR.
    pub fn sectors_for(&self, callsign: &str) -> Vec<SectorMatch<'_>> {
        let callsign = normalise(callsign);
        let fss = callsign.ends_with("_FSS");
        let middle = middle(&callsign);
        if let Some(list) = self.uirs_by_prefix.get(head(&callsign)) {
            let uir = list
                .iter()
                .map(|&i| &self.uirs[i])
                .filter(|u| callsign.starts_with(&u.icao))
                .max_by_key(|u| (u.icao == middle, u.icao.len()));
            if let Some(uir) = uir {
                let out: Vec<SectorMatch> = uir
                    .firs
                    .iter()
                    .flat_map(|id| self.firs_for(id))
                    .filter_map(|fir| self.sector(fir, fss, Some(uir)))
                    .collect();
                if !out.is_empty() {
                    return out;
                }
            }
        }
        self.firs_for(&callsign)
            .into_iter()
            .filter_map(|fir| self.sector(fir, fss, None))
            .collect()
    }

    /// The approach (or tower) area an approach or tower callsign covers.
    /// Tower only matches areas drawn for towers, which carry a suffix.
    pub fn tracon_for(&self, callsign: &str, approach: bool) -> Option<&Tracon> {
        let callsign = normalise(callsign);
        let list = self.tracons_by_prefix.get(head(&callsign))?;
        let mut best: Option<(&Tracon, usize)> = None;
        for &i in list {
            let t = &self.tracons[i];
            match &t.suffix {
                Some(s) if !callsign.ends_with(s.as_str()) => continue,
                None if !approach => continue,
                _ => {}
            }
            let matched = t
                .prefixes
                .iter()
                .filter(|p| callsign.starts_with(p.as_str()))
                .map(String::len)
                .max();
            if let Some(len) = matched {
                if best.is_none_or(|(_, b)| len > b) {
                    best = Some((t, len));
                }
            }
        }
        best.map(|(t, _)| t)
    }

    /// The airport a TRACON's matched prefix names, for callsigns whose own
    /// prefix is not an airport (`NCT_APP` → the area's prefix).
    pub fn tracon_airport(&self, tracon: &Tracon, callsign: &str) -> Option<&Airport> {
        tracon
            .prefixes
            .iter()
            .filter(|p| callsign.starts_with(p.as_str()))
            .find_map(|p| self.airport(head(p)))
    }
}

// --- Loading -----------------------------------------------------------------

fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| crate::paths::home().join(".cache"))
        .join("wilco")
        .join("vatspy")
}

fn fresh(path: &Path) -> bool {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < MAX_AGE)
}

/// The cached data when fresh, otherwise a new download.
pub async fn load() -> Result<Arc<Spy>, String> {
    let dir = cache_dir();
    let files = [DAT_FILE, FIR_FILE, TRACON_FILE].map(|f| dir.join(f));
    if !files.iter().all(|f| fresh(f)) {
        if let Err(e) = download(&dir).await {
            if !files.iter().all(|f| f.is_file()) {
                return Err(format!("VATSIM sectors: {e}"));
            }
        }
    }
    tokio::task::spawn_blocking(move || {
        let read = |p: &Path| std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
        let dat = read(&files[0])?;
        let firs = read(&files[1])?;
        let tracons = read(&files[2])?;
        parse(&String::from_utf8_lossy(&dat), &firs, &tracons).map(Arc::new)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Deserialize)]
struct MapData {
    current_commit_hash: String,
    vatspy_dat_url: String,
    fir_boundaries_geojson_url: String,
}

async fn download(dir: &Path) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let get = |url: String| {
        let client = client.clone();
        async move {
            client
                .get(&url)
                .send()
                .await
                .and_then(reqwest::Response::error_for_status)
                .map_err(|e| e.to_string())?
                .bytes()
                .await
                .map_err(|e| e.to_string())
        }
    };
    let pointer: MapData = serde_json::from_slice(&get(MAP_DATA_URL.to_string()).await?)
        .map_err(|e| format!("map data: {e}"))?;
    let (dat, firs, tracons) = tokio::try_join!(
        get(pointer.vatspy_dat_url),
        get(pointer.fir_boundaries_geojson_url),
        get(TRACON_URL.to_string()),
    )?;
    // Checked before anything replaces a working cache.
    parse(&String::from_utf8_lossy(&dat), &firs, &tracons)?;
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, bytes) in [
        (DAT_FILE, &dat),
        (FIR_FILE, &firs),
        (TRACON_FILE, &tracons),
        ("version", &pointer.current_commit_hash.into_bytes().into()),
    ] {
        let path = dir.join(name);
        let tmp = path.with_extension("part");
        tokio::fs::write(&tmp, bytes)
            .await
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        tokio::fs::rename(&tmp, &path)
            .await
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

// --- Parsing -----------------------------------------------------------------

/// The `|`-separated lines of one `[Section]` of VATSpy.dat, comments and
/// trailing `;` remarks dropped.
fn section<'a>(dat: &'a str, title: &str) -> impl Iterator<Item = Vec<&'a str>> {
    let header = format!("[{title}]");
    let mut inside = false;
    dat.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == header;
            return None;
        }
        if !inside || line.is_empty() || line.starts_with(';') {
            return None;
        }
        Some(
            line.split('|')
                .map(|f| f.split(';').next().unwrap_or("").trim())
                .collect(),
        )
    })
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn label(props: &Value) -> Option<(f64, f64)> {
    Some((number(&props["label_lat"])?, number(&props["label_lon"])?))
}

/// The outer ring of every polygon of a Polygon or MultiPolygon geometry.
fn rings(geometry: &Value) -> Vec<Ring> {
    let ring = |r: &Value| -> Option<Ring> {
        let mut out: Ring = r
            .as_array()?
            .iter()
            .filter_map(|p| Some((number(p.get(1)?)?, number(p.get(0)?)?)))
            .collect();
        if out.len() > 1 && out.first() == out.last() {
            out.pop();
        }
        (out.len() >= 3).then_some(out)
    };
    let outer = |poly: &Value| poly.as_array().and_then(|p| p.first()).and_then(ring);
    let coords = &geometry["coordinates"];
    match geometry["type"].as_str() {
        Some("Polygon") => outer(coords).into_iter().collect(),
        Some("MultiPolygon") => coords
            .as_array()
            .map(|polys| polys.iter().filter_map(outer).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Features of a FeatureCollection, unwrapping the nested collections the
/// TRACON file uses for some entries.
fn features(json: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    for f in json["features"].as_array().into_iter().flatten() {
        if f["type"] == "FeatureCollection" {
            out.extend(features(f));
        } else {
            out.push(f);
        }
    }
    out
}

fn parse(dat: &str, fir_json: &[u8], tracon_json: &[u8]) -> Result<Spy, String> {
    let mut spy = Spy::default();
    let mut real = std::collections::HashSet::new();

    for f in section(dat, "Airports") {
        let [icao, name, lat, lon, alias, _fir, pseudo, ..] = f[..] else {
            continue;
        };
        let (Ok(lat), Ok(lon)) = (lat.parse::<f64>(), lon.parse::<f64>()) else {
            continue;
        };
        if icao.is_empty() {
            continue;
        }
        let pseudo = pseudo == "1";
        let index = spy.airports.len();
        spy.airports.push(Airport {
            icao: icao.to_string(),
            name: name.to_string(),
            lat,
            lon,
        });
        // The first real entry for an ICAO wins; a pseudo one only fills a gap.
        if !spy.by_icao.contains_key(icao) || (!pseudo && !real.contains(icao)) {
            spy.by_icao.insert(icao.to_string(), index);
        }
        if !pseudo {
            real.insert(icao.to_string());
        }
        if !alias.is_empty() {
            spy.by_alias.entry(alias.to_string()).or_insert(index);
        }
    }

    for f in section(dat, "FIRs") {
        let [icao, name, callsign, boundary, ..] = f[..] else {
            continue;
        };
        if icao.is_empty() {
            continue;
        }
        let index = spy.firs.len();
        let fir = Fir {
            icao: icao.to_string(),
            name: name.to_string(),
            callsign: callsign.to_string(),
            boundary: if boundary.is_empty() { icao } else { boundary }.to_string(),
        };
        let mut keys = vec![head(&fir.icao).to_string()];
        if !fir.callsign.is_empty() {
            keys.push(head(&fir.callsign).to_string());
        }
        keys.dedup();
        for key in keys {
            spy.firs_by_prefix.entry(key).or_default().push(index);
        }
        spy.firs.push(fir);
    }

    for f in section(dat, "UIRs") {
        let [icao, name, firs, ..] = f[..] else {
            continue;
        };
        if icao.is_empty() {
            continue;
        }
        let index = spy.uirs.len();
        spy.uirs_by_prefix
            .entry(head(icao).to_string())
            .or_default()
            .push(index);
        spy.uirs.push(Uir {
            icao: icao.to_string(),
            name: name.to_string(),
            firs: firs
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
        });
    }
    if spy.airports.is_empty() || spy.firs.is_empty() {
        return Err("VATSpy.dat has no airports or FIRs".into());
    }

    let json: Value =
        serde_json::from_slice(fir_json).map_err(|e| format!("FIR boundaries: {e}"))?;
    for f in features(&json) {
        let props = &f["properties"];
        let Some(id) = props["id"].as_str() else {
            continue;
        };
        let rings = rings(&f["geometry"]);
        if rings.is_empty() {
            continue;
        }
        spy.boundaries
            .entry(id.to_string())
            .or_default()
            .push(Boundary {
                oceanic: number(&props["oceanic"]).is_some_and(|n| n != 0.0),
                label: label(props),
                rings,
            });
    }
    if spy.boundaries.is_empty() {
        return Err("FIR boundaries are empty".into());
    }

    let json: Value =
        serde_json::from_slice(tracon_json).map_err(|e| format!("TRACON boundaries: {e}"))?;
    for f in features(&json) {
        let props = &f["properties"];
        let prefixes: Vec<String> = props["prefix"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str())
            .map(String::from)
            .collect();
        let rings = rings(&f["geometry"]);
        if prefixes.is_empty() || rings.is_empty() {
            continue;
        }
        let index = spy.tracons.len();
        let mut keys: Vec<String> = prefixes.iter().map(|p| head(p).to_string()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            spy.tracons_by_prefix.entry(key).or_default().push(index);
        }
        spy.tracons.push(Tracon {
            id: props["id"].as_str().unwrap_or_default().to_string(),
            name: props["name"].as_str().unwrap_or_default().to_string(),
            prefixes,
            suffix: props["suffix"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(String::from),
            label: label(props),
            rings,
        });
    }
    Ok(spy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAT: &str = "\
[Countries]
United Kingdom|EG|Control

[Airports]
EGLL|London Heathrow|51.4775|-0.461389|LHR|EGTT|0
KJFK|New York-John F. Kennedy Intl NY|40.63975|-73.778925|JFK|KZNY|0
KLAX|Los Angeles Intl|33.942536|-118.408075|LAX|KZLA|0
KLAX|SOCAL Combined|33.942536|-118.408075|SCT|KZLA|1

[FIRs]
EGTT|London||EGTT
EGTT|London (Thames)|LON_S|EGTT-S
EDGG|Langen||EDGG
EDGG-N|Langen Radar (North)|EDGG_N|EDGG-N
CZQX|Gander|GAND|CZQX
EISN|Shannon||EISN

[UIRs]
EURW|Europe West|EGTT,EISN

[IDL]
90.0|-180.0
";

    fn square(id: &str, oceanic: u8, lat: f64, lon: f64) -> String {
        format!(
            r#"{{"type":"Feature","properties":{{"id":"{id}","oceanic":"{oceanic}","label_lat":"{lat}","label_lon":"{lon}"}},
               "geometry":{{"type":"MultiPolygon","coordinates":[[[[{lon},{lat}],[{lo2},{lat}],[{lo2},{la2}],[{lon},{la2}],[{lon},{lat}]]]]}}}}"#,
            lo2 = lon + 1.0,
            la2 = lat + 1.0
        )
    }

    fn spy() -> Spy {
        let firs = format!(
            r#"{{"type":"FeatureCollection","features":[{}]}}"#,
            [
                square("EGTT", 0, 51.0, -1.0),
                square("EGTT-S", 0, 50.0, -1.0),
                square("EDGG", 0, 50.0, 8.0),
                square("EDGG-N", 0, 51.0, 8.0),
                square("CZQX", 0, 49.0, -55.0),
                square("CZQX", 1, 50.0, -40.0),
                square("EISN", 0, 53.0, -8.0),
            ]
            .join(",")
        );
        let tracons = r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","properties":{"id":"SCT","prefix":["SCT","LAX"],"name":"SoCal Approach"},
             "geometry":{"type":"Polygon","coordinates":[[[-119,33],[-117,33],[-117,35],[-119,35],[-119,33]]]}},
            {"type":"FeatureCollection","features":[
                {"type":"Feature","properties":{"id":"N90","prefix":["NY","JFK"],"name":"New York Approach"},
                 "geometry":{"type":"Polygon","coordinates":[[[-75,40],[-73,40],[-73,41],[-75,40]]]}}]},
            {"type":"Feature","properties":{"id":"EGLL","prefix":["EGLL"],"suffix":"TWR","name":"Heathrow Tower"},
             "geometry":{"type":"Polygon","coordinates":[[[-0.6,51.4],[-0.3,51.4],[-0.3,51.6],[-0.6,51.4]]]}}
        ]}"#;
        parse(DAT, firs.as_bytes(), tracons.as_bytes()).unwrap()
    }

    #[test]
    fn airports_by_alias_then_icao() {
        let s = spy();
        assert_eq!(s.airport("JFK").unwrap().icao, "KJFK");
        assert_eq!(s.airport("EGLL").unwrap().name, "London Heathrow");
        // The pseudo entry doesn't replace the real one.
        assert_eq!(s.airport("KLAX").unwrap().name, "Los Angeles Intl");
        assert_eq!(s.airport("SCT").unwrap().icao, "KLAX");
        assert!(s.airport("ZZZZ").is_none());
    }

    #[test]
    fn centre_callsigns_find_their_fir() {
        let s = spy();
        let keys = |c: &str| {
            s.sectors_for(c)
                .into_iter()
                .map(|m| m.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(keys("EDGG_CTR"), ["EDGG"]);
        assert_eq!(keys("EDGG_N_CTR"), ["EDGG-N"]);
        assert_eq!(keys("EDGG__N_CTR"), ["EDGG-N"]);
        assert_eq!(keys("LON_S_CTR"), ["EGTT-S"]);
        assert_eq!(keys("EGTT_CTR"), ["EGTT"]);
        // Flight service takes the oceanic part, a centre the land one.
        assert_eq!(keys("GAND_FSS"), ["CZQX/O"]);
        assert_eq!(keys("GAND_CTR"), ["CZQX"]);
        // An upper area lights up each of its FIRs, under its own name.
        let uir = s.sectors_for("EURW_FSS");
        assert_eq!(uir.len(), 2);
        assert!(uir.iter().all(|m| m.upper && m.code == "EURW"));
        assert!(keys("XXXX_CTR").is_empty());
    }

    #[test]
    fn approach_callsigns_find_their_tracon() {
        let s = spy();
        assert_eq!(s.tracon_for("SCT_APP", true).unwrap().id, "SCT");
        assert_eq!(s.tracon_for("LAX_APP", true).unwrap().id, "SCT");
        // From inside the nested collection.
        assert_eq!(s.tracon_for("JFK_APP", true).unwrap().id, "N90");
        // Tower only gets an area drawn for towers.
        assert_eq!(s.tracon_for("EGLL_TWR", false).unwrap().id, "EGLL");
        assert!(s.tracon_for("EGLL_APP", true).is_none());
        assert!(s.tracon_for("SCT_TWR", false).is_none());
        let t = s.tracon_for("SCT_APP", true).unwrap();
        assert_eq!(s.tracon_airport(t, "SCT_APP").unwrap().icao, "KLAX");
        // Closed rings come back open.
        assert_eq!(t.rings[0].len(), 4);
    }

    /// `VATSPY_DIR=/path/with/the/three/files cargo test -- --ignored`
    #[test]
    #[ignore]
    fn parses_real_data() {
        let dir = PathBuf::from(std::env::var("VATSPY_DIR").expect("VATSPY_DIR"));
        let read = |f| std::fs::read(dir.join(f)).unwrap();
        let s = parse(
            &String::from_utf8_lossy(&read(DAT_FILE)),
            &read(FIR_FILE),
            &read("TRACON.geojson"),
        )
        .unwrap();
        eprintln!(
            "{} airports, {} FIRs, {} boundaries, {} TRACONs",
            s.airports.len(),
            s.firs.len(),
            s.boundaries.len(),
            s.tracons.len()
        );
        for c in [
            "EGTT_CTR",
            "LON_S_CTR",
            "EDGG_N_CTR",
            "KZNY_CTR",
            "NY_CTR",
            "EURW_FSS",
            "CZQX_FSS",
        ] {
            let m: Vec<_> = s
                .sectors_for(c)
                .into_iter()
                .map(|m| (m.key, m.code))
                .collect();
            eprintln!("{c}: {m:?}");
        }
        for c in [
            "EGLL_APP", "NCT_APP", "SCT_APP", "JFK_APP", "N90_APP", "LON_APP", "EGLL_TWR",
        ] {
            eprintln!(
                "{c}: {:?}",
                s.tracon_for(c, c.ends_with("APP")).map(|t| &t.id)
            );
        }
        assert!(!s.sectors_for("EGTT_CTR").is_empty());
    }
}
