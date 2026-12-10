//! The Charts tab: ChartFox sign-in, the chart list for an airport, and a
//! pan/zoom chart viewer that draws the X-Plane aircraft on top of
//! georeferenced charts.

use std::cell::Cell;

use iced::alignment::{Horizontal, Vertical};
use iced::widget::canvas::{self, Canvas, Frame, Geometry, Path, Stroke, Text};
use iced::widget::text::Wrapping;
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, text_input, tooltip, Column, Space,
};
use iced::{
    keyboard, mouse, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme, Vector,
};

use crate::annotate::{self, Ink, Kind, Pt, Tool};
use crate::chartfox::{self, Category};
use crate::charts::{Camera, Link, Msg, Open, State, LIST_ID, MAX_SCALE, MIN_SCALE};
use crate::icons::{self, Icon};
use crate::style::{self, size};

const SIDEBAR_WIDTH: f32 = 312.0;

/// `airports` are quick picks like ("DEP", "KLGA") from the loaded plan.
/// `on_map` says whether the open chart is laid on the live map.
pub fn tab<'a>(
    state: &'a State,
    airports: Vec<(&'static str, String)>,
    on_map: bool,
) -> Element<'a, Msg> {
    row![sidebar(state, airports), stage(state, on_map)]
        .spacing(12)
        .height(Length::Fill)
        .into()
}

// ---------------------------------------------------------------------------
// Sidebar

fn sidebar<'a>(state: &'a State, airports: Vec<(&'static str, String)>) -> Element<'a, Msg> {
    let body: Element<'a, Msg> = if !state.signed_in() {
        connect_card(state)
    } else {
        chart_picker(state, airports)
    };

    // The X-Plane block always sits at the foot of the panel. The chart list
    // already fills the height; the short sign-in card needs a spacer.
    let mut sections = column![body].spacing(24).height(Length::Fill);
    if !state.signed_in() {
        sections = sections.push(Space::new().width(Length::Shrink).height(Length::Fill));
    }
    sections = sections.push(xplane_section(state));
    if state.signed_in() {
        sections = sections.push(
            row![
                text("Signed in to ChartFox")
                    .size(size::SMALL)
                    .color(style::SUBTLE)
                    .width(Length::Fill),
                button(text("Sign out").size(size::SMALL).wrapping(Wrapping::None))
                    .style(style::ghost)
                    .padding(style::pad(4.0, 8.0))
                    .on_press(Msg::SignOut),
            ]
            .align_y(Vertical::Center),
        );
    }

    container(sections)
        .style(style::panel)
        .padding(16)
        .width(Length::Fixed(SIDEBAR_WIDTH))
        .height(Length::Fill)
        .into()
}

fn connect_card(state: &State) -> Element<'_, Msg> {
    let explainer = if state.has_client_id() {
        "Sign in with your ChartFox account to browse airport charts. \
         Your browser opens, you approve wilco, and you come straight back."
    } else {
        "wilco needs a ChartFox client ID before it can sign you in. \
         Request one from ChartFox, then paste it here."
    };

    // Groups sit 20px apart, items inside a group 6–8px apart, so the card
    // reads as intro / fields / action rather than one even list.
    let intro = column![
        row![
            icons::view::<Msg>(Icon::Map, style::CYAN, 20.0),
            text("Charts from ChartFox")
                .size(size::VALUE)
                .color(style::TEXT),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
        text(explainer).size(size::BODY).color(style::MUTED),
    ]
    .spacing(8);

    let fields = column![
        column![
            eyebrow("Client ID"),
            text_input("paste your ChartFox client ID", &state.client_id)
                .on_input(Msg::ClientId)
                .padding(style::pad(8.0, 10.0))
                .size(size::BODY)
                .style(style::input),
        ]
        .spacing(6),
        column![
            eyebrow("redirect port"),
            text_input("47219", &state.redirect_port)
                .on_input(Msg::RedirectPort)
                .padding(style::pad(8.0, 10.0))
                .size(size::BODY)
                .width(Length::Fixed(96.0))
                .style(style::input),
            text(format!(
                "Register http://127.0.0.1:{}/callback as the redirect URI.",
                state.port()
            ))
            .size(size::CAPTION)
            .color(style::SUBTLE),
        ]
        .spacing(6),
    ]
    .spacing(12);

    let sign_in = button(
        row![
            icons::view::<Msg>(Icon::User, style::CYAN, 18.0),
            text(if state.signing_in {
                "Waiting for browser…"
            } else {
                "Sign in to ChartFox"
            })
            .size(size::LABEL),
        ]
        .spacing(7)
        .align_y(Vertical::Center),
    )
    .style(style::primary)
    .padding(style::pad(10.0, 16.0))
    .width(Length::Fill)
    .on_press_maybe((state.has_client_id() && !state.signing_in).then_some(Msg::SignIn));

    let get_id = button(
        row![
            text("Get a client ID").size(size::SMALL),
            icons::view::<Msg>(Icon::ArrowRight, style::MUTED, 14.0),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::secondary)
    .padding(style::pad(6.0, 10.0));

    let mut stack = column![
        intro,
        fields,
        column![sign_in, get_id.on_press(Msg::OpenDevelopers)].spacing(8),
    ]
    .spacing(20);

    if let Some(error) = &state.error {
        stack = stack.push(error_line(error));
    }

    stack.into()
}

fn chart_picker<'a>(state: &'a State, airports: Vec<(&'static str, String)>) -> Element<'a, Msg> {
    let can_search = !state.list_busy && state.icao.len() >= 3;
    let search = row![
        text_input("ICAO", &state.icao)
            .on_input(Msg::Icao)
            .on_submit_maybe(can_search.then_some(Msg::Search))
            .padding(style::pad(8.0, 10.0))
            .size(size::LABEL)
            .width(Length::Fill)
            .style(style::input),
        button(
            text(if state.list_busy {
                "Finding…"
            } else {
                "Find charts"
            })
            .size(size::BODY)
        )
        .style(style::primary)
        .padding(style::pad(8.0, 12.0))
        .on_press_maybe(can_search.then_some(Msg::Search)),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let mut head = column![eyebrow("airport"), search].spacing(6);

    if !airports.is_empty() {
        let mut picks = row![].spacing(6);
        for (label, icao) in airports {
            let active = state.list_icao == icao;
            picks = picks.push(
                button(
                    row![
                        text(label).size(size::CAPTION).color(if active {
                            style::TEXT
                        } else {
                            style::SUBTLE
                        }),
                        text(icao.clone()).size(size::SMALL),
                    ]
                    .spacing(5)
                    .align_y(Vertical::Center),
                )
                .style(style::chip(active))
                .padding(style::pad(5.0, 8.0))
                .on_press(Msg::QuickAirport(icao)),
            );
        }
        head = head.push(picks);
    }

    let mut stack = column![head].spacing(16).height(Length::Fill);

    if let Some(error) = &state.error {
        stack = stack.push(error_line(error));
    }

    if state.list.is_empty() {
        let hint = if state.list_busy {
            "Asking ChartFox…"
        } else {
            "Enter an airport and find its charts. Charts marked GEO can show your aircraft."
        };
        stack = stack.push(text(hint).size(size::BODY).color(style::MUTED));
        return stack.into();
    }

    stack = stack.push(filter_bar(state));

    let mut list = Column::new().spacing(16);
    let mut shown = 0;
    for category in Category::ORDER {
        let entries: Vec<_> = state.shown().filter(|c| c.category == category).collect();
        if entries.is_empty() {
            continue;
        }
        shown += entries.len();
        let mut group = Column::new().spacing(2);
        // With one category picked, its tab already says what this is.
        if state.filter.category.is_none() {
            group = group.push(
                container(
                    text(format!("{} · {}", category.label(), entries.len()))
                        .size(size::CAPTION)
                        .color(style::category(category)),
                )
                .padding(iced::Padding {
                    bottom: 4.0,
                    ..style::pad(0.0, 8.0)
                }),
            );
        }
        for entry in entries {
            group = group.push(chart_row(state, entry));
        }
        list = list.push(group);
    }

    if shown == 0 {
        return stack
            .push(
                column![
                    text("No charts match.")
                        .size(size::BODY)
                        .color(style::MUTED),
                    button(
                        text("Show all charts")
                            .size(size::SMALL)
                            .wrapping(Wrapping::None)
                    )
                    .style(style::secondary)
                    .padding(style::pad(6.0, 10.0))
                    .on_press(Msg::ClearFilter),
                ]
                .spacing(10),
            )
            .into();
    }

    stack
        .push(
            scrollable(list)
                .id(iced::widget::Id::new(LIST_ID))
                .height(Length::Fill)
                .direction(style::gutter())
                .style(style::scroller),
        )
        .into()
}

/// Search box, category tabs and the GEO switch above the chart list.
fn filter_bar(state: &State) -> Element<'_, Msg> {
    let filter = &state.filter;

    let mut search = row![text_input("Search name, runway or type", &filter.query)
        .on_input(Msg::Query)
        .on_submit(Msg::OpenFirst)
        .padding(style::pad(8.0, 10.0))
        .size(size::BODY)
        .width(Length::Fill)
        .style(style::input)]
    .spacing(6)
    .align_y(Vertical::Center);
    if !filter.query.is_empty() {
        search = search.push(tool(Icon::X, Some(Msg::Query(String::new()))));
    }

    // Tabs stay put while typing; only their counts follow the search.
    let matching = state.list.iter().filter(|c| filter.admits(c)).count();
    let mut tabs = row![category_tab(None, matching, filter.category.is_none())].spacing(4);
    for category in Category::ORDER {
        if state.list.iter().any(|c| c.category == category) {
            let count = state
                .list
                .iter()
                .filter(|c| c.category == category && filter.admits(c))
                .count();
            tabs = tabs.push(category_tab(
                Some(category),
                count,
                filter.category == Some(category),
            ));
        }
    }

    let summary = row![
        text(format!(
            "{} of {} charts",
            state.shown().count(),
            state.list.len()
        ))
        .size(size::CAPTION)
        .color(style::SUBTLE)
        .width(Length::Fill),
        checkbox(filter.geo_only)
            .label("GEO only")
            .on_toggle(Msg::GeoOnly)
            .size(14)
            .spacing(6)
            .text_size(size::SMALL)
            .style(style::toggle),
    ]
    .align_y(Vertical::Center);

    column![search, tabs, summary].spacing(8).into()
}

fn category_tab(category: Option<Category>, count: usize, selected: bool) -> Element<'static, Msg> {
    let accent = category.map_or(style::TEXT, style::category);
    button(
        column![
            text(category.map_or("ALL", Category::short))
                .size(size::CAPTION)
                .color(if count == 0 { style::FAINT } else { accent }),
            text(count.to_string()).size(size::SMALL),
        ]
        .spacing(1)
        .width(Length::Fill)
        .align_x(Horizontal::Center),
    )
    .style(style::chip(selected))
    .padding(style::pad(5.0, 0.0))
    .width(Length::Fill)
    .on_press(Msg::Category(category))
    .into()
}

fn chart_row<'a>(state: &'a State, entry: &'a chartfox::ChartEntry) -> Element<'a, Msg> {
    let selected = state.selected.as_deref() == Some(entry.id.as_str());
    let loading = state.loading.as_deref() == Some(entry.id.as_str());
    let accent = style::category(entry.category);

    // The name takes its colour from the button, so it brightens on hover.
    let mut title = column![text(&entry.name).size(size::BODY)]
        .spacing(2)
        .width(Length::Fill);
    if loading {
        title = title.push(text("Loading…").size(size::CAPTION).color(style::CYAN));
    } else if !entry.code.is_empty() && entry.code != entry.name {
        title = title.push(text(&entry.code).size(size::CAPTION).color(style::SUBTLE));
    }

    let mut line = row![container(
        Space::new()
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(18.0))
    )
    .style(style::swatch(accent))]
    .spacing(8)
    .align_y(Vertical::Center);
    if let Some(runway) = &entry.runway {
        // One width for single runways, so the names line up.
        let width = if runway.contains('/') {
            Length::Shrink
        } else {
            Length::Fixed(36.0)
        };
        line = line.push(
            container(text(runway).size(size::CAPTION).color(accent))
                .style(style::badge(accent))
                .padding(style::pad(1.0, 5.0))
                .width(width)
                .align_x(Horizontal::Center),
        );
    }
    line = line.push(title);
    if entry.georeferenced {
        line = line.push(geo_badge());
    }

    button(line)
        .style(style::list_row(selected))
        .padding(style::pad(7.0, 8.0))
        .width(Length::Fill)
        .on_press(Msg::Select(entry.clone()))
        .into()
}

fn xplane_section(state: &State) -> Element<'_, Msg> {
    let (status, colour) = match &state.link {
        Link::Off => ("Off".to_string(), style::LAMP_OFF),
        Link::Waiting => ("Waiting for X-Plane".to_string(), style::AMBER),
        Link::Live => ("Receiving".to_string(), style::GREEN),
        Link::Error(e) => (e.clone(), style::RED),
    };

    let mut stack = column![
        row![
            eyebrow("X-Plane position"),
            Space::new().width(Length::Fill).height(Length::Shrink),
            lamp(colour),
            text(status).size(size::SMALL).color(colour),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
        checkbox(state.live)
            .label("Show my aircraft on charts")
            .on_toggle(Msg::Live)
            .size(16)
            .text_size(size::BODY)
            .style(style::toggle),
    ]
    .spacing(10);

    let host = text_input(crate::xplane::DEFAULT_HOST, &state.xp_host)
        .padding(style::pad(6.0, 8.0))
        .size(size::SMALL)
        .width(Length::Fill)
        .style(style::input);
    let port = text_input("49000", &state.xp_port)
        .padding(style::pad(6.0, 8.0))
        .size(size::SMALL)
        .width(Length::Fixed(72.0))
        .style(style::input);
    // Address changes only take while the feed is off, so a half-typed IP
    // never restarts the socket mid-taxi.
    let (host, port) = if state.live {
        (host, port)
    } else {
        (host.on_input(Msg::XpHost), port.on_input(Msg::XpPort))
    };
    stack = stack.push(
        row![
            column![caption("sim address"), host]
                .spacing(4)
                .width(Length::Fill),
            column![caption("udp port"), port].spacing(4),
        ]
        .spacing(8),
    );
    stack.into()
}

// ---------------------------------------------------------------------------
// Stage

fn stage(state: &State, on_map: bool) -> Element<'_, Msg> {
    let Some(open) = &state.open else {
        let message = if state.loading.is_some() {
            "Loading chart…"
        } else if state.signed_in() {
            "Pick a chart from the list."
        } else {
            "Sign in to ChartFox to load charts."
        };
        return container(
            column![
                icons::view::<Msg>(Icon::Map, style::FAINT, 40.0),
                text(message).size(size::BODY).color(style::MUTED),
            ]
            .spacing(12)
            .align_x(Horizontal::Center),
        )
        .style(style::stage)
        .center(Length::Fill)
        .into();
    };

    let georef = open.chart.georef.is_some();
    let can_follow = state.aircraft_on_chart().is_some();

    let title = column![
        text(&open.chart.name).size(size::VALUE).color(style::TEXT),
        text(if open.chart.source.is_empty() {
            chartfox::CREDIT.to_string()
        } else {
            // Non-breaking spaces keep "· © NATS" together when the line wraps.
            format!(
                "{}\u{a0}· {}",
                chartfox::CREDIT,
                open.chart.source.replace("© ", "©\u{a0}")
            )
        })
        .size(size::CAPTION)
        .color(style::SUBTLE),
    ]
    .spacing(2)
    .width(Length::Fill);

    let toolbar = row![
        title,
        if state.loading.is_some() {
            Element::from(text("Loading chart…").size(size::SMALL).color(style::CYAN))
        } else {
            Space::new()
                .width(Length::Shrink)
                .height(Length::Shrink)
                .into()
        },
        tooltip(
            tool_toggle(
                Icon::Layers,
                "On map",
                on_map,
                georef.then_some(Msg::OverlayOnMap),
            ),
            container(
                text(if georef {
                    "Lay this chart on the Map tab, under your aircraft and route"
                } else {
                    "Only charts with a GEO badge can go on the map"
                })
                .size(size::SMALL),
            )
            .style(style::tooltip_box)
            .padding(style::pad(6.0, 8.0)),
            tooltip::Position::Bottom,
        ),
        tool_toggle(
            Icon::Pen,
            "Draw",
            state.book.tool.is_some(),
            Some(Msg::Tool(match state.book.tool {
                Some(_) => None,
                None => Some(Tool::Route),
            })),
        ),
        tool_toggle(
            Icon::Crosshair,
            "Follow",
            state.follow,
            can_follow.then_some(Msg::Follow(!state.follow)),
        ),
        row![
            tool(
                Icon::Minus,
                (state.camera.scale > MIN_SCALE).then_some(Msg::ZoomOut)
            ),
            container(
                text(format!("{:.0}%", state.camera.scale * 100.0))
                    .size(size::SMALL)
                    .font(style::NUMERIC)
                    .color(style::MUTED)
            )
            .width(Length::Fixed(52.0))
            .align_x(Horizontal::Center),
            tool(
                Icon::Plus,
                (state.camera.scale < MAX_SCALE).then_some(Msg::ZoomIn)
            ),
            tool(Icon::Maximize, Some(Msg::Fit)),
        ]
        .spacing(2)
        .align_y(Vertical::Center),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    // Three layers: an empty base, then the sheet, then the overlay. Stack
    // gives every child after the first its own layer clipped to the well,
    // which keeps the zoomed chart inside its frame and draws the aircraft
    // above the image (inside one canvas, images paint over paths).
    let canvas = iced::widget::stack![
        Space::new().width(Length::Fill).height(Length::Fill),
        Canvas::new(Viewer::new(state, open, Layer::Sheet))
            .width(Length::Fill)
            .height(Length::Fill),
        Canvas::new(Viewer::new(state, open, Layer::Overlay))
            .width(Length::Fill)
            .height(Length::Fill),
    ];

    let readout: Element<'_, Msg> = match (state.live, state.fix) {
        (false, _) => text("Turn on “Show my aircraft” to see where you are.")
            .size(size::SMALL)
            .color(style::SUBTLE)
            .into(),
        (true, None) => text("Waiting for a position from X-Plane…")
            .size(size::SMALL)
            .color(style::SUBTLE)
            .into(),
        (true, Some(fix)) => {
            let mut line = row![
                readout_value("GS", format!("{:>3.0} kt", fix.ground_speed)),
                readout_value("HDG", format!("{:03.0}°", fix.heading.rem_euclid(360.0))),
                readout_value("POS", format_position(fix.lat, fix.lon)),
            ]
            .spacing(18)
            .align_y(Vertical::Center);
            if !georef {
                line = line.push(
                    text("ChartFox has no georeference for this chart, so your aircraft can't be placed on it. Only charts with a GEO badge can show it.")
                        .size(size::SMALL)
                        .color(style::AMBER),
                );
            } else if !can_follow {
                line = line.push(
                    text("Aircraft is off this chart.")
                        .size(size::SMALL)
                        .color(style::AMBER),
                );
            }
            line.into()
        }
    };

    let footer = row![
        readout,
        Space::new().width(Length::Fill).height(Length::Shrink),
        button(
            text("Clear trail")
                .size(size::SMALL)
                .wrapping(Wrapping::None)
        )
        .style(style::ghost)
        .padding(style::pad(4.0, 8.0))
        .on_press_maybe((!state.trail.is_empty()).then_some(Msg::ClearTrail)),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let mut header = column![toolbar].spacing(10);
    if let Some(tool) = state.book.tool {
        header = header.push(drawing_bar(state, tool));
    }

    container(
        column![
            container(header).padding(style::pad(10.0, 14.0)),
            container(canvas)
                .style(style::canvas_well)
                .width(Length::Fill)
                .height(Length::Fill),
            container(footer).padding(style::pad(8.0, 14.0)),
        ]
        .height(Length::Fill),
    )
    .style(style::stage)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Second toolbar row, shown while drawing.
fn drawing_bar(state: &State, tool_now: Tool) -> Element<'_, Msg> {
    let pick =
        |icon, label, tool| tool_toggle(icon, label, tool_now == tool, Some(Msg::Tool(Some(tool))));
    let inks = Ink::ALL.into_iter().fold(row![].spacing(4), |r, ink| {
        r.push(
            button(
                container(
                    Space::new()
                        .width(Length::Fixed(14.0))
                        .height(Length::Fixed(14.0)),
                )
                .style(style::swatch(style::ink(ink))),
            )
            .style(style::chip(state.book.ink == ink))
            .padding(7)
            .on_press(Msg::Ink(ink)),
        )
    });
    let hint = match tool_now {
        Tool::Route => "Click along the taxiways. Double-click or Esc ends the route.",
        Tool::Pen => "Drag to draw.",
        Tool::Highlighter => "Drag along a taxiway to mark it.",
        Tool::Eraser => "Click or drag over a drawing to remove it.",
    };
    column![
        row![
            pick(Icon::Route, "Route", Tool::Route),
            pick(Icon::Pen, "Pen", Tool::Pen),
            pick(Icon::Highlighter, "Highlight", Tool::Highlighter),
            pick(Icon::Eraser, "Erase", Tool::Eraser),
            Space::new()
                .width(Length::Fixed(6.0))
                .height(Length::Shrink),
            inks,
            Space::new().width(Length::Fill).height(Length::Shrink),
            tool(Icon::Undo2, state.book.can_undo().then_some(Msg::Undo)),
            tool(Icon::Redo2, state.book.can_redo().then_some(Msg::Redo)),
            tool(
                Icon::Trash2,
                (!state.book.strokes().is_empty()).then_some(Msg::ClearDrawings),
            ),
        ]
        .spacing(4)
        .align_y(Vertical::Center),
        text(format!("{hint} Right-drag pans, scroll zooms."))
            .size(size::CAPTION)
            .color(style::SUBTLE),
    ]
    .spacing(6)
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

fn readout_value(label: &'static str, value: String) -> Element<'static, Msg> {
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

fn tool(icon: Icon, on_press: Option<Msg>) -> Element<'static, Msg> {
    let colour = if on_press.is_some() {
        style::MUTED
    } else {
        style::FAINT
    };
    button(icons::view::<Msg>(icon, colour, 16.0))
        .style(style::secondary)
        .padding(7)
        .on_press_maybe(on_press)
        .into()
}

fn tool_toggle(
    icon: Icon,
    label: &'static str,
    on: bool,
    on_press: Option<Msg>,
) -> Element<'static, Msg> {
    let enabled = on_press.is_some();
    let colour = match (on, enabled) {
        (_, false) => style::FAINT,
        (true, true) => Color::WHITE,
        (false, true) => style::MUTED,
    };
    button(
        row![
            icons::view::<Msg>(icon, colour, 16.0),
            text(label).size(size::SMALL).color(colour),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::chip(on && enabled))
    .padding(style::pad(6.0, 10.0))
    .on_press_maybe(on_press)
    .into()
}

fn geo_badge() -> Element<'static, Msg> {
    container(text("GEO").size(size::CAPTION).color(style::GREEN))
        .style(style::badge(style::GREEN))
        .padding(style::pad(1.0, 5.0))
        .into()
}

fn eyebrow(label: &str) -> Element<'static, Msg> {
    text(style::sentence_case(label))
        .size(size::SMALL)
        .color(style::SUBTLE)
        .into()
}

fn caption(label: &str) -> Element<'static, Msg> {
    text(label.to_string())
        .size(size::CAPTION)
        .color(style::SUBTLE)
        .into()
}

fn lamp(colour: Color) -> Element<'static, Msg> {
    container(
        Space::new()
            .width(Length::Fixed(8.0))
            .height(Length::Fixed(8.0)),
    )
    .style(style::lamp(colour))
    .into()
}

fn error_line(error: &str) -> Element<'_, Msg> {
    container(text(error).size(size::SMALL))
        .style(style::notice(style::RED))
        .padding(style::pad(8.0, 10.0))
        .width(Length::Fill)
        .into()
}

// ---------------------------------------------------------------------------
// Canvas

/// Aircraft as the canvas needs it: chart-pixel position and a second point
/// along the nose, so the heading follows whatever rotation the chart has.
#[derive(Clone, Copy)]
struct Aircraft {
    at: (f32, f32),
    nose: (f32, f32),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// The chart image only. Never takes input.
    Sheet,
    /// Drawings, trail, aircraft and pointer readout, plus all pan/zoom input.
    Overlay,
}

struct Viewer<'a> {
    open: &'a Open,
    layer: Layer,
    camera: Camera,
    aircraft: Option<Aircraft>,
    trail: Vec<(f32, f32)>,
    book: &'a annotate::Book,
}

impl<'a> Viewer<'a> {
    fn new(state: &'a State, open: &'a Open, layer: Layer) -> Self {
        let mut aircraft = None;
        let mut trail = Vec::new();
        if let (Layer::Overlay, Some(georef)) = (layer, open.chart.georef) {
            let (w, h) = (open.chart.width as f64, open.chart.height as f64);
            let aspect = w / h;
            let px = |lat: f64, lon: f64| {
                let p = georef.to_chart(lat, lon, aspect);
                ((p.x * w) as f32, (p.y * h) as f32)
            };
            if let Some(fix) = state.fix.filter(|_| state.live) {
                let (nlat, nlon) = crate::georef::offset(fix.lat, fix.lon, fix.heading, 40.0);
                aircraft = Some(Aircraft {
                    at: px(fix.lat, fix.lon),
                    nose: px(nlat, nlon),
                });
            }
            trail = state.trail.iter().map(|&(lat, lon)| px(lat, lon)).collect();
        }
        Self {
            open,
            layer,
            camera: state.camera,
            aircraft,
            trail,
            book: &state.book,
        }
    }

    fn chart_size(&self) -> Size {
        Size::new(self.open.chart.width as f32, self.open.chart.height as f32)
    }

    /// Screen pixels per chart pixel at `scale`, for a viewport of `bounds`.
    fn zoom(&self, bounds: Size, scale: f32) -> f32 {
        let chart = self.chart_size();
        let fit = (bounds.width / chart.width).min(bounds.height / chart.height) * 0.96;
        fit * scale
    }

    fn center(&self) -> (f32, f32) {
        let chart = self.chart_size();
        self.camera
            .center
            .unwrap_or((chart.width / 2.0, chart.height / 2.0))
    }

    fn to_screen(&self, bounds: Size, p: (f32, f32)) -> Point {
        let zoom = self.zoom(bounds, self.camera.scale);
        let (cx, cy) = self.center();
        Point::new(
            bounds.width / 2.0 + (p.0 - cx) * zoom,
            bounds.height / 2.0 + (p.1 - cy) * zoom,
        )
    }

    fn to_chart(&self, bounds: Size, p: Point) -> (f32, f32) {
        let zoom = self.zoom(bounds, self.camera.scale);
        let (cx, cy) = self.center();
        (
            cx + (p.x - bounds.width / 2.0) / zoom,
            cy + (p.y - bounds.height / 2.0) / zoom,
        )
    }

    /// Screen point as fractions of the chart, the unit drawings use.
    fn to_fraction(&self, bounds: Size, p: Point) -> Pt {
        let (x, y) = self.to_chart(bounds, p);
        let chart = self.chart_size();
        (x / chart.width, y / chart.height)
    }

    /// Screen pixels as a fraction of chart height at the current zoom.
    fn reach(&self, bounds: Size, pixels: f32) -> f32 {
        pixels / (self.zoom(bounds, self.camera.scale) * self.chart_size().height)
    }

    fn draw_stroke(&self, frame: &mut Frame, kind: Kind, ink: Ink, width: f32, points: &[Pt]) {
        let size = frame.size();
        let chart = self.chart_size();
        let screen: Vec<Point> = points
            .iter()
            .map(|&(x, y)| self.to_screen(size, (x * chart.width, y * chart.height)))
            .collect();
        let Some((&first, rest)) = screen.split_first() else {
            return;
        };
        // Freehand ink is part of the chart and scales with it; routes stay
        // readable at any zoom.
        let scaled = width * chart.height * self.zoom(size, self.camera.scale);
        let (width, colour) = match kind {
            Kind::Route => (ROUTE_WIDTH, style::ink(ink)),
            Kind::Pen => (scaled.max(1.5), style::ink(ink)),
            Kind::Highlighter => (
                scaled.max(4.0),
                Color {
                    a: 0.38,
                    ..style::ink(ink)
                },
            ),
        };
        if rest.is_empty() {
            frame.fill(&Path::circle(first, width / 2.0), colour);
            return;
        }
        let path = Path::new(|b| {
            b.move_to(first);
            for &p in rest {
                b.line_to(p);
            }
        });
        let line = |width, colour| {
            Stroke::default()
                .with_width(width)
                .with_color(colour)
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round)
        };
        if kind == Kind::Route {
            frame.stroke(
                &path,
                line(
                    width + 3.0,
                    Color {
                        a: 0.8,
                        ..Color::WHITE
                    },
                ),
            );
        }
        frame.stroke(&path, line(width, colour));
    }

    /// Start dot and direction arrow of a route.
    fn draw_route_ends(&self, frame: &mut Frame, ink: Ink, points: &[Pt]) {
        let size = frame.size();
        let chart = self.chart_size();
        let at = |&(x, y): &Pt| self.to_screen(size, (x * chart.width, y * chart.height));
        let Some(start) = points.first().map(at) else {
            return;
        };
        frame.fill(&Path::circle(start, 7.0), Color::WHITE);
        frame.fill(&Path::circle(start, 5.0), style::ink(ink));
        if let [.., before, last] = points {
            let (before, tip) = (at(before), at(last));
            let heading = (tip.x - before.x).atan2(before.y - tip.y);
            let (s, c) = heading.sin_cos();
            let pt = |x: f32, y: f32| Point::new(tip.x + x * c - y * s, tip.y + x * s + y * c);
            let head = Path::new(|b| {
                b.move_to(pt(0.0, -12.0));
                b.line_to(pt(9.0, 6.0));
                b.line_to(pt(-9.0, 6.0));
                b.close();
            });
            frame.stroke(
                &head,
                Stroke::default()
                    .with_width(3.0)
                    .with_color(Color::WHITE)
                    .with_line_join(canvas::LineJoin::Round),
            );
            frame.fill(&head, style::ink(ink));
        }
    }

    /// The saved strokes. Depends only on the page and the view, so it is
    /// drawn into a cache and reused while those stay put.
    fn draw_saved(&self, frame: &mut Frame) {
        for s in self.book.strokes() {
            self.draw_stroke(frame, s.kind, s.ink, s.width, &s.points);
            if s.kind == Kind::Route {
                self.draw_route_ends(frame, s.ink, &s.points);
            }
        }
    }

    /// What follows the pointer: the leg the next route click would add and
    /// a freehand stroke still being drawn.
    fn draw_pending(&self, frame: &mut Frame, gesture: &Gesture, cursor: Option<Point>) {
        let size = frame.size();
        if let (true, Some(Tool::Route), Some(p), Some(s)) = (
            self.book.route_open(),
            self.book.tool,
            cursor,
            self.book.strokes().last(),
        ) {
            if let Some(&last) = s.points.last() {
                self.draw_stroke(
                    frame,
                    s.kind,
                    s.ink,
                    s.width,
                    &[last, self.to_fraction(size, p)],
                );
            }
        }
        if let Gesture::Ink { stroke, .. } = gesture {
            self.draw_stroke(frame, stroke.kind, stroke.ink, stroke.width, &stroke.points);
        }
    }

    /// Everything the cached strokes depend on.
    fn saved_key(&self, size: Size) -> SavedKey {
        SavedKey {
            size,
            scale: self.camera.scale,
            center: self.center(),
            revision: self.book.revision(),
        }
    }
}

/// On-screen widths, in pixels. Pen and highlighter are converted to chart
/// units when the stroke starts.
const ROUTE_WIDTH: f32 = 4.5;
const PEN_WIDTH: f32 = 3.0;
const HIGHLIGHTER_WIDTH: f32 = 16.0;
/// How close a click must land to count as "on" something.
const ERASER_REACH: f32 = 8.0;
const DOUBLE_CLICK_REACH: f32 = 6.0;
/// Freehand points closer together than this are dropped.
const INK_SPACING: f32 = 2.0;

/// Per-canvas state that survives between frames.
#[derive(Default)]
pub struct Memo {
    gesture: Gesture,
    /// Tessellated saved strokes, valid for `saved_for`.
    saved: canvas::Cache,
    saved_for: Cell<Option<SavedKey>>,
}

#[derive(Clone, Copy, PartialEq)]
struct SavedKey {
    size: Size,
    scale: f32,
    center: (f32, f32),
    revision: u64,
}

/// What the held mouse button is doing.
#[derive(Default)]
pub enum Gesture {
    #[default]
    None,
    Pan {
        button: mouse::Button,
        start: Point,
        center: (f32, f32),
    },
    Ink {
        chart: String,
        last: Point,
        stroke: annotate::Stroke,
    },
    Erase,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Ignored,
    Captured,
}

impl Viewer<'_> {
    fn react(
        &self,
        memo: &mut Memo,
        event: canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> (Status, Option<Msg>) {
        if self.layer == Layer::Sheet {
            return (Status::Ignored, None);
        }
        let size = bounds.size();
        let gesture = &mut memo.gesture;

        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(p) = cursor.position_in(bounds) else {
                    return (Status::Ignored, None);
                };
                // One gesture at a time: a second button must not cut a
                // stroke short.
                if !matches!(gesture, Gesture::None) {
                    return (Status::Captured, None);
                }
                let at = self.to_fraction(size, p);
                let (kind, width) = match (button, self.book.tool) {
                    (mouse::Button::Left, Some(Tool::Route)) => {
                        let radius = self.reach(size, DOUBLE_CLICK_REACH);
                        return (Status::Captured, Some(Msg::RoutePoint { at, radius }));
                    }
                    (mouse::Button::Left, Some(Tool::Eraser)) => {
                        *gesture = Gesture::Erase;
                        let radius = self.reach(size, ERASER_REACH);
                        return (Status::Captured, Some(Msg::Erase { at, radius }));
                    }
                    (mouse::Button::Left, Some(Tool::Pen)) => (Kind::Pen, PEN_WIDTH),
                    (mouse::Button::Left, Some(Tool::Highlighter)) => {
                        (Kind::Highlighter, HIGHLIGHTER_WIDTH)
                    }
                    (mouse::Button::Left | mouse::Button::Right | mouse::Button::Middle, _) => {
                        *gesture = Gesture::Pan {
                            button,
                            start: p,
                            center: self.center(),
                        };
                        return (Status::Captured, None);
                    }
                    _ => return (Status::Ignored, None),
                };
                *gesture = Gesture::Ink {
                    chart: self.open.chart.id.clone(),
                    last: p,
                    stroke: annotate::Stroke {
                        kind,
                        ink: self.book.ink,
                        width: self.reach(size, width),
                        points: vec![at],
                    },
                };
                return (Status::Captured, None);
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(released)) => {
                let held = match gesture {
                    Gesture::None => return (Status::Ignored, None),
                    Gesture::Pan { button, .. } => *button,
                    Gesture::Ink { .. } | Gesture::Erase => mouse::Button::Left,
                };
                if released != held {
                    return (Status::Ignored, None);
                }
                let message = match std::mem::take(gesture) {
                    Gesture::Ink { chart, stroke, .. } => Some(Msg::Stroke(chart, stroke)),
                    _ => None,
                };
                return (Status::Captured, message);
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let Some(p) = cursor.position_from(bounds.position()) else {
                    return (Status::Ignored, None);
                };
                match gesture {
                    Gesture::None => {}
                    Gesture::Pan { start, center, .. } => {
                        let zoom = self.zoom(size, self.camera.scale);
                        let moved = p - *start;
                        let camera = Camera {
                            scale: self.camera.scale,
                            center: Some((center.0 - moved.x / zoom, center.1 - moved.y / zoom)),
                        };
                        return (Status::Captured, Some(Msg::Camera(camera)));
                    }
                    Gesture::Ink { last, stroke, .. } => {
                        if p.distance(*last) >= INK_SPACING {
                            *last = p;
                            stroke.points.push(self.to_fraction(size, p));
                        }
                        return (Status::Captured, None);
                    }
                    Gesture::Erase => {
                        let at = self.to_fraction(size, p);
                        let radius = self.reach(size, ERASER_REACH);
                        return (Status::Captured, Some(Msg::Erase { at, radius }));
                    }
                }
            }
            // Only with the pointer on the chart, so shortcuts typed into
            // the sidebar fields stay there.
            canvas::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. })
                if self.book.tool.is_some() && cursor.is_over(bounds) =>
            {
                let message = match key.as_ref() {
                    keyboard::Key::Named(keyboard::key::Named::Escape) => Msg::FinishRoute,
                    keyboard::Key::Character("z" | "Z") if modifiers.command() => {
                        if modifiers.shift() {
                            Msg::Redo
                        } else {
                            Msg::Undo
                        }
                    }
                    keyboard::Key::Character("y") if modifiers.command() => Msg::Redo,
                    _ => return (Status::Ignored, None),
                };
                return (Status::Captured, Some(message));
            }
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(p) = cursor.position_in(bounds) else {
                    return (Status::Ignored, None);
                };
                let steps = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 60.0,
                };
                let scale = (self.camera.scale * 1.18f32.powf(steps)).clamp(MIN_SCALE, MAX_SCALE);
                // Keep the chart point under the pointer where it is.
                let anchor = self.to_chart(size, p);
                let zoom = self.zoom(size, scale);
                let center = (
                    anchor.0 - (p.x - size.width / 2.0) / zoom,
                    anchor.1 - (p.y - size.height / 2.0) / zoom,
                );
                return (
                    Status::Captured,
                    Some(Msg::Camera(Camera {
                        scale,
                        center: Some(center),
                    })),
                );
            }
            _ => {}
        }
        (Status::Ignored, None)
    }
}

impl canvas::Program<Msg> for Viewer<'_> {
    type State = Memo;

    fn update(
        &self,
        memo: &mut Memo,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Msg>> {
        let pointer = matches!(event, canvas::Event::Mouse(_)) && cursor.is_over(bounds);
        let (status, message) = self.react(memo, event.clone(), bounds, cursor);
        // iced 0.14 only repaints a canvas on request; gestures, ink and the
        // hover readout all live in `Memo`, so repaint on any pointer event.
        let mut action = match message {
            Some(message) => canvas::Action::publish(message),
            None if status == Status::Captured || pointer => canvas::Action::request_redraw(),
            None => return None,
        };
        if status == Status::Captured {
            action = action.and_capture();
        }
        Some(action)
    }

    fn draw(
        &self,
        memo: &Memo,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let mut frame = Frame::new(renderer, size);
        let chart = self.chart_size();

        if self.layer == Layer::Sheet {
            // The chart sheet, with a 1px neutral outline so its edge reads
            // on the dark well without tinting the paper.
            let top_left = self.to_screen(size, (0.0, 0.0));
            let zoom = self.zoom(size, self.camera.scale);
            let sheet =
                Rectangle::new(top_left, Size::new(chart.width * zoom, chart.height * zoom));
            frame.stroke(
                &Path::rectangle(
                    Point::new(sheet.x - 1.0, sheet.y - 1.0),
                    Size::new(sheet.width + 2.0, sheet.height + 2.0),
                ),
                Stroke::default()
                    .with_width(1.0)
                    .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.1)),
            );
            frame.draw_image(sheet, canvas::Image::new(self.open.handle.clone()));
            return vec![frame.into_geometry()];
        }

        let key = self.saved_key(size);
        if memo.saved_for.get() != Some(key) {
            memo.saved.clear();
            memo.saved_for.set(Some(key));
        }
        let saved = memo
            .saved
            .draw(renderer, size, |frame| self.draw_saved(frame));
        self.draw_pending(&mut frame, &memo.gesture, cursor.position_in(bounds));

        // Taxi trail.
        if self.trail.len() > 1 {
            let path = Path::new(|b| {
                let mut points = self.trail.iter().map(|&p| self.to_screen(size, p));
                if let Some(first) = points.next() {
                    b.move_to(first);
                    for p in points {
                        b.line_to(p);
                    }
                }
            });
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(5.0)
                    .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.75))
                    .with_line_cap(canvas::LineCap::Round)
                    .with_line_join(canvas::LineJoin::Round),
            );
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(2.5)
                    .with_color(Color {
                        a: 0.85,
                        ..style::OWNSHIP
                    })
                    .with_line_cap(canvas::LineCap::Round)
                    .with_line_join(canvas::LineJoin::Round),
            );
        }

        if let Some(aircraft) = self.aircraft {
            let at = self.to_screen(size, aircraft.at);
            let nose = self.to_screen(size, aircraft.nose);
            let heading = (nose.x - at.x).atan2(-(nose.y - at.y));
            let inside = Rectangle::new(Point::ORIGIN, size).contains(at);
            if inside {
                draw_ownship(&mut frame, at, heading);
            } else {
                draw_offscreen(&mut frame, size, at);
            }
        }

        // Pointer coordinates, so you can read a stand or holding point off
        // the chart and compare with the sim.
        if let (Some(georef), Some(p)) = (self.open.chart.georef, cursor.position_in(bounds)) {
            let (cx, cy) = self.to_chart(size, p);
            if cx >= 0.0 && cy >= 0.0 && cx <= chart.width && cy <= chart.height {
                let (lat, lon) = georef.to_world(
                    crate::georef::ChartPoint {
                        x: (cx / chart.width) as f64,
                        y: (cy / chart.height) as f64,
                    },
                    (chart.width / chart.height) as f64,
                );
                let label = format_position(lat, lon);
                // B612 Mono at 12px advances every glyph 0.65 em.
                let pill = Rectangle::new(
                    Point::new(10.0, size.height - 30.0),
                    Size::new(label.chars().count() as f32 * 12.0 * 0.65 + 16.0, 22.0),
                );
                frame.fill(
                    &Path::rounded_rectangle(pill.position(), pill.size(), 6.0.into()),
                    Color {
                        a: 0.88,
                        ..style::BASE
                    },
                );
                frame.fill_text(Text {
                    content: label,
                    position: Point::new(pill.x + 8.0, pill.center_y()),
                    color: style::TEXT,
                    size: 12.0.into(),
                    font: style::NUMERIC,
                    align_y: Vertical::Center,
                    ..Text::default()
                });
            }
        }

        vec![saved, frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        memo: &Memo,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if self.layer == Layer::Sheet {
            mouse::Interaction::default()
        } else if matches!(memo.gesture, Gesture::Pan { .. }) {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) && self.book.tool.is_some() {
            mouse::Interaction::Crosshair
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

/// The aircraft silhouette from the icon set, scaled to `span` pixels nose to
/// tail and rotated to `heading` (radians, clockwise from screen-up).
fn ownship_path(at: Point, heading: f32, span: f32) -> Path {
    const OUTLINE: [(f32, f32); 18] = [
        (12.0, 2.0),
        (13.1, 3.3),
        (13.1, 8.7),
        (21.0, 13.0),
        (21.0, 14.7),
        (13.1, 12.4),
        (13.1, 17.1),
        (15.6, 18.8),
        (15.6, 20.2),
        (12.0, 19.2),
        (8.4, 20.2),
        (8.4, 18.8),
        (10.9, 17.1),
        (10.9, 12.4),
        (3.0, 14.7),
        (3.0, 13.0),
        (10.9, 8.7),
        (10.9, 3.3),
    ];
    let k = span / 18.2;
    let (s, c) = heading.sin_cos();
    Path::new(|b| {
        for (i, &(x, y)) in OUTLINE.iter().enumerate() {
            // Centre of the silhouette sits at (12, 11) in icon space.
            let (dx, dy) = ((x - 12.0) * k, (y - 11.0) * k);
            let p = Point::new(at.x + dx * c - dy * s, at.y + dx * s + dy * c);
            if i == 0 {
                b.move_to(p);
            } else {
                b.line_to(p);
            }
        }
        b.close();
    })
}

fn draw_ownship(frame: &mut Frame, at: Point, heading: f32) {
    // Ring under the aircraft so it never gets lost in chart linework.
    frame.fill(
        &Path::circle(at, 22.0),
        Color {
            a: 0.14,
            ..style::OWNSHIP
        },
    );
    frame.stroke(
        &Path::circle(at, 22.0),
        Stroke::default().with_width(1.5).with_color(Color {
            a: 0.55,
            ..style::OWNSHIP
        }),
    );
    let body = ownship_path(at, heading, 30.0);
    frame.stroke(
        &body,
        Stroke::default()
            .with_width(4.0)
            .with_color(Color::WHITE)
            .with_line_join(canvas::LineJoin::Round),
    );
    frame.stroke(
        &body,
        Stroke::default()
            .with_width(1.5)
            .with_color(style::BASE)
            .with_line_join(canvas::LineJoin::Round),
    );
    frame.fill(&body, style::OWNSHIP);
}

/// When the aircraft is off-screen, a chevron on the edge points to it.
fn draw_offscreen(frame: &mut Frame, size: Size, at: Point) {
    let center = Point::new(size.width / 2.0, size.height / 2.0);
    let dir = Vector::new(at.x - center.x, at.y - center.y);
    let len = (dir.x * dir.x + dir.y * dir.y).sqrt().max(1.0);
    let (ux, uy) = (dir.x / len, dir.y / len);
    let margin = 26.0;
    let tx = if ux.abs() > 1e-4 {
        (size.width / 2.0 - margin) / ux.abs()
    } else {
        f32::MAX
    };
    let ty = if uy.abs() > 1e-4 {
        (size.height / 2.0 - margin) / uy.abs()
    } else {
        f32::MAX
    };
    let t = tx.min(ty);
    let tip = Point::new(center.x + ux * t, center.y + uy * t);
    let heading = ux.atan2(-uy);
    frame.fill(
        &Path::circle(tip, 16.0),
        Color {
            a: 0.92,
            ..style::BASE
        },
    );
    let chevron = Path::new(|b| {
        let (s, c) = heading.sin_cos();
        let pt = |x: f32, y: f32| Point::new(tip.x + x * c - y * s, tip.y + x * s + y * c);
        b.move_to(pt(0.0, -8.0));
        b.line_to(pt(7.0, 5.0));
        b.line_to(pt(0.0, 1.5));
        b.line_to(pt(-7.0, 5.0));
        b.close();
    });
    frame.fill(&chevron, style::OWNSHIP);
}
