//! The Code lookup utility: search box, result list and a detail card.

use iced::alignment::{Horizontal, Vertical};
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, Column, Space,
};
use iced::{Color, Element, Length};

use crate::icons::{self, Icon};
use crate::lookup::{
    AircraftType, Airline, Airport, AirportKind, Load, Mode, Msg, State, LIST_ID, MAX_RESULTS,
};
use crate::planner::Field;
use crate::style::{self, size};

pub fn tab(state: &State) -> Element<'_, Msg> {
    let head = row![
        text("Code lookup")
            .size(size::HEADING)
            .color(style::TEXT)
            .width(Length::Fill),
        mode_chip(
            "Airlines",
            Icon::Plane,
            state.mode == Mode::Airlines,
            Mode::Airlines
        ),
        mode_chip(
            "Airports",
            Icon::TowerControl,
            state.mode == Mode::Airports,
            Mode::Airports
        ),
        mode_chip(
            "Aircraft",
            Icon::PlaneTakeoff,
            state.mode == Mode::Aircraft,
            Mode::Aircraft
        ),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let mut page = Column::new().spacing(12).push(head);
    if let Some(error) = &state.error {
        page = page.push(text(error).size(size::SMALL).color(style::RED));
    }

    let body: Element<'_, Msg> = match state.load {
        Load::Ready => results(state),
        Load::Idle | Load::Loading => {
            centred(text("Loading codes…").size(size::BODY).color(style::MUTED))
        }
        Load::Downloading => centred(
            text("Downloading airport, runway, airline and aircraft type codes (about 19 MB)…")
                .size(size::BODY)
                .color(style::CYAN),
        ),
        Load::Missing => missing(),
    };

    page.push(body)
        .push(footer(state))
        .height(Length::Fill)
        .into()
}

fn mode_chip(label: &str, icon: Icon, selected: bool, mode: Mode) -> Element<'static, Msg> {
    let colour = if selected { Color::WHITE } else { style::MUTED };
    button(
        row![
            icons::view::<Msg>(icon, colour, 15.0),
            text(label.to_string()).size(size::BODY),
        ]
        .spacing(7)
        .align_y(Vertical::Center),
    )
    .style(style::chip(selected))
    .padding(style::pad(6.0, 12.0))
    .on_press(Msg::Mode(mode))
    .into()
}

fn centred(content: impl Into<Element<'static, Msg>>) -> Element<'static, Msg> {
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Horizontal::Center)
        .align_y(Vertical::Center)
        .into()
}

fn missing() -> Element<'static, Msg> {
    let card = column![
        text("No code database yet")
            .size(size::VALUE)
            .color(style::TEXT),
        text(
            "Download free airport, airline and aircraft type code lists to search \
             offline. This is about 19 MB and is saved on this computer."
        )
        .size(size::BODY)
        .color(style::MUTED),
        button(
            row![
                icons::view::<Msg>(Icon::Download, Color::WHITE, 16.0),
                text("Download codes").size(size::BODY),
            ]
            .spacing(7)
            .align_y(Vertical::Center)
        )
        .style(style::primary)
        .padding(style::pad(8.0, 14.0))
        .on_press(Msg::Download),
    ]
    .spacing(12)
    .max_width(420);
    centred(container(card).style(style::panel).padding(20))
}

fn results(state: &State) -> Element<'_, Msg> {
    let (placeholder, broad_label) = match state.mode {
        Mode::Airlines => (
            "Search airline ICAO, IATA, callsign or name — e.g. UAE, EK, SPEEDBIRD",
            "Include inactive airlines",
        ),
        Mode::Airports => (
            "Search airport ICAO, IATA, city or name — e.g. EGLL, LHR, Lahore",
            "Show heliports & closed",
        ),
        Mode::Aircraft => (
            "Search ICAO type, IATA type or model — e.g. B738, 32N, A350, Skyhawk",
            "",
        ),
    };

    let mut search = row![
        icons::view::<Msg>(Icon::Search, style::MUTED, 16.0),
        text_input(placeholder, &state.query)
            .on_input(Msg::Query)
            .padding(style::pad(8.0, 10.0))
            .size(size::LABEL)
            .width(Length::Fill)
            .style(style::input),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if !state.query.is_empty() {
        search = search.push(
            button(icons::view::<Msg>(Icon::X, style::MUTED, 16.0))
                .style(style::secondary)
                .padding(7)
                .on_press(Msg::Query(String::new())),
        );
    }

    let count = if state.query.trim().is_empty() {
        String::new()
    } else if state.matched > MAX_RESULTS {
        format!(
            "Top {MAX_RESULTS} of {} matches — type more to narrow it",
            state.matched
        )
    } else {
        format!(
            "{} match{}",
            state.matched,
            if state.matched == 1 { "" } else { "es" }
        )
    };
    let mut summary = row![text(count)
        .size(size::CAPTION)
        .color(style::SUBTLE)
        .width(Length::Fill)]
    .align_y(Vertical::Center);
    if !broad_label.is_empty() {
        summary = summary.push(
            checkbox(state.broad)
                .label(broad_label)
                .on_toggle(Msg::Broad)
                .size(14)
                .spacing(6)
                .text_size(size::SMALL)
                .style(style::toggle),
        );
    }

    // Codes downloaded before aircraft types existed lack them.
    let no_aircraft =
        state.mode == Mode::Aircraft && state.db.as_ref().is_some_and(|db| db.aircraft.is_empty());

    let list: Element<'_, Msg> = if no_aircraft {
        centred(
            column![
                text("Aircraft types aren't downloaded yet.")
                    .size(size::BODY)
                    .color(style::SUBTLE),
                button(
                    row![
                        icons::view::<Msg>(Icon::Download, Color::WHITE, 16.0),
                        text("Update codes").size(size::BODY),
                    ]
                    .spacing(7)
                    .align_y(Vertical::Center)
                )
                .style(style::primary)
                .padding(style::pad(8.0, 14.0))
                .on_press_maybe((state.load == Load::Ready).then_some(Msg::Download)),
            ]
            .spacing(10)
            .align_x(Horizontal::Center),
        )
    } else if state.query.trim().is_empty() {
        centred(
            text(match state.mode {
                Mode::Airlines => "Type a code, callsign or airline name.",
                Mode::Airports => "Type a code, city or airport name.",
                Mode::Aircraft => "Type a type designator, IATA type code or model name.",
            })
            .size(size::BODY)
            .color(style::SUBTLE),
        )
    } else if state.results.is_empty() {
        centred(
            text("Nothing matches.")
                .size(size::BODY)
                .color(style::SUBTLE),
        )
    } else {
        let mut rows = Column::new().spacing(2);
        for &index in &state.results {
            let selected = state.selected == Some(index);
            let row = match state.mode {
                Mode::Airlines => state.airline(index).map(airline_row),
                Mode::Airports => state.airport(index).map(airport_row),
                Mode::Aircraft => state.aircraft(index).map(aircraft_row),
            };
            if let Some(row) = row {
                rows = rows.push(
                    button(row)
                        .style(style::list_row(selected))
                        .padding(style::pad(7.0, 8.0))
                        .width(Length::Fill)
                        .on_press(Msg::Select(index)),
                );
            }
        }
        scrollable(rows)
            .id(iced::widget::Id::new(LIST_ID))
            .height(Length::Fill)
            .direction(style::gutter())
            .style(style::scroller)
            .into()
    };

    let detail: Element<'_, Msg> = match (state.mode, state.selected) {
        (Mode::Airlines, Some(i)) => state
            .airline(i)
            .map(|a| airline_card(a, state.copied.as_deref()))
            .unwrap_or_else(|| empty_card()),
        (Mode::Airports, Some(i)) => state
            .airport(i)
            .map(|a| airport_card(a, state.copied.as_deref()))
            .unwrap_or_else(|| empty_card()),
        (Mode::Aircraft, Some(i)) => state
            .aircraft(i)
            .map(|t| aircraft_card(t, state.copied.as_deref()))
            .unwrap_or_else(|| empty_card()),
        _ => empty_card(),
    };

    column![
        search,
        summary,
        row![
            container(list)
                .style(style::console)
                .padding(6)
                .width(Length::FillPortion(3))
                .height(Length::Fill),
            container(
                scrollable(detail)
                    .direction(style::gutter())
                    .style(style::scroller)
            )
            .style(style::panel)
            .padding(16)
            .width(Length::FillPortion(2))
            .height(Length::Fill),
        ]
        .spacing(12)
        .height(Length::Fill),
    ]
    .spacing(8)
    .height(Length::Fill)
    .into()
}

/// Fixed-width code cell so names line up down the list.
fn code_cell(code: &str, width: f32, colour: Color) -> Element<'static, Msg> {
    let (label, colour) = if code.is_empty() {
        ("—".to_string(), style::FAINT)
    } else {
        (code.to_string(), colour)
    };
    text(label)
        .size(size::BODY)
        .color(colour)
        .width(Length::Fixed(width))
        .into()
}

fn airline_row(a: &Airline) -> Element<'_, Msg> {
    let mut sub = vec![];
    if !a.callsign.is_empty() {
        sub.push(format!("“{}”", a.callsign));
    }
    if !a.country.is_empty() {
        sub.push(a.country.clone());
    }
    if !a.active {
        sub.push("inactive".into());
    }
    row![
        code_cell(&a.icao, 44.0, style::CYAN),
        code_cell(&a.iata, 30.0, style::AMBER),
        column![
            text(&a.name).size(size::BODY),
            text(sub.join(" · "))
                .size(size::CAPTION)
                .color(style::SUBTLE),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}

fn airport_row(a: &Airport) -> Element<'_, Msg> {
    let place = [a.municipality.as_str(), a.country.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    // Big airports are the usual answer; flag everything else.
    let sub = if matches!(a.kind, AirportKind::Large | AirportKind::Medium) {
        place
    } else {
        format!("{place} · {}", a.kind.label())
    };
    row![
        code_cell(a.primary(), 52.0, style::CYAN),
        code_cell(&a.iata, 30.0, style::AMBER),
        column![
            text(&a.name).size(size::BODY),
            text(sub).size(size::CAPTION).color(style::SUBTLE),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}

fn aircraft_row(t: &AircraftType) -> Element<'_, Msg> {
    let mut sub = vec![t.kind.clone(), engines(t)];
    if !t.wtc.is_empty() {
        sub.push(format!("wake {}", t.wtc));
    }
    if t.models.len() > 1 {
        sub.push(format!("{} variants", t.models.len()));
    }
    sub.retain(|s| !s.is_empty());
    row![
        code_cell(&t.designator, 52.0, style::CYAN),
        code_cell(&t.iata.join(" "), 30.0, style::AMBER),
        column![
            text(t.name()).size(size::BODY),
            text(sub.join(" · "))
                .size(size::CAPTION)
                .color(style::SUBTLE),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Vertical::Center)
    .into()
}

/// "2 × Jet", or just the type when the count isn't a number.
fn engines(t: &AircraftType) -> String {
    match (t.engine_count.as_str(), t.engine_type.as_str()) {
        (_, "") => String::new(),
        (n, kind) if n.parse::<u32>().is_ok() => format!("{n} × {kind}"),
        (_, kind) => kind.to_string(),
    }
}

fn empty_card() -> Element<'static, Msg> {
    text("Pick a result to see all of its codes.")
        .size(size::BODY)
        .color(style::SUBTLE)
        .into()
}

fn card_title<'a>(code: &str, name: &'a str, caption: String) -> Element<'a, Msg> {
    column![
        text(if code.is_empty() {
            "—".to_string()
        } else {
            code.to_string()
        })
        .size(size::DISPLAY)
        .color(style::CYAN),
        text(name).size(size::VALUE).color(style::TEXT),
        text(caption).size(size::SMALL).color(style::SUBTLE),
    ]
    .spacing(4)
    .into()
}

/// A labelled value. Codes get a copy button; a click puts them on the
/// clipboard and the icon turns into a tick.
fn field(label: &str, value: &str, copyable: bool, copied: Option<&str>) -> Element<'static, Msg> {
    let empty = value.trim().is_empty();
    let mut line = row![
        text(label.to_string())
            .size(size::SMALL)
            .color(style::SUBTLE)
            .width(Length::Fixed(96.0)),
        text(if empty {
            "—".to_string()
        } else {
            value.to_string()
        })
        .size(size::LABEL)
        .color(if empty { style::FAINT } else { style::TEXT })
        .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if copyable && !empty {
        let done = copied == Some(value);
        line = line.push(
            button(icons::view::<Msg>(
                if done { Icon::Check } else { Icon::Copy },
                if done { style::GREEN } else { style::MUTED },
                14.0,
            ))
            .style(style::ghost)
            .padding(4)
            .on_press(Msg::Copy(value.to_string())),
        );
    }
    line.into()
}

fn link_button(icon: Icon, label: &str, msg: Msg) -> Element<'static, Msg> {
    button(
        row![
            icons::view::<Msg>(icon, style::MUTED, 15.0),
            text(label.to_string()).size(size::SMALL),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::secondary)
    .padding(style::pad(6.0, 10.0))
    .on_press(msg)
    .into()
}

fn airline_card<'a>(a: &'a Airline, copied: Option<&str>) -> Element<'a, Msg> {
    let status = if a.active {
        "Active"
    } else {
        "Inactive or unknown"
    };
    column![
        card_title(&a.icao, &a.name, a.country.clone()),
        plan_actions(&a.icao, &[(Field::Airline, "Set as airline")]),
        Space::new().height(4),
        field("ICAO", &a.icao, true, copied),
        field("IATA", &a.iata, true, copied),
        field("Callsign", &a.callsign, true, copied),
        field("Country", &a.country, false, copied),
        field("Also known as", &a.alias, false, copied),
        field("Status", status, false, copied),
        Space::new().height(4),
        text("Airline codes come from OpenFlights, which is no longer actively updated. Check new or renamed airlines elsewhere.")
            .size(size::CAPTION)
            .color(style::FAINT),
    ]
    .spacing(8)
    .into()
}

fn airport_card<'a>(a: &'a Airport, copied: Option<&str>) -> Element<'a, Msg> {
    let caption = [
        a.municipality.as_str(),
        a.region.as_str(),
        a.country.as_str(),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let elevation = a
        .elevation_ft
        .map(|ft| format!("{ft} ft"))
        .unwrap_or_default();
    let position = format!(
        "{:.4}°{} {:.4}°{}",
        a.lat.abs(),
        if a.lat >= 0.0 { 'N' } else { 'S' },
        a.lon.abs(),
        if a.lon >= 0.0 { 'E' } else { 'W' },
    );

    let mut actions = row![].spacing(6);
    if let Some(code) = a.chart_code() {
        actions = actions.push(link_button(
            Icon::Map,
            "Charts",
            Msg::Charts(code.to_string()),
        ));
    }
    if !a.wikipedia.is_empty() {
        actions = actions.push(link_button(
            Icon::BookOpen,
            "Wikipedia",
            Msg::OpenLink(a.wikipedia.clone()),
        ));
    }
    if !a.home_link.is_empty() {
        actions = actions.push(link_button(
            Icon::ExternalLink,
            "Website",
            Msg::OpenLink(a.home_link.clone()),
        ));
    }

    let plan_code = a.chart_code().unwrap_or(a.primary());
    column![
        card_title(a.primary(), &a.name, caption),
        actions,
        plan_actions(
            plan_code,
            &[
                (Field::Origin, "Set as departure"),
                (Field::Destination, "Set as arrival"),
                (Field::Alternate, "Set as alternate"),
            ],
        ),
        Space::new().height(4),
        field("ICAO", &a.icao, true, copied),
        field("IATA", &a.iata, true, copied),
        field("GPS code", &a.gps, true, copied),
        field("Local code", &a.local, true, copied),
        field("Ident", &a.ident, true, copied),
        field("Type", a.kind.label(), false, copied),
        field(
            "Scheduled",
            if a.scheduled { "Yes" } else { "No" },
            false,
            copied
        ),
        field("Elevation", &elevation, false, copied),
        field("Position", &position, true, copied),
    ]
    .spacing(8)
    .into()
}

fn aircraft_card<'a>(t: &'a AircraftType, copied: Option<&str>) -> Element<'a, Msg> {
    let maker = t
        .models
        .first()
        .map(|m| m.manufacturer.clone())
        .unwrap_or_default();
    let wake = match t.wtc_label() {
        "" => t.wtc.clone(),
        label => format!("{} ({label})", t.wtc),
    };
    let title = t.models.first().map(|m| m.model.as_str()).unwrap_or("");
    let mut card = column![
        card_title(&t.designator, title, maker),
        plan_actions(&t.designator, &[(Field::Aircraft, "Set as aircraft type")]),
        Space::new().height(4),
        field("ICAO type", &t.designator, true, copied),
        // Copyable only when there's one code; a list isn't a code.
        field("IATA type", &t.iata.join(", "), t.iata.len() == 1, copied),
    ]
    .spacing(8);
    card = card
        .push(field("Description", &t.description, false, copied))
        .push(field("Kind", &t.kind, false, copied))
        .push(field("Engines", &engines(t), false, copied))
        .push(field("Wake", &wake, false, copied))
        .push(field("RECAT group", &t.wtg, false, copied))
        .push(Space::new().height(4))
        .push(
            text(format!("Models filed as {}", t.designator))
                .size(size::SMALL)
                .color(style::SUBTLE),
        );
    let mut models = Column::new().spacing(3);
    for m in &t.models {
        models = models.push(
            text(format!("{} {}", m.manufacturer, m.model))
                .size(size::SMALL)
                .color(style::TEXT),
        );
    }
    card.push(models)
        .push(Space::new().height(4))
        .push(
            text("Types come from ICAO Doc 8643. SimBrief takes most airliner and common GA designators, but not every one.")
                .size(size::CAPTION)
                .color(style::FAINT),
        )
        .into()
}

/// "Send to New flight" buttons. Hidden for codes the form can't take.
fn plan_actions(code: &str, targets: &[(Field, &str)]) -> Element<'static, Msg> {
    let usable = match targets.first() {
        Some((Field::Airline, _)) => {
            code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_alphabetic())
        }
        Some((Field::Aircraft, _)) => {
            (2..=4).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
        }
        _ => crate::planner::valid_icao(code),
    };
    if !usable {
        return Space::new().height(0).into();
    }
    let mut actions = Column::new().spacing(6);
    for (field, label) in targets {
        actions = actions.push(
            button(text(label.to_string()).size(size::BODY))
                .width(Length::Fill)
                .style(style::secondary)
                .padding(style::pad(4.0, 9.0))
                .on_press(Msg::Plan(*field, code.to_string())),
        );
    }
    actions.into()
}

fn footer(state: &State) -> Element<'_, Msg> {
    let age = state
        .db
        .as_ref()
        .and_then(|db| db.fetched)
        .map(|t| {
            let local: chrono::DateTime<chrono::Local> = t.into();
            format!("Downloaded {}. ", local.format("%-d %b %Y"))
        })
        .unwrap_or_default();
    let busy = matches!(state.load, Load::Downloading | Load::Loading);

    let mut actions = row![].spacing(2).align_y(Vertical::Center);
    if state.db.is_some() {
        actions = actions.push(footer_button(
            Icon::RefreshCw,
            if state.load == Load::Downloading {
                "Updating…"
            } else {
                "Update codes"
            },
            style::MUTED,
            (!busy).then_some(Msg::Download),
        ));
    }
    actions = actions.push(footer_button(
        Icon::FolderOpen,
        "Open folder",
        style::MUTED,
        Some(Msg::OpenFolder),
    ));
    if state.db.is_some() {
        if state.confirm_delete {
            actions = actions
                .push(
                    text("Delete the downloaded codes?")
                        .size(size::SMALL)
                        .color(style::RED),
                )
                .push(footer_button(
                    Icon::Trash2,
                    "Delete",
                    style::RED,
                    (!busy).then_some(Msg::Delete),
                ))
                .push(footer_button(
                    Icon::X,
                    "Cancel",
                    style::MUTED,
                    Some(Msg::CancelDelete),
                ));
        } else {
            actions = actions.push(footer_button(
                Icon::Trash2,
                "Delete codes",
                style::MUTED,
                (!busy).then_some(Msg::AskDelete),
            ));
        }
    }

    column![
        row![
            text(format!(
                "{age}Airports: OurAirports (public domain). Airlines: OpenFlights (ODbL). \
                 Aircraft types: ICAO Doc 8643."
            ))
            .size(size::CAPTION)
            .color(style::FAINT)
            .width(Length::Fill),
            actions,
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(format!("Saved in {}", crate::lookup::cache_dir().display()))
            .size(size::CAPTION)
            .color(style::FAINT),
    ]
    .spacing(2)
    .into()
}

fn footer_button(
    icon: Icon,
    label: &str,
    colour: Color,
    on_press: Option<Msg>,
) -> Element<'static, Msg> {
    button(
        row![
            icons::view::<Msg>(icon, colour, 13.0),
            text(label.to_string()).size(size::SMALL),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::ghost)
    .padding(style::pad(4.0, 8.0))
    .on_press_maybe(on_press)
    .into()
}
