use std::path::{Path, PathBuf};

pub const FLIGHTPLAN_BASE_URL: &str = "https://www.simbrief.com/ofp/flightplans/";
pub const FLIGHTPLAN_XML_URL: &str = "https://www.simbrief.com/ofp/flightplans/xml/";

pub struct FormatSpec {
    /// Config key. Identical to the Python dict key.
    pub key: &'static str,
    pub tip: &'static str,
    /// Path relative to the X-Plane root, when the format has a standard home.
    pub standard_path: Option<&'static str>,
    /// SimBrief download tag, e.g. `PDF` in `EDDFLEMD_PDF_1699999999.pdf`.
    pub tag: &'static str,
    /// Everything after the timecode, including any `--XXX` client suffix.
    pub url_suffix: &'static str,
    /// Extension written to disk.
    pub ext: &'static str,
    /// Served from the `/xml/` endpoint rather than the plain one.
    pub xml_endpoint: bool,
    /// Aircraft that demand a fixed filename instead of a rotating one.
    pub fixed_name: Option<&'static str>,
}

pub const FORMATS: &[FormatSpec] = &[
    FormatSpec {
        key: "PDF",
        tip: "SimBrief flightplan as PDF, e.g. for AviTab.",
        standard_path: Some("Resources/plugins/AviTab/charts"),
        tag: "PDF",
        url_suffix: ".pdf",
        ext: "pdf",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "FMS",
        tip: "X-Plane 11/12 (no SID/STAR).",
        standard_path: Some("Output/FMS plans"),
        tag: "XPN",
        url_suffix: ".fms",
        ext: "fms",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "FF757",
        tip: "FlightFactor 757 V2.",
        standard_path: Some("Aircraft/FlightFactor & StepToSky/Boeing 757-Full/co-routes"),
        tag: "VMX",
        url_suffix: ".flp--VM5",
        ext: "flp",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "STSFF",
        tip: "FlightFactor 757, 767, 777 V2.",
        standard_path: Some("Custom Data/STSFF/co-routes"),
        tag: "VMX",
        url_suffix: ".flp--VM5",
        ext: "flp",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "XPE",
        tip: "X-Plane 11/12 including SID/STAR.",
        standard_path: Some("Output/FMS plans"),
        tag: "XPE",
        url_suffix: ".fms",
        ext: "fms",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "TDS",
        tip: "TDS GTNXi.",
        standard_path: None,
        tag: "GTN",
        url_suffix: ".gfp--VM5",
        ext: "gfp",
        xml_endpoint: false,
        fixed_name: None,
    },
    FormatSpec {
        key: "Zibo",
        tip: "Zibo Mod B737 XML.",
        standard_path: Some("Output/FMS plans"),
        tag: "XML",
        url_suffix: ".xml--ZBO",
        ext: "xml",
        xml_endpoint: true,
        fixed_name: Some("b738x"),
    },
    FormatSpec {
        key: "XML",
        tip: "XML data file.",
        standard_path: Some("Output/FMS plans"),
        tag: "XML",
        url_suffix: ".xml",
        ext: "xml",
        xml_endpoint: true,
        fixed_name: None,
    },
    FormatSpec {
        key: "MD11",
        tip: "Rotate MD-11.",
        standard_path: Some("Aircraft/Rotate-MD-11/user-data/saved-routes"),
        tag: "JAR",
        url_suffix: ".txt--RMD",
        ext: "txt",
        xml_endpoint: false,
        fixed_name: None,
    },
];

pub fn spec(key: &str) -> Option<&'static FormatSpec> {
    FORMATS.iter().find(|f| f.key == key)
}

impl FormatSpec {
    /// `https://www.simbrief.com/ofp/flightplans/EDDFLEMD_PDF_1712345678.pdf`
    pub fn url(&self, pair: &str, timecode: &str) -> String {
        let base = if self.xml_endpoint {
            FLIGHTPLAN_XML_URL
        } else {
            FLIGHTPLAN_BASE_URL
        };
        format!(
            "{base}{pair}_{tag}_{timecode}{suffix}",
            tag = self.tag,
            suffix = self.url_suffix
        )
    }

    /// Base filename before the rotation counter is appended.
    pub fn base_name(&self, pair: &str) -> String {
        self.fixed_name
            .map(str::to_string)
            .unwrap_or_else(|| pair.to_string())
    }

    pub fn standard_dir(&self, xplane_root: &str) -> Option<PathBuf> {
        let rel = self.standard_path?;
        let root = xplane_root.trim();
        if root.is_empty() {
            // Mirrors get_standard_path: with no root set, show the bare
            // relative path so the field is still informative.
            Some(PathBuf::from(rel))
        } else {
            Some(Path::new(root).join(rel))
        }
    }
}

/// Formats with a fixed name (Zibo) always overwrite. Everything else rotates
/// `EDDFLEMD01.fms`, `EDDFLEMD02.fms`, ... until a free slot is found.
pub fn next_filename(
    directory: &Path,
    base_name: &str,
    ext: &str,
    fixed: bool,
) -> std::io::Result<String> {
    std::fs::create_dir_all(directory)?;
    if fixed {
        return Ok(format!("{base_name}.{ext}"));
    }

    let existing: Vec<String> = std::fs::read_dir(directory)?
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();

    let mut counter: u32 = 1;
    loop {
        let candidate = format!("{base_name}{counter:02}.{ext}");
        if !existing.iter().any(|e| e == &candidate) {
            return Ok(candidate);
        }
        counter += 1;
    }
}
