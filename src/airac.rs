//! Navigraph AIRAC handling.
//!
//! Ports `airac_targets`, `airac_addon_name_patterns`, `airac_zip_prefixes`,
//! `get_airac_installed_info_for_target_path`, `find_airac_zip`,
//! `pick_latest_cycle_zip`, `extract_airac_zip`, `pick_airac_source_dir` and
//! `copy_tree`.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use walkdir::WalkDir;

use crate::paths;

pub struct AiracTarget {
    pub name: &'static str,
    /// Relative to the X-Plane root when `rooted`, otherwise a `~` path.
    pub path: &'static str,
    pub rooted: bool,
    /// Navigraph archive filename prefixes for this add-on.
    pub zip_prefixes: &'static [&'static str],
    /// Substrings matched against the `name` attribute of `<addon>` in `.index`.
    pub addon_patterns: &'static [&'static str],
    /// Add-ons that ship a `cycle.json` instead of an `.index` file.
    pub cycle_json: bool,
}

pub const AIRAC_TARGETS: &[AiracTarget] = &[
    AiracTarget {
        name: "124th ATC",
        path: "Resources/plugins/124thATC64/navdata",
        rooted: true,
        zip_prefixes: &["124thatcv2_native_"],
        addon_patterns: &[],
        cycle_json: false,
    },
    AiracTarget {
        name: "World Traffic 2.0+",
        path: "ClassicJetSimUtils/navigraph",
        rooted: true,
        zip_prefixes: &["worldtraffic_native_"],
        addon_patterns: &[],
        cycle_json: false,
    },
    AiracTarget {
        name: "FlightFactor 777v2",
        path: "Custom Data/STSFF/nav-data/ndbl/data",
        rooted: true,
        zip_prefixes: &["ffb777v2_native_"],
        addon_patterns: &["flightfactor boeing 777v2"],
        cycle_json: false,
    },
    AiracTarget {
        name: "X-Plane 12 native",
        path: "Custom Data",
        rooted: true,
        zip_prefixes: &["xplane12_native_"],
        addon_patterns: &["x-plane 12"],
        cycle_json: false,
    },
    AiracTarget {
        name: "X-Plane GNS430",
        path: "Custom Data/GNS430",
        rooted: true,
        zip_prefixes: &["xplane_customdata_native_"],
        addon_patterns: &["x-plane gns430", "ff757/767/777"],
        cycle_json: false,
    },
    AiracTarget {
        name: "SSG (UFMC)",
        path: "Custom Data/UFMC",
        rooted: true,
        zip_prefixes: &["ssg_native_"],
        addon_patterns: &["ssg"],
        cycle_json: false,
    },
    AiracTarget {
        name: "IXEG 737 Classic Plus",
        path: "Aircraft/X-Aviation/IXEG 737 Classic Plus",
        rooted: true,
        zip_prefixes: &["ixeg737classicplus_native_"],
        addon_patterns: &["ixeg 737 classic plus", "ixeg 737 classic"],
        cycle_json: true,
    },
    AiracTarget {
        name: "Rotate MD-11 Passenger",
        path: "Aircraft/Rotate-MD-11P-x12b",
        rooted: true,
        zip_prefixes: &["rotate_md11_native_"],
        addon_patterns: &["rotate md-11"],
        cycle_json: true,
    },
    AiracTarget {
        name: "Rotate MD-11 Freighter",
        path: "Aircraft/Rotate-MD-11F",
        rooted: true,
        zip_prefixes: &["rotate_md11_native_"],
        addon_patterns: &["rotate md-11"],
        cycle_json: true,
    },
    AiracTarget {
        name: "Rotate MD-80",
        path: "Aircraft/Rotate-MD-80",
        rooted: true,
        zip_prefixes: &["rotate_md80_native_"],
        addon_patterns: &["rotate md-80"],
        cycle_json: true,
    },
    AiracTarget {
        name: "SimToolkitPro",
        path: "~/Documents/SimToolkitPro",
        rooted: false,
        zip_prefixes: &["simtoolkitpro_native_"],
        addon_patterns: &[],
        cycle_json: false,
    },
    AiracTarget {
        name: "Little Navmap",
        path: "~/.config/ABarthel",
        rooted: false,
        zip_prefixes: &["lnm_native_"],
        addon_patterns: &["little navmap", "little_navmap"],
        cycle_json: false,
    },
];

pub fn target(name: &str) -> Option<&'static AiracTarget> {
    AIRAC_TARGETS.iter().find(|t| t.name == name)
}

impl AiracTarget {
    /// Empty when the target is X-Plane-rooted and no root has been set yet,
    /// matching `get_airac_default_path`.
    pub fn default_dir(&self, xplane_root: &str) -> String {
        if self.rooted {
            let root = xplane_root.trim();
            if root.is_empty() {
                String::new()
            } else {
                paths::display(&Path::new(root).join(self.path))
            }
        } else {
            paths::display(&paths::expand(self.path))
        }
    }

    fn matches_addon(&self, addon_name: &str) -> bool {
        let fallback = [self.name.to_lowercase()];
        let patterns: Vec<&str> = if self.addon_patterns.is_empty() {
            fallback.iter().map(String::as_str).collect()
        } else {
            self.addon_patterns.to_vec()
        };
        patterns.iter().any(|p| addon_name.contains(p))
    }
}

// ---- number parsing ------------------------------------------------------

fn cycle_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d{4})").unwrap())
}

fn digits_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d+)").unwrap())
}

fn zip_cycle_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"_(\d+)\.zip$").unwrap())
}

/// `parse_cycle_number`: first four-digit run, e.g. `2508` out of `AIRAC 2508`.
pub fn parse_cycle(text: &str) -> Option<u32> {
    cycle_re()
        .captures(text)?
        .get(1)?
        .as_str()
        .parse::<u32>()
        .ok()
}

/// `parse_revision_number`: first integer run.
pub fn parse_revision(text: &str) -> Option<u32> {
    digits_re()
        .captures(text)?
        .get(1)?
        .as_str()
        .parse::<u32>()
        .ok()
}

// ---- installed cycle detection -------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub cycle: Option<u32>,
    pub revision: Option<u32>,
    pub logs: Vec<String>,
}

/// Port of `get_airac_installed_info_for_target_path`.
pub fn probe_installed(dir: &Path, hint: &AiracTarget) -> Probe {
    let mut probe = Probe::default();
    if !dir.is_dir() {
        return probe;
    }

    if hint.cycle_json {
        let cycle_json = dir.join("cycle.json");
        if cycle_json.exists() {
            match std::fs::read_to_string(&cycle_json)
                .map_err(|e| e.to_string())
                .and_then(|raw| {
                    serde_json::from_str::<serde_json::Value>(&raw).map_err(|e| e.to_string())
                }) {
                Ok(data) => {
                    let cycle = data
                        .get("cycle")
                        .map(json_to_string)
                        .and_then(|s| parse_cycle(&s));
                    let revision = data
                        .get("revision")
                        .map(json_to_string)
                        .and_then(|s| parse_revision(&s));
                    if let Some(cycle) = cycle {
                        probe.cycle = Some(cycle);
                        probe.revision = revision;
                        return probe;
                    }
                }
                Err(e) => {
                    // The Python version bails out entirely on a bad cycle.json.
                    probe
                        .logs
                        .push(format!("AIRAC: {} cycle.json unreadable ({e})", hint.name));
                    return probe;
                }
            }
        }
    }

    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return probe,
    };

    let mut index_files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .map(|ext| ext.to_string_lossy().to_lowercase() == "index")
                .unwrap_or(false)
        })
        .collect();
    index_files.sort();

    for file in index_files {
        let raw = match std::fs::read_to_string(&file) {
            Ok(raw) => raw,
            Err(_) => continue,
        };
        let doc = match roxmltree::Document::parse(&raw) {
            Ok(doc) => doc,
            Err(_) => continue,
        };

        let filename = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        // First <addon> anywhere in the document, root included.
        let addon = doc.descendants().find(|n| n.has_tag_name("addon"));
        let addon_name = addon
            .and_then(|n| n.attribute("name"))
            .unwrap_or("")
            .to_lowercase();
        let addon_cycle = addon.and_then(|n| n.attribute("cycle")).unwrap_or("");
        let addon_revision = addon.and_then(|n| n.attribute("revision")).unwrap_or("");

        if hint.matches_addon(&addon_name) {
            if let Some(cycle) = parse_cycle(addon_cycle) {
                probe.cycle = Some(cycle);
                probe.revision = parse_revision(addon_revision);
                return probe;
            }
        }

        probe.logs.push(format!(
            "AIRAC: {} index '{filename}' addon '{addon_name}' cycle '{addon_cycle}'",
            hint.name
        ));

        // Fall back to any element carrying a cycle attribute.
        for node in doc.descendants() {
            for attribute in node.attributes() {
                if attribute.name().to_lowercase() == "cycle" {
                    if let Some(cycle) = parse_cycle(attribute.value()) {
                        probe.cycle = Some(cycle);
                        probe.revision = node.attribute("revision").and_then(parse_revision_str);
                        return probe;
                    }
                }
            }
        }
    }

    probe
}

fn parse_revision_str(value: &str) -> Option<u32> {
    parse_revision(value)
}

fn json_to_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// ---- cycle comparison ----------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleState {
    Unknown,
    Current,
    Behind,
    Ahead,
}

impl CycleState {
    pub fn label(self) -> &'static str {
        match self {
            CycleState::Unknown => "NO DATA",
            CycleState::Current => "CURRENT",
            CycleState::Behind => "OUT OF DATE",
            CycleState::Ahead => "AHEAD",
        }
    }

    pub fn colour(self) -> iced::Color {
        match self {
            CycleState::Unknown => crate::style::MUTED,
            CycleState::Current => crate::style::GREEN,
            CycleState::Behind => crate::style::AMBER,
            CycleState::Ahead => crate::style::CYAN,
        }
    }
}

/// The colour rules from `update_airac_main_colors` /
/// `update_airac_directory_statuses`, kept in one place.
pub fn compare(
    installed_cycle: Option<u32>,
    installed_revision: Option<u32>,
    latest_cycle: Option<u32>,
    latest_revision: Option<u32>,
) -> CycleState {
    let (Some(installed), Some(latest)) = (installed_cycle, latest_cycle) else {
        return CycleState::Unknown;
    };
    if installed == latest {
        match (installed_revision, latest_revision) {
            (Some(a), Some(b)) if a < b => CycleState::Behind,
            (Some(a), Some(b)) if a > b => CycleState::Ahead,
            _ => CycleState::Current,
        }
    } else if installed < latest {
        CycleState::Behind
    } else {
        CycleState::Ahead
    }
}

// ---- archive discovery ---------------------------------------------------

/// Port of `find_airac_zip` plus `pick_latest_cycle_zip`.
pub fn find_zip(source_dir: &Path, hint: &AiracTarget) -> Option<PathBuf> {
    if hint.zip_prefixes.is_empty() {
        return None;
    }
    let mut matches: Vec<PathBuf> = std::fs::read_dir(source_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| {
            let lower = p
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            lower.ends_with(".zip")
                && hint
                    .zip_prefixes
                    .iter()
                    .any(|prefix| lower.starts_with(prefix))
        })
        .collect();

    matches.sort();
    match matches.len() {
        0 => None,
        1 => matches.into_iter().next(),
        _ => Some(pick_latest_cycle_zip(matches)),
    }
}

fn pick_latest_cycle_zip(paths: Vec<PathBuf>) -> PathBuf {
    let mut best: Option<(u32, PathBuf)> = None;
    for path in &paths {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if let Some(cycle) = zip_cycle_re()
            .captures(&name)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<u32>().ok())
        {
            if best.as_ref().map(|(b, _)| cycle > *b).unwrap_or(true) {
                best = Some((cycle, path.clone()));
            }
        }
    }
    best.map(|(_, p)| p)
        .unwrap_or_else(|| paths.into_iter().next().expect("non-empty"))
}

/// Cycle number embedded in a Navigraph archive filename.
#[allow(dead_code)]
pub fn zip_cycle(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    zip_cycle_re()
        .captures(&name)?
        .get(1)?
        .as_str()
        .parse::<u32>()
        .ok()
}

// ---- install -------------------------------------------------------------

/// Port of `extract_airac_zip`: unpack to a temp dir, work out which subtree is
/// the payload, then merge it into the target.
pub fn install(zip_path: &Path, target_dir: &Path) -> Result<u64, String> {
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let file = File::open(zip_path).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", zip_path.display()))?;
    archive
        .extract(temp.path())
        .map_err(|e| format!("{}: {e}", zip_path.display()))?;

    let source = pick_source_dir(temp.path(), target_dir)
        .ok_or_else(|| "Could not determine AIRAC content folder.".to_string())?;

    std::fs::create_dir_all(target_dir).map_err(|e| format!("{}: {e}", target_dir.display()))?;
    copy_tree(&source, target_dir)
}

/// Port of `pick_airac_source_dir`.
fn pick_source_dir(temp_dir: &Path, target_dir: &Path) -> Option<PathBuf> {
    let custom_data_root = temp_dir.join("Custom Data");
    let target_lower = target_dir.to_string_lossy().to_lowercase();
    let target_leaf = target_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    for (needle, folder) in [("gns430", "GNS430"), ("ufmc", "UFMC"), ("stsff", "STSFF")] {
        if target_lower.contains(needle) {
            for candidate in [custom_data_root.join(folder), temp_dir.join(folder)] {
                if candidate.is_dir() {
                    return Some(candidate);
                }
            }
        }
    }

    if !target_leaf.is_empty() {
        let leaf_lower = target_leaf.to_lowercase();
        for entry in WalkDir::new(temp_dir).into_iter().filter_map(Result::ok) {
            if entry.file_type().is_dir() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if name == leaf_lower && entry.path() != temp_dir {
                    return Some(entry.path().to_path_buf());
                }
            }
        }
    }

    if custom_data_root.is_dir() {
        return Some(custom_data_root);
    }
    if temp_dir.is_dir() {
        return Some(temp_dir.to_path_buf());
    }
    None
}

/// Port of `copy_tree`. Returns the number of files written.
fn copy_tree(source_dir: &Path, target_dir: &Path) -> Result<u64, String> {
    let mut written = 0u64;
    for entry in WalkDir::new(source_dir).into_iter().filter_map(Result::ok) {
        let relative = entry
            .path()
            .strip_prefix(source_dir)
            .map_err(|e| e.to_string())?;
        let destination = target_dir.join(relative);
        if entry.file_type().is_dir() {
            std::fs::create_dir_all(&destination)
                .map_err(|e| format!("{}: {e}", destination.display()))?;
        } else if entry.file_type().is_file() {
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            std::fs::copy(entry.path(), &destination)
                .map_err(|e| format!("{}: {e}", destination.display()))?;
            written += 1;
        }
    }
    Ok(written)
}
