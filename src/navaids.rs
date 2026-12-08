//! Radio navaids (VOR, NDB, DME, TACAN) for the live map, from OurAirports'
//! `navaids.csv`: public domain, worldwide, no account needed. It is
//! community-maintained rather than AIRAC-cycled, so a recently moved or
//! withdrawn aid can lag behind; good for orientation, not for navigation.
//!
//! Downloaded on first use and cached next to the code lookup's files.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const URL: &str = "https://davidmegginson.github.io/ourairports-data/navaids.csv";
const FILE: &str = "navaids.csv";
/// Re-download a cached copy older than this.
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Vor,
    VorDme,
    Vortac,
    Tacan,
    Dme,
    Ndb,
    NdbDme,
}

impl Kind {
    fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "VOR" => Kind::Vor,
            "VOR-DME" => Kind::VorDme,
            "VORTAC" => Kind::Vortac,
            "TACAN" => Kind::Tacan,
            "DME" => Kind::Dme,
            "NDB" => Kind::Ndb,
            "NDB-DME" => Kind::NdbDme,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Vor => "VOR",
            Kind::VorDme => "VOR-DME",
            Kind::Vortac => "VORTAC",
            Kind::Tacan => "TACAN",
            Kind::Dme => "DME",
            Kind::Ndb => "NDB",
            Kind::NdbDme => "NDB-DME",
        }
    }

    pub fn is_ndb(self) -> bool {
        matches!(self, Kind::Ndb | Kind::NdbDme)
    }
}

#[derive(Debug, Clone)]
pub struct Navaid {
    pub ident: String,
    pub name: String,
    pub kind: Kind,
    pub frequency_khz: Option<u32>,
    pub lat: f64,
    pub lon: f64,
}

impl Navaid {
    pub fn frequency(&self) -> Option<String> {
        let khz = self.frequency_khz?;
        Some(if self.kind.is_ndb() {
            format!("{khz} kHz")
        } else {
            format!("{:.2} MHz", khz as f64 / 1000.0)
        })
    }

    /// One line for the map's hover label.
    pub fn describe(&self) -> String {
        let mut out = format!("{} {}", self.ident, self.kind.label());
        if let Some(f) = self.frequency() {
            out.push_str(&format!(" {f}"));
        }
        if !self.name.is_empty() {
            out.push_str(&format!(" · {}", self.name));
        }
        out
    }
}

/// The cached copy when fresh, otherwise a new download. A failed download
/// falls back to a stale copy if there is one.
pub async fn load() -> Result<Arc<Vec<Navaid>>, String> {
    let path = crate::lookup::cache_dir().join(FILE);
    let fresh = tokio::fs::metadata(&path)
        .await
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .is_some_and(|age| age < MAX_AGE);
    if !fresh {
        if let Err(e) = download(&path).await {
            if !path.is_file() {
                return Err(format!("Navaids: {e}"));
            }
        }
    }
    tokio::task::spawn_blocking(move || parse(&path).map(Arc::new))
        .await
        .map_err(|e| e.to_string())?
}

async fn download(path: &Path) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let bytes = client
        .get(URL)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("csv.part");
    tokio::fs::write(&tmp, &bytes)
        .await
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    tokio::fs::rename(&tmp, path)
        .await
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn parse(path: &Path) -> Result<Vec<Navaid>, String> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_path(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    parse_records(&mut reader)
}

fn parse_records<R: std::io::Read>(reader: &mut csv::Reader<R>) -> Result<Vec<Navaid>, String> {
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("navaids.csv has no `{name}` column"))
    };
    let (ident, name, kind, freq, lat, lon) = (
        col("ident")?,
        col("name")?,
        col("type")?,
        col("frequency_khz")?,
        col("latitude_deg")?,
        col("longitude_deg")?,
    );

    let mut out = Vec::new();
    for record in reader.records().flatten() {
        let get = |i: usize| record.get(i).unwrap_or("").trim();
        let (Some(k), Ok(la), Ok(lo)) = (
            Kind::parse(get(kind)),
            get(lat).parse::<f64>(),
            get(lon).parse::<f64>(),
        ) else {
            continue;
        };
        if get(ident).is_empty() {
            continue;
        }
        out.push(Navaid {
            ident: get(ident).to_string(),
            name: get(name).to_string(),
            kind: k,
            frequency_khz: get(freq).parse().ok(),
            lat: la,
            lon: lo,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#""id","filename","ident","name","type","frequency_khz","latitude_deg","longitude_deg","elevation_ft","iso_country"
1,"x","BNN","Bovingdon","VOR-DME",113750,51.726,-0.549,,"GB"
2,"y","1B","Sable Island","NDB",277,43.93,-60.02,,"CA"
3,"z","ZZ","Broken","VOR",,not-a-number,1.0,,"XX"
4,"w","MKR","Marker","OM",75000,1.0,1.0,,"XX"
"#;

    #[test]
    fn parses_navaids_and_skips_bad_rows() {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(SAMPLE.as_bytes());
        let navaids = parse_records(&mut reader).unwrap();
        assert_eq!(navaids.len(), 2);
        assert_eq!(navaids[0].kind, Kind::VorDme);
        assert_eq!(navaids[0].frequency().as_deref(), Some("113.75 MHz"));
        assert_eq!(navaids[1].frequency().as_deref(), Some("277 kHz"));
        assert_eq!(navaids[0].describe(), "BNN VOR-DME 113.75 MHz · Bovingdon");
    }
}
