use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

pub const CONFIG_NAME: &str = "wilco_config.json";
pub const LEGACY_CONFIG_NAME: &str = "simbrief_downloader_config.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlightInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icao_airline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flight_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aircraft: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timecode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub formats: Vec<String>,
    #[serde(default)]
    pub directories: BTreeMap<String, String>,
    #[serde(default)]
    pub use_standard_dirs: BTreeMap<String, bool>,
    #[serde(default = "default_xplane_root")]
    pub xplane_root: String,
    #[serde(default)]
    pub auto_update: bool,
    #[serde(default = "default_cleanup_days", deserialize_with = "loose_string")]
    pub cleanup_days: String,
    #[serde(default)]
    pub last_flight_info: FlightInfo,
    #[serde(default)]
    pub airac_path: String,
    #[serde(default = "default_airac_target")]
    pub airac_target: String,
    #[serde(default)]
    pub airac_directories: BTreeMap<String, String>,
    #[serde(default)]
    pub airac_use_default: BTreeMap<String, bool>,
    #[serde(default)]
    pub airac_enabled: BTreeMap<String, bool>,
    #[serde(default)]
    pub airac_source: String,
    #[serde(default)]
    pub airac_latest: String,
    #[serde(default = "default_revision", deserialize_with = "loose_string")]
    pub airac_latest_revision: String,
    /// Empty means "use the client ID baked into this build".
    #[serde(default)]
    pub chartfox_client_id: String,
    #[serde(default = "default_chartfox_port")]
    pub chartfox_redirect_port: u16,
    #[serde(default = "default_xplane_host")]
    pub xplane_host: String,
    #[serde(default = "default_xplane_port")]
    pub xplane_port: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            username: String::new(),
            formats: Vec::new(),
            directories: BTreeMap::new(),
            use_standard_dirs: BTreeMap::new(),
            xplane_root: default_xplane_root(),
            auto_update: false,
            cleanup_days: default_cleanup_days(),
            last_flight_info: FlightInfo::default(),
            airac_path: String::new(),
            airac_target: default_airac_target(),
            airac_directories: BTreeMap::new(),
            airac_use_default: BTreeMap::new(),
            airac_enabled: BTreeMap::new(),
            airac_source: String::new(),
            airac_latest: String::new(),
            airac_latest_revision: default_revision(),
            chartfox_client_id: String::new(),
            chartfox_redirect_port: default_chartfox_port(),
            xplane_host: default_xplane_host(),
            xplane_port: default_xplane_port(),
        }
    }
}

fn default_xplane_root() -> String {
    crate::paths::home()
        .join("Games")
        .join("X-Plane 12")
        .to_string_lossy()
        .into_owned()
}

fn default_cleanup_days() -> String {
    "7".to_string()
}

fn default_revision() -> String {
    "0".to_string()
}

fn default_chartfox_port() -> u16 {
    crate::chartfox::DEFAULT_REDIRECT_PORT
}

fn default_xplane_host() -> String {
    crate::xplane::DEFAULT_HOST.to_string()
}

fn default_xplane_port() -> u16 {
    crate::xplane::DEFAULT_PORT
}

fn default_airac_target() -> String {
    "X-Plane 12 native".to_string()
}

/// Old configs stored some of these as numbers. Take either.
fn loose_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(match value {
        serde_json::Value::String(s) => s,
        serde_json::Value::Number(n) => n.to_string(),
        _ => String::new(),
    })
}

/// Where settings live. `WILCO_CONFIG` wins, then a portable file next to the
/// executable, then the platform config directory.
pub fn config_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("WILCO_CONFIG") {
        if !explicit.trim().is_empty() {
            return PathBuf::from(explicit);
        }
    }
    if let Some(portable) = exe_dir().map(|d| d.join(CONFIG_NAME)) {
        if portable.exists() {
            return portable;
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| crate::paths::home().join(".config"))
        .join("wilco")
        .join(CONFIG_NAME)
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
}

fn legacy_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(dir) = exe_dir() {
        out.push(dir.join(LEGACY_CONFIG_NAME));
    }
    if let Ok(cwd) = std::env::current_dir() {
        out.push(cwd.join(LEGACY_CONFIG_NAME));
    }
    out
}

pub struct Loaded {
    pub config: Config,
    /// Set when settings came from a Python install rather than our own file.
    pub imported_from: Option<PathBuf>,
    pub error: Option<String>,
}

pub fn load() -> Loaded {
    let path = config_path();
    if path.exists() {
        return match read(&path) {
            Ok(config) => Loaded {
                config,
                imported_from: None,
                error: None,
            },
            Err(e) => Loaded {
                config: Config::default(),
                imported_from: None,
                error: Some(format!("{}: {e}", path.display())),
            },
        };
    }

    for legacy in legacy_candidates() {
        if legacy.exists() {
            match read(&legacy) {
                Ok(config) => {
                    return Loaded {
                        config,
                        imported_from: Some(legacy),
                        error: None,
                    }
                }
                Err(e) => {
                    return Loaded {
                        config: Config::default(),
                        imported_from: None,
                        error: Some(format!("{}: {e}", legacy.display())),
                    }
                }
            }
        }
    }

    Loaded {
        config: Config::default(),
        imported_from: None,
        error: None,
    }
}

fn read(path: &PathBuf) -> Result<Config, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

pub fn save(config: &Config) -> Result<PathBuf, String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}
