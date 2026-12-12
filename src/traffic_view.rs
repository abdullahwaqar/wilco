//! The info panel beside the map: what you clicked on in the VATSIM layer.
//! A pilot shows its flight, phase and progress; an airport its controllers,
//! ATIS and the traffic leaving and arriving; a sector who is working it;
//! "centre" every area position.
//!
//! Type follows the rest of the app: Fira Sans throughout, labels at SMALL
//! beside LABEL values like the Code lookup cards, sentence-case section
//! titles like the New flight panels, and the route set like the OFP
//! briefing's. Fira's figures are proportional, so the monospace `NUMERIC`
//! face is kept for the one right-aligned number column (distance out).

use chrono::{DateTime, Utc};
use iced::alignment::{Horizontal, Vertical};
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{
    button, column, container, progress_bar, row, scrollable, text, Column, Row, Space,
};
use iced::{Color, Element, Font, Length};

use crate::app::Message;
use crate::live_map::Msg;
use crate::style::{self, size};
use crate::traffic::{self, Area, Layer, Selection, StaffedAirport, Status};
use crate::vatsim::{self, Controller, Pilot};

const WIDTH: f32 = 340.0;
/// Width of the label column in value rows, as in Code lookup.
const LABEL_WIDTH: f32 = 96.0;
/// Longest departure and arrival lists before "and N more".
const LIST_MAX: usize = 25;

/// Headings: tight, they are one line.
const TITLE_LEADING: f32 = 1.25;
/// Anything that can wrap to several lines.
const PROSE_LEADING: f32 = 1.45;

pub fn panel(layer: &Layer) -> Option<Element<'_, Message>> {
    let body = match layer.selection.as_ref()? {
        Selection::Pilot(callsign) => match layer.pilot(callsign) {
            Some(p) => pilot(layer, p),
            None => gone(callsign),
        },
        Selection::Airport(code) => match layer.staffed(code) {
            Some(a) => airport(layer, a),
            None => gone(code),
        },
        Selection::Area(key) => match layer.area(key) {
            Some(a) => area(a),
            None => gone(key),
        },
        Selection::Centres => centres(layer),
    };
    Some(
        container(
            scrollable(container(body).padding(iced::Padding::ZERO.right(10)))
                .direction(style::gutter())
                .style(style::scroller)
                .height(Length::Fill),
        )
        .style(style::panel)
        .padding(14)
        .width(Length::Fixed(WIDTH))
        .height(Length::Fill)
        .into(),
    )
}

fn pilot<'a>(layer: &'a Layer, p: &'a Pilot) -> Element<'a, Message> {
    let status = layer.status(&p.callsign);

    let mut head = row![title(&p.callsign)]
        .spacing(10)
        .align_y(Vertical::Center);
    if let Some(s) = status {
        head = head.push(badge(
            s.phase.label(),
            traffic::group_colour(s.phase.group()),
        ));
    }
    let mut out = Column::new().spacing(18).push(match who(&p.name, p.cid) {
        Some(who) => header_with(head, who),
        None => header(head),
    });

    // The flight: where from and to, how far along.
    let mut flight = Column::new().spacing(8);
    if !p.departure.is_empty() {
        flight = flight.push(airport_line("From", &p.departure, layer));
    }
    if !p.arrival.is_empty() {
        flight = flight.push(airport_line("To", &p.arrival, layer));
    }
    if let Some(progress) = status.and_then(|s| progress(p, s)) {
        flight = flight.push(progress);
    }
    if !p.aircraft.is_empty() {
        flight = flight.push(value_line("Aircraft", p.aircraft.clone()));
    }
    match p.rules.as_str() {
        "I" => flight = flight.push(value_line("Rules", "IFR".into())),
        "V" => flight = flight.push(value_line("Rules", "VFR".into())),
        _ => {}
    }
    if !p.alternate.is_empty() {
        flight = flight.push(airport_line("Alternate", &p.alternate, layer));
    }
    if p.departure.is_empty() && p.arrival.is_empty() {
        flight = flight.push(note("No flight plan filed."));
    }
    out = out.push(section("Flight", flight));

    // Where it is now. These change while you watch.
    let mut now = Column::new().spacing(8);
    now = now.push(live_line(
        "Altitude",
        vatsim::altitude(p.altitude_ft),
        filed_cruise(&p.cruise).map(|f| format!("filed {f}")),
    ));
    if let Some(vs) = status.and_then(|s| s.vertical_fpm) {
        now = now.push(live_line("Vertical", vertical(vs), None));
    }
    now = now.push(live_line(
        "Ground speed",
        format!("{} kt", p.ground_speed),
        None,
    ));
    now = now.push(live_line(
        "Heading",
        format!("{:03.0}°", p.heading.rem_euclid(360.0)),
        None,
    ));
    if !p.squawk.is_empty() {
        now = now.push(live_line("Squawk", p.squawk.clone(), None));
    }
    if let Some(on) = online_for(p.logon) {
        now = now.push(value_line("Online", on));
    }
    out = out.push(section("Now", now));

    if !p.route.is_empty() {
        // As the OFP briefing sets its planned route.
        out = out.push(section(
            "Route",
            text(&p.route)
                .size(size::LABEL)
                .line_height(LineHeight::Relative(PROSE_LEADING))
                .color(style::TEXT),
        ));
    }
    out.push(zoom_button()).into()
}

/// Distance flown and to go along the great circle, and time left at the
/// current ground speed.
fn progress<'a>(p: &Pilot, s: Status) -> Option<Element<'a, Message>> {
    let (from, to) = (s.to_departure_nm?, s.to_arrival_nm?);
    let total = from + to;
    if total < 1.0 {
        return None;
    }
    let mut line = format!(
        "{} NM flown · {} NM to go",
        grouped(from.round() as i64),
        grouped(to.round() as i64)
    );
    if p.ground_speed >= 60 && to > 1.0 {
        let minutes = (to / p.ground_speed as f64 * 60.0).round() as i64;
        line.push_str(&format!(" · {} left", duration(minutes)));
    }
    Some(
        column![
            progress_bar(0.0..=1.0, (from / total) as f32)
                .girth(Length::Fixed(5.0))
                .style(style::bar),
            text(line)
                .size(size::SMALL)
                .line_height(LineHeight::Relative(PROSE_LEADING))
                .color(style::SUBTLE),
        ]
        .spacing(6)
        .into(),
    )
}

fn airport<'a>(layer: &'a Layer, a: &'a StaffedAirport) -> Element<'a, Message> {
    let head = row![title(&a.code), badge(&a.letters, traffic::ATC_COLOUR)]
        .spacing(10)
        .align_y(Vertical::Center);
    let mut out = Column::new()
        .spacing(18)
        .push(header_with(head, a.name.clone()));

    let mut stations = Column::new().spacing(14);
    for c in &a.stations {
        stations = stations.push(station(c));
    }
    out = out.push(section("ATC online", stations));

    let (departures, arrivals) = layer.movements(&a.code);
    out = out.push(section(
        &format!("Departures ({})", departures.len()),
        movement_list(&departures, true),
    ));
    out = out.push(section(
        &format!("Arrivals ({})", arrivals.len()),
        movement_list(&arrivals, false),
    ));
    out.push(zoom_button()).into()
}

/// One row per flight: callsign, the other airport, phase, and for
/// arrivals the distance out. Cells never wrap, so rows keep one height.
fn movement_list<'a>(list: &[(&'a Pilot, Status)], leaving: bool) -> Element<'a, Message> {
    if list.is_empty() {
        return note(if leaving {
            "Nobody waiting to leave."
        } else {
            "Nobody inbound."
        });
    }
    let mut rows = Column::new().spacing(2);
    for (p, s) in list.iter().take(LIST_MAX) {
        let other = if leaving { &p.arrival } else { &p.departure };
        let other = match (leaving, other.is_empty()) {
            (_, true) => String::new(),
            (true, false) => format!("→ {other}"),
            (false, false) => format!("{other} →"),
        };
        let distance = match (leaving, s.to_arrival_nm) {
            (false, Some(d)) if d >= 1.0 => format!("{} NM", grouped(d.round() as i64)),
            _ => String::new(),
        };
        let line = row![
            cell(&p.callsign, style::TEXT, style::UI).width(Length::Fixed(80.0)),
            cell(other, style::SUBTLE, style::UI).width(Length::Fixed(54.0)),
            cell(
                s.phase.label(),
                traffic::group_colour(s.phase.group()),
                style::UI
            )
            .width(Length::Fill),
            cell(distance, style::SUBTLE, style::NUMERIC)
                .align_x(Horizontal::Right)
                .width(Length::Shrink),
        ]
        .spacing(8)
        .align_y(Vertical::Center);
        rows = rows.push(
            button(line)
                .style(style::list_row(false))
                .padding(style::pad(5.0, 6.0))
                .width(Length::Fill)
                .on_press(Message::Map(Msg::Select(Selection::Pilot(
                    p.callsign.clone(),
                )))),
        );
    }
    if list.len() > LIST_MAX {
        rows = rows.push(note(format!("and {} more", list.len() - LIST_MAX)));
    }
    rows.into()
}

/// A staffed FIR or approach area: who is working it.
fn area(a: &Area) -> Element<'_, Message> {
    let head = row![title(&a.code), badge(a.kind.label(), a.kind.colour())]
        .spacing(10)
        .align_y(Vertical::Center);
    let mut stations = Column::new().spacing(14);
    for c in &a.stations {
        stations = stations.push(station(c));
    }
    let mut out = column![
        header_with(head, a.name.clone()),
        section("ATC online", stations)
    ]
    .spacing(18);
    if let Some(code) = &a.airport {
        out = out.push(
            button(text(format!("Show {code}")).size(size::SMALL))
                .style(style::secondary)
                .padding(style::pad(5.0, 10.0))
                .on_press(Message::Map(Msg::Select(Selection::Airport(code.clone())))),
        );
    }
    out.push(zoom_button()).into()
}

fn centres(layer: &Layer) -> Element<'_, Message> {
    let list = layer.centres();
    let mut stations = Column::new().spacing(14);
    if list.is_empty() {
        stations = stations.push(note("No centre positions online."));
    }
    for c in list {
        let mut entry = column![station(c)].spacing(6);
        if let Some(a) = layer.area_of(&c.callsign) {
            entry = entry.push(
                button(text(format!("Show {} on the map", a.code)).size(size::SMALL))
                    .style(style::ghost)
                    .padding(style::pad(2.0, 0.0))
                    .on_press(Message::Map(Msg::Select(Selection::Area(a.key.clone())))),
            );
        }
        stations = stations.push(entry);
    }
    column![
        header_with(
            row![title("Centre & FSS")],
            "Every area position online. Their sectors are shaded on the map: \
             green for a FIR, purple for an upper area or flight service."
                .to_string(),
        ),
        section("Online", stations),
    ]
    .spacing(18)
    .into()
}

fn station(c: &Controller) -> Element<'_, Message> {
    let mut head = row![
        text(&c.callsign).size(size::LABEL).color(style::TEXT),
        text(&c.frequency)
            .size(size::LABEL)
            .color(traffic::ATC_COLOUR),
    ]
    .spacing(10)
    .align_y(Vertical::Center);
    if let Some(code) = &c.atis_code {
        head = head.push(badge(format!("Info {code}"), traffic::ATC_COLOUR));
    }

    let mut about = vec![c.facility.name().to_string()];
    if !c.name.is_empty() && c.facility != vatsim::Facility::Atis {
        about.push(c.name.clone());
    }
    let rating = vatsim::rating(c.rating);
    if !rating.is_empty() && c.facility != vatsim::Facility::Atis {
        about.push(rating.to_string());
    }
    if let Some(on) = online_for(c.logon) {
        about.push(format!("online {on}"));
    }

    let mut out = column![
        head,
        text(about.join(" · "))
            .size(size::SMALL)
            .line_height(LineHeight::Relative(PROSE_LEADING))
            .color(style::SUBTLE)
    ]
    .spacing(4);
    if !c.text.is_empty() {
        out = out.push(
            container(
                text(c.text.join("\n"))
                    .size(size::SMALL)
                    .line_height(LineHeight::Relative(PROSE_LEADING))
                    .color(style::MUTED),
            )
            .style(style::console)
            .padding(style::pad(8.0, 10.0))
            .width(Length::Fill),
        );
    }
    out.into()
}

fn gone(what: &str) -> Element<'_, Message> {
    column![header_with(
        row![title(what)],
        "No longer online.".to_string()
    )]
    .spacing(18)
    .into()
}

// --- Pieces ------------------------------------------------------------------

/// The panel title: a callsign or airport code.
fn title<'a>(label: impl Into<String>) -> Element<'a, Message> {
    text(label.into())
        .size(size::HEADING)
        .line_height(LineHeight::Relative(TITLE_LEADING))
        .wrapping(Wrapping::None)
        .color(style::TEXT)
        .into()
}

/// A title row with the close button on the right.
fn header<'a>(title: Row<'a, Message>) -> Element<'a, Message> {
    row![
        title,
        Space::new().width(Length::Fill).height(Length::Shrink),
        button(
            text("×")
                .size(size::HEADING)
                .line_height(LineHeight::Relative(1.0))
        )
        .style(style::ghost)
        .padding(style::pad(0.0, 8.0))
        .on_press(Message::Map(Msg::CloseInfo)),
    ]
    .align_y(Vertical::Center)
    .into()
}

/// The title row with a line under it: the airport name, or who is flying.
fn header_with<'a>(title: Row<'a, Message>, subtitle: String) -> Element<'a, Message> {
    column![
        header(title),
        text(subtitle)
            .size(size::BODY)
            .line_height(LineHeight::Relative(PROSE_LEADING))
            .color(style::MUTED),
    ]
    .spacing(2)
    .into()
}

fn who(name: &str, cid: u64) -> Option<String> {
    match (name.is_empty(), cid) {
        (true, 0) => None,
        (true, cid) => Some(format!("CID {cid}")),
        (false, 0) => Some(name.to_string()),
        (false, cid) => Some(format!("{name} · CID {cid}")),
    }
}

/// A sentence-case group title, as on the New flight panels.
fn section<'a>(title: &str, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    column![
        text(title.to_string())
            .size(size::VALUE)
            .line_height(LineHeight::Relative(TITLE_LEADING))
            .color(style::TEXT),
        body.into(),
    ]
    .spacing(10)
    .into()
}

fn label<'a>(label: &'static str) -> Element<'a, Message> {
    text(label)
        .size(size::SMALL)
        .color(style::SUBTLE)
        .wrapping(Wrapping::None)
        .width(Length::Fixed(LABEL_WIDTH))
        .into()
}

/// A labelled value that stays put, in the UI face.
fn value_line<'a>(name: &'static str, value: String) -> Element<'a, Message> {
    row![
        label(name),
        text(value).size(size::LABEL).color(style::TEXT),
    ]
    .spacing(8)
    .align_y(Vertical::Center)
    .into()
}

/// A labelled value with an optional quieter note after it.
fn live_line<'a>(name: &'static str, value: String, aside: Option<String>) -> Element<'a, Message> {
    let mut line = row![
        label(name),
        text(value).size(size::LABEL).color(style::TEXT),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if let Some(aside) = aside {
        line = line.push(text(aside).size(size::SMALL).color(style::SUBTLE));
    }
    line.into()
}

fn airport_line<'a>(name: &'static str, code: &'a str, layer: &'a Layer) -> Element<'a, Message> {
    let mut place = column![row![text(code).size(size::LABEL).color(style::TEXT)]
        .spacing(8)
        .align_y(Vertical::Center)];
    if let Some(airport) = layer.airport_name(code) {
        place = place.push(
            text(airport)
                .size(size::SMALL)
                .line_height(LineHeight::Relative(PROSE_LEADING))
                .color(style::MUTED),
        );
    }
    let mut line = row![label(name), place.width(Length::Fill)]
        .spacing(8)
        .align_y(Vertical::Top);
    // A staffed airport opens its own panel.
    if layer.staffed(code).is_some() {
        line = line.push(
            button(text("ATC").size(size::CAPTION).wrapping(Wrapping::None))
                .style(style::chip(false))
                .padding(style::pad(2.0, 7.0))
                .on_press(Message::Map(Msg::Select(Selection::Airport(
                    code.to_string(),
                )))),
        );
    }
    line.into()
}

/// One cell of the movement list: a single line that never wraps.
fn cell<'a>(
    value: impl Into<String>,
    colour: Color,
    font: Font,
) -> iced::widget::Text<'a, iced::Theme> {
    text(value.into())
        .size(size::SMALL)
        .font(font)
        .color(colour)
        .wrapping(Wrapping::None)
}

fn badge<'a>(label: impl Into<String>, colour: Color) -> Element<'a, Message> {
    container(
        text(label.into())
            .size(size::CAPTION)
            .wrapping(Wrapping::None)
            .color(colour),
    )
    .style(style::badge(colour))
    .padding(style::pad(2.0, 7.0))
    .into()
}

fn note<'a>(label: impl Into<String>) -> Element<'a, Message> {
    text(label.into())
        .size(size::SMALL)
        .line_height(LineHeight::Relative(PROSE_LEADING))
        .color(style::SUBTLE)
        .into()
}

fn zoom_button<'a>() -> Element<'a, Message> {
    button(
        text("Show on map")
            .size(size::BODY)
            .wrapping(Wrapping::None),
    )
    .style(style::secondary)
    .padding(style::pad(5.0, 10.0))
    .on_press(Message::Map(Msg::FocusSelection))
    .into()
}

/// Vertical speed to the nearest 100 fpm, with a true minus sign.
fn vertical(fpm: f64) -> String {
    let rounded = ((fpm / 100.0).round() * 100.0) as i64;
    match rounded {
        0 => "Level".to_string(),
        n if n > 0 => format!("+{} fpm", grouped(n)),
        n => format!("\u{2212}{} fpm", grouped(-n)),
    }
}

/// Thousands separated: 12,345.
fn grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        format!("\u{2212}{out}")
    } else {
        out
    }
}

/// Filed cruise as pilots type it ("35000", "FL350", "F350"), shown as a
/// flight level or feet.
fn filed_cruise(raw: &str) -> Option<String> {
    let raw = raw.trim().to_ascii_uppercase();
    let digits = raw.trim_start_matches("FL").trim_start_matches('F');
    let n: i32 = digits.parse().ok()?;
    let feet = if raw.starts_with('F') || n < 1000 {
        n * 100
    } else {
        n
    };
    (feet > 0).then(|| vatsim::altitude(feet))
}

fn online_for(since: Option<DateTime<Utc>>) -> Option<String> {
    let minutes = (Utc::now() - since?).num_minutes();
    (minutes >= 0).then(|| duration(minutes))
}

fn duration(minutes: i64) -> String {
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filed_cruise_forms() {
        assert_eq!(filed_cruise("35000").as_deref(), Some("FL350"));
        assert_eq!(filed_cruise("FL370").as_deref(), Some("FL370"));
        assert_eq!(filed_cruise("F240").as_deref(), Some("FL240"));
        assert_eq!(filed_cruise("4500").as_deref(), Some("4,500 ft"));
        assert_eq!(filed_cruise("045").as_deref(), Some("4,500 ft"));
        assert_eq!(filed_cruise("VFR"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(duration(7), "7 min");
        assert_eq!(duration(125), "2 h 05 min");
    }

    #[test]
    fn numbers_read_typographically() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1240), "1,240");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(vertical(1234.0), "+1,200 fpm");
        assert_eq!(vertical(-850.0), "\u{2212}900 fpm");
        assert_eq!(vertical(30.0), "Level");
    }
}
