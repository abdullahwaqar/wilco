use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;

use crate::style;

#[derive(Debug, Clone, Default)]
pub struct Briefing {
    pub date: String,
    pub callsign: String,
    pub aircraft: String,
    pub aircraft_reg: String,
    pub aircraft_name: String,
    pub etd: String,
    pub eta: String,

    pub dep: String,
    pub arr: String,
    pub altn: String,
    pub cruise: String,
    pub cruise_mach: String,
    pub cruise_tas: String,
    pub cost_index: String,

    pub dep_rwy: String,
    pub arr_rwy: String,
    pub sid: String,
    pub star: String,
    pub route: String,

    /// "LBS" or "KG" — every mass field below is already suffixed with this.
    pub weight_unit: &'static str,
    pub zfw: String,
    pub max_zfw: String,
    pub tow: String,
    pub max_tow: String,
    pub est_ldw: String,
    pub max_ldw: String,
    pub oew: String,
    pub payload: String,
    pub cargo: String,

    pub block_fuel: String,
    pub fuel_taxi: String,
    pub fuel_trip: String,
    pub fuel_contingency: String,
    pub fuel_alternate: String,
    pub fuel_reserve: String,
    pub fuel_extra: String,
    pub fuel_takeoff: String,
    pub fuel_landing: String,

    pub pax: String,
    pub wind_component: String,
    pub distance_nm: String,
    pub air_distance_nm: String,
    pub air_time: String,

    /// Filed departure weather.
    pub metar_dep: String,
    /// Current conditions at the destination, where SimBrief has them —
    /// distinct from the forecast below.
    pub metar_arr: String,
    /// Destination forecast.
    pub taf_arr: String,
    /// Alternate's current conditions, when SimBrief bundles them.
    pub metar_altn: String,

    pub dep_name: Option<String>,
    pub arr_name: Option<String>,
    pub altn_name: Option<String>,
}

const DASH: &str = "—";
const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

fn get(value: &Value, key: &str) -> Option<Value> {
    value.get(key).cloned()
}

fn as_str(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

fn as_num(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn field(section: &Value, key: &str) -> Option<String> {
    get(section, key).as_ref().and_then(as_str)
}

fn numeric_field(section: &Value, key: &str) -> Option<f64> {
    get(section, key).as_ref().and_then(as_num)
}

/// `epoch * 1000` in the JS became a JS-Date; here we just work in seconds.
fn ymd_hm_utc(epoch_seconds: i64) -> Option<(u32, u32, u32, u32)> {
    let dt = chrono::DateTime::from_timestamp(epoch_seconds, 0)?;
    use chrono::Datelike;
    use chrono::Timelike;
    Some((dt.day(), dt.month0(), dt.hour(), dt.minute()))
}

fn stamp(epoch_seconds: i64) -> String {
    match ymd_hm_utc(epoch_seconds) {
        Some((day, month0, hour, minute)) => {
            format!("{} {day:02} {hour:02}{minute:02}Z", MONTHS[month0 as usize])
        }
        None => DASH.to_string(),
    }
}

/// Field paths below beyond the original reference project (fuel breakdown,
/// weights, aircraft reg/name, cruise speed, arrival/alternate weather) are
/// this module's best-effort read of the documented SimBrief OFP JSON shape,
/// not something verified against a live payload in this session. Every one
/// of them degrades to a dash rather than guessing at a value if the key
/// turns out to be named differently on the account this runs against — so
/// a wrong guess here costs a blank field, never a wrong number.
pub fn parse(json: &Value) -> Briefing {
    let empty = Value::Null;
    let params = json.get("params").unwrap_or(&empty);
    let general = json.get("general").unwrap_or(&empty);
    let origin = json.get("origin").unwrap_or(&empty);
    let destination = json.get("destination").unwrap_or(&empty);
    let alternate = json.get("alternate").unwrap_or(&empty);
    let weather = json.get("weather").unwrap_or(&empty);
    let fuel = json.get("fuel").unwrap_or(&empty);
    let times = json.get("times").unwrap_or(&empty);
    let weights = json.get("weights").unwrap_or(&empty);
    let aircraft = json.get("aircraft").unwrap_or(&empty);

    let mut b = Briefing::default();

    let weight_unit: &'static str = match field(params, "units").as_deref() {
        Some("kgs") | Some("kg") => "KG",
        _ => "LBS",
    };
    b.weight_unit = weight_unit;
    let mass = |value: Option<f64>| -> String {
        value
            .map(|v| format!("{} {weight_unit}", v.round()))
            .unwrap_or_else(|| DASH.to_string())
    };

    let generated =
        numeric_field(params, "time_generated").or_else(|| numeric_field(params, "date_utc"));
    b.date = generated
        .map(|ts| {
            let (day, month0, ..) = ymd_hm_utc(ts as i64).unwrap_or((0, 0, 0, 0));
            format!("{} {day}, {}", MONTHS[month0 as usize], year_of(ts as i64))
        })
        .unwrap_or_else(|| DASH.to_string());

    let airline = field(general, "icao_airline").unwrap_or_default();
    let flight_number = field(general, "flight_number").unwrap_or_default();
    b.callsign = if airline.is_empty() && flight_number.is_empty() {
        DASH.to_string()
    } else {
        format!("{airline}{flight_number}")
    };

    b.dep = field(origin, "icao_code").unwrap_or_else(|| DASH.to_string());
    b.arr = field(destination, "icao_code").unwrap_or_else(|| DASH.to_string());
    b.altn = match alternate {
        Value::Array(list) => list
            .first()
            .and_then(|v| field(v, "icao_code"))
            .unwrap_or_else(|| DASH.to_string()),
        Value::Object(_) => field(alternate, "icao_code").unwrap_or_else(|| DASH.to_string()),
        _ => DASH.to_string(),
    };
    b.aircraft = field(aircraft, "icaocode").unwrap_or_else(|| DASH.to_string());
    b.aircraft_reg = field(aircraft, "reg").unwrap_or_else(|| DASH.to_string());
    b.aircraft_name = field(aircraft, "name").unwrap_or_else(|| DASH.to_string());
    b.cost_index = field(general, "costindex")
        .or_else(|| numeric_field(general, "costindex").map(|n| (n as i64).to_string()))
        .unwrap_or_else(|| DASH.to_string());
    b.cruise_mach = field(general, "cruise_mach").unwrap_or_else(|| DASH.to_string());
    b.cruise_tas = numeric_field(general, "cruise_tas")
        .map(|v| format!("{} KT", v.round()))
        .unwrap_or_else(|| DASH.to_string());

    b.zfw =
        mass(numeric_field(weights, "est_zfw").or_else(|| numeric_field(general, "zfw_weight")));
    b.max_zfw = mass(numeric_field(weights, "max_zfw"));
    b.tow =
        mass(numeric_field(weights, "est_tow").or_else(|| numeric_field(general, "tow_weight")));
    b.max_tow = mass(numeric_field(weights, "max_tow"));
    b.est_ldw = mass(numeric_field(weights, "est_ldw"));
    b.max_ldw = mass(numeric_field(weights, "max_ldw"));
    b.oew = mass(numeric_field(weights, "oew"));
    b.payload = mass(numeric_field(weights, "payload"));
    b.cargo = mass(numeric_field(weights, "cargo"));

    b.block_fuel = mass(numeric_field(fuel, "plan_ramp"));
    b.fuel_taxi = mass(numeric_field(fuel, "taxi"));
    b.fuel_trip = mass(numeric_field(fuel, "enroute_burn"));
    b.fuel_contingency = mass(numeric_field(fuel, "contingency"));
    b.fuel_alternate = mass(numeric_field(fuel, "alternate_burn"));
    b.fuel_reserve = mass(numeric_field(fuel, "reserve"));
    b.fuel_extra = mass(numeric_field(fuel, "extra"));
    b.fuel_takeoff = mass(numeric_field(fuel, "plan_takeoff"));
    b.fuel_landing = mass(numeric_field(fuel, "plan_landing"));

    b.pax = field(general, "passengers")
        .or_else(|| numeric_field(general, "passengers").map(|n| (n as i64).to_string()))
        .unwrap_or_else(|| DASH.to_string());
    b.distance_nm = numeric_field(general, "gc_distance")
        .map(|v| format!("{} NM", v.round()))
        .unwrap_or_else(|| DASH.to_string());
    b.air_distance_nm = numeric_field(general, "air_distance")
        .map(|v| format!("{} NM", v.round()))
        .unwrap_or_else(|| DASH.to_string());

    let wc = numeric_field(general, "avg_wind_comp")
        .or_else(|| numeric_field(general, "wind_component"))
        .unwrap_or(0.0) as i64;
    b.wind_component = if wc >= 0 {
        format!("TL{wc} KT")
    } else {
        format!("HD{} KT", wc.abs())
    };

    b.cruise = numeric_field(general, "initial_altitude")
        .map(|alt| {
            let alt = alt as i64;
            if alt >= 1000 {
                format!("FL{}", (alt as f64 / 100.0).round() as i64)
            } else {
                format!("FL{alt}")
            }
        })
        .unwrap_or_else(|| DASH.to_string());

    let enroute_seconds = numeric_field(times, "est_time_enroute").unwrap_or(0.0) as i64;
    let hours = enroute_seconds / 3600;
    let minutes = (enroute_seconds % 3600) / 60;
    b.air_time = if hours > 0 {
        format!("{hours}h {minutes}min")
    } else {
        format!("{minutes}min")
    };

    let est_off = numeric_field(times, "est_off").map(|v| v as i64);
    b.etd = est_off.map(stamp).unwrap_or_else(|| DASH.to_string());
    let sta = est_off.map(|off| off + enroute_seconds);
    b.eta = sta.map(stamp).unwrap_or_else(|| DASH.to_string());

    b.dep_rwy = field(origin, "plan_rwy").unwrap_or_else(|| DASH.to_string());
    b.arr_rwy = field(destination, "plan_rwy").unwrap_or_else(|| DASH.to_string());
    b.sid = field(general, "sid_ident")
        .or_else(|| field(json, "sid"))
        .unwrap_or_else(|| DASH.to_string());
    let star_raw = field(general, "star_ident").unwrap_or_default();
    b.star = if star_raw.is_empty() || star_raw == "DCT" {
        "NONE".to_string()
    } else {
        star_raw
    };
    b.route = field(general, "route").unwrap_or_else(|| DASH.to_string());

    b.metar_dep = field(weather, "orig_metar").unwrap_or_else(|| DASH.to_string());
    b.metar_arr = field(weather, "dest_metar").unwrap_or_else(|| DASH.to_string());
    b.taf_arr = field(weather, "dest_taf").unwrap_or_else(|| DASH.to_string());
    b.metar_altn = field(weather, "alt_metar").unwrap_or_else(|| DASH.to_string());

    b
}

fn year_of(epoch_seconds: i64) -> i32 {
    use chrono::Datelike;
    chrono::DateTime::from_timestamp(epoch_seconds, 0)
        .map(|dt| dt.year())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightCategory {
    Vfr,
    Mvfr,
    Ifr,
    Lifr,
}

impl FlightCategory {
    pub fn label(self) -> &'static str {
        match self {
            FlightCategory::Vfr => "VFR",
            FlightCategory::Mvfr => "MVFR",
            FlightCategory::Ifr => "IFR",
            FlightCategory::Lifr => "LIFR",
        }
    }

    pub fn colour(self) -> iced::Color {
        match self {
            FlightCategory::Vfr => style::GREEN,
            FlightCategory::Mvfr => style::CYAN,
            FlightCategory::Ifr => style::AMBER,
            FlightCategory::Lifr => style::RED,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SkyLayer {
    pub cover: String,
    pub height_ft: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct WxCard {
    pub raw: String,
    pub wind: Option<(String, String)>, // (direction label, speed label)
    pub visibility: Option<String>,
    pub sky: Vec<SkyLayer>,
    pub temp_dewpoint: Option<(i32, i32)>,
    pub altimeter: Option<String>,
    pub cavok: bool,
    pub weather_codes: Vec<String>,
    pub category: Option<FlightCategory>,
}

fn wind_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{3}|VRB)(\d{2,3})(G(\d{2,3}))?(KT|MPS)\b").unwrap())
}

fn vis_meters_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s(\d{4})\s").unwrap())
}

fn vis_sm_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(\d{1,2})SM\b").unwrap())
}

fn sky_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(FEW|SCT|BKN|OVC)(\d{3})\b").unwrap())
}

fn temp_dew_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(M?\d{2})/(M?\d{2})\b").unwrap())
}

fn qnh_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(Q(\d{4})|A(\d{4}))\b").unwrap())
}

fn wx_code_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b[+-]?(VC)?(MI|PR|BC|DR|BL|SH|TS|FZ)?(DZ|RA|SN|SG|IC|PL|GR|GS|UP|BR|FG|FU|VA|DU|SA|HZ|PY|PO|SQ|FC|SS|DS)+\b")
            .unwrap()
    })
}

fn parse_num(text: &str) -> i32 {
    if let Some(rest) = text.strip_prefix('M') {
        -rest.parse::<i32>().unwrap_or(0)
    } else {
        text.parse::<i32>().unwrap_or(0)
    }
}

/// Decodes a single base weather group (works for a METAR, or the leading
/// group of a TAF before its first change indicator). This intentionally
/// does not track BECMG/TEMPO/FM segments.
pub fn decode(raw: &str) -> Option<WxCard> {
    let raw = raw.trim();
    if raw.is_empty() || raw == DASH {
        return None;
    }

    // Only look at the base group of a TAF: everything before the first
    // change indicator, mirroring formatTAF's split points.
    let change_re = {
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new(r"\b(FM\d{6}|BECMG|TEMPO|INTER|PROB\d{2})\b").unwrap())
    };
    let base = match change_re.find(raw) {
        Some(m) => &raw[..m.start()],
        None => raw,
    };

    let mut card = WxCard {
        raw: raw.to_string(),
        ..WxCard::default()
    };

    if let Some(caps) = wind_re().captures(base) {
        let dir = &caps[1];
        let speed: i32 = caps[2].parse().unwrap_or(0);
        let gust = caps.get(4).and_then(|m| m.as_str().parse::<i32>().ok());
        let unit = &caps[5];
        let (speed, gust) = if unit == "MPS" {
            (
                (speed as f64 * 1.943_84).round() as i32,
                gust.map(|g| (g as f64 * 1.943_84).round() as i32),
            )
        } else {
            (speed, gust)
        };
        let dir_label = if dir == "VRB" {
            "VRB".to_string()
        } else {
            format!("{dir}°")
        };
        let speed_label = match gust {
            Some(g) => format!("{speed}G{g}KT"),
            None => format!("{speed}KT"),
        };
        card.wind = Some((dir_label, speed_label));
    }

    if base.contains("CAVOK") {
        card.cavok = true;
    } else if let Some(caps) = vis_sm_re().captures(base) {
        card.visibility = Some(format!("{}SM", &caps[1]));
    } else if let Some(caps) = vis_meters_re().captures(base) {
        let meters: i32 = caps[1].parse().unwrap_or(9999);
        card.visibility = Some(if meters >= 9999 {
            "10km+".to_string()
        } else {
            format!("{meters}m")
        });
    }

    for caps in sky_re().captures_iter(base) {
        let cover = caps[1].to_string();
        let height_ft = caps[2].parse::<u32>().ok().map(|h| h * 100);
        card.sky.push(SkyLayer { cover, height_ft });
    }

    if let Some(caps) = temp_dew_re().captures(base) {
        card.temp_dewpoint = Some((parse_num(&caps[1]), parse_num(&caps[2])));
    }

    if let Some(caps) = qnh_re().captures(base) {
        card.altimeter = Some(if let Some(hpa) = caps.get(2) {
            format!("Q{} hPa", hpa.as_str())
        } else if let Some(inhg) = caps.get(3) {
            let value: f64 = inhg.as_str().parse().unwrap_or(0.0);
            format!("{:.2} inHg", value / 100.0)
        } else {
            DASH.to_string()
        });
    }

    for caps in wx_code_re().captures_iter(base) {
        let code = caps[0].to_string();
        // The wind/QNH/sky groups can false-positive against this loose
        // regex; keep only genuine weather abbreviations.
        if code.len() >= 2 && !code.chars().next().unwrap().is_ascii_digit() {
            card.weather_codes.push(code);
        }
    }
    card.weather_codes.dedup();

    card.category = Some(flight_category(&card));
    Some(card)
}

fn flight_category(card: &WxCard) -> FlightCategory {
    let ceiling = card
        .sky
        .iter()
        .filter(|l| l.cover == "BKN" || l.cover == "OVC")
        .filter_map(|l| l.height_ft)
        .min();

    let vis_sm = if card.cavok {
        Some(10.0)
    } else {
        card.visibility.as_ref().and_then(|v| {
            if let Some(sm) = v.strip_suffix("SM") {
                sm.parse::<f64>().ok()
            } else if v.starts_with("10km") {
                Some(10.0)
            } else if let Some(m) = v.strip_suffix('m') {
                m.parse::<f64>().ok().map(|meters| meters / 1609.34)
            } else {
                None
            }
        })
    };

    let ceiling = ceiling.unwrap_or(u32::MAX);
    let vis_sm = vis_sm.unwrap_or(f64::INFINITY);

    if ceiling < 500 || vis_sm < 1.0 {
        FlightCategory::Lifr
    } else if ceiling < 1000 || vis_sm < 3.0 {
        FlightCategory::Ifr
    } else if ceiling < 3000 || vis_sm < 5.0 {
        FlightCategory::Mvfr
    } else {
        FlightCategory::Vfr
    }
}

pub async fn airport_name(icao: String) -> Option<(String, String)> {
    if icao.trim().is_empty() || icao == DASH {
        return None;
    }
    let url = format!(
        "https://ryanburnette.github.io/airports-api/icao/{}.json",
        icao.to_lowercase()
    );
    let response = reqwest::get(&url).await.ok()?;
    let json: Value = response.json().await.ok()?;
    let name = field(&json, "airport_name")?;
    let country = field(&json, "country")?;
    Some((name, country))
}
