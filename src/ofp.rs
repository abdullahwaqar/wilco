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

    /// Waypoint-by-waypoint navlog, used to draw the vertical profile.
    /// Empty if SimBrief didn't return a `navlog.fix` array (e.g. Detailed
    /// Navlog wasn't enabled when the OFP was generated) — the profile
    /// view degrades to "not enough data" rather than guessing.
    pub navlog: Vec<NavlogFix>,

    /// Airport reference points, so the live map route starts and ends on
    /// the field rather than at the first and last navlog fix.
    pub dep_pos: Option<(f64, f64)>,
    pub arr_pos: Option<(f64, f64)>,

    /// Takeoff & Landing Report — the planned runway/config for each
    /// phase plus every runway SimBrief's performance engine evaluated.
    /// `None` if the OFP has no TLR at all (the "Runway Analysis" option
    /// wasn't enabled when it was generated).
    pub tlr: Option<TlrReport>,

    /// SimBrief's ready-made prefile links (`prefile.vatsim.link` and
    /// `prefile.ivao.link`), which open the network's flight plan form
    /// with this OFP's ICAO flight plan filled in.
    pub vatsim_prefile: Option<String>,
    pub ivao_prefile: Option<String>,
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

    b.navlog = parse_navlog(json);
    b.dep_pos = numeric_field(origin, "pos_lat").zip(numeric_field(origin, "pos_long"));
    b.arr_pos = numeric_field(destination, "pos_lat").zip(numeric_field(destination, "pos_long"));
    b.tlr = parse_tlr(json);

    let prefile = |network: &str| {
        json.get("prefile")
            .and_then(|p| p.get(network))
            .and_then(|n| field(n, "link"))
            .filter(|link| link.starts_with("https://"))
    };
    b.vatsim_prefile = prefile("vatsim");
    b.ivao_prefile = prefile("ivao");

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

/// Surface wind from a METAR, in knots. `direction` is `None` for VRB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wind {
    pub direction: Option<f64>,
    pub speed: f64,
    pub gust: Option<f64>,
}

pub fn wind(raw: &str) -> Option<Wind> {
    let caps = wind_re().captures(raw)?;
    let factor = if &caps[5] == "MPS" { 1.943_84 } else { 1.0 };
    Some(Wind {
        direction: caps[1].parse::<f64>().ok(),
        speed: caps[2].parse::<f64>().ok()? * factor,
        gust: caps
            .get(4)
            .and_then(|m| m.as_str().parse::<f64>().ok())
            .map(|g| g * factor),
    })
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

/// A single waypoint from SimBrief's navlog, trimmed to what the vertical
/// profile needs. Field paths (`navlog.fix[].ident/altitude_feet/distance/
/// stage/is_sid_star`) match the schema documented by Microsoft's MSFS
/// avionics mirror (`SimbriefNavlogFix`), which independently corroborates
/// the same shape this module already assumed for other OFP fields — but
/// it's still community documentation of a third party's API, not verified
/// against a live payload in this session. Every field degrades quietly
/// (missing altitude just excludes that fix from the profile line) rather
/// than guessing at a value.
#[derive(Debug, Clone, Default)]
pub struct NavlogFix {
    pub ident: String,
    pub is_sid_star: bool,
    pub stage: String,
    pub altitude_ft: Option<f64>,
    /// Running total distance from the origin, in NM. SimBrief reports
    /// `distance` as the length of that one leg, not a cumulative value —
    /// this field is the cumulative sum, computed once here so the profile
    /// renderer doesn't have to.
    pub distance_from_origin_nm: f64,
    /// `pos_lat` / `pos_long`, for drawing the route on the live map.
    pub position: Option<(f64, f64)>,
}

impl NavlogFix {
    /// Formats the altitude the same way `Briefing::cruise` already does,
    /// so the nav log table and the rest of the document read consistently.
    pub fn altitude_label(&self) -> String {
        match self.altitude_ft {
            Some(alt) => {
                let alt = alt.round() as i64;
                if alt >= 1000 {
                    format!("FL{}", (alt as f64 / 100.0).round() as i64)
                } else {
                    format!("FL{alt}")
                }
            }
            None => DASH.to_string(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TlrRunway {
    pub ident: String,
    pub length_ft: Option<u32>,
    /// The magnetic course SimBrief reports for this runway direction
    /// read directly from the OFP, not derived from the runway number.
    pub magnetic_course: Option<u16>,
    pub ils_frequency: Option<String>,
    /// Takeoff: the performance-limited max weight for this runway/config.
    /// Landing: max weight on a dry runway (`max_weight_dry`).
    pub max_weight: Option<u32>,
    /// Landing only: max weight on a wet runway.
    pub max_weight_wet: Option<u32>,
    /// Takeoff only.
    pub flap_setting: Option<String>,
    /// Takeoff only.
    pub thrust_setting: Option<String>,
    pub flex_temperature: Option<i32>,
    pub speeds_v1: Option<u16>,
    pub speeds_vr: Option<u16>,
    pub speeds_v2: Option<u16>,
    pub limit_code: Option<String>,
}

/// `tlr.takeoff.conditions` or `tlr.landing.conditions` — the airport,
/// planned runway/weight, and weather this phase's calculation used.
#[derive(Debug, Clone, Default)]
pub struct TlrConditions {
    pub airport_icao: String,
    pub planned_runway: String,
    pub planned_weight: Option<u32>,
    pub wind_direction: Option<u16>,
    pub wind_speed: Option<u16>,
    pub temperature: Option<f64>,
    pub altimeter: Option<String>,
    pub surface_condition: String,
    /// Landing only.
    pub flap_setting: Option<String>,
}

/// `tlr.landing.distance_dry` / `distance_wet` — landing distance for the
/// planned weight and flap setting, at that specific surface condition.
#[derive(Debug, Clone, Default)]
pub struct TlrLandingDistance {
    pub speeds_vref: Option<u16>,
    pub actual_distance: Option<u32>,
    pub factored_distance: Option<u32>,
}

/// One phase of the TLR (takeoff or landing).
#[derive(Debug, Clone, Default)]
pub struct TlrPhase {
    pub conditions: TlrConditions,
    pub runways: Vec<TlrRunway>,
    /// Landing only.
    pub distance_dry: Option<TlrLandingDistance>,
    /// Landing only.
    pub distance_wet: Option<TlrLandingDistance>,
}

impl TlrPhase {
    /// The runway entry matching `conditions.planned_runway`, if SimBrief's
    /// runway list happens to include it (it always should, in practice).
    pub fn planned_runway(&self) -> Option<&TlrRunway> {
        self.runways
            .iter()
            .find(|r| r.ident == self.conditions.planned_runway)
    }

    /// Whichever distance block matches `conditions.surface_condition`,
    /// falling back to the dry block if the condition string doesn't
    /// match either "dry" or "wet" exactly.
    pub fn matching_distance(&self) -> Option<&TlrLandingDistance> {
        if self
            .conditions
            .surface_condition
            .eq_ignore_ascii_case("wet")
        {
            self.distance_wet.as_ref().or(self.distance_dry.as_ref())
        } else {
            self.distance_dry.as_ref().or(self.distance_wet.as_ref())
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TlrReport {
    /// `None` if SimBrief's response had a `tlr` object but no `takeoff`
    /// key inside it — degrades quietly rather than discarding the whole
    /// report over one missing phase.
    pub takeoff: Option<TlrPhase>,
    pub landing: Option<TlrPhase>,
}

/// Reads the `tlr` object, if present. Returns `None` only if the key is
/// missing entirely or neither phase parsed — e.g. Runway Analysis wasn't
/// enabled when the OFP was generated.
pub fn parse_tlr(json: &Value) -> Option<TlrReport> {
    let tlr = json.get("tlr")?;
    let takeoff = tlr.get("takeoff").map(parse_tlr_phase);
    let landing = tlr.get("landing").map(parse_tlr_phase);
    if takeoff.is_none() && landing.is_none() {
        return None;
    }
    Some(TlrReport { takeoff, landing })
}

fn parse_tlr_phase(section: &Value) -> TlrPhase {
    let conditions_json = section.get("conditions");
    let conditions = TlrConditions {
        airport_icao: conditions_json
            .and_then(|c| field(c, "airport_icao"))
            .unwrap_or_else(|| DASH.to_string()),
        planned_runway: conditions_json
            .and_then(|c| field(c, "planned_runway"))
            .unwrap_or_else(|| DASH.to_string()),
        planned_weight: conditions_json
            .and_then(|c| numeric_field(c, "planned_weight"))
            .map(|v| v as u32),
        wind_direction: conditions_json
            .and_then(|c| numeric_field(c, "wind_direction"))
            .map(|v| v as u16),
        wind_speed: conditions_json
            .and_then(|c| numeric_field(c, "wind_speed"))
            .map(|v| v as u16),
        temperature: conditions_json.and_then(|c| numeric_field(c, "temperature")),
        altimeter: conditions_json.and_then(|c| field(c, "altimeter")),
        surface_condition: conditions_json
            .and_then(|c| field(c, "surface_condition"))
            .unwrap_or_else(|| DASH.to_string()),
        flap_setting: conditions_json.and_then(|c| field(c, "flap_setting")),
    };

    let runways = section
        .get("runway")
        .and_then(|r| r.as_array())
        .map(|list| list.iter().map(parse_tlr_runway).collect())
        .unwrap_or_default();

    let distance_dry = section.get("distance_dry").map(parse_tlr_distance);
    let distance_wet = section.get("distance_wet").map(parse_tlr_distance);

    TlrPhase {
        conditions,
        runways,
        distance_dry,
        distance_wet,
    }
}

fn parse_tlr_runway(v: &Value) -> TlrRunway {
    TlrRunway {
        ident: field(v, "identifier").unwrap_or_else(|| DASH.to_string()),
        length_ft: numeric_field(v, "length").map(|n| n as u32),
        magnetic_course: numeric_field(v, "magnetic_course").map(|n| n as u16),
        ils_frequency: field(v, "ils_frequency"),
        max_weight: numeric_field(v, "max_weight")
            .or_else(|| numeric_field(v, "max_weight_dry"))
            .map(|n| n as u32),
        max_weight_wet: numeric_field(v, "max_weight_wet").map(|n| n as u32),
        flap_setting: field(v, "flap_setting"),
        thrust_setting: field(v, "thrust_setting"),
        flex_temperature: numeric_field(v, "flex_temperature").map(|n| n as i32),
        speeds_v1: numeric_field(v, "speeds_v1").map(|n| n as u16),
        speeds_vr: numeric_field(v, "speeds_vr").map(|n| n as u16),
        speeds_v2: numeric_field(v, "speeds_v2").map(|n| n as u16),
        limit_code: field(v, "limit_code"),
    }
}

fn parse_tlr_distance(v: &Value) -> TlrLandingDistance {
    TlrLandingDistance {
        speeds_vref: numeric_field(v, "speeds_vref").map(|n| n as u16),
        actual_distance: numeric_field(v, "actual_distance").map(|n| n as u32),
        factored_distance: numeric_field(v, "factored_distance").map(|n| n as u32),
    }
}

/// Reads `navlog.fix[]`, if present, into a flat list with a running
/// cumulative distance. Returns an empty Vec — not an error — if the key
/// is missing or isn't an array, since "no navlog" is an expected, valid
/// state (e.g. Detailed Navlog wasn't enabled for this OFP).
fn parse_navlog(json: &Value) -> Vec<NavlogFix> {
    let Some(fixes) = json
        .get("navlog")
        .and_then(|navlog| navlog.get("fix"))
        .and_then(|fix| fix.as_array())
    else {
        return Vec::new();
    };

    let mut running_distance = 0.0;
    let mut out = Vec::with_capacity(fixes.len());
    for fix in fixes {
        let leg_distance = numeric_field(fix, "distance").unwrap_or(0.0);
        running_distance += leg_distance;
        out.push(NavlogFix {
            ident: field(fix, "ident").unwrap_or_else(|| DASH.to_string()),
            is_sid_star: field(fix, "is_sid_star")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
            stage: field(fix, "stage").unwrap_or_default(),
            altitude_ft: numeric_field(fix, "altitude_feet"),
            distance_from_origin_nm: running_distance,
            position: numeric_field(fix, "pos_lat").zip(numeric_field(fix, "pos_long")),
        });
    }
    out
}
fn to_hex(colour: iced::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (colour.r * 255.0).round() as u8,
        (colour.g * 255.0).round() as u8,
        (colour.b * 255.0).round() as u8
    )
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders the OFP's altitude-vs-distance profile as inline SVG markup —
/// same rendering path `icons.rs` already uses via `svg::Handle::from_memory`,
/// rather than a `Canvas` widget, since this codebase has no other Canvas
/// usage to confirm the exact API against.
///
/// Returns `None` if fewer than two navlog fixes carry an altitude, since
/// there is nothing meaningful to plot — the caller should show a "not
/// enough data" placeholder in that case rather than an empty chart.
pub fn vertical_profile_svg(
    fixes: &[NavlogFix],
    width: f32,
    height: f32,
    ink: iced::Color,
    muted: iced::Color,
    rule: iced::Color,
) -> Option<String> {
    let points: Vec<&NavlogFix> = fixes.iter().filter(|f| f.altitude_ft.is_some()).collect();
    if points.len() < 2 {
        return None;
    }

    let width = width as f64;
    let height = height as f64;
    let left = 40.0_f64;
    let right = 10.0_f64;
    // Extra headroom on top vs. the earlier version, so per-waypoint idents
    // drawn above the line have somewhere to sit without clipping.
    let top = 22.0_f64;
    let bottom = 20.0_f64;
    let plot_w = (width - left - right).max(1.0);
    let plot_h = (height - top - bottom).max(1.0);

    let max_dist = points
        .last()
        .map(|f| f.distance_from_origin_nm)
        .unwrap_or(1.0)
        .max(1.0);
    let max_alt = points
        .iter()
        .filter_map(|f| f.altitude_ft)
        .fold(0.0_f64, f64::max)
        .max(1000.0);

    let x_of = |distance: f64| left + (distance / max_dist) * plot_w;
    let y_of = |altitude: f64| top + plot_h - (altitude / max_alt) * plot_h;
    let baseline_y = top + plot_h;

    let mut polyline = String::new();
    for fix in &points {
        let altitude = fix.altitude_ft.unwrap_or(0.0);
        polyline.push_str(&format!(
            "{:.1},{:.1} ",
            x_of(fix.distance_from_origin_nm),
            y_of(altitude)
        ));
    }
    let polyline = polyline.trim_end().to_string();

    let first_x = x_of(points[0].distance_from_origin_nm);
    let last_x = x_of(points[points.len() - 1].distance_from_origin_nm);

    let ink_hex = to_hex(ink);
    let muted_hex = to_hex(muted);
    let rule_hex = to_hex(rule);

    let mut svg = String::new();
    svg.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\">"
    ));

    // Ground baseline.
    svg.push_str(&format!(
        "<line x1=\"{:.1}\" y1=\"{:.1}\" x2=\"{:.1}\" y2=\"{:.1}\" stroke=\"{}\" stroke-width=\"1\"/>",
        left,
        baseline_y,
        width - right,
        baseline_y,
        rule_hex
    ));

    // Dashed markers at every climb/cruise/descent stage transition
    // (in practice: top of climb and top of descent).
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if !a.stage.is_empty() && !b.stage.is_empty() && a.stage != b.stage {
            let x = x_of(b.distance_from_origin_nm);
            svg.push_str(&format!(
                "<line x1=\"{x:.1}\" y1=\"{top:.1}\" x2=\"{x:.1}\" y2=\"{baseline_y:.1}\" \
                 stroke=\"{rule_hex}\" stroke-width=\"1\" stroke-dasharray=\"3,3\"/>",
            ));
        }
    }

    // Filled area under the profile line.
    svg.push_str(&format!(
        "<path d=\"M {:.1} {:.1} L {} L {:.1} {:.1} Z\" fill=\"{}\" fill-opacity=\"0.10\" stroke=\"none\"/>",
        first_x, baseline_y, polyline, last_x, baseline_y, ink_hex
    ));

    // The profile line itself.
    svg.push_str(&format!(
        "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.6\"/>",
        polyline, ink_hex
    ));

    // Top-of-scale altitude label.
    svg.push_str(&format!(
        "<text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\" fill=\"{}\">FL{}</text>",
        left,
        top - 8.0,
        muted_hex,
        (max_alt / 100.0).round() as i64
    ));

    // A dot at every waypoint, with its ident above — decluttered by a
    // minimum pixel gap so dense navlogs (lots of closely-spaced DCT/
    // airway fixes) don't turn into an unreadable smear of overlapping
    // text. The first and last points always get a label regardless of
    // spacing, since departure and arrival idents matter most.
    let min_label_gap = 26.0_f64;
    let last_index = points.len() - 1;
    let mut last_label_x: Option<f64> = None;
    for (index, fix) in points.iter().enumerate() {
        let x = x_of(fix.distance_from_origin_nm);
        let y = y_of(fix.altitude_ft.unwrap_or(0.0));

        svg.push_str(&format!(
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"2\" fill=\"{ink_hex}\"/>",
        ));

        let force_label = index == 0 || index == last_index;
        let far_enough = last_label_x
            .map(|prev| (x - prev).abs() >= min_label_gap)
            .unwrap_or(true);
        if force_label || far_enough {
            last_label_x = Some(x);
            let label_y = (y - 6.0).max(top - 4.0);
            svg.push_str(&format!(
                "<text x=\"{x:.1}\" y=\"{label_y:.1}\" font-size=\"7\" fill=\"{muted_hex}\" \
                 text-anchor=\"middle\">{ident}</text>",
                ident = escape_xml(&fix.ident),
            ));
        }
    }

    svg.push_str("</svg>");
    Some(svg)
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
