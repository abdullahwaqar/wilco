//! Airport ground layouts read straight from X-Plane's `apt.dat` files:
//! pavement, runways, taxiway markings, taxiway names and gates, drawn into
//! a north-up bitmap the map lays over its tiles.
//!
//! The global file runs to hundreds of megabytes, so it is scanned once
//! into an index of where each airport starts (cached on disk, keyed by the
//! files' sizes and times) and an airport is read from its offset when it is
//! wanted. Custom Scenery packs that carry their own `apt.dat` win over the
//! global airports, in the order `scenery_packs.ini` gives, as in the sim.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use tiny_skia::{
    Color as SkColor, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, StrokeDash,
    Transform,
};

const GLOBAL_APT: &str = "Global Scenery/Global Airports/Earth nav data/apt.dat";
const PACK_APT: &str = "Earth nav data/apt.dat";
const INDEX_FILE: &str = "apt_index.json";
/// Bumped when the index layout or what it records changes.
const INDEX_VERSION: u32 = 1;

/// Longest side and largest area of a layout bitmap. A big airport drawn
/// finer than this would cost hundreds of megabytes; it gets coarser instead.
const MAX_SIDE: u32 = 4096;
const MAX_PIXELS: u64 = 12_000_000;
/// Room left around the layout, in metres.
const MARGIN_M: f64 = 60.0;
/// Taxiway name labels of the same name stay at least this far apart.
const TAXI_LABEL_SPACING_M: f64 = 350.0;
/// Taxi routing edges shorter than this get no label of their own.
const TAXI_LABEL_MIN_EDGE_M: f64 = 25.0;
/// Points per curved pavement or marking segment.
const BEZIER_STEPS: usize = 10;

const M_PER_DEG: f64 = 111_320.0;

// ---------------------------------------------------------------------------
// Index

/// Where one airport sits and where its rows start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub ident: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    file: u16,
    offset: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Source {
    path: PathBuf,
    len: u64,
    modified: u64,
}

/// Every airport X-Plane knows, first source wins.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    version: u32,
    sources: Vec<Source>,
    pub airports: Vec<Entry>,
}

impl Index {
    pub fn len(&self) -> usize {
        self.airports.len()
    }

    /// Reads the airport's layout from its `apt.dat`.
    pub fn layout(&self, entry: &Entry) -> Result<Layout, String> {
        let source = self
            .sources
            .get(entry.file as usize)
            .ok_or("Airport index is out of date")?;
        let mut file =
            File::open(&source.path).map_err(|e| format!("{}: {e}", source.path.display()))?;
        file.seek(SeekFrom::Start(entry.offset))
            .map_err(|e| format!("{}: {e}", source.path.display()))?;
        parse_layout(BufReader::new(file)).map_err(|e| format!("{}: {e}", source.path.display()))
    }
}

/// The cached index when it still matches the files under `root`, otherwise
/// a fresh scan, which is then cached. Blocking: several seconds on a cold
/// scan of the global airports.
pub fn load_index(root: &Path, cache_dir: &Path) -> Result<Index, String> {
    let files = apt_files(root);
    if files.is_empty() {
        return Err(format!(
            "No apt.dat under {}. Check the X-Plane folder in Settings.",
            root.display()
        ));
    }
    let sources: Vec<Source> = files
        .iter()
        .filter_map(|path| {
            let meta = std::fs::metadata(path).ok()?;
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            Some(Source {
                path: path.clone(),
                len: meta.len(),
                modified,
            })
        })
        .collect();

    let cache = cache_dir.join(INDEX_FILE);
    if let Some(index) = std::fs::read(&cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Index>(&bytes).ok())
        .filter(|i| i.version == INDEX_VERSION && i.sources == sources)
    {
        return Ok(index);
    }

    let mut seen = HashSet::new();
    let mut airports = Vec::new();
    for (n, source) in sources.iter().enumerate() {
        let file =
            File::open(&source.path).map_err(|e| format!("{}: {e}", source.path.display()))?;
        scan(
            BufReader::with_capacity(1 << 20, file),
            n as u16,
            &mut seen,
            &mut airports,
        )
        .map_err(|e| format!("{}: {e}", source.path.display()))?;
    }
    let index = Index {
        version: INDEX_VERSION,
        sources,
        airports,
    };
    // Best effort: without a cache the next start just scans again.
    if std::fs::create_dir_all(cache_dir).is_ok() {
        if let Ok(bytes) = serde_json::to_vec(&index) {
            let tmp = cache.with_extension("json.part");
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &cache);
            }
        }
    }
    Ok(index)
}

/// The `apt.dat` files under `root`, highest priority first.
fn apt_files(root: &Path) -> Vec<PathBuf> {
    let global = root.join(GLOBAL_APT);
    let mut out = Vec::new();
    let mut global_placed = false;
    match std::fs::read_to_string(root.join("Custom Scenery/scenery_packs.ini")) {
        Ok(ini) => {
            for line in ini.lines() {
                let Some(pack) = line.trim().strip_prefix("SCENERY_PACK ") else {
                    continue;
                };
                let pack = pack.trim();
                if pack.contains("*GLOBAL_AIRPORTS*") {
                    out.push(global.clone());
                    global_placed = true;
                    continue;
                }
                let dir = if Path::new(pack).is_absolute() {
                    PathBuf::from(pack)
                } else {
                    root.join(pack)
                };
                out.push(dir.join(PACK_APT));
            }
        }
        Err(_) => {
            let mut packs: Vec<PathBuf> = std::fs::read_dir(root.join("Custom Scenery"))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path().join(PACK_APT))
                .collect();
            packs.sort();
            out.extend(packs);
        }
    }
    if !global_placed {
        out.push(global);
    }
    let mut seen = HashSet::new();
    out.retain(|p| p.is_file() && seen.insert(p.clone()));
    out
}

/// An airport header seen, waiting for a position.
struct Pending {
    ident: String,
    name: String,
    offset: u64,
    datum: (Option<f64>, Option<f64>),
    first: Option<(f64, f64)>,
}

impl Pending {
    fn finish(self, file: u16, seen: &mut HashSet<String>, out: &mut Vec<Entry>) {
        let at = match self.datum {
            (Some(lat), Some(lon)) => Some((lat, lon)),
            _ => self.first,
        };
        let Some((lat, lon)) = at else { return };
        if !seen.insert(self.ident.clone()) {
            return;
        }
        out.push(Entry {
            ident: self.ident,
            name: self.name,
            lat,
            lon,
            file,
            offset: self.offset,
        });
    }
}

fn scan<R: BufRead>(
    mut reader: R,
    file: u16,
    seen: &mut HashSet<String>,
    out: &mut Vec<Entry>,
) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(256);
    let mut offset = 0u64;
    let mut current: Option<Pending> = None;
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        let start = offset;
        offset += n as u64;
        // Cheap prefix checks first: almost every line is a pavement node.
        let wanted = buf.starts_with(b"1 ")
            || buf.starts_with(b"16 ")
            || buf.starts_with(b"17 ")
            || buf.starts_with(b"100 ")
            || buf.starts_with(b"101 ")
            || buf.starts_with(b"102 ")
            || buf.starts_with(b"1302 datum_")
            || buf.starts_with(b"99");
        if !wanted {
            continue;
        }
        let line = String::from_utf8_lossy(&buf);
        let f: Vec<&str> = line.split_whitespace().collect();
        match f.first().copied() {
            Some("1" | "16" | "17") => {
                if let Some(p) = current.take() {
                    p.finish(file, seen, out);
                }
                if f.len() >= 5 {
                    current = Some(Pending {
                        ident: f[4].to_string(),
                        name: f[5..].join(" "),
                        offset: start,
                        datum: (None, None),
                        first: None,
                    });
                }
            }
            Some("99") => break,
            Some(code) => {
                let Some(p) = current.as_mut() else { continue };
                let num = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
                match code {
                    "1302" => match f.get(1).copied() {
                        Some("datum_lat") => p.datum.0 = num(2),
                        Some("datum_lon") => p.datum.1 = num(2),
                        _ => {}
                    },
                    _ if p.first.is_some() => {}
                    "100" => p.first = midpoint(num(9), num(10), num(18), num(19)),
                    "101" => p.first = midpoint(num(4), num(5), num(7), num(8)),
                    "102" => p.first = num(2).zip(num(3)),
                    _ => {}
                }
            }
            None => {}
        }
    }
    if let Some(p) = current.take() {
        p.finish(file, seen, out);
    }
    Ok(())
}

fn midpoint(a: Option<f64>, b: Option<f64>, c: Option<f64>, d: Option<f64>) -> Option<(f64, f64)> {
    Some(((a? + c?) / 2.0, (b? + d?) / 2.0))
}

// ---------------------------------------------------------------------------
// Layout

/// What a pavement is made of, as far as drawing goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Paved,
    /// Grass, dirt, gravel and the like.
    Soft,
    /// Water, snow or the transparent surface: markings only.
    None,
}

impl Surface {
    fn from_code(code: u16) -> Self {
        match code {
            3 | 4 | 5 | 12 => Surface::Soft,
            13..=15 => Surface::None,
            _ => Surface::Paved,
        }
    }
}

/// The painted lines worth showing on a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Taxiway centreline.
    Centre,
    /// Runway holding position, also the ILS one.
    RunwayHold,
    /// Intermediate holding position.
    Hold,
    /// Taxiway edge.
    Edge,
    /// Other yellow lines: boundaries, ILS critical areas.
    Other,
}

impl LineKind {
    /// apt.dat line types; 51 and up are the same with a black border.
    /// White roadway lines and the like are left out.
    fn from_code(code: u16) -> Option<Self> {
        let base = if (51..=99).contains(&code) {
            code - 50
        } else {
            code
        };
        match base {
            1 | 7 => Some(LineKind::Centre),
            4 | 6 => Some(LineKind::RunwayHold),
            5 => Some(LineKind::Hold),
            3 => Some(LineKind::Edge),
            2 | 8..=14 => Some(LineKind::Other),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Pavement {
    pub surface: Surface,
    /// Outer ring then holes, each open, as (lat, lon).
    pub rings: Vec<Vec<(f64, f64)>>,
}

#[derive(Debug, Clone)]
pub struct Marking {
    pub kind: LineKind,
    pub points: Vec<(f64, f64)>,
}

#[derive(Debug, Clone)]
pub struct Runway {
    pub width_m: f64,
    pub paved: bool,
    pub ends: [(String, f64, f64); 2],
}

/// A name to show at a place.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Layout {
    pub ident: String,
    pub name: String,
    pub pavements: Vec<Pavement>,
    pub markings: Vec<Marking>,
    pub runways: Vec<Runway>,
    /// Taxiway names, spread along their routes.
    pub taxiways: Vec<Label>,
    pub gates: Vec<Label>,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    p: (f64, f64),
    /// The control point on the way out of the node; the one on the way in
    /// is its mirror image.
    ctl: Option<(f64, f64)>,
    line: Option<u16>,
}

enum Shape {
    Pavement(Surface),
    Linear,
    /// A boundary or anything else drawn with nodes that is not shown.
    Ignored,
}

/// Reads one airport, starting at its header row, up to the next airport.
fn parse_layout<R: BufRead>(reader: R) -> std::io::Result<Layout> {
    let mut layout = Layout::default();
    let mut shape: Option<Shape> = None;
    let mut nodes: Vec<Node> = Vec::new();
    let mut rings: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut taxi_nodes: HashMap<String, (f64, f64)> = HashMap::new();
    let mut taxi_edges: Vec<(String, String, String)> = Vec::new();

    let finish_shape = |shape: &mut Option<Shape>,
                        rings: &mut Vec<Vec<(f64, f64)>>,
                        nodes: &mut Vec<Node>,
                        layout: &mut Layout| {
        if let Some(Shape::Pavement(surface)) = shape.take() {
            if !rings.is_empty() {
                layout.pavements.push(Pavement {
                    surface,
                    rings: std::mem::take(rings),
                });
            }
        }
        rings.clear();
        nodes.clear();
    };

    let mut header_seen = false;
    for line in reader.lines() {
        let line = line?;
        let f: Vec<&str> = line.split_whitespace().collect();
        let Some(&code) = f.first() else { continue };
        let num = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok());
        match code {
            "1" | "16" | "17" => {
                if header_seen {
                    break;
                }
                header_seen = true;
                layout.ident = f.get(4).unwrap_or(&"").to_string();
                layout.name = f.get(5..).map(|r| r.join(" ")).unwrap_or_default();
            }
            "99" => break,
            "111" | "112" | "113" | "114" | "115" | "116" => {
                if shape.is_none() {
                    continue;
                }
                let curved = matches!(code, "112" | "114" | "116");
                let (Some(lat), Some(lon)) = (num(1), num(2)) else {
                    continue;
                };
                let ctl = if curved { num(3).zip(num(4)) } else { None };
                let attr = if curved { 5 } else { 3 };
                // A line type, then optionally a light type (100 and up).
                let line_type = f
                    .get(attr)
                    .and_then(|v| v.parse::<u16>().ok())
                    .filter(|&c| c > 0 && c < 100);
                nodes.push(Node {
                    p: (lat, lon),
                    ctl,
                    line: line_type,
                });
                let closed = matches!(code, "113" | "114");
                let ended = matches!(code, "115" | "116");
                if closed || ended {
                    let mut ring = Vec::new();
                    flatten(&nodes, closed, &mut ring, &mut layout.markings);
                    if closed && ring.len() >= 3 {
                        if let Some(Shape::Pavement(_)) = shape {
                            rings.push(ring);
                        }
                    }
                    nodes.clear();
                }
            }
            _ => {
                finish_shape(&mut shape, &mut rings, &mut nodes, &mut layout);
                match code {
                    "110" => {
                        let surface = f
                            .get(1)
                            .and_then(|v| v.parse::<u16>().ok())
                            .map_or(Surface::Paved, Surface::from_code);
                        shape = Some(Shape::Pavement(surface));
                    }
                    "120" => shape = Some(Shape::Linear),
                    "130" => shape = Some(Shape::Ignored),
                    "100" => {
                        let (Some(width), Some(a), Some(b), Some(c), Some(d)) =
                            (num(1), num(9), num(10), num(18), num(19))
                        else {
                            continue;
                        };
                        let surface = f.get(2).and_then(|v| v.parse::<u16>().ok()).unwrap_or(1);
                        layout.runways.push(Runway {
                            width_m: width,
                            paved: Surface::from_code(surface) == Surface::Paved,
                            ends: [
                                (f.get(8).unwrap_or(&"").to_string(), a, b),
                                (f.get(17).unwrap_or(&"").to_string(), c, d),
                            ],
                        });
                    }
                    "1201" => {
                        if let (Some(lat), Some(lon), Some(id)) = (num(1), num(2), f.get(4)) {
                            taxi_nodes.insert(id.to_string(), (lat, lon));
                        }
                    }
                    "1202" => {
                        // 1202 from to oneway|twoway taxiway[_X]|runway name...
                        if f.len() >= 6 && f[4].starts_with("taxiway") {
                            taxi_edges.push((f[1].to_string(), f[2].to_string(), f[5..].join(" ")));
                        }
                    }
                    "1300" => {
                        if let (Some(lat), Some(lon)) = (num(1), num(2)) {
                            let text = f.get(6..).map(|r| r.join(" ")).unwrap_or_default();
                            if !text.is_empty() {
                                layout.gates.push(Label { text, lat, lon });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    finish_shape(&mut shape, &mut rings, &mut nodes, &mut layout);
    layout.taxiways = taxi_labels(&taxi_nodes, &taxi_edges);
    Ok(layout)
}

/// Turns a run of nodes into a polyline (curves broken into straight
/// pieces) and collects the painted lines along it. The line type of a node
/// holds for the segment leaving it.
fn flatten(nodes: &[Node], closed: bool, ring: &mut Vec<(f64, f64)>, marks: &mut Vec<Marking>) {
    let n = nodes.len();
    if n < 2 {
        return;
    }
    let segments = if closed { n } else { n - 1 };
    let mut run: Option<Marking> = None;
    ring.push(nodes[0].p);
    for i in 0..segments {
        let (a, b) = (&nodes[i], &nodes[(i + 1) % n]);
        let points = segment(a, b);
        let kind = a.line.and_then(LineKind::from_code);
        match (&mut run, kind) {
            (Some(m), Some(k)) if m.kind == k => m.points.extend_from_slice(&points),
            _ => {
                if let Some(m) = run.take() {
                    marks.push(m);
                }
                run = kind.map(|kind| {
                    let mut pts = Vec::with_capacity(points.len() + 1);
                    pts.push(a.p);
                    pts.extend_from_slice(&points);
                    Marking { kind, points: pts }
                });
            }
        }
        ring.extend_from_slice(&points);
    }
    if let Some(m) = run.take() {
        marks.push(m);
    }
    if closed {
        // The last segment came back to the first node.
        ring.pop();
    }
}

/// The points from `a` to `b`, without `a`, along the curve if either end
/// has a control point.
fn segment(a: &Node, b: &Node) -> Vec<(f64, f64)> {
    let c1 = a.ctl;
    let c2 = b.ctl.map(|c| (2.0 * b.p.0 - c.0, 2.0 * b.p.1 - c.1));
    if c1.is_none() && c2.is_none() {
        return vec![b.p];
    }
    let (p0, p3) = (a.p, b.p);
    let (p1, p2) = match (c1, c2) {
        (Some(c1), Some(c2)) => (c1, c2),
        // A quadratic curve, raised to a cubic one.
        (Some(q), None) | (None, Some(q)) => (
            (
                p0.0 + 2.0 / 3.0 * (q.0 - p0.0),
                p0.1 + 2.0 / 3.0 * (q.1 - p0.1),
            ),
            (
                p3.0 + 2.0 / 3.0 * (q.0 - p3.0),
                p3.1 + 2.0 / 3.0 * (q.1 - p3.1),
            ),
        ),
        (None, None) => unreachable!(),
    };
    (1..=BEZIER_STEPS)
        .map(|i| {
            let t = i as f64 / BEZIER_STEPS as f64;
            let u = 1.0 - t;
            let (w0, w1, w2, w3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            (
                w0 * p0.0 + w1 * p1.0 + w2 * p2.0 + w3 * p3.0,
                w0 * p0.1 + w1 * p1.1 + w2 * p2.1 + w3 * p3.1,
            )
        })
        .collect()
}

/// Rough distance in metres, fine across an airport.
fn metres(a: (f64, f64), b: (f64, f64)) -> f64 {
    let k = ((a.0 + b.0) / 2.0).to_radians().cos();
    let (dy, dx) = ((b.0 - a.0) * M_PER_DEG, (b.1 - a.1) * M_PER_DEG * k);
    (dx * dx + dy * dy).sqrt()
}

/// Taxiway names placed along the taxi routing network: on the longest
/// edges first, kept apart from other labels of the same name.
fn taxi_labels(
    nodes: &HashMap<String, (f64, f64)>,
    edges: &[(String, String, String)],
) -> Vec<Label> {
    let mut candidates: Vec<(f64, &str, (f64, f64))> = edges
        .iter()
        .filter(|(_, _, name)| !name.is_empty())
        .filter_map(|(a, b, name)| {
            let (pa, pb) = (*nodes.get(a)?, *nodes.get(b)?);
            let length = metres(pa, pb);
            (length >= TAXI_LABEL_MIN_EDGE_M).then(|| {
                (
                    length,
                    name.as_str(),
                    ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0),
                )
            })
        })
        .collect();
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut placed: HashMap<&str, Vec<(f64, f64)>> = HashMap::new();
    let mut out = Vec::new();
    for (_, name, at) in candidates {
        let spots = placed.entry(name).or_default();
        if spots.iter().any(|&s| metres(s, at) < TAXI_LABEL_SPACING_M) {
            continue;
        }
        spots.push(at);
        out.push(Label {
            text: name.to_string(),
            lat: at.0,
            lon: at.1,
        });
    }
    out
}

impl Layout {
    /// The corners of the runway strip as (lat, lon), or `None` for a
    /// runway with both ends in one place.
    fn runway_corners(r: &Runway) -> Option<[(f64, f64); 4]> {
        let (a, b) = ((r.ends[0].1, r.ends[0].2), (r.ends[1].1, r.ends[1].2));
        let k = ((a.0 + b.0) / 2.0).to_radians().cos();
        let (dy, dx) = ((b.0 - a.0) * M_PER_DEG, (b.1 - a.1) * M_PER_DEG * k);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1.0 {
            return None;
        }
        // Half the width, perpendicular to the runway, back in degrees.
        let h = r.width_m / 2.0;
        let (ny, nx) = (dx / len * h, -dy / len * h);
        let off =
            |p: (f64, f64), s: f64| (p.0 + s * ny / M_PER_DEG, p.1 + s * nx / (M_PER_DEG * k));
        Some([off(a, 1.0), off(b, 1.0), off(b, -1.0), off(a, -1.0)])
    }

    /// (south, west, north, east) of everything drawn.
    pub fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let mut b: Option<(f64, f64, f64, f64)> = None;
        let mut add = |(lat, lon): (f64, f64)| {
            b = Some(match b {
                None => (lat, lon, lat, lon),
                Some((s, w, n, e)) => (s.min(lat), w.min(lon), n.max(lat), e.max(lon)),
            });
        };
        for p in &self.pavements {
            p.rings.iter().flatten().copied().for_each(&mut add);
        }
        for m in &self.markings {
            m.points.iter().copied().for_each(&mut add);
        }
        for r in &self.runways {
            if let Some(c) = Self::runway_corners(r) {
                c.into_iter().for_each(&mut add);
            }
        }
        for g in &self.gates {
            add((g.lat, g.lon));
        }
        b
    }

    /// Size of the layout in metres, east-west and north-south.
    fn extent_m(&self) -> Option<(f64, f64)> {
        let (s, w, n, e) = self.bounds()?;
        let k = ((s + n) / 2.0).to_radians().cos();
        Some((
            (e - w) * M_PER_DEG * k + 2.0 * MARGIN_M,
            (n - s) * M_PER_DEG + 2.0 * MARGIN_M,
        ))
    }

    /// The detail level to draw at for a map showing `screen_mpp` metres per
    /// screen pixel: metres per bitmap pixel are `level_mpp(level)`, as fine
    /// as the screen but no finer than the bitmap size limits allow.
    pub fn level_for(&self, screen_mpp: f64) -> i32 {
        let finest = self.extent_m().map_or(0.25, |(w, h)| {
            (w.max(h) / MAX_SIDE as f64).max((w * h / MAX_PIXELS as f64).sqrt())
        });
        let mpp = screen_mpp.max(finest).max(0.25);
        // Round up so the bitmap never exceeds the limits.
        let level = (2.0 * mpp.log2()).ceil() as i32;
        level.clamp(-4, 16)
    }
}

// ---------------------------------------------------------------------------
// Drawing

/// A drawn layout and where its corners lie.
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA.
    pub rgba: Vec<u8>,
    pub north_west: (f64, f64),
    pub south_east: (f64, f64),
}

struct Palette {
    paved: SkColor,
    soft: SkColor,
    runway: SkColor,
    runway_line: SkColor,
    centre: SkColor,
    edge: SkColor,
    other: SkColor,
    runway_hold: SkColor,
    hold: SkColor,
    gate: SkColor,
}

impl Palette {
    fn new(dark: bool) -> Self {
        let c = |r, g, b, a: f32| SkColor::from_rgba8(r, g, b, (a * 255.0) as u8);
        if dark {
            Palette {
                paved: c(0x3c, 0x45, 0x52, 1.0),
                soft: c(0x2e, 0x40, 0x30, 0.6),
                runway: c(0x1c, 0x21, 0x28, 1.0),
                runway_line: c(0xe8, 0xec, 0xf0, 0.85),
                centre: c(0xf0, 0xc2, 0x3a, 1.0),
                edge: c(0xd8, 0xab, 0x2a, 0.8),
                other: c(0xd8, 0xab, 0x2a, 0.55),
                runway_hold: c(0xff, 0x52, 0x52, 1.0),
                hold: c(0xf0, 0xc2, 0x3a, 1.0),
                gate: c(0x8f, 0xb8, 0xe8, 1.0),
            }
        } else {
            Palette {
                paved: c(0xb3, 0xb7, 0xbd, 1.0),
                soft: c(0x9c, 0xc0, 0x8c, 0.6),
                runway: c(0x5f, 0x64, 0x6b, 1.0),
                runway_line: c(0xff, 0xff, 0xff, 0.9),
                centre: c(0xd9, 0x9a, 0x00, 1.0),
                edge: c(0xc0, 0x8a, 0x10, 0.85),
                other: c(0xc0, 0x8a, 0x10, 0.6),
                runway_hold: c(0xd6, 0x1f, 0x1f, 1.0),
                hold: c(0xd9, 0x9a, 0x00, 1.0),
                gate: c(0x2a, 0x5d, 0x9e, 1.0),
            }
        }
    }
}

/// Metres per bitmap pixel at a detail level: half-octave steps.
pub fn level_mpp(level: i32) -> f64 {
    2f64.powf(level as f64 / 2.0)
}

fn merc_y(lat: f64) -> f64 {
    (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0)
        .tan()
        .ln()
}

/// Draws the layout at `level_mpp(level)` metres per pixel for a dark or light map.
/// `None` when there is nothing to draw.
pub fn render(layout: &Layout, level: i32, dark: bool) -> Option<Raster> {
    let (s, w, n, e) = layout.bounds()?;
    let mid = ((s + n) / 2.0).to_radians().cos();
    let (dlat, dlon) = (MARGIN_M / M_PER_DEG, MARGIN_M / (M_PER_DEG * mid));
    let (s, w, n, e) = (s - dlat, w - dlon, n + dlat, e + dlon);
    let mpp = level_mpp(level);
    let width_m = (e - w) * M_PER_DEG * mid;
    let height_m = (n - s) * M_PER_DEG;
    let width = ((width_m / mpp).ceil() as u32).clamp(8, MAX_SIDE);
    let height = ((height_m / mpp).ceil() as u32).clamp(8, MAX_SIDE);
    let mut pixmap = Pixmap::new(width, height)?;

    let (top, bottom) = (merc_y(n), merc_y(s));
    let px = |(lat, lon): (f64, f64)| -> (f32, f32) {
        (
            ((lon - w) / (e - w) * width as f64) as f32,
            ((top - merc_y(lat)) / (top - bottom) * height as f64) as f32,
        )
    };
    // A width of `m` metres, but at least `min` pixels.
    let wide = |m: f64, min: f32| (m / mpp).max(min as f64) as f32;
    let palette = Palette::new(dark);
    let paint = |colour: SkColor| {
        let mut p = Paint::default();
        p.set_color(colour);
        p.anti_alias = true;
        p
    };
    let polyline = |points: &[(f64, f64)], close: bool| {
        let mut pb = PathBuilder::new();
        let mut it = points.iter().map(|&p| px(p));
        let (x, y) = it.next()?;
        pb.move_to(x, y);
        for (x, y) in it {
            pb.line_to(x, y);
        }
        if close {
            pb.close();
        }
        pb.finish()
    };

    // Soft surfaces under the paved ones, then the paved ones.
    for wanted in [Surface::Soft, Surface::Paved] {
        let colour = if wanted == Surface::Soft {
            palette.soft
        } else {
            palette.paved
        };
        for pavement in layout.pavements.iter().filter(|p| p.surface == wanted) {
            let mut pb = PathBuilder::new();
            for ring in &pavement.rings {
                let mut it = ring.iter().map(|&p| px(p));
                let Some((x, y)) = it.next() else { continue };
                pb.move_to(x, y);
                for (x, y) in it {
                    pb.line_to(x, y);
                }
                pb.close();
            }
            if let Some(path) = pb.finish() {
                pixmap.fill_path(
                    &path,
                    &paint(colour),
                    FillRule::EvenOdd,
                    Transform::identity(),
                    None,
                );
            }
        }
    }

    for runway in &layout.runways {
        let Some(corners) = Layout::runway_corners(runway) else {
            continue;
        };
        let colour = if runway.paved {
            palette.runway
        } else {
            palette.soft
        };
        if let Some(path) = polyline(&corners, true) {
            pixmap.fill_path(
                &path,
                &paint(colour),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        let ends = [
            (runway.ends[0].1, runway.ends[0].2),
            (runway.ends[1].1, runway.ends[1].2),
        ];
        if let Some(path) = polyline(&ends, false) {
            let dash = ((30.0 / mpp) as f32).max(4.0);
            let stroke = Stroke {
                width: wide(1.0, 1.2),
                line_cap: LineCap::Butt,
                dash: StrokeDash::new(vec![dash, dash * 0.7], 0.0),
                ..Stroke::default()
            };
            pixmap.stroke_path(
                &path,
                &paint(palette.runway_line),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }

    // Faint lines first so centrelines and holds sit on top.
    let order = [
        LineKind::Other,
        LineKind::Edge,
        LineKind::Centre,
        LineKind::Hold,
        LineKind::RunwayHold,
    ];
    for kind in order {
        let (colour, width, dash) = match kind {
            LineKind::Other => (palette.other, wide(0.3, 0.8), Some((2.0, 2.0))),
            LineKind::Edge => (palette.edge, wide(0.3, 1.0), None),
            LineKind::Centre => (palette.centre, wide(0.4, 1.5), None),
            LineKind::Hold => (palette.hold, wide(0.8, 2.0), Some((3.0, 2.0))),
            LineKind::RunwayHold => (palette.runway_hold, wide(1.5, 3.0), None),
        };
        let stroke = Stroke {
            width,
            line_cap: if dash.is_some() {
                LineCap::Butt
            } else {
                LineCap::Round
            },
            line_join: LineJoin::Round,
            dash: dash.and_then(|(on, off)| StrokeDash::new(vec![on * width, off * width], 0.0)),
            ..Stroke::default()
        };
        for marking in layout.markings.iter().filter(|m| m.kind == kind) {
            if let Some(path) = polyline(&marking.points, false) {
                pixmap.stroke_path(&path, &paint(colour), &stroke, Transform::identity(), None);
            }
        }
    }

    let radius = wide(2.5, 1.5);
    for gate in &layout.gates {
        let (x, y) = px((gate.lat, gate.lon));
        if let Some(path) = PathBuilder::from_circle(x, y, radius) {
            pixmap.fill_path(
                &path,
                &paint(palette.gate),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for p in pixmap.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Some(Raster {
        width,
        height,
        rgba,
        north_west: (n, w),
        south_east: (s, e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
1     83 0 0 EGTT Test Field
1302 datum_lat 51.4775
1302 datum_lon -0.4613
100 45.00 1 0 0.00 1 3 0 09 51.4770 -0.4700 0 0 3 4 1 1 27 51.4770 -0.4500 0 0 3 4 1 1
110 1 0.00 0.0 Apron
111 51.4780 -0.4650 1
112 51.4790 -0.4650 51.4795 -0.4640 1
111 51.4790 -0.4600
113 51.4780 -0.4600
111 51.4783 -0.4640
111 51.4787 -0.4640
113 51.4787 -0.4610
120 Hold
111 51.4775 -0.4620 4
115 51.4775 -0.4610
1201 51.4776 -0.4650 both 0 n0
1201 51.4776 -0.4600 both 1 n1
1202 0 1 twoway taxiway_E Alpha
1300 51.4785 -0.4620 90.0 gate jets A12
1     10 0 0 XNXT Next Field
100 30 1 0 0.00 1 3 0 01 10.0 10.0 0 0 3 4 1 1 19 10.1 10.0 0 0 3 4 1 1
";

    #[test]
    fn indexes_airports_with_their_positions() {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        scan(SAMPLE.as_bytes(), 0, &mut seen, &mut out).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].ident, "EGTT");
        assert_eq!(out[0].name, "Test Field");
        assert_eq!(out[0].offset, 0);
        assert!((out[0].lat - 51.4775).abs() < 1e-9);
        // No datum: the middle of the first runway.
        assert_eq!(out[1].ident, "XNXT");
        assert!((out[1].lat - 10.05).abs() < 1e-9);
        assert_eq!(&SAMPLE[out[1].offset as usize..][..2], "1 ");

        // A second source with the same airport does not replace it.
        scan(SAMPLE.as_bytes(), 1, &mut seen, &mut out).unwrap();
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn parses_one_airport_layout() {
        let layout = parse_layout(SAMPLE.as_bytes()).unwrap();
        assert_eq!(layout.ident, "EGTT");
        assert_eq!(layout.runways.len(), 1);
        assert_eq!(layout.runways[0].ends[1].0, "27");
        assert_eq!(layout.pavements.len(), 1);
        // Outer ring and one hole.
        assert_eq!(layout.pavements[0].rings.len(), 2);
        // The curve adds points between its nodes.
        assert!(layout.pavements[0].rings[0].len() > 4);
        let centre: Vec<_> = layout
            .markings
            .iter()
            .filter(|m| m.kind == LineKind::Centre)
            .collect();
        assert_eq!(centre.len(), 1, "two lined segments merge into one marking");
        assert!(layout
            .markings
            .iter()
            .any(|m| m.kind == LineKind::RunwayHold));
        assert_eq!(layout.taxiways.len(), 1);
        assert_eq!(layout.taxiways[0].text, "Alpha");
        assert_eq!(layout.gates[0].text, "A12");
        // Stops at the next airport.
        assert!(layout.runways.iter().all(|r| r.ends[0].0 != "01"));
    }

    #[test]
    fn curves_end_on_their_nodes() {
        let a = Node {
            p: (0.0, 0.0),
            ctl: Some((0.0, 1.0)),
            line: None,
        };
        let b = Node {
            p: (1.0, 1.0),
            ctl: Some((2.0, 1.0)),
            line: None,
        };
        let pts = segment(&a, &b);
        assert_eq!(pts.len(), BEZIER_STEPS);
        let last = pts[BEZIER_STEPS - 1];
        assert!((last.0 - 1.0).abs() < 1e-12 && (last.1 - 1.0).abs() < 1e-12);
    }

    #[test]
    fn line_codes() {
        assert_eq!(LineKind::from_code(1), Some(LineKind::Centre));
        assert_eq!(LineKind::from_code(51), Some(LineKind::Centre));
        assert_eq!(LineKind::from_code(54), Some(LineKind::RunwayHold));
        assert_eq!(LineKind::from_code(20), None);
    }

    #[test]
    fn renders_within_limits() {
        let layout = parse_layout(SAMPLE.as_bytes()).unwrap();
        let level = layout.level_for(0.01);
        let raster = render(&layout, level, true).unwrap();
        assert!(raster.width <= MAX_SIDE && raster.height <= MAX_SIDE);
        assert_eq!(
            raster.rgba.len(),
            (raster.width * raster.height * 4) as usize
        );
        assert!(raster.rgba.chunks(4).any(|p| p[3] == 255));
        assert!(raster.north_west.0 > raster.south_east.0);
        assert!(raster.north_west.1 < raster.south_east.1);
    }
}
