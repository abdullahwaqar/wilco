//! The Map tab: a toolbar with the X-Plane link, view controls and layers
//! over the map, and a readout of the aircraft underneath.

use iced::alignment::Vertical;
use iced::widget::text::Wrapping;
use iced::widget::{button, checkbox, column, container, pick_list, row, slider, text, Row, Space};
use iced::{Color, Element, Length};

use crate::app::Message;
use crate::charts::{self, Link};
use crate::live_map::{self, MapStyle, Msg, State};
use crate::style::{self, size};
use crate::traffic::{self, Selection};

pub fn tab<'a>(state: &'a State, feed: &'a charts::State) -> Element<'a, Message> {
    let (status, colour) = match &feed.link {
        Link::Off => ("X-Plane feed off".to_string(), style::LAMP_OFF),
        Link::Waiting => ("Waiting for X-Plane".to_string(), style::AMBER),
        Link::Live => ("Receiving".to_string(), style::GREEN),
        Link::Error(e) => (e.clone(), style::RED),
    };

    let toolbar = row![
        lamp(colour),
        text(status).size(size::SMALL).color(colour),
        checkbox(feed.live)
            .label("Show my aircraft")
            .on_toggle(|on| Message::Charts(charts::Msg::Live(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        checkbox(state.follow)
            .label("Follow")
            .on_toggle(|on| Message::Map(Msg::Follow(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        Space::new().width(Length::Fill).height(Length::Shrink),
        tool_button(
            "Aircraft",
            state
                .fix
                .is_some()
                .then_some(Message::Map(Msg::CenterAircraft)),
        ),
        tool_button(
            "Route",
            state.has_route().then_some(Message::Map(Msg::ShowRoute)),
        ),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let navaid_status: Element<'a, Message> = if !state.show_navaids {
        Space::new()
            .width(Length::Shrink)
            .height(Length::Shrink)
            .into()
    } else if state.navaids_loading {
        caption("Loading navaids…", style::SUBTLE)
    } else if let Some(e) = &state.navaid_error {
        caption(e, style::RED)
    } else if state.navaid_count == 0 {
        caption(
            "Shown along the route and around the aircraft",
            style::SUBTLE,
        )
    } else {
        caption(&format!("{} shown", state.navaid_count), style::SUBTLE)
    };

    let layers = row![
        text("Style").size(size::SMALL).color(style::SUBTLE),
        pick_list(MapStyle::ALL, Some(state.style), |s| Message::Map(
            Msg::Style(s)
        ))
        .text_size(size::SMALL)
        .padding(style::pad(4.0, 8.0))
        .style(style::select)
        .menu_style(style::select_menu),
        checkbox(state.show_fixes)
            .label("Route fixes")
            .on_toggle(|on| Message::Map(Msg::ShowFixes(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        checkbox(state.show_navaids)
            .label("Navaids")
            .on_toggle(|on| Message::Map(Msg::ShowNavaids(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        navaid_status,
        checkbox(state.traffic.on)
            .label("VATSIM")
            .on_toggle(|on| Message::Map(Msg::ShowVatsim(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        phase_toggle(state),
        vatsim_status(state),
        checkbox(state.airports.on)
            .label("Airport layouts")
            .on_toggle(|on| Message::Map(Msg::ShowAirports(on)))
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
        airport_status(state),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let body: Element<'a, Message> = match (state.map(), &state.error) {
        // Left-drag pans as well as map_iced's own middle-drag.
        (Some((map, id, generation)), _) => {
            let canvas: Element<'a, Message> =
                crate::drag_pan::left_drag_pan(map.canvas(id).map(move |command| {
                    Message::Map(Msg::Map(generation, Box::new(command.into())))
                }))
                .into();
            match crate::traffic_view::panel(&state.traffic) {
                Some(panel) => row![canvas, panel].into(),
                None => canvas,
            }
        }
        (None, Some(error)) => centred(text(error.as_str()).size(size::BODY).color(style::RED)),
        (None, None) => centred(text("Starting map…").size(size::BODY).color(style::SUBTLE)),
    };

    let readout: Element<'a, Message> = match (feed.live, state.fix) {
        (false, _) => text("Turn on “Show my aircraft” to see where you are.")
            .size(size::SMALL)
            .color(style::SUBTLE)
            .into(),
        (true, None) => text("Waiting for a position from X-Plane…")
            .size(size::SMALL)
            .color(style::SUBTLE)
            .into(),
        (true, Some(fix)) => row![
            readout_value("GS", format!("{:>3.0} kt", fix.ground_speed)),
            readout_value("HDG", format!("{:03.0}°", fix.heading.rem_euclid(360.0))),
            readout_value("POS", format_position(fix.lat, fix.lon)),
        ]
        .spacing(14)
        .align_y(Vertical::Center)
        .into(),
    };

    // Tight enough that readout, legend and button share one line in B612
    // at the default window width.
    let mut legend = row![].spacing(10).align_y(Vertical::Center);
    if let Some(label) = &state.route_label {
        legend = legend.push(key(live_map::ROUTE_COLOUR, label.clone()));
    }
    if state.has_track() {
        legend = legend.push(key(live_map::TRACK_COLOUR, "Flown".to_string()));
    }
    if state.traffic.on {
        use crate::vatsim::Group;
        if state.traffic.phase_colours {
            for (group, label) in [
                (Group::Ground, "Ground"),
                (Group::Departing, "Departing"),
                (Group::EnRoute, "En route"),
                (Group::Arriving, "Arriving"),
            ] {
                legend = legend.push(key(traffic::group_colour(group), label.to_string()));
            }
        } else {
            legend = legend
                .push(key(traffic::AIRBORNE_COLOUR, "Airborne".to_string()))
                .push(key(traffic::GROUND_COLOUR, "Ground".to_string()));
        }
        legend = legend
            .push(key(traffic::FIR_COLOUR, "FIR".to_string()))
            .push(key(traffic::UPPER_COLOUR, "UIR/FSS".to_string()))
            .push(key(traffic::APPROACH_COLOUR, "APP".to_string()));
    }

    let footer = row![
        readout,
        Space::new().width(Length::Fill).height(Length::Shrink),
        legend,
        button(
            text("Clear track")
                .size(size::SMALL)
                .wrapping(Wrapping::None)
        )
        .style(style::ghost)
        .padding(style::pad(4.0, 8.0))
        .on_press_maybe(state.has_track().then_some(Message::Map(Msg::ClearTrack))),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let mut header = column![toolbar, layers].spacing(10);
    if let Some(charts) = charts_row(state) {
        header = header.push(charts);
    }
    let mut sections = column![container(header).padding(style::pad(10.0, 14.0))];
    if let (Some(_), Some(error)) = (state.map(), &state.error) {
        sections = sections.push(
            container(text(error.as_str()).size(size::SMALL))
                .style(style::notice(style::RED))
                .padding(style::pad(6.0, 10.0))
                .width(Length::Fill),
        );
    }

    container(
        sections
            .push(
                container(body)
                    .style(style::canvas_well)
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .push(container(footer).padding(style::pad(8.0, 14.0)))
            .height(Length::Fill),
    )
    .style(style::stage)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn centred<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

fn tool_button(label: &'static str, on_press: Option<Message>) -> Element<'static, Message> {
    button(text(label).size(size::SMALL).wrapping(Wrapping::None))
        .style(style::secondary)
        .padding(style::pad(5.0, 10.0))
        .on_press_maybe(on_press)
        .into()
}

fn key(colour: Color, label: String) -> Element<'static, Message> {
    row![
        container(
            Space::new()
                .width(Length::Fixed(14.0))
                .height(Length::Fixed(3.0))
        )
        .style(style::swatch(colour)),
        text(label)
            .size(size::CAPTION)
            .color(style::SUBTLE)
            .wrapping(Wrapping::None),
    ]
    .spacing(6)
    .align_y(Vertical::Center)
    .into()
}

fn airport_status<'a>(state: &'a State) -> Element<'a, Message> {
    let layer = &state.airports;
    if !layer.on {
        return Space::new()
            .width(Length::Shrink)
            .height(Length::Shrink)
            .into();
    }
    if let Some(e) = &layer.error {
        return caption(e, style::RED);
    }
    if layer.loading {
        return caption("Reading X-Plane airports…", style::SUBTLE);
    }
    let shown: Vec<&str> = layer.shown().collect();
    if shown.is_empty() {
        caption("Zoom in on an airport", style::SUBTLE)
    } else {
        caption(&shown.join(" · "), style::SUBTLE)
    }
}

fn lamp(colour: Color) -> Element<'static, Message> {
    container(
        Space::new()
            .width(Length::Fixed(8.0))
            .height(Length::Fixed(8.0)),
    )
    .style(style::lamp(colour))
    .into()
}

fn readout_value(label: &'static str, value: String) -> Element<'static, Message> {
    row![
        text(label).size(size::CAPTION).color(style::SUBTLE),
        text(value)
            .size(size::SMALL)
            .font(style::NUMERIC)
            .color(style::TEXT),
    ]
    .spacing(6)
    .align_y(Vertical::Center)
    .into()
}

fn format_position(lat: f64, lon: f64) -> String {
    format!(
        "{:08.5}°{} {:09.5}°{}",
        lat.abs(),
        if lat >= 0.0 { 'N' } else { 'S' },
        lon.abs(),
        if lon >= 0.0 { 'E' } else { 'W' }
    )
}

fn caption<'a>(label: &str, colour: Color) -> Element<'a, Message> {
    text(label.to_string())
        .size(size::CAPTION)
        .color(colour)
        .into()
}

/// The charts laid on the map: a chip each (click to fly there, × to take
/// it off) and one opacity slider for all of them.
fn charts_row(state: &State) -> Option<Element<'_, Message>> {
    let mut chips = Row::new().spacing(6).align_y(Vertical::Center);
    let mut any = false;
    for (id, name, preparing) in state.charts() {
        any = true;
        let label = if preparing {
            format!("{name} …")
        } else {
            name.to_string()
        };
        chips = chips.push(
            row![
                button(text(label).size(size::SMALL))
                    .style(style::chip(false))
                    .padding(style::pad(4.0, 8.0))
                    .on_press(Message::Map(Msg::FocusChart(id.to_string()))),
                button(text("×").size(size::SMALL).wrapping(Wrapping::None))
                    .style(style::ghost)
                    .padding(style::pad(4.0, 6.0))
                    .on_press(Message::Map(Msg::RemoveChart(id.to_string()))),
            ]
            .spacing(0)
            .align_y(Vertical::Center),
        );
    }
    if !any {
        return None;
    }
    Some(
        row![
            text("Charts").size(size::SMALL).color(style::SUBTLE),
            chips,
            Space::new().width(Length::Fill).height(Length::Shrink),
            text("Opacity").size(size::SMALL).color(style::SUBTLE),
            slider(0.1..=1.0, state.chart_opacity, |v| {
                Message::Map(Msg::ChartOpacity(v))
            })
            .step(0.05_f32)
            .width(Length::Fixed(140.0)),
            text(format!("{:.0}%", state.chart_opacity * 100.0))
                .size(size::SMALL)
                .font(style::NUMERIC)
                .color(style::MUTED)
                .width(Length::Fixed(40.0)),
        ]
        .spacing(12)
        .align_y(Vertical::Center)
        .into(),
    )
}

/// Aircraft by flight phase instead of air/ground, while the layer is on.
fn phase_toggle(state: &State) -> Element<'_, Message> {
    if !state.traffic.on {
        return Space::new()
            .width(Length::Shrink)
            .height(Length::Shrink)
            .into();
    }
    checkbox(state.traffic.phase_colours)
        .label("Phases")
        .on_toggle(|on| Message::Map(Msg::PhaseColours(on)))
        .size(16)
        .text_size(size::BODY)
        .style(style::toggle)
        .into()
}

/// What the VATSIM layer is showing, or why it isn't.
fn vatsim_status(state: &State) -> Element<'_, Message> {
    let layer = &state.traffic;
    if !layer.on {
        return Space::new()
            .width(Length::Shrink)
            .height(Length::Shrink)
            .into();
    }
    if let Some(e) = &layer.error {
        return caption(e, style::RED);
    }
    let s = layer.summary;
    if layer.feed().is_none() {
        return caption("Loading VATSIM…", style::SUBTLE);
    }
    let mut line = format!(
        "{} pilots · {} airports · {} sectors",
        s.pilots, s.airports, s.areas
    );
    if layer.spy_loading {
        line.push_str(" · loading sector boundaries…");
    }
    let mut out = row![caption(&line, style::SUBTLE)]
        .spacing(8)
        .align_y(Vertical::Center);
    if let Some(e) = &layer.spy_error {
        // Traffic still works without sectors; say why they're missing.
        out = out.push(caption(e, style::RED));
    } else if !layer.has_spy() && !layer.spy_loading && s.unplaced > 0 && s.airports == 0 {
        out = out.push(caption(
            "download codes in Code lookup to place ATC",
            style::SUBTLE,
        ));
    }
    if s.area > 0 {
        out = out.push(
            button(
                text(format!("{} centre", s.area))
                    .size(size::CAPTION)
                    .wrapping(Wrapping::None),
            )
            .style(style::chip(layer.selection == Some(Selection::Centres)))
            .padding(style::pad(2.0, 8.0))
            .on_press(Message::Map(Msg::Select(Selection::Centres))),
        );
    }
    out.into()
}
