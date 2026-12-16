use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use iced::widget::scrollable;
use iced::{Subscription, Task, Theme};

use crate::airac::{self, AIRAC_TARGETS};
use crate::config::{self, Config, FlightInfo, Graphics};
use crate::formats::{self, FORMATS};
use crate::simbrief::{self, Ofp};
use crate::style;
use crate::views;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const POLL_INTERVAL: Duration = Duration::from_secs(30);
const ERROR_THROTTLE: Duration = Duration::from_secs(300);
const MAX_LOG_LINES: usize = 600;

pub const LOG_ID: &str = "flightplan-log";
pub const AIRAC_LOG_ID: &str = "airac-log";

/// Number of pages in the native OFP document view. Kept as a constant
/// rather than derived from the briefing, since the page split (general,
/// weights/fuel, weather, vertical profile, nav log, runway analysis) is
/// fixed regardless of what SimBrief returns.
pub const DOCUMENT_PAGES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Plan,
    Flightplans,
    Airac,
    Ofp,
    Document,
    Charts,
    Map,
    Utility(Utility),
}

/// Pages nested under "Utilities" in the rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Utility {
    Atis,
    Codes,
}

impl Utility {
    pub const ALL: [Utility; 2] = [Utility::Atis, Utility::Codes];

    pub fn label(self) -> &'static str {
        match self {
            Utility::Atis => "ATIS & weather",
            Utility::Codes => "Code lookup",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Main,
    Settings,
    Help,
    License,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Idle,
    Polling,
    Online,
    Offline,
}

impl Link {
    pub fn label(self) -> &'static str {
        match self {
            Link::Idle => "IDLE",
            Link::Polling => "POLLING",
            Link::Online => "ONLINE",
            Link::Offline => "OFFLINE",
        }
    }

    pub fn colour(self) -> iced::Color {
        match self {
            Link::Idle => style::LAMP_OFF,
            Link::Polling => style::AMBER,
            Link::Online => style::GREEN,
            Link::Offline => style::RED,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Data,
    Good,
    Warn,
    Bad,
}

impl LogKind {
    pub fn colour(self) -> iced::Color {
        match self {
            LogKind::Info => style::MUTED,
            LogKind::Data => style::CYAN,
            LogKind::Good => style::GREEN,
            LogKind::Warn => style::AMBER,
            LogKind::Bad => style::RED,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub stamp: String,
    pub text: String,
    pub kind: LogKind,
}

impl LogLine {
    fn new(kind: LogKind, text: impl Into<String>) -> Self {
        Self {
            stamp: chrono::Local::now().format("%H:%M:%S").to_string(),
            text: text.into(),
            kind,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Good,
    Warn,
    Bad,
}

impl NoticeKind {
    pub fn colour(self) -> iced::Color {
        match self {
            NoticeKind::Info => style::CYAN,
            NoticeKind::Good => style::GREEN,
            NoticeKind::Warn => style::AMBER,
            NoticeKind::Bad => style::RED,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prompt {
    NewPlan,
    ConfirmCleanup { days: u64 },
}

#[derive(Debug, Clone)]
pub struct FlightCard {
    pub airline: String,
    pub number: String,
    pub aircraft: String,
    pub origin: String,
    pub destination: String,
    pub origin_name: String,
    pub destination_name: String,
    pub is_new: bool,
    pub stale: bool,
}

#[derive(Debug, Clone)]
struct Job {
    fmt: String,
    dir: PathBuf,
    url: String,
    base_name: String,
    ext: String,
    fixed: bool,
}

#[derive(Debug)]
struct Queue<T> {
    pending: VecDeque<T>,
    total: usize,
    done: usize,
    succeeded: usize,
    failed: usize,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            total: 0,
            done: 0,
            succeeded: 0,
            failed: 0,
        }
    }
}

impl<T> Queue<T> {
    fn load(&mut self, items: Vec<T>) {
        self.pending = items.into();
        self.total = self.pending.len();
        self.done = 0;
        self.succeeded = 0;
        self.failed = 0;
    }

    fn progress(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.done as f32 / self.total as f32) * 100.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TargetScan {
    pub name: String,
    pub cycle: Option<u32>,
    pub revision: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct AiracScan {
    pub targets: Vec<TargetScan>,
    pub installed: Option<TargetScan>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CleanupReport {
    pub logs: Vec<String>,
    pub deleted: usize,
    pub errors: usize,
}

#[derive(Debug, Clone)]
pub enum Message {
    Tab(Tab),
    Page(Page),

    Username(String),
    XplaneRoot(String),
    PickXplaneRoot,
    XplaneRootPicked(Option<String>),
    ToggleFormat(String),
    ToggleStandardDir(String, bool),
    DirEdited(String, String),
    PickDir(String),
    DirPicked(String, Option<String>),

    ToggleAutoUpdate(bool),
    Graphics(Graphics),
    Poll,
    Polled(Result<Option<String>, String>),

    Download,
    OfpFetched(Result<Ofp, String>),
    FileFinished {
        fmt: String,
        outcome: Result<(String, u64), String>,
    },

    CleanupDays(String),
    RequestCleanup,
    CleanupFinished(CleanupReport),

    Save,
    Saved(Result<String, String>),

    AiracSource(String),
    PickAiracSource,
    AiracSourcePicked(Option<String>),
    ToggleAiracEnabled(String, bool),
    ToggleAiracDefault(String, bool),
    AiracDirEdited(String, String),
    PickAiracDir(String),
    AiracDirPicked(String, Option<String>),
    ReferenceCycle(String),
    ReferenceRevision(String),
    CheckAiracUpdates,
    InstallAllAirac,
    InstallAiracTarget(String),
    AiracInstalled {
        name: String,
        outcome: Result<(String, u64), String>,
    },
    RescanAirac,
    AiracScanned(AiracScan),

    AcceptPrompt,
    DismissPrompt,
    ClearNotice,
    Noop,

    LoadOfp,
    OfpLoaded(Result<crate::ofp::Briefing, String>),
    AirportNamed {
        slot: AirportSlot,
        outcome: Option<(String, String)>,
    },
    DocumentPage(usize),

    Charts(crate::charts::Msg),
    Map(crate::live_map::Msg),

    ToggleUtilities,
    Lookup(crate::lookup::Msg),
    Atis(crate::atis::Msg),

    Planner(crate::planner::Msg),
    /// Time to ask SimBrief whether the plan opened from New flight exists.
    WatchTick,
    WatchBaseline(Result<Option<String>, String>),
    WatchPolled(Result<Option<String>, String>),
    Prefile(crate::planner::Network),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirportSlot {
    Dep,
    Arr,
    Altn,
}

pub struct Wilco {
    pub tab: Tab,
    pub page: Page,

    pub username: String,
    pub xplane_root: String,
    pub formats_on: HashMap<String, bool>,
    pub manual_dirs: HashMap<String, String>,
    pub use_standard: HashMap<String, bool>,

    pub auto_update: bool,
    pub link: Link,
    last_error_at: Option<Instant>,

    pub cleanup_days: String,
    pub flight: Option<FlightCard>,
    last_flight_info: FlightInfo,

    pub log_lines: Vec<LogLine>,
    pub airac_log_lines: Vec<LogLine>,

    pub busy: bool,
    pub progress: f32,
    downloads: Queue<Job>,
    installs: Queue<String>,

    pub airac_source: String,
    pub airac_dirs: HashMap<String, String>,
    pub airac_use_default: HashMap<String, bool>,
    pub airac_enabled: HashMap<String, bool>,
    pub airac_installed: TargetScan,
    pub airac_scan: HashMap<String, TargetScan>,
    pub reference_cycle: String,
    pub reference_revision: String,
    reference_initialised: bool,

    pub notice: Option<(NoticeKind, String)>,
    pub prompt: Option<Prompt>,

    pub briefing: Option<crate::ofp::Briefing>,
    pub ofp_busy: bool,
    pub ofp_error: Option<String>,
    pub document_page: usize,

    pub charts: crate::charts::State,
    pub live_map: crate::live_map::State,

    /// Whether the Utilities group in the rail is expanded.
    pub utilities_open: bool,
    pub lookup: crate::lookup::State,
    pub atis: crate::atis::State,

    pub planner: crate::planner::State,

    /// Saved renderer choice, applied on the next launch.
    pub graphics: Graphics,
    /// The renderer this session started with.
    pub graphics_running: Graphics,
}

impl Wilco {
    pub fn new() -> (Self, Task<Message>) {
        let loaded = config::load();
        let config = loaded.config;

        let mut app = Self {
            tab: Tab::Flightplans,
            page: Page::Main,
            username: config.username.clone(),
            xplane_root: config.xplane_root.clone(),
            formats_on: FORMATS
                .iter()
                .map(|f| (f.key.to_string(), config.formats.iter().any(|k| k == f.key)))
                .collect(),
            manual_dirs: FORMATS
                .iter()
                .map(|f| {
                    (
                        f.key.to_string(),
                        config.directories.get(f.key).cloned().unwrap_or_default(),
                    )
                })
                .collect(),
            use_standard: FORMATS
                .iter()
                .map(|f| {
                    let stored = config.use_standard_dirs.get(f.key).copied();
                    // Default matches the Python constructor: standard on for
                    // every format that has one.
                    (
                        f.key.to_string(),
                        stored.unwrap_or(f.standard_path.is_some()) && f.standard_path.is_some(),
                    )
                })
                .collect(),
            auto_update: config.auto_update,
            link: Link::Idle,
            last_error_at: None,
            cleanup_days: config.cleanup_days.clone(),
            flight: None,
            last_flight_info: config.last_flight_info.clone(),
            log_lines: Vec::new(),
            airac_log_lines: Vec::new(),
            busy: false,
            progress: 0.0,
            downloads: Queue::default(),
            installs: Queue::default(),
            airac_source: config.airac_source.clone(),
            airac_dirs: AIRAC_TARGETS
                .iter()
                .map(|t| {
                    (
                        t.name.to_string(),
                        config
                            .airac_directories
                            .get(t.name)
                            .cloned()
                            .unwrap_or_default(),
                    )
                })
                .collect(),
            airac_use_default: AIRAC_TARGETS
                .iter()
                .map(|t| {
                    (
                        t.name.to_string(),
                        config
                            .airac_use_default
                            .get(t.name)
                            .copied()
                            .unwrap_or(true),
                    )
                })
                .collect(),
            airac_enabled: AIRAC_TARGETS
                .iter()
                .map(|t| {
                    (
                        t.name.to_string(),
                        config.airac_enabled.get(t.name).copied().unwrap_or(true),
                    )
                })
                .collect(),
            airac_installed: TargetScan::default(),
            airac_scan: HashMap::new(),
            reference_cycle: config.airac_latest.clone(),
            reference_revision: config.airac_latest_revision.clone(),
            reference_initialised: !config.airac_latest.trim().is_empty(),
            notice: None,
            prompt: None,

            briefing: None,
            ofp_busy: false,
            ofp_error: None,
            document_page: 0,

            graphics: config.graphics,
            graphics_running: config.graphics,

            utilities_open: false,
            lookup: crate::lookup::State::new(),
            atis: crate::atis::State::new(),
            planner: crate::planner::State::new(),

            live_map: crate::live_map::State::new(
                crate::live_map::MapStyle::from_key(&config.map_style),
                config.map_route_fixes,
                config.map_navaids,
                config.map_vatsim,
                config.map_phase_colours,
                config.map_airports,
            ),
            charts: crate::charts::State::new(
                config.chartfox_client_id.clone(),
                config.chartfox_redirect_port,
                config.xplane_host.clone(),
                config.xplane_port,
            ),
        };

        app.flight = app.card_from_stored();
        // Nothing is read until the map is first shown.
        let _ = app.live_map.set_xplane_root(&app.xplane_root);
        #[allow(unused_mut)]
        let mut tasks_pending: Vec<Task<Message>> = Vec::new();

        // Debug builds only: open on the Charts tab (with a local demo chart
        // when WILCO_DEMO_CHART is set) for UI work without an account.
        #[cfg(debug_assertions)]
        if app.charts.demo() || std::env::var("WILCO_START_TAB").is_ok_and(|t| t == "charts") {
            app.tab = Tab::Charts;
        }
        // WILCO_START_TAB=map opens the Map tab with a parked demo aircraft
        // and route, for map work without a sim or a SimBrief login.
        #[cfg(debug_assertions)]
        if std::env::var("WILCO_START_TAB").is_ok_and(|t| t == "map") {
            app.tab = Tab::Map;
            app.live_map.demo();
            tasks_pending.push(app.live_map.shown().map(Message::Map));
        }
        // WILCO_START_TAB=settings opens the Settings page.
        #[cfg(debug_assertions)]
        if std::env::var("WILCO_START_TAB").is_ok_and(|t| t == "settings") {
            app.page = Page::Settings;
        }
        #[cfg(debug_assertions)]
        if std::env::var("WILCO_START_TAB").is_ok_and(|t| t == "plan") {
            app.tab = Tab::Plan;
            app.planner.prefill(app.plan_prefill());
            if let Ok(route) = std::env::var("WILCO_DEMO_ROUTE") {
                let mut parts = route.split(',').map(str::to_string);
                if let (Some(dep), Some(arr)) = (parts.next(), parts.next()) {
                    tasks_pending.push(
                        app.planner
                            .set(crate::planner::Field::Origin, dep)
                            .map(Message::Planner),
                    );
                    tasks_pending.push(
                        app.planner
                            .set(crate::planner::Field::Destination, arr)
                            .map(Message::Planner),
                    );
                }
            }
            tasks_pending.push(
                app.lookup
                    .update(crate::lookup::Msg::Shown)
                    .map(Message::Lookup),
            );
        }
        // WILCO_START_TAB=codes opens Code lookup; WILCO_DEMO_LOOKUP=mode:query
        // (airlines, airports or aircraft) presets a search, for screenshots.
        #[cfg(debug_assertions)]
        if std::env::var("WILCO_START_TAB").is_ok_and(|t| t == "codes") {
            app.tab = Tab::Utility(Utility::Codes);
            app.utilities_open = true;
            if let Some((mode, query)) = std::env::var("WILCO_DEMO_LOOKUP")
                .ok()
                .as_deref()
                .and_then(|v| v.split_once(':'))
            {
                app.lookup.mode = match mode {
                    "airports" => crate::lookup::Mode::Airports,
                    "aircraft" => crate::lookup::Mode::Aircraft,
                    _ => crate::lookup::Mode::Airlines,
                };
                app.lookup.query = query.to_string();
            }
            tasks_pending.push(
                app.lookup
                    .update(crate::lookup::Msg::Shown)
                    .map(Message::Lookup),
            );
        }

        let mut tasks = vec![];
        tasks.append(&mut tasks_pending);
        tasks.push(app.log(LogKind::Info, format!("wilco {APP_VERSION} ready.")));
        match loaded.imported_from {
            Some(path) => tasks.push(app.log(
                LogKind::Good,
                format!("Imported settings from {}", path.display()),
            )),
            None => tasks.push(app.log(
                LogKind::Info,
                format!("Settings file: {}", config::config_path().display()),
            )),
        }
        if let Some(error) = loaded.error {
            tasks.push(app.log(LogKind::Bad, format!("Config load error: {error}")));
        }
        tasks.push(Task::perform(
            scan_airac(app.scan_request()),
            Message::AiracScanned,
        ));

        (app, Task::batch(tasks))
    }

    pub fn title(&self) -> String {
        match &self.flight {
            Some(card) if !card.stale => format!(
                "wilco — {} {} · {} → {}",
                card.airline, card.number, card.origin, card.destination
            ),
            _ => "wilco — SimBrief & AIRAC console".to_string(),
        }
    }

    pub fn theme(&self) -> Theme {
        style::theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let poll = if self.auto_update {
            iced::time::every(POLL_INTERVAL).map(|_| Message::Poll)
        } else {
            Subscription::none()
        };
        let position = if self.charts.live {
            crate::xplane::subscription(
                self.charts.xp_host_or_default(),
                self.charts.xp_port_number(),
            )
            .map(|event| Message::Charts(crate::charts::Msg::Xp(event)))
        } else {
            Subscription::none()
        };
        let watch = if self.planner.watching() {
            iced::time::every(crate::planner::WATCH_INTERVAL).map(|_| Message::WatchTick)
        } else {
            Subscription::none()
        };
        // VATSIM traffic only refreshes while someone is looking at it.
        let vatsim = if self.tab == Tab::Map && self.live_map.wants_vatsim() {
            Subscription::batch([
                iced::time::every(crate::vatsim::REFRESH)
                    .map(|_| Message::Map(crate::live_map::Msg::VatsimRefresh)),
                iced::time::every(crate::vatsim::TICK)
                    .map(|_| Message::Map(crate::live_map::Msg::VatsimTick)),
            ])
        } else {
            Subscription::none()
        };
        let atis = if self.tab == Tab::Utility(Utility::Atis) && self.atis.active() {
            iced::time::every(crate::atis::TICK).map(|_| Message::Atis(crate::atis::Msg::Tick))
        } else {
            Subscription::none()
        };
        let airports = if self.tab == Tab::Map && self.live_map.wants_airports() {
            iced::time::every(crate::airport_map::TICK)
                .map(|_| Message::Map(crate::live_map::Msg::AirportTick))
        } else {
            Subscription::none()
        };
        Subscription::batch([poll, position, watch, vatsim, atis, airports])
    }

    /// Quick picks for the Charts tab: the loaded briefing's airports, or
    /// the last plan's origin and destination when no briefing is loaded.
    pub fn chart_airports(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        let mut push = |label: &'static str, icao: &str| {
            let icao = icao.trim().to_ascii_uppercase();
            let valid =
                (3..=4).contains(&icao.len()) && icao.chars().all(|c| c.is_ascii_alphanumeric());
            if valid
                && !out
                    .iter()
                    .any(|(_, existing): &(&str, String)| *existing == icao)
            {
                out.push((label, icao));
            }
        };
        if let Some(b) = &self.briefing {
            push("DEP", &b.dep);
            push("ARR", &b.arr);
            push("ALTN", &b.altn);
        } else if let Some(card) = &self.flight {
            push("DEP", &card.origin);
            push("ARR", &card.destination);
        }
        out
    }

    pub fn view(&self) -> iced::Element<'_, Message> {
        views::root(self)
    }

    fn log(&mut self, kind: LogKind, text: impl Into<String>) -> Task<Message> {
        self.log_lines.push(LogLine::new(kind, text));
        if self.log_lines.len() > MAX_LOG_LINES {
            let excess = self.log_lines.len() - MAX_LOG_LINES;
            self.log_lines.drain(0..excess);
        }
        iced::widget::operation::snap_to(
            iced::widget::Id::new(LOG_ID),
            scrollable::RelativeOffset::END,
        )
    }

    /// Mirrors `log_airac`: AIRAC lines land in both consoles.
    fn log_airac(&mut self, kind: LogKind, text: impl Into<String>) -> Task<Message> {
        let text = text.into();
        self.airac_log_lines.push(LogLine::new(kind, text.clone()));
        if self.airac_log_lines.len() > MAX_LOG_LINES {
            let excess = self.airac_log_lines.len() - MAX_LOG_LINES;
            self.airac_log_lines.drain(0..excess);
        }
        Task::batch([
            self.log(kind, text),
            iced::widget::operation::snap_to(
                iced::widget::Id::new(AIRAC_LOG_ID),
                scrollable::RelativeOffset::END,
            ),
        ])
    }

    fn notify_user(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notice = Some((kind, text.into()));
    }

    pub fn format_dir_display(&self, key: &str) -> String {
        let Some(spec) = formats::spec(key) else {
            return String::new();
        };
        if self.uses_standard(key) {
            spec.standard_dir(&self.xplane_root)
                .map(|p| crate::paths::display(&p))
                .unwrap_or_default()
        } else {
            self.manual_dirs.get(key).cloned().unwrap_or_default()
        }
    }

    pub fn uses_standard(&self, key: &str) -> bool {
        formats::spec(key)
            .map(|spec| spec.standard_path.is_some())
            .unwrap_or(false)
            && self.use_standard.get(key).copied().unwrap_or(false)
    }

    /// Strict resolution used before a download. `Err` carries the reason the
    /// format has to be skipped.
    fn resolve_format_dir(&self, key: &str) -> Result<PathBuf, String> {
        let spec = formats::spec(key).ok_or_else(|| format!("Unknown format {key}."))?;
        if self.uses_standard(key) {
            let root = self.xplane_root.trim();
            if root.is_empty() {
                return Err("X-Plane root folder is not set.".to_string());
            }
            return Ok(PathBuf::from(root).join(spec.standard_path.unwrap_or_default()));
        }
        let manual = self.manual_dirs.get(key).cloned().unwrap_or_default();
        if manual.trim().is_empty() {
            return Err(format!("No target directory set for {key}."));
        }
        Ok(crate::paths::expand(&manual))
    }

    pub fn airac_dir_display(&self, name: &str) -> String {
        let Some(target) = airac::target(name) else {
            return String::new();
        };
        if self.airac_use_default.get(name).copied().unwrap_or(true) {
            target.default_dir(&self.xplane_root)
        } else {
            self.airac_dirs.get(name).cloned().unwrap_or_default()
        }
    }

    fn resolve_airac_dir(&self, name: &str) -> Option<PathBuf> {
        let raw = self.airac_dir_display(name);
        if raw.trim().is_empty() {
            None
        } else {
            Some(crate::paths::expand(&raw))
        }
    }

    pub fn reference_cycle_number(&self) -> Option<u32> {
        airac::parse_cycle(&self.reference_cycle)
    }

    pub fn reference_revision_number(&self) -> Option<u32> {
        airac::parse_revision(&self.reference_revision)
    }

    pub fn state_of(&self, scan: &TargetScan) -> airac::CycleState {
        airac::compare(
            scan.cycle,
            scan.revision,
            self.reference_cycle_number(),
            self.reference_revision_number(),
        )
    }

    pub fn selected_formats(&self) -> Vec<&'static formats::FormatSpec> {
        FORMATS
            .iter()
            .filter(|f| self.formats_on.get(f.key).copied().unwrap_or(false))
            .collect()
    }

    pub fn enabled_airac_targets(&self) -> Vec<&'static airac::AiracTarget> {
        AIRAC_TARGETS
            .iter()
            .filter(|t| self.airac_enabled.get(t.name).copied().unwrap_or(true))
            .collect()
    }

    fn snapshot(&self) -> Config {
        Config {
            username: self.username.clone(),
            formats: FORMATS
                .iter()
                .filter(|f| self.formats_on.get(f.key).copied().unwrap_or(false))
                .map(|f| f.key.to_string())
                .collect(),
            directories: FORMATS
                .iter()
                .map(|f| (f.key.to_string(), self.format_dir_display(f.key)))
                .collect(),
            use_standard_dirs: FORMATS
                .iter()
                .map(|f| {
                    (
                        f.key.to_string(),
                        self.use_standard.get(f.key).copied().unwrap_or(false),
                    )
                })
                .collect(),
            xplane_root: self.xplane_root.clone(),
            auto_update: self.auto_update,
            cleanup_days: self.cleanup_days.clone(),
            last_flight_info: self.last_flight_info.clone(),
            airac_path: self
                .resolve_airac_dir("X-Plane 12 native")
                .map(|p| crate::paths::display(&p))
                .unwrap_or_default(),
            airac_target: "X-Plane 12 native".to_string(),
            airac_directories: AIRAC_TARGETS
                .iter()
                .map(|t| (t.name.to_string(), self.airac_dir_display(t.name)))
                .collect(),
            airac_use_default: AIRAC_TARGETS
                .iter()
                .map(|t| {
                    (
                        t.name.to_string(),
                        self.airac_use_default.get(t.name).copied().unwrap_or(true),
                    )
                })
                .collect(),
            airac_enabled: AIRAC_TARGETS
                .iter()
                .map(|t| {
                    (
                        t.name.to_string(),
                        self.airac_enabled.get(t.name).copied().unwrap_or(true),
                    )
                })
                .collect(),
            airac_source: self.airac_source.clone(),
            airac_latest: self.reference_cycle.clone(),
            airac_latest_revision: self.reference_revision.clone(),
            chartfox_client_id: self.charts.persisted().0,
            chartfox_redirect_port: self.charts.persisted().1,
            xplane_host: self.charts.persisted().2,
            xplane_port: self.charts.persisted().3,
            map_style: self.live_map.style.key().to_string(),
            map_route_fixes: self.live_map.show_fixes,
            map_navaids: self.live_map.show_navaids,
            map_vatsim: self.live_map.traffic.on,
            map_phase_colours: self.live_map.traffic.phase_colours,
            map_airports: self.live_map.airports.on,
            graphics: self.graphics,
        }
    }

    fn save_quietly(&self) -> Task<Message> {
        let config = self.snapshot();
        Task::perform(
            async move { tokio::task::spawn_blocking(move || config::save(&config)).await },
            |joined| match joined {
                Ok(Ok(_)) => Message::Noop,
                Ok(Err(e)) => Message::Saved(Err(e)),
                Err(e) => Message::Saved(Err(e.to_string())),
            },
        )
    }

    fn scan_request(&self) -> ScanRequest {
        ScanRequest {
            xplane_root: self.xplane_root.clone(),
            dirs: AIRAC_TARGETS
                .iter()
                .map(|t| (t.name.to_string(), self.resolve_airac_dir(t.name)))
                .collect(),
        }
    }

    fn card_from_stored(&self) -> Option<FlightCard> {
        let info = &self.last_flight_info;
        let origin = info.origin.clone()?;
        let destination = info.destination.clone()?;
        Some(FlightCard {
            airline: info.icao_airline.clone().unwrap_or_else(|| "----".into()),
            number: info.flight_number.clone().unwrap_or_else(|| "----".into()),
            aircraft: info.aircraft.clone().unwrap_or_else(|| "----".into()),
            origin,
            destination,
            origin_name: info.origin_name.clone().unwrap_or_default(),
            destination_name: info.destination_name.clone().unwrap_or_default(),
            is_new: false,
            stale: true,
        })
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => Task::none(),
            Message::Tab(tab) => {
                self.tab = tab;
                self.page = Page::Main;
                match tab {
                    Tab::Plan => {
                        self.planner.prefill(self.plan_prefill());
                        // Airport names and runways come from the code cache.
                        self.lookup
                            .update(crate::lookup::Msg::Shown)
                            .map(Message::Lookup)
                    }
                    Tab::Map => {
                        // Staffed airports are placed with the code database.
                        let codes = if self.live_map.traffic.on {
                            self.lookup
                                .update(crate::lookup::Msg::Shown)
                                .map(Message::Lookup)
                        } else {
                            Task::none()
                        };
                        self.live_map.set_airports(self.lookup.db.clone());
                        Task::batch([self.live_map.shown().map(Message::Map), codes])
                    }
                    Tab::Utility(Utility::Atis) => {
                        self.utilities_open = true;
                        // Arrival first: the reason to come here is a fresh
                        // ATIS before landing.
                        let airports = self.chart_airports();
                        let default = airports
                            .iter()
                            .find(|(label, _)| *label == "ARR")
                            .or(airports.first())
                            .map(|(_, icao)| icao.clone());
                        // Names and runways come from the code cache.
                        Task::batch([
                            self.atis.shown(default).map(Message::Atis),
                            self.lookup
                                .update(crate::lookup::Msg::Shown)
                                .map(Message::Lookup),
                        ])
                    }
                    Tab::Utility(Utility::Codes) => {
                        self.utilities_open = true;
                        self.lookup
                            .update(crate::lookup::Msg::Shown)
                            .map(Message::Lookup)
                    }
                    _ => Task::none(),
                }
            }
            Message::ToggleUtilities => {
                self.utilities_open = !self.utilities_open;
                Task::none()
            }
            Message::Lookup(crate::lookup::Msg::Charts(icao)) => {
                self.tab = Tab::Charts;
                self.page = Page::Main;
                self.charts
                    .update(crate::charts::Msg::QuickAirport(icao))
                    .map(Message::Charts)
            }
            Message::Lookup(crate::lookup::Msg::Plan(field, code)) => {
                self.planner.prefill(self.plan_prefill());
                self.notify_user(
                    NoticeKind::Good,
                    format!(
                        "New flight draft updated · {} set to {code}.",
                        field.label()
                    ),
                );
                self.planner.set(field, code).map(Message::Planner)
            }
            Message::Lookup(msg) => {
                let note = match &msg {
                    crate::lookup::Msg::Downloaded(Ok(db)) => Some((
                        LogKind::Good,
                        format!(
                            "Code lookup: {} airports, {} airlines and {} aircraft types downloaded.",
                            db.airports.len(),
                            db.airlines.len(),
                            db.aircraft.len()
                        ),
                    )),
                    crate::lookup::Msg::Downloaded(Err(e)) => {
                        Some((LogKind::Bad, format!("Code lookup: {e}")))
                    }
                    _ => None,
                };
                let mut tasks = vec![self.lookup.update(msg).map(Message::Lookup)];
                // The map places staffed VATSIM airports with these codes.
                self.live_map.set_airports(self.lookup.db.clone());
                if let Some((kind, line)) = note {
                    tasks.push(self.log(kind, line));
                }
                Task::batch(tasks)
            }
            Message::Atis(msg) => {
                let task = self.atis.update(msg).map(Message::Atis);
                match self.atis.news.take() {
                    Some(news) => {
                        desktop_notify("ATIS updated", &news);
                        Task::batch([task, self.log(LogKind::Data, news)])
                    }
                    None => task,
                }
            }
            Message::Page(page) => {
                self.page = page;
                Task::none()
            }

            Message::Planner(crate::planner::Msg::Open) => self.open_dispatch(),
            Message::Planner(crate::planner::Msg::FindCodes) => {
                self.update(Message::Tab(Tab::Utility(Utility::Codes)))
            }
            Message::Planner(crate::planner::Msg::Prefile(network)) => {
                self.update(Message::Prefile(network))
            }
            Message::Planner(crate::planner::Msg::DownloadCodes) => self
                .lookup
                .update(crate::lookup::Msg::Download)
                .map(Message::Lookup),
            Message::Planner(msg) => self.planner.update(msg).map(Message::Planner),
            Message::Prefile(network) => {
                use crate::planner::Network;
                let link = self.briefing.as_ref().and_then(|b| match network {
                    Network::Vatsim => b.vatsim_prefile.clone(),
                    Network::Ivao => b.ivao_prefile.clone(),
                });
                let Some(link) = link else {
                    self.notify_user(
                        NoticeKind::Warn,
                        format!(
                            "The loaded OFP has no {} prefile link. Load the briefing first.",
                            network.label()
                        ),
                    );
                    return Task::none();
                };
                match open::that_detached(&link) {
                    Ok(()) => self.log(
                        LogKind::Info,
                        format!(
                            "Opened the {} prefile form in the browser.",
                            network.label()
                        ),
                    ),
                    Err(e) => {
                        self.notify_user(
                            NoticeKind::Bad,
                            format!("Could not open the browser: {e}"),
                        );
                        self.log(
                            LogKind::Bad,
                            format!("Prefile: could not open browser: {e}"),
                        )
                    }
                }
            }
            Message::WatchBaseline(outcome) => {
                if let crate::planner::Watch::Waiting { baseline, .. } = &mut self.planner.watch {
                    // Only fill a missing baseline; never move it forward,
                    // or a plan generated meanwhile would be missed.
                    if let (None, Ok(Some(tc))) = (baseline.as_ref(), outcome) {
                        *baseline = Some(tc);
                    }
                }
                Task::none()
            }
            Message::WatchTick => {
                let username = self.username.trim().to_string();
                let crate::planner::Watch::Waiting {
                    started, checking, ..
                } = &mut self.planner.watch
                else {
                    return Task::none();
                };
                if started.elapsed() > crate::planner::WATCH_LIMIT {
                    self.planner.watch = crate::planner::Watch::TimedOut;
                    return self.log(
                        LogKind::Warn,
                        "New flight: stopped waiting for SimBrief after 20 minutes.",
                    );
                }
                if *checking || username.is_empty() {
                    return Task::none();
                }
                *checking = true;
                Task::perform(poll(username), Message::WatchPolled)
            }
            Message::WatchPolled(outcome) => {
                let crate::planner::Watch::Waiting {
                    baseline,
                    checking,
                    error,
                    ..
                } = &mut self.planner.watch
                else {
                    return Task::none();
                };
                *checking = false;
                let timecode = match outcome {
                    Ok(tc) => {
                        *error = None;
                        tc
                    }
                    Err(e) => {
                        *error = Some(e);
                        return Task::none();
                    }
                };
                let Some(timecode) = timecode else {
                    return Task::none();
                };
                match baseline {
                    None => {
                        *baseline = Some(timecode);
                        Task::none()
                    }
                    Some(previous) if *previous == timecode => Task::none(),
                    Some(_) => self.plan_generated(),
                }
            }
            Message::ClearNotice => {
                self.notice = None;
                Task::none()
            }
            Message::DismissPrompt => {
                self.prompt = None;
                Task::none()
            }
            Message::AcceptPrompt => match self.prompt.take() {
                Some(Prompt::NewPlan) => self.update(Message::Download),
                Some(Prompt::ConfirmCleanup { days }) => self.start_cleanup(days),
                None => Task::none(),
            },

            Message::Username(value) => {
                self.username = value;
                Task::none()
            }
            Message::XplaneRoot(value) => {
                self.xplane_root = value;
                Task::batch([
                    self.save_quietly(),
                    Task::perform(scan_airac(self.scan_request()), Message::AiracScanned),
                    self.live_map
                        .set_xplane_root(&self.xplane_root)
                        .map(Message::Map),
                ])
            }
            Message::PickXplaneRoot => Task::perform(
                pick_folder("Select X-Plane root folder".into()),
                Message::XplaneRootPicked,
            ),
            Message::XplaneRootPicked(Some(path)) => {
                self.xplane_root = path;
                Task::batch([
                    self.save_quietly(),
                    Task::perform(scan_airac(self.scan_request()), Message::AiracScanned),
                    self.live_map
                        .set_xplane_root(&self.xplane_root)
                        .map(Message::Map),
                ])
            }
            Message::XplaneRootPicked(None) => Task::none(),

            Message::ToggleFormat(key) => {
                let entry = self.formats_on.entry(key).or_insert(false);
                *entry = !*entry;
                Task::none()
            }
            Message::ToggleStandardDir(key, value) => {
                if formats::spec(&key)
                    .map(|s| s.standard_path.is_some())
                    .unwrap_or(false)
                {
                    self.use_standard.insert(key, value);
                }
                self.save_quietly()
            }
            Message::DirEdited(key, value) => {
                self.manual_dirs.insert(key, value);
                self.save_quietly()
            }
            Message::PickDir(key) => {
                let for_message = key.clone();
                Task::perform(
                    pick_folder(format!("Select target directory for {key}")),
                    move |picked| Message::DirPicked(for_message.clone(), picked),
                )
            }
            Message::DirPicked(key, Some(path)) => {
                self.use_standard.insert(key.clone(), false);
                self.manual_dirs.insert(key, path);
                self.save_quietly()
            }
            Message::DirPicked(_, None) => Task::none(),

            Message::Graphics(choice) => {
                if choice == self.graphics {
                    return Task::none();
                }
                self.graphics = choice;
                let note = if choice == self.graphics_running {
                    format!("Graphics: {choice}.")
                } else {
                    format!("Graphics: {choice}. Takes effect when wilco restarts.")
                };
                Task::batch([self.log(LogKind::Info, note), self.save_quietly()])
            }

            Message::ToggleAutoUpdate(value) => {
                self.auto_update = value;
                self.link = Link::Idle;
                if value {
                    self.log(
                        LogKind::Info,
                        format!(
                            "Auto-update on. Polling every {}s.",
                            POLL_INTERVAL.as_secs()
                        ),
                    )
                } else {
                    self.log(LogKind::Info, "Auto-update off.")
                }
            }

            Message::Poll => {
                if self.busy {
                    return Task::none();
                }
                let username = self.username.trim().to_string();
                if username.is_empty() {
                    return Task::none();
                }
                self.link = Link::Polling;
                Task::perform(poll(username), Message::Polled)
            }
            Message::Polled(Ok(timecode)) => {
                self.link = Link::Online;
                let Some(timecode) = timecode else {
                    return Task::none();
                };
                match self.last_flight_info.timecode.clone() {
                    None => {
                        // First observation only seeds the baseline.
                        self.last_flight_info.timecode = Some(timecode);
                        self.save_quietly()
                    }
                    Some(previous) if previous == timecode => Task::none(),
                    Some(_) => {
                        self.last_flight_info.timecode = Some(timecode);
                        if let Some(card) = self.flight.as_mut() {
                            card.stale = true;
                        }
                        self.prompt = Some(Prompt::NewPlan);
                        desktop_notify("New flightplan", "New SimBrief flightplan detected.");
                        Task::batch([
                            self.log(LogKind::Data, "New SimBrief flightplan detected."),
                            self.save_quietly(),
                        ])
                    }
                }
            }
            Message::Polled(Err(error)) => {
                self.link = Link::Offline;
                let now = Instant::now();
                let should_log = self
                    .last_error_at
                    .map(|at| now.duration_since(at) > ERROR_THROTTLE)
                    .unwrap_or(true);
                if should_log {
                    self.last_error_at = Some(now);
                    self.log(LogKind::Bad, format!("Auto-update error: {error}"))
                } else {
                    Task::none()
                }
            }

            Message::Download => {
                if self.busy {
                    return Task::none();
                }
                if self.username.trim().is_empty() {
                    self.notify_user(NoticeKind::Bad, "Enter your SimBrief ID first.");
                    return self.log(LogKind::Bad, "No SimBrief ID entered.");
                }
                if self.selected_formats().is_empty() {
                    self.notify_user(NoticeKind::Warn, "Select at least one file format.");
                    return self.log(LogKind::Warn, "No formats selected.");
                }
                self.busy = true;
                self.progress = 0.0;
                self.notice = None;
                self.prompt = None;
                let username = self.username.trim().to_string();
                let url = simbrief::api_url(&username);
                Task::batch([
                    self.log(LogKind::Info, format!("Fetching SimBrief data from {url}")),
                    Task::perform(simbrief::fetch_ofp(username), Message::OfpFetched),
                ])
            }
            Message::OfpFetched(Err(error)) => {
                self.busy = false;
                self.link = Link::Offline;
                self.notify_user(NoticeKind::Bad, format!("SimBrief fetch failed: {error}"));
                self.log(LogKind::Bad, format!("Error while fetching data: {error}"))
            }
            Message::OfpFetched(Ok(ofp)) => {
                self.link = Link::Online;
                let incoming = ofp.as_flight_info();
                let is_new = incoming != self.last_flight_info;
                self.flight = Some(FlightCard {
                    airline: ofp.icao_airline.clone(),
                    number: ofp.flight_number.clone(),
                    aircraft: ofp.aircraft.clone(),
                    origin: ofp.origin_icao.clone(),
                    destination: ofp.destination_icao.clone(),
                    origin_name: ofp.origin_name.clone(),
                    destination_name: ofp.destination_name.clone(),
                    is_new,
                    stale: false,
                });

                let mut tasks = Vec::new();
                if is_new {
                    self.last_flight_info = incoming;
                    tasks.push(self.log(
                        LogKind::Data,
                        format!(
                            "New route detected: {} {} · {}–{} · {}",
                            ofp.icao_airline,
                            ofp.flight_number,
                            ofp.origin_icao,
                            ofp.destination_icao,
                            ofp.aircraft
                        ),
                    ));
                    tasks.push(self.save_quietly());
                } else {
                    tasks.push(self.log(LogKind::Info, "No new route detected."));
                }

                // Build the job list, logging every format we have to skip.
                let pair = ofp.pair();
                let mut jobs = Vec::new();
                for spec in self.selected_formats() {
                    match self.resolve_format_dir(spec.key) {
                        Ok(dir) => jobs.push(Job {
                            fmt: spec.key.to_string(),
                            url: spec.url(&pair, &ofp.timecode),
                            base_name: spec.base_name(&pair),
                            ext: spec.ext.to_string(),
                            fixed: spec.fixed_name.is_some(),
                            dir,
                        }),
                        Err(reason) => {
                            tasks.push(
                                self.log(LogKind::Warn, format!("Skipped {}: {reason}", spec.key)),
                            );
                        }
                    }
                }

                if jobs.is_empty() {
                    self.busy = false;
                    self.notify_user(
                        NoticeKind::Warn,
                        "Nothing downloaded. Check your format selection and target directories.",
                    );
                    tasks.push(self.log(LogKind::Warn, "No files were downloaded."));
                    return Task::batch(tasks);
                }

                self.downloads.load(jobs);
                self.progress = 0.0;
                tasks.push(self.next_download());
                Task::batch(tasks)
            }
            Message::FileFinished { fmt, outcome } => {
                self.downloads.done += 1;
                self.progress = self.downloads.progress();
                let entry = match outcome {
                    Ok((filename, bytes)) => {
                        self.downloads.succeeded += 1;
                        self.log(
                            LogKind::Good,
                            format!("{fmt}: saved {filename} ({})", human_bytes(bytes)),
                        )
                    }
                    Err(error) => {
                        self.downloads.failed += 1;
                        self.log(LogKind::Bad, format!("Failed to download {fmt}: {error}"))
                    }
                };
                Task::batch([entry, self.next_download()])
            }

            Message::CleanupDays(value) => {
                self.cleanup_days = value;
                Task::none()
            }
            Message::RequestCleanup => {
                let days = match self.cleanup_days.trim().parse::<u64>() {
                    Ok(days) if days > 0 => days,
                    Ok(_) => {
                        self.notify_user(
                            NoticeKind::Warn,
                            "Cleanup age must be greater than zero.",
                        );
                        return Task::none();
                    }
                    Err(_) => {
                        self.notify_user(
                            NoticeKind::Warn,
                            "Cleanup age must be a whole number of days.",
                        );
                        return Task::none();
                    }
                };
                self.prompt = Some(Prompt::ConfirmCleanup { days });
                Task::none()
            }
            Message::CleanupFinished(report) => {
                self.busy = false;
                let mut tasks: Vec<Task<Message>> = report
                    .logs
                    .into_iter()
                    .map(|line| {
                        let kind = if line.starts_with("Error") {
                            LogKind::Bad
                        } else {
                            LogKind::Info
                        };
                        self.log(kind, line)
                    })
                    .collect();
                self.notify_user(
                    if report.errors > 0 {
                        NoticeKind::Warn
                    } else {
                        NoticeKind::Good
                    },
                    format!(
                        "Cleanup finished. {} file(s) removed, {} error(s).",
                        report.deleted, report.errors
                    ),
                );
                tasks.push(self.log(
                    LogKind::Info,
                    format!(
                        "Cleanup finished: {} removed, {} errors.",
                        report.deleted, report.errors
                    ),
                ));
                Task::batch(tasks)
            }

            Message::Save => {
                let config = self.snapshot();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || config::save(&config))
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|inner| inner)
                            .map(|path| crate::paths::display(&path))
                    },
                    Message::Saved,
                )
            }
            Message::Saved(Ok(path)) => {
                self.notify_user(NoticeKind::Good, "Settings saved.");
                self.log(LogKind::Good, format!("Settings written to {path}"))
            }
            Message::Saved(Err(error)) => {
                self.notify_user(NoticeKind::Bad, format!("Could not save settings: {error}"));
                self.log(LogKind::Bad, format!("Settings save failed: {error}"))
            }

            Message::AiracSource(value) => {
                self.airac_source = value;
                Task::none()
            }
            Message::PickAiracSource => Task::perform(
                pick_folder("Select AIRAC ZIP source directory".into()),
                Message::AiracSourcePicked,
            ),
            Message::AiracSourcePicked(Some(path)) => {
                self.airac_source = path;
                Task::none()
            }
            Message::AiracSourcePicked(None) => Task::none(),
            Message::ToggleAiracEnabled(name, value) => {
                self.airac_enabled.insert(name, value);
                Task::none()
            }
            Message::ToggleAiracDefault(name, value) => {
                self.airac_use_default.insert(name.clone(), value);
                Task::perform(scan_airac(self.scan_request()), Message::AiracScanned)
            }
            Message::AiracDirEdited(name, value) => {
                self.airac_dirs.insert(name, value);
                Task::none()
            }
            Message::PickAiracDir(name) => {
                let for_message = name.clone();
                Task::perform(
                    pick_folder(format!("Select AIRAC folder for {name}")),
                    move |picked| Message::AiracDirPicked(for_message.clone(), picked),
                )
            }
            Message::AiracDirPicked(name, Some(path)) => {
                self.airac_use_default.insert(name.clone(), false);
                self.airac_dirs.insert(name, path);
                Task::perform(scan_airac(self.scan_request()), Message::AiracScanned)
            }
            Message::AiracDirPicked(_, None) => Task::none(),
            Message::ReferenceCycle(value) => {
                self.reference_cycle = value;
                self.reference_initialised = true;
                Task::none()
            }
            Message::ReferenceRevision(value) => {
                self.reference_revision = value;
                Task::none()
            }

            Message::CheckAiracUpdates => {
                self.notify_user(
                    NoticeKind::Info,
                    "Navigraph has no public update API. Set the reference cycle by hand, or drop \
                     the downloaded ZIPs in the source folder and install.",
                );
                self.log_airac(LogKind::Warn, "AIRAC: Navigraph API is not configured yet.")
            }
            Message::RescanAirac => Task::batch([
                self.log_airac(LogKind::Info, "AIRAC: re-reading installed cycles."),
                Task::perform(scan_airac(self.scan_request()), Message::AiracScanned),
            ]),
            Message::AiracScanned(scan) => {
                let mut tasks = Vec::new();
                for line in scan.logs {
                    tasks.push(self.log_airac(LogKind::Info, line));
                }
                self.airac_scan = scan
                    .targets
                    .into_iter()
                    .map(|t| (t.name.clone(), t))
                    .collect();

                match scan.installed {
                    Some(installed) if installed.cycle.is_some() => {
                        self.airac_installed = installed.clone();
                        let cycle = installed.cycle.unwrap_or_default();
                        tasks.push(self.log_airac(
                            LogKind::Data,
                            format!("AIRAC: installed cycle -> {cycle}"),
                        ));
                        if !self.reference_initialised {
                            // Same seeding behaviour as update_installed_cycle's
                            // initialize_latest branch.
                            self.reference_cycle = cycle.to_string();
                            self.reference_revision = installed
                                .revision
                                .map(|r| r.to_string())
                                .unwrap_or_else(|| "0".to_string());
                            self.reference_initialised = true;
                            tasks.push(self.save_quietly());
                        }
                    }
                    _ => {
                        self.airac_installed = TargetScan::default();
                        if self.xplane_root.trim().is_empty() {
                            tasks.push(
                                self.log_airac(LogKind::Warn, "AIRAC: X-Plane root not set."),
                            );
                        } else {
                            tasks.push(self.log_airac(
                                LogKind::Warn,
                                "AIRAC: installed cycle not found in .index file.",
                            ));
                        }
                    }
                }
                Task::batch(tasks)
            }

            Message::InstallAllAirac => {
                if self.busy {
                    return Task::none();
                }
                if !self.source_dir_ok() {
                    self.notify_user(
                        NoticeKind::Warn,
                        "Select a valid source directory holding the Navigraph ZIPs.",
                    );
                    return self.log_airac(LogKind::Bad, "AIRAC: invalid source directory.");
                }
                let names: Vec<String> = self
                    .enabled_airac_targets()
                    .iter()
                    .map(|t| t.name.to_string())
                    .collect();
                if names.is_empty() {
                    self.notify_user(NoticeKind::Warn, "No AIRAC targets are enabled.");
                    return self.log_airac(LogKind::Warn, "AIRAC: no targets enabled.");
                }
                let source = self.airac_source.clone();
                self.busy = true;
                self.progress = 0.0;
                self.installs.load(names);
                Task::batch([
                    self.log_airac(
                        LogKind::Info,
                        format!("AIRAC: scanning source directory -> {source}"),
                    ),
                    self.next_install(),
                ])
            }
            Message::InstallAiracTarget(name) => {
                if self.busy {
                    return Task::none();
                }
                if !self.source_dir_ok() {
                    self.notify_user(
                        NoticeKind::Warn,
                        "Select a valid source directory holding the Navigraph ZIPs.",
                    );
                    return self.log_airac(LogKind::Bad, "AIRAC: invalid source directory.");
                }
                if !self.airac_enabled.get(&name).copied().unwrap_or(true) {
                    self.notify_user(NoticeKind::Warn, format!("{name} is disabled."));
                    return self.log_airac(
                        LogKind::Warn,
                        format!("AIRAC: skipped (disabled) -> {name}"),
                    );
                }
                self.busy = true;
                self.progress = 0.0;
                self.installs.load(vec![name]);
                self.next_install()
            }
            Message::LoadOfp => {
                if self.ofp_busy {
                    return Task::none();
                }
                let username = self.username.trim().to_string();
                if username.is_empty() {
                    self.notify_user(NoticeKind::Bad, "Enter your SimBrief ID first.");
                    return Task::none();
                }
                self.ofp_busy = true;
                self.ofp_error = None;
                Task::perform(fetch_briefing(username), Message::OfpLoaded)
            }
            Message::OfpLoaded(Ok(briefing)) => {
                self.ofp_busy = false;
                let dep = briefing.dep.clone();
                let arr = briefing.arr.clone();
                let altn = briefing.altn.clone();
                self.briefing = Some(briefing);
                self.live_map
                    .set_route(self.briefing.as_ref().and_then(route_of));
                Task::batch([
                    self.log(LogKind::Good, "OFP briefing loaded."),
                    Task::perform(crate::ofp::airport_name(dep), |outcome| {
                        Message::AirportNamed {
                            slot: AirportSlot::Dep,
                            outcome,
                        }
                    }),
                    Task::perform(crate::ofp::airport_name(arr), |outcome| {
                        Message::AirportNamed {
                            slot: AirportSlot::Arr,
                            outcome,
                        }
                    }),
                    Task::perform(crate::ofp::airport_name(altn), |outcome| {
                        Message::AirportNamed {
                            slot: AirportSlot::Altn,
                            outcome,
                        }
                    }),
                ])
            }
            Message::OfpLoaded(Err(error)) => {
                self.ofp_busy = false;
                self.ofp_error = Some(error.clone());
                self.notify_user(NoticeKind::Bad, format!("OFP fetch failed: {error}"));
                self.log(LogKind::Bad, format!("OFP briefing fetch failed: {error}"))
            }
            Message::AirportNamed { slot, outcome } => {
                if let (Some(briefing), Some((name, country))) = (self.briefing.as_mut(), outcome) {
                    let label = format!("{name}, {country}");
                    match slot {
                        AirportSlot::Dep => briefing.dep_name = Some(label),
                        AirportSlot::Arr => briefing.arr_name = Some(label),
                        AirportSlot::Altn => briefing.altn_name = Some(label),
                    }
                }
                Task::none()
            }
            Message::DocumentPage(page) => {
                self.document_page = page.min(DOCUMENT_PAGES.saturating_sub(1));
                Task::none()
            }

            Message::Charts(crate::charts::Msg::Procedure(wanted)) => {
                self.tab = Tab::Charts;
                self.page = Page::Main;
                self.charts
                    .update(crate::charts::Msg::Procedure(wanted))
                    .map(Message::Charts)
            }
            Message::Charts(crate::charts::Msg::OverlayOnMap) => {
                let Some(source) = self.charts.overlay_source() else {
                    return Task::none();
                };
                let adding = !self.live_map.has_chart(&source.id);
                let name = source.name.clone();
                let mut tasks = vec![self.live_map.toggle_chart(source).map(Message::Map)];
                if adding {
                    tasks.push(self.log(LogKind::Info, format!("Map: {name} overlaid.")));
                }
                Task::batch(tasks)
            }
            Message::Charts(msg) => {
                use crate::charts::Msg;
                // Settings worth keeping are saved the moment they take
                // effect, not on every keystroke.
                let persist = matches!(msg, Msg::SignIn | Msg::Live(true));
                let note = match &msg {
                    Msg::SignedIn(Ok(_)) => {
                        Some((LogKind::Good, "ChartFox: signed in.".to_string()))
                    }
                    Msg::SignedIn(Err(e)) => Some((LogKind::Bad, format!("ChartFox: {e}"))),
                    Msg::Listed(Ok(list)) => Some((
                        LogKind::Data,
                        format!(
                            "ChartFox: {} chart(s) for {}.",
                            list.charts.len(),
                            list.icao
                        ),
                    )),
                    Msg::Listed(Err(e)) | Msg::Loaded(Err(e)) => {
                        Some((LogKind::Bad, format!("ChartFox: {e}")))
                    }
                    Msg::Xp(crate::xplane::Event::Error(e)) => {
                        Some((LogKind::Bad, format!("X-Plane position: {e}")))
                    }
                    _ => None,
                };
                let feed = match &msg {
                    Msg::Xp(crate::xplane::Event::Fix(fix)) => Some(*fix),
                    _ => None,
                };
                let feed_off = matches!(msg, Msg::Live(false));
                let mut tasks = vec![self.charts.update(msg).map(Message::Charts)];
                // Charts ignores fixes once the feed is off; so does the map.
                if let Some(fix) = feed.filter(|_| self.charts.live) {
                    self.live_map.on_fix(fix);
                }
                if feed_off {
                    self.live_map.feed_off();
                }
                if let Some((kind, line)) = note {
                    tasks.push(self.log(kind, line));
                }
                if persist {
                    tasks.push(self.save_quietly());
                }
                Task::batch(tasks)
            }

            Message::Map(msg) => {
                use crate::live_map::Msg;
                let persist = matches!(
                    msg,
                    Msg::Style(_)
                        | Msg::ShowFixes(_)
                        | Msg::ShowNavaids(_)
                        | Msg::ShowVatsim(_)
                        | Msg::PhaseColours(_)
                        | Msg::ShowAirports(_)
                );
                let wants_codes = matches!(msg, Msg::ShowVatsim(true));
                let note = match &msg {
                    Msg::NavaidsLoaded(Ok(list)) => Some((
                        LogKind::Data,
                        format!("Map: {} navaids loaded.", list.len()),
                    )),
                    Msg::NavaidsLoaded(Err(e)) => Some((LogKind::Bad, format!("Map: {e}"))),
                    Msg::SpyLoaded(Ok(_)) => Some((
                        LogKind::Data,
                        "Map: VATSIM sector boundaries loaded.".to_string(),
                    )),
                    Msg::SpyLoaded(Err(e)) => Some((LogKind::Bad, format!("Map: {e}"))),
                    Msg::AirportIndex(Ok(index)) => Some((
                        LogKind::Data,
                        format!("Map: {} X-Plane airport layouts indexed.", index.len()),
                    )),
                    Msg::AirportIndex(Err(e)) => Some((LogKind::Bad, format!("Map: {e}"))),
                    _ => None,
                };
                let mut tasks = vec![self.live_map.update(msg).map(Message::Map)];
                if wants_codes {
                    tasks.push(
                        self.lookup
                            .update(crate::lookup::Msg::Shown)
                            .map(Message::Lookup),
                    );
                }
                if let Some((kind, line)) = note {
                    tasks.push(self.log(kind, line));
                }
                if persist {
                    tasks.push(self.save_quietly());
                }
                Task::batch(tasks)
            }

            Message::AiracInstalled { name, outcome } => {
                self.installs.done += 1;
                self.progress = self.installs.progress();
                let entry = match outcome {
                    Ok((archive, files)) => {
                        self.installs.succeeded += 1;
                        self.log_airac(
                            LogKind::Good,
                            format!("AIRAC: installed -> {name} ({archive}, {files} file(s))"),
                        )
                    }
                    Err(error) => {
                        self.installs.failed += 1;
                        let kind = if error.starts_with("No ZIP") || error.starts_with("No target")
                        {
                            LogKind::Warn
                        } else {
                            LogKind::Bad
                        };
                        self.log_airac(kind, format!("AIRAC: {name}: {error}"))
                    }
                };
                Task::batch([entry, self.next_install()])
            }
        }
    }

    /// Airline, type and registration of the last plan, for a blank New
    /// flight form.
    fn plan_prefill(&self) -> crate::planner::Prefill {
        match &self.briefing {
            Some(b) => crate::planner::Prefill {
                airline: self
                    .last_flight_info
                    .icao_airline
                    .clone()
                    .unwrap_or_default(),
                aircraft: b.aircraft.clone(),
                registration: b.aircraft_reg.clone(),
            },
            None => crate::planner::Prefill {
                airline: self
                    .last_flight_info
                    .icao_airline
                    .clone()
                    .unwrap_or_default(),
                aircraft: self.last_flight_info.aircraft.clone().unwrap_or_default(),
                registration: String::new(),
            },
        }
    }

    /// Destination of the last plan, offered as the next origin.
    pub fn last_arrival(&self) -> Option<&str> {
        match &self.briefing {
            Some(b) => Some(b.arr.as_str()),
            None => self.last_flight_info.destination.as_deref(),
        }
    }

    /// Opens SimBrief's dispatch page pre-filled from New flight, then
    /// watches the fetcher for the plan the pilot generates there.
    fn open_dispatch(&mut self) -> Task<Message> {
        let url = match crate::planner::dispatch_url(&self.planner.form) {
            Ok(url) => url,
            Err(e) => {
                self.notify_user(NoticeKind::Warn, e);
                return Task::none();
            }
        };
        if let Err(e) = open::that_detached(&url) {
            self.notify_user(NoticeKind::Bad, format!("Could not open the browser: {e}"));
            return self.log(
                LogKind::Bad,
                format!("New flight: could not open browser: {e}"),
            );
        }
        let mut tasks = vec![self.log(LogKind::Info, format!("Opened SimBrief dispatch: {url}"))];
        let username = self.username.trim().to_string();
        if username.is_empty() {
            self.notify_user(
                NoticeKind::Warn,
                "SimBrief opened. Set your SimBrief ID so wilco can pick the new plan up.",
            );
            return Task::batch(tasks);
        }
        self.planner.watch = crate::planner::Watch::Waiting {
            started: Instant::now(),
            baseline: self.last_flight_info.timecode.clone(),
            checking: false,
            error: None,
        };
        // Confirm the baseline against SimBrief now, in case the stored one
        // is missing.
        tasks.push(Task::perform(poll(username), Message::WatchBaseline));
        Task::batch(tasks)
    }

    /// The plan from New flight is on SimBrief: load the briefing, and
    /// download the files when any formats are selected.
    fn plan_generated(&mut self) -> Task<Message> {
        self.planner.watch = crate::planner::Watch::Found;
        desktop_notify("New flightplan", "Your SimBrief plan is ready in wilco.");
        let mut tasks = vec![
            self.log(LogKind::Data, "New flight: SimBrief plan generated."),
            self.update(Message::LoadOfp),
        ];
        if self.selected_formats().is_empty() {
            self.prompt = None;
            self.notify_user(
                NoticeKind::Good,
                "New OFP loaded. Pick formats on the Flightplans tab to download the files.",
            );
        } else if self.busy {
            // Something else is downloading or installing; offer it after.
            self.prompt = Some(Prompt::NewPlan);
        } else {
            tasks.push(self.update(Message::Download));
        }
        Task::batch(tasks)
    }

    fn source_dir_ok(&self) -> bool {
        let raw = self.airac_source.trim();
        !raw.is_empty() && crate::paths::expand(raw).is_dir()
    }

    fn next_download(&mut self) -> Task<Message> {
        match self.downloads.pending.pop_front() {
            Some(job) => Task::perform(run_job(job), |(fmt, outcome)| Message::FileFinished {
                fmt,
                outcome,
            }),
            None => {
                self.busy = false;
                self.progress = if self.downloads.total == 0 {
                    0.0
                } else {
                    100.0
                };
                if self.downloads.succeeded > 0 {
                    self.notify_user(
                        if self.downloads.failed > 0 {
                            NoticeKind::Warn
                        } else {
                            NoticeKind::Good
                        },
                        format!(
                            "{} of {} file(s) downloaded.",
                            self.downloads.succeeded, self.downloads.total
                        ),
                    );
                } else if self.downloads.total > 0 {
                    self.notify_user(
                        NoticeKind::Bad,
                        "No files were downloaded. Check your selection and SimBrief plan.",
                    );
                }
                Task::none()
            }
        }
    }

    fn next_install(&mut self) -> Task<Message> {
        match self.installs.pending.pop_front() {
            Some(name) => {
                let source = crate::paths::expand(&self.airac_source);
                let target = self.resolve_airac_dir(&name);
                Task::perform(run_install(name, source, target), |(name, outcome)| {
                    Message::AiracInstalled { name, outcome }
                })
            }
            None => {
                self.busy = false;
                self.progress = if self.installs.total == 0 { 0.0 } else { 100.0 };
                if self.installs.total > 0 {
                    if self.installs.succeeded > 0 {
                        self.notify_user(
                            if self.installs.failed > 0 {
                                NoticeKind::Warn
                            } else {
                                NoticeKind::Good
                            },
                            format!(
                                "AIRAC install finished. {} of {} target(s) updated.",
                                self.installs.succeeded, self.installs.total
                            ),
                        );
                    } else {
                        self.notify_user(NoticeKind::Bad, "No AIRAC packages were installed.");
                    }
                }
                Task::batch([
                    Task::perform(scan_airac(self.scan_request()), Message::AiracScanned),
                    self.save_quietly(),
                ])
            }
        }
    }

    fn start_cleanup(&mut self, days: u64) -> Task<Message> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        for spec in FORMATS {
            let raw = self.format_dir_display(spec.key);
            if raw.trim().is_empty() {
                continue;
            }
            let path = crate::paths::expand(&raw);
            if !dirs.contains(&path) {
                dirs.push(path);
            }
        }
        if dirs.is_empty() {
            self.notify_user(NoticeKind::Warn, "No target directories to clean.");
            return Task::none();
        }
        self.busy = true;
        Task::batch([
            self.log(
                LogKind::Info,
                format!(
                    "Cleaning files older than {days} day(s) across {} directory(ies).",
                    dirs.len()
                ),
            ),
            Task::perform(run_cleanup(dirs, days), Message::CleanupFinished),
        ])
    }
}

async fn pick_folder(title: String) -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title(title)
        .pick_folder()
        .await
        .map(|handle| handle.path().to_string_lossy().into_owned())
}

async fn fetch_briefing(username: String) -> Result<crate::ofp::Briefing, String> {
    let data = simbrief::fetch_raw(username).await?;
    Ok(crate::ofp::parse(&data))
}

async fn poll(username: String) -> Result<Option<String>, String> {
    let data = simbrief::fetch_raw(username).await?;
    Ok(simbrief::timecode_of(&data))
}

async fn run_job(job: Job) -> (String, Result<(String, u64), String>) {
    let Job {
        fmt,
        dir,
        url,
        base_name,
        ext,
        fixed,
    } = job;

    let naming_dir = dir.clone();
    let filename = tokio::task::spawn_blocking(move || {
        formats::next_filename(&naming_dir, &base_name, &ext, fixed)
    })
    .await;

    let filename = match filename {
        Ok(Ok(name)) => name,
        Ok(Err(e)) => return (fmt, Err(format!("{}: {e}", dir.display()))),
        Err(e) => return (fmt, Err(e.to_string())),
    };

    match simbrief::download_file(url, dir, filename.clone()).await {
        Ok(bytes) => (fmt, Ok((filename, bytes))),
        Err(e) => (fmt, Err(e)),
    }
}

async fn run_install(
    name: String,
    source: PathBuf,
    target: Option<PathBuf>,
) -> (String, Result<(String, u64), String>) {
    let Some(target) = target else {
        return (name, Err("No target path set.".to_string()));
    };
    let Some(spec) = airac::target(&name) else {
        return (name, Err("Unknown AIRAC target.".to_string()));
    };

    let outcome = tokio::task::spawn_blocking(move || {
        let Some(zip) = airac::find_zip(&source, spec) else {
            return Err(format!(
                "No ZIP found in {} (expecting {}*.zip).",
                source.display(),
                spec.zip_prefixes.first().copied().unwrap_or("")
            ));
        };
        let archive = zip
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        airac::install(&zip, &target).map(|files| (archive, files))
    })
    .await;

    match outcome {
        Ok(result) => (name, result),
        Err(e) => (name, Err(e.to_string())),
    }
}

pub struct ScanRequest {
    xplane_root: String,
    dirs: Vec<(String, Option<PathBuf>)>,
}

async fn scan_airac(request: ScanRequest) -> AiracScan {
    tokio::task::spawn_blocking(move || {
        let mut scan = AiracScan::default();

        for (name, dir) in &request.dirs {
            let Some(spec) = airac::target(name) else {
                continue;
            };
            let mut entry = TargetScan {
                name: name.clone(),
                ..TargetScan::default()
            };
            if let Some(dir) = dir {
                let probe = airac::probe_installed(dir, spec);
                entry.cycle = probe.cycle;
                entry.revision = probe.revision;
                scan.logs.extend(probe.logs);
            }
            scan.targets.push(entry);
        }

        // The headline "installed cycle" reads X-Plane's own Custom Data, as
        // update_installed_cycle does.
        let root = request.xplane_root.trim();
        if !root.is_empty() {
            if let Some(spec) = airac::target("X-Plane 12 native") {
                let probe = airac::probe_installed(&PathBuf::from(root).join("Custom Data"), spec);
                scan.logs.extend(probe.logs.clone());
                scan.installed = Some(TargetScan {
                    name: "X-Plane 12 native".to_string(),
                    cycle: probe.cycle,
                    revision: probe.revision,
                });
            }
        }

        scan
    })
    .await
    .unwrap_or_default()
}

async fn run_cleanup(dirs: Vec<PathBuf>, days: u64) -> CleanupReport {
    tokio::task::spawn_blocking(move || {
        let mut report = CleanupReport::default();
        let cutoff = SystemTime::now()
            .checked_sub(Duration::from_secs(days * 86_400))
            .unwrap_or(SystemTime::UNIX_EPOCH);

        for dir in dirs {
            if !dir.is_dir() {
                continue;
            }
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) => {
                    report
                        .logs
                        .push(format!("Error reading {}: {e}", dir.display()));
                    report.errors += 1;
                    continue;
                }
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let Ok(modified) = meta.modified() else {
                    continue;
                };
                if modified < cutoff {
                    match std::fs::remove_file(&path) {
                        Ok(()) => {
                            report.deleted += 1;
                            report
                                .logs
                                .push(format!("Deleted old file: {}", path.display()));
                        }
                        Err(e) => {
                            report.errors += 1;
                            report
                                .logs
                                .push(format!("Error deleting file {}: {e}", path.display()));
                        }
                    }
                }
            }
        }
        report
    })
    .await
    .unwrap_or_default()
}

fn desktop_notify(title: &str, body: &str) {
    let _ = notify_rust::Notification::new()
        .summary(title)
        .body(body)
        .appname("wilco")
        .show();
}

fn human_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let bytes = bytes as f64;
    if bytes < KIB {
        format!("{bytes:.0} B")
    } else if bytes < KIB * KIB {
        format!("{:.1} KiB", bytes / KIB)
    } else {
        format!("{:.1} MiB", bytes / (KIB * KIB))
    }
}

/// The briefing's route for the live map: departure field, every navlog fix
/// SimBrief placed, arrival field. `None` when there is nothing to draw.
fn route_of(briefing: &crate::ofp::Briefing) -> Option<(String, Vec<crate::live_map::RoutePoint>)> {
    use crate::live_map::RoutePoint;
    let point = |ident: &str, (lat, lon): (f64, f64)| RoutePoint {
        ident: ident.to_string(),
        lat,
        lon,
    };
    let fixes = briefing
        .navlog
        .iter()
        .filter_map(|fix| fix.position.map(|p| point(&fix.ident, p)));
    let mut points: Vec<RoutePoint> = Vec::new();
    for p in briefing
        .dep_pos
        .map(|p| point(&briefing.dep, p))
        .into_iter()
        .chain(fixes)
        .chain(briefing.arr_pos.map(|p| point(&briefing.arr, p)))
    {
        // SimBrief repeats the airports as navlog fixes; skip the duplicates.
        let same = points
            .last()
            .is_some_and(|q| (q.lat - p.lat).abs() < 1e-4 && (q.lon - p.lon).abs() < 1e-4);
        if !same {
            points.push(p);
        }
    }
    (points.len() >= 2).then(|| (format!("{} → {}", briefing.dep, briefing.arr), points))
}
