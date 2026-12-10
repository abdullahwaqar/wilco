//! The ATIS & weather utility: airport picker, live ATIS, a strip of
//! decoded conditions, METAR/TAF, and a windsock on a compass rose with the
//! airport's runways and their wind components.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::canvas::{self, Canvas, Frame, Geometry, LineDash, Path, Stroke, Text};
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, Column, Row, Space,
};
use iced::{mouse, Color, Element, Length, Point, Rectangle, Renderer, Theme};

use crate::atis::{self, Change, Msg, Report, State};
use crate::icons::{self, Icon};
use crate::lookup::{Db, RunwayEnd};
use crate::ofp::{Briefing, Wind, WxCard};
use crate::planner::{self, Atis};
use crate::style::{self, size};

const SOCK_ORANGE: Color = Color::from_rgb8(0xf2, 0x7a, 0x1e);
const SOCK_WHITE: Color = Color::from_rgb8(0xee, 0xf2, 0xf6);
const RUNWAY: Color = Color::from_rgb8(0x3a, 0x4a, 0x5c);

/// Longest ATIS line, in pixels: about 75 characters of uppercase body text.
const MEASURE: f32 = 640.0;

/// Strong enough to mention, in knots.
const STRONG_KT: f64 = 25.0;

pub struct Ctx<'a> {
    /// The OFP's (or last plan's) airports, labelled DEP/ARR/ALTN.
    pub picks: Vec<(&'static str, String)>,
    pub db: Option<&'a Db>,
    pub briefing: Option<&'a Briefing>,
}

pub fn tab<'a>(state: &'a State, ctx: Ctx<'a>) -> Element<'a, Msg> {
    let refresh_label = if state.loading {
        "Refreshing…"
    } else {
        "Refresh"
    };
    let head = row![
        text("ATIS & weather")
            .size(size::HEADING)
            .color(style::TEXT)
            .width(Length::Fill),
        checkbox(state.auto)
            .label("Auto-refresh every minute")
            .on_toggle(Msg::Auto)
            .size(14)
            .spacing(6)
            .text_size(size::SMALL)
            .style(style::toggle),
        button(
            row![
                icons::view::<Msg>(Icon::RefreshCw, style::MUTED, 14.0),
                text(refresh_label).size(size::BODY),
            ]
            .spacing(6)
            .align_y(Vertical::Center),
        )
        .style(style::secondary)
        .padding(style::pad(6.0, 12.0))
        .on_press_maybe((state.icao.is_some() && !state.loading).then_some(Msg::Refresh)),
    ]
    .spacing(14)
    .align_y(Vertical::Center);

    let mut page = Column::new()
        .spacing(12)
        .push(head)
        .push(picker(state, &ctx));
    if let Some(e) = &state.input_error {
        page = page.push(text(e.as_str()).size(size::SMALL).color(style::RED));
    }

    let body: Element<'a, Msg> = match (&state.icao, &state.report) {
        (None, _) => centred(
            "Pick an airport from your OFP, or type an ICAO code, to get its live ATIS and weather.",
            style::MUTED,
        ),
        (Some(icao), None) if state.loading => centred(
            &format!("Getting the ATIS and weather for {icao}…"),
            style::CYAN,
        ),
        (Some(_), None) => centred("Nothing yet. Press Refresh to try again.", style::MUTED),
        (Some(_), Some(report)) => {
            scrollable(report_view(state, report, &ctx).padding(iced::Padding::ZERO.right(14)))
                .direction(style::gutter())
                .style(style::scroller)
                .height(Length::Fill)
                .into()
        }
    };
    page.push(body).height(Length::Fill).into()
}

fn picker<'a>(state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Msg> {
    let mut bar = Row::new()
        .spacing(8)
        .align_y(Vertical::Center)
        .push(
            text_input("ICAO, e.g. EGLL", &state.query)
                .on_input(Msg::Query)
                .on_submit(Msg::Submit)
                .padding(style::pad(8.0, 10.0))
                .size(size::LABEL)
                .width(Length::Fixed(170.0))
                .style(style::input),
        )
        .push(
            button(
                row![
                    icons::view::<Msg>(Icon::Search, Color::WHITE, 14.0),
                    text("Get ATIS").size(size::BODY),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
            )
            .style(style::primary)
            .padding(style::pad(7.0, 12.0))
            .on_press(Msg::Submit),
        )
        .push(Space::new().width(10));

    if ctx.picks.is_empty() {
        bar = bar.push(
            text("Load an OFP to get departure, arrival and alternate in one click.")
                .size(size::SMALL)
                .color(style::SUBTLE),
        );
    } else {
        bar = bar.push(text("Your flight").size(size::SMALL).color(style::SUBTLE));
        for (label, icao) in &ctx.picks {
            let selected = state.icao.as_deref() == Some(icao.as_str());
            let icon = match *label {
                "DEP" => Icon::PlaneTakeoff,
                "ARR" => Icon::PlaneLanding,
                _ => Icon::Plane,
            };
            let colour = if selected { Color::WHITE } else { style::MUTED };
            bar = bar.push(
                button(
                    row![
                        icons::view::<Msg>(icon, colour, 14.0),
                        text(*label).size(size::SMALL).color(colour),
                        text(icao.clone()).size(size::BODY),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .style(style::chip(selected))
                .padding(style::pad(6.0, 10.0))
                .on_press(Msg::Pick(icao.clone())),
            );
        }
    }
    bar.wrap().vertical_spacing(8).into()
}

fn report_view<'a>(state: &'a State, report: &'a Report, ctx: &Ctx<'a>) -> Column<'a, Msg> {
    let now = chrono::Utc::now();
    let airport = ctx.db.and_then(|db| db.airport_by_code(&report.icao));
    let name = airport.map(|a| a.name.as_str()).unwrap_or("");
    let checked = format!(
        "Checked {} · {}",
        report.fetched.format("%H%MZ"),
        atis::ago(report.fetched, now)
    );
    let title = row![
        text(report.icao.as_str())
            .size(size::HEADING)
            .color(style::CYAN),
        text(name)
            .size(size::VALUE)
            .color(style::TEXT)
            .width(Length::Fill),
        text(checked).size(size::SMALL).color(style::SUBTLE),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let card = report.metar().and_then(crate::ofp::decode);
    let wind = report.wind();
    let variable = report.metar().and_then(atis::variable_range);

    let ends: Vec<RunwayEnd> = match (ctx.db, airport) {
        (Some(db), Some(a)) => db.runways_at(a).map(<[_]>::to_vec).unwrap_or_default(),
        _ => Vec::new(),
    };
    let planned = planned_runway(ctx.briefing, &report.icao);

    let left = column![
        atis_panel(state, report, now),
        metar_panel(report, ctx.briefing, now),
        taf_panel(report, now),
    ]
    .spacing(12)
    .width(Length::FillPortion(3));
    let right = wind_panel(report, wind, variable, &ends, planned, ctx.db.is_some());

    let mut col = Column::new().spacing(12).push(title);
    if let Some(card) = &card {
        col = col.push(conditions(card, wind));
    }
    col.push(row![left, right].spacing(12).align_y(Vertical::Top))
}

// --- Conditions strip -------------------------------------------------------

fn chip<'a>(icon: Icon, label: String, colour: Color) -> Element<'a, Msg> {
    container(
        row![
            icons::view::<Msg>(icon, colour, 15.0),
            text(label)
                .size(size::BODY)
                .color(style::TEXT)
                .wrapping(Wrapping::None),
        ]
        .spacing(7)
        .align_y(Vertical::Center),
    )
    .style(style::badge(colour))
    .padding(style::pad(5.0, 10.0))
    .into()
}

/// Everything the METAR says, one glance: category, wind, gusts,
/// visibility, cloud, weather, temperature and pressure.
fn conditions<'a>(card: &WxCard, wind: Option<Wind>) -> Element<'a, Msg> {
    let mut strip = Row::new().spacing(8).align_y(Vertical::Center);

    if let Some(cat) = card.category {
        strip = strip.push(
            container(text(cat.label()).size(size::BODY).color(cat.colour()))
                .style(style::badge(cat.colour()))
                .padding(style::pad(5.0, 10.0)),
        );
    }

    if let Some(w) = wind {
        let strong = w.speed >= STRONG_KT;
        let label = match w.direction {
            _ if w.speed < 1.0 => "Calm".to_string(),
            Some(d) => format!("{d:03.0}° {:.0} kt", w.speed),
            None => format!("Variable {:.0} kt", w.speed),
        };
        let colour = if strong { style::AMBER } else { style::CYAN };
        strip = strip.push(chip(Icon::Wind, label, colour));
        if let Some(g) = w.gust {
            let spread = g - w.speed;
            let colour = if g >= 35.0 || spread >= 15.0 {
                style::RED
            } else {
                style::AMBER
            };
            strip = strip.push(chip(
                Icon::WindArrowDown,
                format!("Gusts {g:.0} kt (+{spread:.0})"),
                colour,
            ));
        }
    }

    if card.cavok {
        strip = strip.push(chip(Icon::Sun, "CAVOK".into(), style::GREEN));
    } else {
        if let Some(v) = &card.visibility {
            let low = visibility_m(v).is_some_and(|m| m < 5000.0);
            let colour = if low { style::AMBER } else { style::MUTED };
            strip = strip.push(chip(Icon::Eye, v.clone(), colour));
        }
        strip = strip.push(sky_chip(card));
    }

    for code in &card.weather_codes {
        let (icon, label, severe) = phenomenon(code);
        let colour = if severe { style::RED } else { style::AMBER };
        strip = strip.push(chip(icon, label, colour));
    }

    if let Some((t, d)) = card.temp_dewpoint {
        let (icon, colour) = if t <= 3 {
            (Icon::ThermometerSnowflake, style::CYAN)
        } else if t - d <= 2 {
            // Near saturation: mist or fog likely.
            (Icon::Droplets, style::AMBER)
        } else {
            (Icon::Thermometer, style::MUTED)
        };
        strip = strip.push(chip(icon, format!("{t}° / {d}°"), colour));
    }

    if let Some(q) = &card.altimeter {
        strip = strip.push(chip(Icon::Gauge, qnh_label(q), style::MUTED));
    }

    strip.wrap().vertical_spacing(8).into()
}

fn sky_chip<'a>(card: &WxCard) -> Element<'a, Msg> {
    let ceiling = card
        .sky
        .iter()
        .find(|l| l.cover == "BKN" || l.cover == "OVC");
    let shown = ceiling.or(card.sky.first());
    let Some(layer) = shown else {
        return chip(Icon::Sun, "No cloud".into(), style::GREEN);
    };
    let icon = match layer.cover.as_str() {
        "FEW" | "SCT" => Icon::CloudSun,
        "BKN" => Icon::Cloud,
        _ => Icon::Cloudy,
    };
    let height = layer
        .height_ft
        .map(|h| format!(" {} ft", thousands(h)))
        .unwrap_or_default();
    let colour = match (ceiling, layer.height_ft) {
        (Some(_), Some(h)) if h < 500 => style::RED,
        (Some(_), Some(h)) if h < 1500 => style::AMBER,
        _ => style::MUTED,
    };
    let what = if ceiling.is_some() { "Ceiling " } else { "" };
    chip(icon, format!("{what}{}{height}", layer.cover), colour)
}

/// The decoder's "Q0999 hPa" as "QNH 999 hPa"; inches pass through.
fn qnh_label(raw: &str) -> String {
    match raw
        .strip_prefix('Q')
        .and_then(|r| r.strip_suffix(" hPa"))
        .and_then(|n| n.parse::<u32>().ok())
    {
        Some(hpa) => format!("QNH {hpa} hPa"),
        None => raw.to_string(),
    }
}

fn thousands(n: u32) -> String {
    if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}

fn visibility_m(v: &str) -> Option<f64> {
    if v.starts_with("10km") {
        Some(10_000.0)
    } else if let Some(sm) = v.strip_suffix("SM") {
        sm.parse::<f64>().ok().map(|s| s * 1609.34)
    } else {
        v.strip_suffix('m').and_then(|m| m.parse().ok())
    }
}

/// A METAR weather group in words, with an icon and whether it is a real
/// hazard (thunder, hail, freezing, heavy, squalls, funnel cloud).
pub fn phenomenon(code: &str) -> (Icon, String, bool) {
    let mut rest = code;
    let mut words: Vec<&str> = Vec::new();
    let mut severe = false;
    if let Some(r) = rest.strip_prefix('+') {
        words.push("Heavy");
        severe = true;
        rest = r;
    } else if let Some(r) = rest.strip_prefix('-') {
        words.push("Light");
        rest = r;
    }
    let nearby = rest.starts_with("VC");
    if nearby {
        rest = &rest[2..];
    }
    let mut icon = Icon::Cloud;
    let mut freezing = false;
    let mut showers = false;
    let mut thunder = false;
    let mut nouns: Vec<&str> = Vec::new();
    for pair in rest.as_bytes().chunks(2) {
        let Ok(part) = std::str::from_utf8(pair) else {
            continue;
        };
        match part {
            "TS" => {
                thunder = true;
                severe = true;
                icon = Icon::CloudLightning;
            }
            "SH" => showers = true,
            "FZ" => {
                freezing = true;
                severe = true;
                icon = Icon::ThermometerSnowflake;
            }
            "MI" => words.push("Shallow"),
            "BC" => words.push("Patches of"),
            "PR" => words.push("Partial"),
            "DR" => words.push("Drifting"),
            "BL" => words.push("Blowing"),
            "RA" => {
                nouns.push("rain");
                if !thunder && !freezing {
                    icon = Icon::CloudRain;
                }
            }
            "DZ" => {
                nouns.push("drizzle");
                if !thunder && !freezing {
                    icon = Icon::CloudDrizzle;
                }
            }
            "SN" | "SG" => {
                nouns.push("snow");
                if !thunder {
                    icon = Icon::CloudSnow;
                }
            }
            "PL" | "IC" => {
                nouns.push("ice pellets");
                icon = Icon::Snowflake;
            }
            "GR" | "GS" => {
                nouns.push("hail");
                severe = true;
                icon = Icon::CloudHail;
            }
            "FG" => {
                nouns.push("fog");
                icon = Icon::CloudFog;
            }
            "BR" => {
                nouns.push("mist");
                icon = Icon::CloudFog;
            }
            "HZ" | "FU" | "DU" | "SA" | "VA" => {
                nouns.push(match part {
                    "HZ" => "haze",
                    "FU" => "smoke",
                    "DU" => "dust",
                    "SA" => "sand",
                    _ => "volcanic ash",
                });
                if part == "VA" {
                    severe = true;
                }
                icon = Icon::Haze;
            }
            "SQ" => {
                nouns.push("squalls");
                severe = true;
                icon = Icon::Wind;
            }
            "FC" => {
                nouns.push("funnel cloud");
                severe = true;
                icon = Icon::Tornado;
            }
            "SS" | "DS" => {
                nouns.push(if part == "SS" {
                    "sandstorm"
                } else {
                    "duststorm"
                });
                severe = true;
                icon = Icon::Tornado;
            }
            _ => {}
        }
    }
    if freezing {
        words.push("Freezing");
    }
    let mut label = words.join(" ");
    let noun = nouns.join(" and ");
    let push = |label: &mut String, s: &str| {
        if !label.is_empty() {
            label.push(' ');
        }
        label.push_str(s);
    };
    if thunder {
        push(
            &mut label,
            if noun.is_empty() {
                "thunderstorm".into()
            } else {
                format!("thunderstorm with {noun}")
            }
            .as_str(),
        );
    } else if showers {
        push(
            &mut label,
            if noun.is_empty() {
                "showers".into()
            } else {
                format!("{noun} showers")
            }
            .as_str(),
        );
    } else {
        push(&mut label, &noun);
    }
    if nearby {
        push(&mut label, "nearby");
    }
    let label = style::sentence_case(label.trim());
    (
        icon,
        if label.is_empty() { code.into() } else { label },
        severe,
    )
}

// --- ATIS, METAR, TAF -------------------------------------------------------

fn panel<'a>(
    icon: Icon,
    title: &str,
    meta: Option<(String, Color)>,
    body: impl Into<Element<'a, Msg>>,
) -> Element<'a, Msg> {
    let mut head = row![
        icons::view::<Msg>(icon, style::MUTED, 16.0),
        text(title.to_string())
            .size(size::VALUE)
            .color(style::TEXT)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if let Some((meta, colour)) = meta {
        head = head.push(text(meta).size(size::SMALL).color(colour));
    }
    container(column![head, body.into()].spacing(12))
        .style(style::panel)
        .padding(16)
        .width(Length::Fill)
        .into()
}

fn note<'a>(message: impl Into<String>, colour: Color) -> Element<'a, Msg> {
    text(message.into())
        .size(size::SMALL)
        .line_height(LineHeight::Relative(1.4))
        .color(colour)
        .into()
}

fn badge<'a>(label: String, colour: Color) -> Element<'a, Msg> {
    container(
        text(label)
            .size(size::SMALL)
            .color(colour)
            .wrapping(Wrapping::None),
    )
    .style(style::badge(colour))
    .padding(style::pad(2.0, 6.0))
    .into()
}

fn atis_panel<'a>(
    state: &'a State,
    report: &'a Report,
    now: chrono::DateTime<chrono::Utc>,
) -> Element<'a, Msg> {
    let body: Element<'a, Msg> = match &report.atis {
        Err(e) => note(format!("VATSIM unavailable: {e}"), style::AMBER),
        Ok(list) if list.is_empty() => note(
            format!(
                "No VATSIM ATIS online at {}. The METAR below is the latest official weather.",
                report.icao
            ),
            style::SUBTLE,
        ),
        Ok(list) => {
            let mut col = Column::new().spacing(16);
            for a in list {
                let change = state.changes.iter().find(|c| c.callsign == a.callsign);
                col = col.push(atis_entry(a, change, now));
            }
            col.into()
        }
    };
    panel(
        Icon::Radio,
        "ATIS",
        Some(("VATSIM".into(), style::SUBTLE)),
        body,
    )
}

fn atis_entry<'a>(
    a: &'a Atis,
    change: Option<&Change>,
    now: chrono::DateTime<chrono::Utc>,
) -> Element<'a, Msg> {
    let letter = a.code.clone().unwrap_or_else(|| "–".into());
    let accent = if change.is_some() {
        style::AMBER
    } else {
        style::GREEN
    };
    let tile = container(
        text(letter)
            .size(size::DISPLAY)
            .line_height(LineHeight::Relative(1.1))
            .color(accent)
            .align_x(Horizontal::Center),
    )
    .style(style::badge(accent))
    .padding(style::pad(6.0, 14.0));

    let mut line = row![text(a.callsign.as_str())
        .size(size::LABEL)
        .color(style::TEXT)]
    .spacing(10)
    .align_y(Vertical::Center);
    if let Some(f) = &a.frequency {
        line = line.push(
            text(format!("{f} MHz"))
                .size(size::BODY)
                .font(style::NUMERIC)
                .color(style::CYAN),
        );
    }
    if let Some(c) = change {
        let label = match &c.from {
            Some(old) => format!("NEW · was {old}"),
            None => "JUST ONLINE".into(),
        };
        line = line.push(badge(label, style::AMBER));
    }
    let updated = match a.updated {
        Some(t) => format!("Updated {} · {}", t.format("%H%MZ"), atis::ago(t, now)),
        None => String::new(),
    };
    let mut info = column![line, note(updated, style::SUBTLE)].spacing(4);

    let mut rwys = Row::new().spacing(6).align_y(Vertical::Center);
    let mut any = false;
    for (label, list, icon) in [
        ("DEP", &a.dep, Icon::PlaneTakeoff),
        ("ARR", &a.arr, Icon::PlaneLanding),
    ] {
        if list.is_empty() {
            continue;
        }
        any = true;
        rwys = rwys
            .push(icons::view::<Msg>(icon, style::MUTED, 14.0))
            .push(text(label).size(size::SMALL).color(style::SUBTLE));
        for r in list {
            rwys = rwys.push(badge(r.clone(), style::GREEN));
        }
        rwys = rwys.push(Space::new().width(8));
    }
    if any {
        info = info.push(rwys);
    }

    let mut col = column![row![tile, info].spacing(14).align_y(Vertical::Center)].spacing(10);
    if !a.text.trim().is_empty() {
        // About 75 characters a line, however wide the window.
        col = col.push(
            container(
                text(a.text.as_str())
                    .size(size::BODY)
                    .line_height(LineHeight::Relative(1.55))
                    .color(style::TEXT),
            )
            .max_width(MEASURE),
        );
    }
    col.into()
}

/// The OFP's METAR for this airport, if the OFP is for it.
fn ofp_metar<'a>(b: Option<&'a Briefing>, icao: &str) -> Option<&'a str> {
    let b = b?;
    let raw = if b.dep.eq_ignore_ascii_case(icao) {
        &b.metar_dep
    } else if b.arr.eq_ignore_ascii_case(icao) {
        &b.metar_arr
    } else if b.altn.eq_ignore_ascii_case(icao) {
        &b.metar_altn
    } else {
        return None;
    };
    raw.contains(icao).then_some(raw.as_str())
}

fn planned_runway(b: Option<&Briefing>, icao: &str) -> Option<String> {
    let b = b?;
    let rwy = if b.dep.eq_ignore_ascii_case(icao) {
        &b.dep_rwy
    } else if b.arr.eq_ignore_ascii_case(icao) {
        &b.arr_rwy
    } else {
        return None;
    };
    let rwy = rwy.trim();
    (!rwy.is_empty() && rwy != "—").then(|| planner::normalise_runway(rwy))
}

fn metar_panel<'a>(
    report: &'a Report,
    briefing: Option<&'a Briefing>,
    now: chrono::DateTime<chrono::Utc>,
) -> Element<'a, Msg> {
    let (meta, body): (Option<(String, Color)>, Element<'a, Msg>) = match &report.metar {
        Err(e) => (None, note(e.clone(), style::RED)),
        Ok(None) => (None, note("No METAR from this airport.", style::SUBTLE)),
        Ok(Some(m)) => {
            let meta = atis::report_time(m, now).map(|t| {
                let old = (now - t).num_minutes() > atis::METAR_STALE_MIN;
                (
                    format!(
                        "Observed {} · {}{}",
                        t.format("%H%MZ"),
                        atis::ago(t, now),
                        if old { " · overdue" } else { "" }
                    ),
                    if old { style::AMBER } else { style::SUBTLE },
                )
            });
            let mut col = Column::new().spacing(10).push(
                text(m.as_str())
                    .size(size::BODY)
                    .font(style::NUMERIC)
                    .line_height(LineHeight::Relative(1.5))
                    .color(style::TEXT),
            );
            match ofp_metar(briefing, &report.icao) {
                Some(filed) if !atis::same_metar(filed, m) => {
                    col = col.push(
                        row![
                            icons::view::<Msg>(Icon::TriangleAlert, style::AMBER, 14.0),
                            note(
                                "The weather has changed since your OFP was made.",
                                style::AMBER
                            ),
                        ]
                        .spacing(6)
                        .align_y(Vertical::Center),
                    );
                    col = col.push(
                        text(format!("OFP: {filed}"))
                            .size(size::SMALL)
                            .font(style::NUMERIC)
                            .line_height(LineHeight::Relative(1.4))
                            .color(style::SUBTLE),
                    );
                }
                Some(_) => {
                    col = col.push(note(
                        "Same report as in your OFP. No newer observation yet.",
                        style::SUBTLE,
                    ));
                }
                None => {}
            }
            (meta, col.into())
        }
    };
    panel(Icon::CloudSun, "METAR", meta, body)
}

fn taf_panel<'a>(report: &'a Report, now: chrono::DateTime<chrono::Utc>) -> Element<'a, Msg> {
    let (meta, body): (Option<(String, Color)>, Element<'a, Msg>) = match &report.taf {
        Err(e) => (None, note(e.clone(), style::RED)),
        Ok(None) => (None, note("No TAF for this airport.", style::SUBTLE)),
        Ok(Some(t)) => {
            let meta = atis::report_time(t, now).map(|at| {
                (
                    format!("Issued {} · {}", at.format("%H%MZ"), atis::ago(at, now)),
                    style::SUBTLE,
                )
            });
            let mut col = Column::new().spacing(4);
            for (i, line) in t.lines().enumerate() {
                let line = text(line.to_string())
                    .size(size::BODY)
                    .font(style::NUMERIC)
                    .line_height(LineHeight::Relative(1.5))
                    .color(if i == 0 { style::TEXT } else { style::MUTED });
                col = col.push(if i == 0 {
                    Element::from(line)
                } else {
                    container(line).padding(iced::Padding::ZERO.left(16)).into()
                });
            }
            (meta, col.into())
        }
    };
    panel(Icon::Clock, "TAF", meta, body)
}

// --- Wind -------------------------------------------------------------------

fn wind_summary(wind: Option<Wind>, variable: Option<(f64, f64)>) -> String {
    let Some(w) = wind else {
        return "No wind group in the METAR.".into();
    };
    let mut out = match w.direction {
        _ if w.speed < 1.0 => "Calm".to_string(),
        _ if w.speed < atis::CALM_KT => match w.direction {
            Some(d) => format!("Light, {d:03.0}° at {:.0} kt", w.speed),
            None => format!("Light and variable, {:.0} kt", w.speed),
        },
        Some(d) => format!("From {d:03.0}° at {:.0} kt", w.speed),
        None => format!("Variable at {:.0} kt", w.speed),
    };
    if let Some(g) = w.gust {
        out.push_str(&format!(", gusting {g:.0}"));
    }
    if let Some((a, b)) = variable {
        out.push_str(&format!(" · varying {a:03.0}°–{b:03.0}°"));
    }
    out
}

fn wind_panel<'a>(
    report: &'a Report,
    wind: Option<Wind>,
    variable: Option<(f64, f64)>,
    ends: &[RunwayEnd],
    planned: Option<String>,
    have_db: bool,
) -> Element<'a, Msg> {
    let atis_rwys = report.atis_runways();
    let hard_only = ends.iter().any(|e| e.hard);
    let mut shown: Vec<&RunwayEnd> = ends.iter().filter(|e| e.hard || !hard_only).collect();
    shown.dedup_by(|a, b| a.ident == b.ident);

    let sock = Sock {
        wind,
        variable,
        runways: shown
            .iter()
            .map(|e| {
                (
                    e.ident.clone(),
                    e.heading,
                    planner::atis_names(&atis_rwys, ends, &e.ident),
                )
            })
            .collect(),
    };

    let gusty = wind.and_then(|w| w.gust).is_some();
    let mut col = column![
        Canvas::new(sock).width(Length::Fill).height(270),
        row![
            icons::view::<Msg>(
                if gusty { Icon::WindArrowDown } else { Icon::Wind },
                if gusty { style::AMBER } else { style::CYAN },
                16.0
            ),
            text(wind_summary(wind, variable))
                .size(size::LABEL)
                .color(style::TEXT),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        note(
            "True north. The arrow shows where the wind comes from; the sock streams downwind, one band per 3 kt, fully out at 15 kt. Dashed: the sock in the gusts.",
            style::SUBTLE,
        ),
    ]
    .spacing(10);

    let steady = wind.and_then(|w| Some((w.direction?, w.speed, w.gust)));
    if shown.is_empty() {
        if !have_db {
            col = col.push(note(
                "Download the airport codes in Code lookup to see the runways here.",
                style::SUBTLE,
            ));
        }
    } else if let Some((dir, speed, gust)) = steady.filter(|s| s.1 >= 1.0) {
        let mut rows: Vec<(&RunwayEnd, f64, f64, bool)> = shown
            .iter()
            .map(|e| {
                let (h, x) = atis::components(dir, speed, e.heading);
                (*e, h, x, planner::atis_names(&atis_rwys, ends, &e.ident))
            })
            .collect();
        rows.sort_by(|a, b| b.3.cmp(&a.3).then(b.1.total_cmp(&a.1)));
        let mut table = Column::new()
            .spacing(6)
            .push(text("Runway winds").size(size::BODY).color(style::TEXT));
        for (e, h, x, active) in rows {
            table = table.push(runway_row(
                e,
                h,
                x,
                gust.map(|g| g / speed),
                active,
                planned.as_deref(),
            ));
        }
        col = col.push(table);
    } else {
        col = col.push(note(
            "Calm or variable: no steady crosswind to work out.",
            style::SUBTLE,
        ));
    }

    container(col)
        .style(style::panel)
        .padding(16)
        .width(Length::Fixed(340.0))
        .into()
}

fn runway_row<'a>(
    e: &RunwayEnd,
    head: f64,
    cross: f64,
    gust_factor: Option<f64>,
    active: bool,
    planned: Option<&str>,
) -> Element<'a, Msg> {
    let (along, along_colour) = if head < -0.5 {
        (format!("Tail {:.0}", -head), style::RED)
    } else {
        (format!("Head {:.0}", head.max(0.0)), style::TEXT)
    };
    let side = if cross.abs() < 0.5 {
        String::new()
    } else if cross > 0.0 {
        " R".into()
    } else {
        " L".into()
    };
    let mut across = format!("X {:.0}{side}", cross.abs());
    if let Some(f) = gust_factor {
        across.push_str(&format!(" (G {:.0})", (cross * f).abs()));
    }
    let cross_colour = match (cross * gust_factor.unwrap_or(1.0)).abs() {
        c if c >= 25.0 => style::RED,
        c if c >= 15.0 => style::AMBER,
        _ => style::MUTED,
    };

    let mut r = row![
        text(e.ident.clone())
            .size(size::BODY)
            .font(style::NUMERIC)
            .color(if active { style::GREEN } else { style::TEXT })
            .width(Length::Fixed(44.0)),
        text(along)
            .size(size::BODY)
            .font(style::NUMERIC)
            .color(along_colour)
            .width(Length::Fixed(64.0)),
        text(across)
            .size(size::BODY)
            .font(style::NUMERIC)
            .color(cross_colour)
            .width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Vertical::Center);
    if active {
        r = r.push(badge("ATIS".into(), style::GREEN));
    }
    if planned == Some(planner::normalise_runway(&e.ident).as_str()) {
        r = r.push(badge("OFP".into(), style::CYAN));
    }
    r.into()
}

fn centred<'a>(message: &str, colour: Color) -> Element<'a, Msg> {
    container(text(message.to_string()).size(size::BODY).color(colour))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .into()
}

// --- Windsock ---------------------------------------------------------------

/// A compass rose (true north up) with the runways, a "wind from" arrow on
/// the ring, and a windsock at the centre streaming downwind.
struct Sock {
    wind: Option<Wind>,
    variable: Option<(f64, f64)>,
    /// Ident, true heading, named in the ATIS.
    runways: Vec<(String, f64, bool)>,
}

impl<Message> canvas::Program<Message> for Sock {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let c = frame.center();
        let r = (bounds.width.min(bounds.height) / 2.0 - 22.0).max(40.0);
        // Screen point `dist` from the centre along a true bearing.
        let at = |bearing: f64, dist: f32| -> Point {
            let (s, cs) = (bearing.to_radians() as f32).sin_cos();
            Point::new(c.x + dist * s, c.y - dist * cs)
        };
        let shift = |p: Point, bearing: f64, dist: f32| -> Point {
            let (s, cs) = (bearing.to_radians() as f32).sin_cos();
            Point::new(p.x + dist * s, p.y - dist * cs)
        };
        let line = |w: f32, col: Color| Stroke::default().with_width(w).with_color(col);
        let label =
            |frame: &mut Frame, content: String, position: Point, size: f32, color: Color| {
                frame.fill_text(Text {
                    content,
                    position,
                    size: size.into(),
                    color,
                    font: style::UI,
                    align_x: Horizontal::Center.into(),
                    align_y: Vertical::Center,
                    ..Text::default()
                });
            };

        // Rose.
        frame.fill(&Path::circle(c, r), style::SUNKEN);
        frame.stroke(&Path::circle(c, r), line(1.0, style::HAIRLINE));
        for deg in (0..360).step_by(10) {
            let (len, col) = match deg {
                d if d % 90 == 0 => (11.0, style::MUTED),
                d if d % 30 == 0 => (7.0, style::FAINT),
                _ => (3.5, style::FAINT),
            };
            let d = f64::from(deg);
            frame.stroke(&Path::line(at(d, r), at(d, r - len)), line(1.0, col));
        }
        for (deg, name) in [(0.0, "N"), (90.0, "E"), (180.0, "S"), (270.0, "W")] {
            let col = if name == "N" {
                style::TEXT
            } else {
                style::MUTED
            };
            label(&mut frame, name.into(), at(deg, r + 12.0), 12.0, col);
        }
        for deg in [30.0, 60.0, 120.0, 150.0, 210.0, 240.0, 300.0, 330.0] {
            label(
                &mut frame,
                format!("{:02.0}", deg / 10.0),
                at(deg, r - 18.0),
                size::CAPTION as f32,
                style::FAINT,
            );
        }

        // Runways: a strip per end, labelled at its threshold (the end you
        // land from, opposite its heading). Parallels sit left/right.
        let strip = r * 0.5;
        let side = |ident: &str, heading: f64| match ident.chars().last() {
            Some('L') => Some(heading - 90.0),
            Some('R') => Some(heading + 90.0),
            _ => None,
        };
        let mut ordered: Vec<&(String, f64, bool)> = self.runways.iter().collect();
        ordered.sort_by_key(|(_, _, active)| *active);
        for (ident, heading, active) in &ordered {
            let off = |p: Point| match side(ident, *heading) {
                Some(b) => shift(p, b, 9.0),
                None => p,
            };
            let col = if *active {
                Color {
                    a: 0.7,
                    ..style::GREEN
                }
            } else {
                RUNWAY
            };
            frame.stroke(
                &Path::line(off(at(*heading, strip)), off(at(heading + 180.0, strip))),
                line(7.0, col),
            );
        }
        // Labels, ATIS runways first so they get the spot by their strip.
        // Close headings (07/08, 16R/17R) would stack: nudge out or aside
        // until clear.
        let mut placed: Vec<Point> = Vec::new();
        for (ident, heading, active) in ordered.iter().rev() {
            let threshold = heading + 180.0;
            // `out` along the threshold's bearing, `across` at right angles.
            let spot = |(out, across): (f32, f32)| {
                let p = shift(at(threshold, strip + out), threshold + 90.0, across);
                match side(ident, *heading) {
                    Some(b) => shift(p, b, 12.0),
                    None => p,
                }
            };
            let clear = |p: &Point| {
                placed
                    .iter()
                    .all(|q| (p.x - q.x).abs() >= 24.0 || (p.y - q.y).abs() >= 13.0)
            };
            // A label is about 24 x 13 px: stepping 15 clears it vertically,
            // 26 horizontally, whichever way the runway runs.
            let at_spot = [
                (12.0, 0.0),
                (12.0, 15.0),
                (12.0, -15.0),
                (27.0, 0.0),
                (12.0, 26.0),
                (12.0, -26.0),
                (27.0, 15.0),
                (27.0, -15.0),
                (27.0, 26.0),
                (27.0, -26.0),
                (12.0, 39.0),
                (12.0, -39.0),
                (40.0, 0.0),
            ]
            .into_iter()
            .map(spot)
            .find(clear)
            .unwrap_or_else(|| spot((12.0, 0.0)));
            placed.push(at_spot);
            label(
                &mut frame,
                ident.clone(),
                at_spot,
                size::CAPTION as f32,
                if *active { style::GREEN } else { style::SUBTLE },
            );
        }

        // Variable sector on the ring.
        if let Some((from, to)) = self.variable {
            let to = if to < from { to + 360.0 } else { to };
            let arc = Path::new(|b| {
                let mut d = from;
                b.move_to(at(d, r - 4.0));
                while d < to {
                    d = (d + 2.0).min(to);
                    b.line_to(at(d, r - 4.0));
                }
            });
            frame.stroke(
                &arc,
                line(
                    4.0,
                    Color {
                        a: 0.75,
                        ..style::AMBER
                    },
                )
                .with_line_cap(canvas::LineCap::Round),
            );
        }

        let sock_len = r * 0.55;
        match self.wind {
            Some(w) if w.speed >= atis::CALM_KT => match w.direction {
                Some(dir) => {
                    // "From" arrow on the ring, pointing in.
                    let tip = at(dir, r - 16.0);
                    let base = at(dir, r + 2.0);
                    let arrow = Path::new(|b| {
                        b.move_to(tip);
                        b.line_to(shift(base, dir + 90.0, 7.0));
                        b.line_to(shift(base, dir - 90.0, 7.0));
                        b.close();
                    });
                    frame.fill(&arrow, style::CYAN);

                    let down = atis::downwind(dir);
                    let half = |t: f32| 10.0 - 5.0 * t;
                    let edge =
                        |t: f32, s: f32| shift(at(down, sock_len * t), down + 90.0, s * half(t));
                    let outline = |upto: f32| {
                        Path::new(|b| {
                            b.move_to(edge(0.0, -1.0));
                            b.line_to(edge(upto, -1.0));
                            b.line_to(edge(upto, 1.0));
                            b.line_to(edge(0.0, 1.0));
                            b.close();
                        })
                    };

                    let ext = atis::inflation(w.speed) as f32;
                    if let Some(g) = w.gust {
                        let gext = atis::inflation(g) as f32;
                        if gext > ext {
                            frame.stroke(
                                &outline(gext),
                                Stroke {
                                    line_dash: LineDash {
                                        segments: &[4.0, 3.0],
                                        offset: 0,
                                    },
                                    ..line(
                                        1.5,
                                        Color {
                                            a: 0.8,
                                            ..SOCK_ORANGE
                                        },
                                    )
                                },
                            );
                        }
                    }
                    let bands = atis::BANDS as f32;
                    for i in 0..atis::BANDS {
                        let t0 = i as f32 / bands;
                        if t0 >= ext {
                            break;
                        }
                        let t1 = ((i + 1) as f32 / bands).min(ext);
                        let band = Path::new(|b| {
                            b.move_to(edge(t0, -1.0));
                            b.line_to(edge(t1, -1.0));
                            b.line_to(edge(t1, 1.0));
                            b.line_to(edge(t0, 1.0));
                            b.close();
                        });
                        let col = if i % 2 == 0 { SOCK_ORANGE } else { SOCK_WHITE };
                        frame.fill(&band, col);
                    }
                    frame.stroke(
                        &outline(ext),
                        line(1.0, Color::from_rgba(0.0, 0.0, 0.0, 0.45)),
                    );
                }
                None => {
                    // Variable: the sock could be anywhere on this circle.
                    let reach = sock_len * atis::inflation(w.speed) as f32;
                    frame.stroke(
                        &Path::circle(c, reach),
                        Stroke {
                            line_dash: LineDash {
                                segments: &[5.0, 4.0],
                                offset: 0,
                            },
                            ..line(2.0, SOCK_ORANGE)
                        },
                    );
                    label(
                        &mut frame,
                        "VRB".into(),
                        Point::new(c.x, c.y + 22.0),
                        size::CAPTION as f32,
                        SOCK_ORANGE,
                    );
                }
            },
            Some(_) => {
                // Limp: hanging straight down the mast, seen from above.
                frame.fill(&Path::circle(c, 8.0), SOCK_ORANGE);
                frame.fill(&Path::circle(c, 4.5), SOCK_WHITE);
                label(
                    &mut frame,
                    "CALM".into(),
                    Point::new(c.x, c.y + 22.0),
                    size::CAPTION as f32,
                    style::MUTED,
                );
            }
            None => {
                label(
                    &mut frame,
                    "NO WIND".into(),
                    Point::new(c.x, c.y + 22.0),
                    size::CAPTION as f32,
                    style::FAINT,
                );
            }
        }

        // Mast.
        frame.fill(&Path::circle(c, 3.0), style::TEXT);

        frame.fill_text(Text {
            content: "TRUE".into(),
            position: Point::new(4.0, 4.0),
            size: (size::CAPTION as f32).into(),
            color: style::FAINT,
            font: style::UI,
            ..Text::default()
        });

        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::phenomenon;

    #[test]
    fn weather_groups_in_words() {
        assert_eq!(phenomenon("-RA").1, "Light rain");
        assert_eq!(phenomenon("+TSRA").1, "Heavy thunderstorm with rain");
        assert!(phenomenon("+TSRA").2);
        assert_eq!(phenomenon("SHRA").1, "Rain showers");
        assert_eq!(phenomenon("FZFG").1, "Freezing fog");
        assert!(phenomenon("FZFG").2);
        assert_eq!(phenomenon("BR").1, "Mist");
        assert!(!phenomenon("BR").2);
        assert_eq!(phenomenon("VCSH").1, "Showers nearby");
        assert_eq!(phenomenon("-RADZ").1, "Light rain and drizzle");
    }

    #[test]
    fn qnh_reads_plainly() {
        assert_eq!(super::qnh_label("Q0999 hPa"), "QNH 999 hPa");
        assert_eq!(super::qnh_label("Q1022 hPa"), "QNH 1022 hPa");
        assert_eq!(super::qnh_label("30.19 inHg"), "30.19 inHg");
    }
}
