use std::path::{Path, PathBuf};

use serde_json::Value;

pub const API_URL: &str = "https://simbrief.com/api/xml.fetcher.php?userid={username}&json=1";

/// The subset of the OFP the app actually uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ofp {
    pub origin_icao: String,
    pub destination_icao: String,
    pub timecode: String,
    pub icao_airline: String,
    pub flight_number: String,
    pub aircraft: String,
    pub origin_name: String,
    pub destination_name: String,
}

impl Ofp {
    pub fn pair(&self) -> String {
        format!("{}{}", self.origin_icao, self.destination_icao)
    }

    pub fn as_flight_info(&self) -> crate::config::FlightInfo {
        crate::config::FlightInfo {
            icao_airline: Some(self.icao_airline.clone()),
            flight_number: Some(self.flight_number.clone()),
            aircraft: Some(self.aircraft.clone()),
            origin: Some(self.origin_icao.clone()),
            destination: Some(self.destination_icao.clone()),
            timecode: Some(self.timecode.clone()),
            origin_name: Some(self.origin_name.clone()),
            destination_name: Some(self.destination_name.clone()),
        }
    }
}

pub fn api_url(username: &str) -> String {
    API_URL.replace("{username}", username.trim())
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())
}

/// Raw fetch, used by the auto-update poll which only needs `time_generated`.
pub async fn fetch_raw(username: String) -> Result<Value, String> {
    let url = api_url(&username);
    let response = client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    response.json::<Value>().await.map_err(|e| e.to_string())
}

pub fn timecode_of(data: &Value) -> Option<String> {
    data.get("params")?
        .get("time_generated")
        .and_then(scalar_string)
}

/// Port of the validation and field extraction in `download_flightplan`.
pub fn parse_ofp(data: &Value) -> Result<Ofp, String> {
    let sections = ["fetch", "params", "origin", "destination", "aircraft"];
    for name in sections {
        let present = data
            .get(name)
            .map(|v| match v {
                Value::Object(map) => !map.is_empty(),
                Value::Null => false,
                _ => true,
            })
            .unwrap_or(false);
        if !present {
            return Err(
                "Incomplete data received from SimBrief. Check your flightplan.".to_string(),
            );
        }
    }

    let general = data.get("general");
    let params = data.get("params");
    let origin = data.get("origin");
    let destination = data.get("destination");
    let aircraft = data.get("aircraft");

    let origin_icao = field(origin, "icao_code").ok_or("SimBrief returned no origin ICAO code.")?;
    let destination_icao =
        field(destination, "icao_code").ok_or("SimBrief returned no destination ICAO code.")?;
    let timecode =
        field(params, "time_generated").ok_or("SimBrief returned no generation timestamp.")?;

    Ok(Ofp {
        origin_icao,
        destination_icao,
        timecode,
        icao_airline: field(general, "icao_airline").unwrap_or_else(|| "Private Charter".into()),
        flight_number: field(general, "flight_number").unwrap_or_else(|| "N/A".into()),
        aircraft: field(aircraft, "icao_code").unwrap_or_else(|| "N/A".into()),
        origin_name: field(origin, "name").unwrap_or_else(|| "N/A".into()),
        destination_name: field(destination, "name").unwrap_or_else(|| "N/A".into()),
    })
}

fn field(section: Option<&Value>, key: &str) -> Option<String> {
    section?.get(key).and_then(scalar_string)
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub async fn fetch_ofp(username: String) -> Result<Ofp, String> {
    let data = fetch_raw(username).await?;
    parse_ofp(&data)
}

/// Downloads one flightplan file. Returns the bytes written.
pub async fn download_file(
    url: String,
    directory: PathBuf,
    filename: String,
) -> Result<u64, String> {
    let bytes = client()?
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?;

    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|e| format!("{}: {e}", directory.display()))?;

    let target: PathBuf = Path::new(&directory).join(&filename);
    let len = bytes.len() as u64;
    tokio::fs::write(&target, bytes)
        .await
        .map_err(|e| format!("{}: {e}", target.display()))?;
    Ok(len)
}
