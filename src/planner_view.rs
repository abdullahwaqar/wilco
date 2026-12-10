//! The New flight page: flight and route fields, weather and runway picks
//! per leg, remarks, then the hand-off to SimBrief and the network prefile.

use iced::alignment::Vertical;
use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{
    button, column, container, row, scrollable, text, text_input, Column, Row, Space,
};
use iced::{Color, Element, Length};

use crate::icons::{self, Icon};
use crate::lookup::{Db, Load};
use crate::ofp::Briefing;
use crate::planner::{
    self, valid_icao, Basis, Candidate, Field, Leg, Msg, Network, State, Station, Watch,
};
use crate::style::{self, size};

/// What the page needs from the rest of the app.
pub struct Ctx<'a> {
    pub db: Option<&'a Db>,
    pub codes: &'a Load,
    pub briefing: Option<&'a Briefing>,
    /// Destination of the last plan, offered as the next origin.
    pub last_arrival: Option<&'a str>,
    pub has_username: bool,
}

pub fn tab<'a>(state: &'a State, ctx: Ctx<'a>) -> Element<'a, Msg> {
    let head = row![
        text("New flight")
            .size(size::HEADING)
            .line_height(LineHeight::Relative(1.25))
            .color(style::TEXT)
            .width(Length::Fill),
        small_button(Icon::Search, "Find codes", Some(Msg::FindCodes)),
        small_button(Icon::Eraser, "Clear", Some(Msg::Clear)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut page = Column::new().spacing(14).push(head).push(
        text(
            "Fill in what changes between flights. wilco opens SimBrief with these \
                 filled in; everything else comes from your SimBrief defaults and can be \
                 changed there.",
        )
        .size(size::BODY)
        .line_height(LineHeight::Relative(1.5))
        .color(style::SUBTLE),
    );

    if let Some(hint) = codes_hint(&ctx) {
        page = page.push(hint);
    }
    page = page
        .push(flight_panel(state, &ctx))
        .push(route_panel(state, &ctx))
        .push(runways_panel(state, &ctx))
        .push(remarks_panel(state))
        .push(action_panel(state, &ctx));

    scrollable(page.padding(iced::Padding::ZERO.right(14)))
        .direction(style::gutter())
        .style(style::scroller)
        .height(Length::Fill)
        .into()
}

fn panel<'a>(title: &str, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(
        column![
            text(title.to_string())
                .size(size::VALUE)
                .line_height(LineHeight::Relative(1.25))
                .color(style::TEXT),
            body.into(),
        ]
        .spacing(12),
    )
    .style(style::panel)
    .padding(16)
    .width(Length::Fill)
    .into()
}

fn small_button(icon: Icon, label: &str, msg: Option<Msg>) -> Element<'static, Msg> {
    button(
        row![
            icons::view::<Msg>(icon, style::MUTED, 14.0),
            text(label.to_string()).size(size::SMALL),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::secondary)
    .padding(style::pad(5.0, 10.0))
    .on_press_maybe(msg)
    .into()
}

/// The lookup database gives airport names, airline names and runways.
/// Without it the form still works, just blind.
fn codes_hint(ctx: &Ctx<'_>) -> Option<Element<'static, Msg>> {
    let (message, action) = match (ctx.db, ctx.codes) {
        (_, Load::Downloading) => ("Downloading the code database…".to_string(), None),
        (_, Load::Idle | Load::Loading) => return None,
        (None, _) => (
            "Download the free code database (about 17 MB) to check airport and airline \
             codes and get runway suggestions."
                .to_string(),
            Some("Download codes"),
        ),
        (Some(db), _) if db.runways.is_none() => (
            "Your code database has no runway data yet. Update it to get runway suggestions."
                .to_string(),
            Some("Update codes"),
        ),
        _ => return None,
    };
    let mut line = row![text(message)
        .size(size::SMALL)
        .color(style::MUTED)
        .width(Length::Fill)]
    .spacing(10)
    .align_y(Vertical::Center);
    if let Some(label) = action {
        line = line.push(small_button(
            Icon::Download,
            label,
            Some(Msg::DownloadCodes),
        ));
    }
    Some(
        container(line)
            .style(style::notice(style::CYAN))
            .padding(style::pad(8.0, 12.0))
            .width(Length::Fill)
            .into(),
    )
}

/// A labelled input with a caption underneath: what the code resolves to,
/// or why it doesn't.
fn input<'a>(
    field: Field,
    placeholder: &str,
    value: &'a str,
    width: Length,
    caption: Option<(String, Color)>,
) -> Element<'a, Msg> {
    let mut col = column![
        text(field.label()).size(size::BODY).color(style::TEXT),
        text_input(placeholder, value)
            .on_input(move |v| Msg::Edit(field, v))
            .padding(style::pad(8.0, 10.0))
            .size(size::LABEL)
            .style(style::input),
    ]
    .spacing(6)
    .width(width);
    let (caption, colour) = caption.unwrap_or((String::new(), style::FAINT));
    col = col.push(
        text(caption)
            .size(size::SMALL)
            .line_height(LineHeight::Relative(1.4))
            .color(colour),
    );
    col.into()
}

fn airline_caption(db: Option<&Db>, code: &str) -> Option<(String, Color)> {
    let code = code.trim();
    if code.is_empty() {
        return Some(("Optional".into(), style::SUBTLE));
    }
    let db = db?;
    match db.airline_by_icao(code) {
        Some(a) if a.callsign.is_empty() => Some((a.name.clone(), style::MUTED)),
        Some(a) => Some((format!("{} · “{}”", a.name, a.callsign), style::MUTED)),
        None if code.len() == 3 => Some(("Not in the airline list".into(), style::AMBER)),
        None => Some(("Airline ICAO codes have 3 letters".into(), style::AMBER)),
    }
}

fn airport_caption(db: Option<&Db>, code: &str, optional: &str) -> Option<(String, Color)> {
    let code = code.trim();
    if code.is_empty() {
        return Some((optional.to_string(), style::SUBTLE));
    }
    if !valid_icao(code) {
        return Some(("4-letter ICAO code".into(), style::AMBER));
    }
    let db = db?;
    match db.airport_by_code(code) {
        Some(a) => {
            let place = [a.municipality.as_str(), a.country.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            Some((
                if place.is_empty() {
                    a.name.clone()
                } else {
                    format!("{} · {place}", a.name)
                },
                style::MUTED,
            ))
        }
        None => Some(("Not in the airport list".into(), style::AMBER)),
    }
}

fn flight_panel<'a>(state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Msg> {
    let f = &state.form;
    panel(
        "Flight",
        row![
            input(
                Field::Airline,
                "UAE",
                &f.airline,
                Length::FillPortion(3),
                airline_caption(ctx.db, &f.airline),
            ),
            input(
                Field::FlightNumber,
                "1",
                &f.flight_number,
                Length::FillPortion(2),
                Some(("Required".into(), style::SUBTLE)),
            ),
            input(
                Field::Aircraft,
                "B77W",
                &f.aircraft,
                Length::FillPortion(2),
                Some(if f.aircraft.trim().is_empty() {
                    ("Required, ICAO type".into(), style::SUBTLE)
                } else {
                    (String::new(), style::FAINT)
                }),
            ),
            input(
                Field::Registration,
                "A6-EGO",
                &f.registration,
                Length::FillPortion(2),
                Some(("Blank uses your SimBrief airframe".into(), style::SUBTLE)),
            ),
        ]
        .spacing(14),
    )
}

fn route_panel<'a>(state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Msg> {
    let f = &state.form;
    let swap = column![
        Space::new().height(Length::Fixed(18.0)),
        button(icons::view::<Msg>(Icon::ArrowLeftRight, style::MUTED, 16.0))
            .style(style::ghost)
            .padding(8)
            .on_press(Msg::Swap),
    ];
    let mut body = column![row![
        input(
            Field::Origin,
            "OMDB",
            &f.origin,
            Length::FillPortion(3),
            airport_caption(ctx.db, &f.origin, "Required"),
        ),
        swap,
        input(
            Field::Destination,
            "EGLL",
            &f.destination,
            Length::FillPortion(3),
            airport_caption(ctx.db, &f.destination, "Required"),
        ),
        input(
            Field::Alternate,
            "Auto",
            &f.alternate,
            Length::FillPortion(3),
            airport_caption(ctx.db, &f.alternate, "Blank lets SimBrief choose"),
        ),
    ]
    .spacing(14)]
    .spacing(8);

    if let Some(last) = ctx.last_arrival.filter(|l| valid_icao(l)) {
        if f.origin.trim().is_empty() {
            body = body.push(
                button(
                    row![
                        icons::view::<Msg>(Icon::CornerDownRight, style::CYAN, 14.0),
                        text(format!("Start at {last}, where your last plan ended"))
                            .size(size::SMALL),
                    ]
                    .spacing(6)
                    .align_y(Vertical::Center),
                )
                .style(style::ghost)
                .padding(style::pad(4.0, 6.0))
                .on_press(Msg::StartAt(last.to_string())),
            );
        }
    }
    panel("Route", body)
}

fn runways_panel<'a>(state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Msg> {
    let f = &state.form;
    let refresh_label = if state.wx_loading {
        "Checking…"
    } else {
        "Refresh weather"
    };
    let have_airport = [&f.origin, &f.destination]
        .iter()
        .any(|c| valid_icao(c.trim()));
    let stamp = state
        .wx_at
        .map(|t| format!("Weather from {}", t.format("%H:%M")))
        .unwrap_or_default();

    let mut body = column![row![
        text("Picking a runway is optional. Auto leaves it to SimBrief.")
            .size(size::SMALL)
            .color(style::SUBTLE)
            .width(Length::Fill),
        text(stamp).size(size::SMALL).color(style::FAINT),
        small_button(
            Icon::RefreshCw,
            refresh_label,
            (have_airport && !state.wx_loading).then_some(Msg::RefreshWeather),
        ),
    ]
    .spacing(10)
    .align_y(Vertical::Center)]
    .spacing(14);

    if let Some(e) = &state.wx_error {
        body = body.push(
            text(format!("Weather unavailable: {e}"))
                .size(size::SMALL)
                .color(style::RED),
        );
    }
    if let Some(e) = &state.vatsim_error {
        body = body.push(
            text(format!("No VATSIM ATIS: {e}"))
                .size(size::SMALL)
                .color(style::AMBER),
        );
    }

    body = body
        .push(leg_block(state, ctx, Leg::Dep))
        .push(leg_block(state, ctx, Leg::Arr));
    panel("Weather & runways", body)
}

fn leg_block<'a>(state: &'a State, ctx: &Ctx<'a>, leg: Leg) -> Element<'a, Msg> {
    let (label, code, picked) = match leg {
        Leg::Dep => ("Departure", &state.form.origin, &state.form.dep_runway),
        Leg::Arr => ("Arrival", &state.form.destination, &state.form.arr_runway),
    };
    let code = code.trim();
    let mut head = row![
        text(label).size(size::LABEL).color(style::TEXT),
        text(if code.is_empty() { "—" } else { code })
            .size(size::LABEL)
            .color(style::CYAN),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    if !valid_icao(code) {
        return column![
            head,
            text("Enter the airport to see its weather and runways.")
                .size(size::SMALL)
                .color(style::FAINT),
        ]
        .spacing(8)
        .into();
    }

    let station = state.station(code);
    for atis in station.map(|s| s.atis.as_slice()).unwrap_or_default() {
        let label = match &atis.code {
            Some(c) => format!("{} · INFO {c}", atis.callsign),
            None => atis.callsign.clone(),
        };
        head = head.push(badge(label, style::GREEN));
    }

    let mut col = Column::new().spacing(8).push(head);
    match station {
        Some(Station { metar: Some(m), .. }) => {
            col = col.push(
                text(m.as_str())
                    .size(size::BODY)
                    .line_height(LineHeight::Relative(1.5))
                    .color(style::MUTED),
            );
        }
        Some(_) => {
            col = col.push(
                text("No METAR for this airport.")
                    .size(size::SMALL)
                    .color(style::FAINT),
            );
        }
        None if state.wx_loading => {
            col = col.push(
                text("Checking weather…")
                    .size(size::SMALL)
                    .color(style::FAINT),
            );
        }
        None => {}
    }
    for atis in station.map(|s| s.atis.as_slice()).unwrap_or_default() {
        if !atis.text.trim().is_empty() {
            col = col.push(
                text(atis.text.as_str())
                    .size(size::BODY)
                    .line_height(LineHeight::Relative(1.5))
                    .color(style::SUBTLE),
            );
        }
    }

    let Some(db) = ctx.db else {
        return col.into();
    };
    match planner::suggestions(db, code, station, leg) {
        Some((ranked, basis)) => {
            col = col.push(runway_chips(&ranked, picked.as_deref(), leg));
            if let Some(best) = ranked.first() {
                col = col.push(
                    text(reason(best, basis, station))
                        .size(size::SMALL)
                        .color(style::SUBTLE),
                );
            }
        }
        None if db.runways.is_some() => {
            col = col.push(
                text("No runway data for this airport.")
                    .size(size::SMALL)
                    .color(style::FAINT),
            );
        }
        None => {}
    }
    col.into()
}

fn reason(best: &Candidate, basis: Basis, station: Option<&Station>) -> String {
    let wind = station.and_then(Station::wind);
    match basis {
        Basis::Atis => format!("Suggested {}: named in the VATSIM ATIS.", best.ident),
        Basis::Wind => format!(
            "Suggested {}: most headwind ({}).",
            best.ident,
            components(best)
        ),
        Basis::Length => match wind {
            Some(w) if w.direction.is_none() => {
                format!(
                    "Suggested {}: wind variable, so the longest runway.",
                    best.ident
                )
            }
            Some(_) => format!(
                "Suggested {}: light wind, so the longest runway.",
                best.ident
            ),
            None => format!(
                "Suggested {}: no wind report, so the longest runway.",
                best.ident
            ),
        },
    }
}

fn components(c: &Candidate) -> String {
    match (c.headwind, c.crosswind) {
        (Some(h), Some(x)) => {
            let along = if h >= -0.5 {
                format!("head {:.0} kt", h.max(0.0))
            } else {
                format!("tail {:.0} kt", -h)
            };
            format!("{along}, cross {x:.0} kt")
        }
        _ => String::new(),
    }
}

fn runway_chips<'a>(ranked: &[Candidate], picked: Option<&str>, leg: Leg) -> Element<'a, Msg> {
    let mut chips = Row::new().spacing(6).align_y(Vertical::Center);
    chips = chips.push(
        button(text("Auto").size(size::SMALL).wrapping(Wrapping::None))
            .style(style::chip(picked.is_none()))
            .padding(style::pad(6.0, 10.0))
            .on_press(Msg::Runway(leg, None)),
    );
    for (i, c) in ranked.iter().take(8).enumerate() {
        let selected = picked == Some(c.ident.as_str());
        let mut label = row![text(c.ident.clone()).size(size::SMALL)]
            .spacing(5)
            .align_y(Vertical::Center);
        if i == 0 {
            label = label.push(icons::view::<Msg>(Icon::Star, style::AMBER, 12.0));
        }
        let mut detail = Vec::new();
        if let Some(l) = c.length_ft {
            detail.push(format!("{} ft", group_thousands(l)));
        }
        if let Some(h) = c.headwind {
            detail.push(if h >= -0.5 {
                format!("H{:.0}", h.max(0.0))
            } else {
                format!("T{:.0}", -h)
            });
        }
        if let Some(x) = c.crosswind {
            detail.push(format!("X{x:.0}"));
        }
        if c.atis {
            detail.push("ATIS".into());
        }
        label = label.push(text(detail.join(" · ")).size(size::SMALL).color(
            if c.headwind.is_some_and(|h| h < -0.5) {
                style::AMBER
            } else {
                style::SUBTLE
            },
        ));
        chips = chips.push(
            button(label)
                .style(style::chip(selected))
                .padding(style::pad(6.0, 10.0))
                .on_press(Msg::Runway(leg, Some(c.ident.clone()))),
        );
    }
    scrollable(chips)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .spacing(6),
        ))
        .style(style::scroller)
        .into()
}

fn group_thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn remarks_panel(state: &State) -> Element<'_, Msg> {
    panel(
        "Remarks",
        column![
            text_input("e.g. NEW PILOT, /V/", &state.form.remarks)
                .on_input(|v| Msg::Edit(Field::Remarks, v))
                .padding(style::pad(8.0, 10.0))
                .size(size::LABEL)
                .style(style::input),
            text("Added to the ATC flight plan's RMK/, so they show on VATSIM and IVAO.")
                .size(size::SMALL)
                .color(style::FAINT),
        ]
        .spacing(6),
    )
}

fn action_panel<'a>(state: &'a State, ctx: &Ctx<'a>) -> Element<'a, Msg> {
    let ready = planner::dispatch_url(&state.form);
    let open = button(
        row![
            icons::view::<Msg>(Icon::ExternalLink, style::CYAN, 18.0),
            text("Open in SimBrief").size(size::LABEL),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .style(style::primary)
    .padding(style::pad(10.0, 16.0))
    .on_press_maybe(ready.is_ok().then_some(Msg::Open));

    let hint = match &ready {
        Err(e) => text(e.clone()).size(size::SMALL).color(style::AMBER),
        Ok(_) => text(
            "Check the plan on SimBrief and press Generate. wilco picks the new OFP up \
             by itself.",
        )
        .size(size::SMALL)
        .color(style::SUBTLE),
    };

    let mut body = column![row![open, hint.width(Length::Fill)]
        .spacing(14)
        .align_y(Vertical::Center)]
    .spacing(12);

    if let Some(status) = watch_line(state, ctx) {
        body = body.push(status);
    }

    // Prefile buttons whenever a loaded OFP carries the links.
    if let Some(b) = ctx.briefing {
        let mut files = Row::new().spacing(8).align_y(Vertical::Center);
        let mut any = false;
        for (network, link) in [
            (Network::Vatsim, &b.vatsim_prefile),
            (Network::Ivao, &b.ivao_prefile),
        ] {
            if link.is_some() {
                any = true;
                files = files.push(small_button(
                    Icon::Send,
                    &format!("File on {}", network.label()),
                    Some(Msg::Prefile(network)),
                ));
            }
        }
        if any {
            body = body.push(
                column![
                    files,
                    text(format!(
                        "Files the loaded OFP ({} {} → {}). The network's form opens filled \
                         in; check it and submit there.",
                        b.callsign, b.dep, b.arr
                    ))
                    .size(size::SMALL)
                    .color(style::FAINT),
                ]
                .spacing(6),
            );
        }
    }

    panel("Generate", body)
}

fn watch_line<'a>(state: &'a State, ctx: &Ctx<'a>) -> Option<Element<'a, Msg>> {
    let (colour, message, stop) = match &state.watch {
        Watch::Off if !ctx.has_username => (
            style::AMBER,
            "Set your SimBrief ID on the Flightplans tab so wilco can pick the new plan up."
                .to_string(),
            false,
        ),
        Watch::Off => return None,
        Watch::Waiting { started, error, .. } => {
            let mins = started.elapsed().as_secs() / 60;
            let mut m = format!(
                "Waiting for the new OFP on SimBrief… checking every {}s",
                planner::WATCH_INTERVAL.as_secs()
            );
            if mins > 0 {
                m.push_str(&format!(" ({mins} min so far)"));
            }
            if let Some(e) = error {
                m.push_str(&format!(". Last check failed: {e}"));
            }
            (style::CYAN, m, true)
        }
        Watch::Found => (
            style::GREEN,
            "New OFP picked up from SimBrief.".to_string(),
            false,
        ),
        Watch::TimedOut => (
            style::AMBER,
            "Stopped waiting after 20 minutes. Use Download or Load briefing once the plan is \
             generated."
                .to_string(),
            false,
        ),
    };
    let mut line = row![
        container(
            Space::new()
                .width(Length::Fixed(8.0))
                .height(Length::Fixed(8.0))
        )
        .style(style::lamp(colour)),
        text(message)
            .size(size::SMALL)
            .color(colour)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Vertical::Center);
    if stop {
        line = line.push(
            button(text("Stop").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(4.0, 8.0))
                .on_press(Msg::StopWatch),
        );
    }
    Some(line.into())
}

fn badge(label: String, colour: Color) -> Element<'static, Msg> {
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
