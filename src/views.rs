use iced::alignment::Vertical;
use iced::widget::text::Wrapping;
use iced::widget::{
    button, canvas, checkbox, column, container, progress_bar, row, scrollable, text, text_input,
    tooltip, Column, Space,
};
use iced::{Background, Border, Color, Element, Length, Theme};

use crate::airac::AIRAC_TARGETS;
use crate::app::{
    LogLine, Message, NoticeKind, Page, Prompt, Tab, TargetScan, Utility, Wilco, AIRAC_LOG_ID,
    APP_VERSION, DOCUMENT_PAGES, LOG_ID,
};
use crate::chartfox::Category;
use crate::formats::FORMATS;
use crate::icons::{self, Icon};
use crate::style::{self, size};

const CHIPS_PER_ROW: usize = 5;

pub fn root(app: &Wilco) -> Element<'_, Message> {
    row![rail(app), workspace(app)].height(Length::Fill).into()
}

fn rail(app: &Wilco) -> Element<'_, Message> {
    let wordmark = text("wilco").size(size::HEADING).color(style::TEXT);

    let nav = column![
        nav_entry("New flight", app.tab == Tab::Plan, Tab::Plan),
        nav_entry("Flightplans", app.tab == Tab::Flightplans, Tab::Flightplans),
        nav_entry("OFP Briefing", app.tab == Tab::Ofp, Tab::Ofp),
        nav_entry("OFP Document", app.tab == Tab::Document, Tab::Document),
        nav_entry("Charts", app.tab == Tab::Charts, Tab::Charts),
        nav_entry("Map", app.tab == Tab::Map, Tab::Map),
        nav_entry("AIRAC", app.tab == Tab::Airac, Tab::Airac),
        utilities_group(app),
    ]
    .spacing(4);

    let status = row![
        lamp(app.link.colour()),
        text(app.link.label())
            .size(size::CAPTION)
            .color(app.link.colour()),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    let footer = column![
        status,
        hairline(),
        row![
            button(text("Settings").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(4.0, 6.0))
                .on_press(Message::Page(Page::Settings)),
            button(text("Help").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(4.0, 6.0))
                .on_press(Message::Page(Page::Help)),
            button(text("License").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(4.0, 6.0))
                .on_press(Message::Page(Page::License)),
        ]
        .spacing(2),
        text(format!("v{APP_VERSION}"))
            .size(size::CAPTION)
            .color(style::SUBTLE),
    ]
    .spacing(10);

    container(
        column![
            wordmark,
            Space::new()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(20.0)),
            nav,
            Space::new().width(Length::Fill).height(Length::Fill),
            footer
        ]
        .spacing(6),
    )
    .style(style::rail)
    .width(Length::Fixed(206.0))
    .height(Length::Fill)
    .padding(18)
    .into()
}

fn nav_entry(label: &'static str, selected: bool, tab: Tab) -> Element<'static, Message> {
    let marker = container(
        Space::new()
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(15.0)),
    )
    .style(move |_t: &Theme| container::Style {
        background: Some(Background::Color(if selected {
            style::MAGENTA
        } else {
            Color::TRANSPARENT
        })),
        ..container::Style::default()
    });

    button(
        row![marker, text(label).size(size::LABEL)]
            .spacing(10)
            .align_y(Vertical::Center),
    )
    .style(style::nav(selected))
    .width(Length::Fill)
    .padding(style::pad(8.0, 10.0))
    .on_press(Message::Tab(tab))
    .into()
}

/// "Utilities" folds open to show its pages, indented under it.
fn utilities_group(app: &Wilco) -> Element<'_, Message> {
    let inside = matches!(app.tab, Tab::Utility(_));
    let open = app.utilities_open || inside;
    let chevron = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    let colour = if inside { style::TEXT } else { style::MUTED };

    let header = button(
        row![
            icons::view::<Message>(chevron, colour, 14.0),
            text("Utilities").size(size::LABEL),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(style::nav(false))
    .width(Length::Fill)
    .padding(style::pad(8.0, 8.0))
    .on_press(Message::ToggleUtilities);

    let mut group = Column::new().spacing(4).push(header);
    if open {
        for utility in Utility::ALL {
            let tab = Tab::Utility(utility);
            group = group.push(
                container(nav_entry(utility.label(), app.tab == tab, tab))
                    .padding(iced::Padding::ZERO.left(14)),
            );
        }
    }
    group.into()
}

fn workspace(app: &Wilco) -> Element<'_, Message> {
    let body: Element<'_, Message> = match app.page {
        Page::Main => match app.tab {
            Tab::Plan => crate::planner_view::tab(
                &app.planner,
                crate::planner_view::Ctx {
                    db: app.lookup.db.as_deref(),
                    codes: &app.lookup.load,
                    briefing: app.briefing.as_ref(),
                    last_arrival: app.last_arrival(),
                    has_username: !app.username.trim().is_empty(),
                },
            )
            .map(Message::Planner),
            Tab::Flightplans => flightplans(app),
            Tab::Airac => airac_tab(app),
            Tab::Ofp => ofp_tab(app),
            Tab::Document => document_tab(app),
            Tab::Charts => {
                let on_map = app
                    .charts
                    .open
                    .as_ref()
                    .is_some_and(|open| app.live_map.has_chart(&open.chart.id));
                crate::chart_view::tab(&app.charts, app.chart_airports(), on_map)
                    .map(Message::Charts)
            }
            Tab::Map => crate::map_view::tab(&app.live_map, &app.charts),
            Tab::Utility(Utility::Atis) => crate::atis_view::tab(
                &app.atis,
                crate::atis_view::Ctx {
                    picks: app.chart_airports(),
                    db: app.lookup.db.as_deref(),
                    briefing: app.briefing.as_ref(),
                },
            )
            .map(Message::Atis),
            Tab::Utility(Utility::Codes) => {
                crate::lookup_view::tab(&app.lookup).map(Message::Lookup)
            }
        },
        Page::Settings => settings_page(app),
        Page::Help => help_page(),
        Page::License => license_page(),
    };

    let mut shell = Column::new().spacing(12).padding(18).width(Length::Fill);
    if let Some((kind, message)) = &app.notice {
        shell = shell.push(notice_strip(*kind, message));
    }
    if let Some(prompt) = &app.prompt {
        shell = shell.push(prompt_strip(prompt));
    }
    if app.page == Page::Main && matches!(app.tab, Tab::Flightplans | Tab::Airac) {
        shell = shell.push(flight_strip(app));
    }
    shell = shell.push(body);

    container(shell).height(Length::Fill).into()
}

fn notice_strip<'a>(kind: NoticeKind, message: &'a str) -> Element<'a, Message> {
    container(
        row![
            text(message).size(size::BODY).width(Length::Fill),
            button(text("Dismiss").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(2.0, 6.0))
                .on_press(Message::ClearNotice),
        ]
        .spacing(10)
        .align_y(Vertical::Center),
    )
    .style(style::notice(kind.colour()))
    .padding(style::pad(8.0, 12.0))
    .width(Length::Fill)
    .into()
}

/// Stands in for the Python `askyesno` dialogs: a background poll can surface
/// this without stealing focus mid-approach.
fn prompt_strip(prompt: &Prompt) -> Element<'static, Message> {
    let (message, accept) = match prompt {
        Prompt::NewPlan => (
            "SimBrief has a newer flightplan than the one on disk.".to_string(),
            "Download it",
        ),
        Prompt::ConfirmCleanup { days } => (
            format!("Delete every file older than {days} day(s) in all target directories?"),
            "Delete them",
        ),
    };

    container(
        row![
            text(message).size(size::BODY).width(Length::Fill),
            button(text(accept).size(size::SMALL).wrapping(Wrapping::None))
                .style(style::primary)
                .padding(style::pad(4.0, 10.0))
                .on_press(Message::AcceptPrompt),
            button(text("Not now").size(size::SMALL).wrapping(Wrapping::None))
                .style(style::ghost)
                .padding(style::pad(4.0, 8.0))
                .on_press(Message::DismissPrompt),
        ]
        .spacing(8)
        .align_y(Vertical::Center),
    )
    .style(style::notice(style::MAGENTA))
    .padding(style::pad(8.0, 12.0))
    .width(Length::Fill)
    .into()
}

/// The signature element: an OFP header strip, read left to right the way a
/// paper briefing is.
fn flight_strip(app: &Wilco) -> Element<'_, Message> {
    let Some(card) = &app.flight else {
        return container(
            text("No flightplan loaded. Enter your SimBrief ID and fetch.")
                .size(size::BODY)
                .color(style::MUTED),
        )
        .style(style::strip)
        .padding(16)
        .width(Length::Fill)
        .into();
    };

    let route = row![
        text(&card.origin).size(size::DISPLAY).color(style::TEXT),
        icons::view::<Message>(Icon::ArrowRight, style::MUTED, 18.0),
        text(&card.destination)
            .size(size::DISPLAY)
            .color(style::TEXT),
    ]
    .spacing(12)
    .align_y(Vertical::Center);

    let names = row![
        text(blank_to_dash(&card.origin_name))
            .size(size::CAPTION)
            .color(style::MUTED),
        icons::view::<Message>(Icon::ArrowRight, style::SUBTLE, 11.0),
        text(blank_to_dash(&card.destination_name))
            .size(size::CAPTION)
            .color(style::MUTED),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let (badge_text, badge_colour) = if card.is_new {
        ("NEW ROUTE", style::MAGENTA)
    } else if card.stale {
        ("LAST KNOWN", style::MUTED)
    } else {
        ("UNCHANGED", style::GREEN)
    };

    container(
        row![
            column![
                row![
                    icons::view::<Message>(Icon::Tag, style::FAINT, 15.0),
                    eyebrow("callsign"),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
                text(format!("{} {}", card.airline, card.number))
                    .size(size::VALUE)
                    .color(style::CYAN),
            ]
            .spacing(6)
            .width(Length::Fixed(190.0)),
            vline(),
            column![
                row![
                    icons::view::<Message>(Icon::Route, style::FAINT, 15.0),
                    eyebrow("route"),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
                route,
                names,
            ]
            .spacing(6)
            .width(Length::Fill),
            vline(),
            column![
                row![
                    icons::view::<Message>(Icon::Plane, style::FAINT, 15.0),
                    eyebrow("type"),
                ]
                .spacing(6)
                .align_y(Vertical::Center),
                text(&card.aircraft).size(size::VALUE).color(style::CYAN),
            ]
            .spacing(6)
            .width(Length::Fixed(90.0)),
            badge(badge_text.to_string(), badge_colour),
        ]
        .spacing(16)
        .align_y(Vertical::Center),
    )
    .style(if card.is_new {
        style::strip_new
    } else {
        style::strip
    })
    .padding(16)
    .width(Length::Fill)
    .into()
}

fn flightplans(app: &Wilco) -> Element<'_, Message> {
    let id_field = column![
        row![
            icons::view::<Message>(Icon::User, style::FAINT, 15.0),
            eyebrow("SimBrief ID"),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
        with_tip(
            text_input("numeric user id", &app.username)
                .on_input(Message::Username)
                .padding(style::pad(8.0, 10.0))
                .size(size::LABEL)
                .width(Length::Fixed(180.0))
                .style(style::input)
                .into(),
            "The numeric SimBrief user ID from your account, not your display name. \
             It is the value after userid= in the SimBrief URL.",
        ),
    ]
    .spacing(6);

    let fetch = button(btn_label(
        Icon::Download,
        "Fetch and download",
        style::CYAN,
        size::LABEL,
    ))
    .style(style::primary)
    .padding(style::pad(10.0, 16.0))
    .on_press_maybe((!app.busy).then_some(Message::Download));

    let auto = with_tip(
        row![
            icons::view::<Message>(Icon::RefreshCw, style::MUTED, 19.0),
            checkbox(app.auto_update)
                .label("Auto-update")
                .on_toggle(Message::ToggleAutoUpdate)
                .size(16)
                .text_size(size::BODY)
                .style(style::toggle),
        ]
        .spacing(8)
        .align_y(Vertical::Center)
        .into(),
        "Ask SimBrief for a newer plan every 30 seconds and offer to download it.",
    );

    let head = row![
        id_field,
        column![
            Space::new()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(16.0)),
            fetch
        ],
        Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
        column![
            Space::new()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(16.0)),
            row![auto, lamp(app.link.colour())]
                .spacing(10)
                .align_y(Vertical::Center)
        ],
    ]
    .spacing(14)
    .align_y(Vertical::Bottom);

    let mut chips = Column::new().spacing(8);
    let mut current = row![].spacing(8);
    for (index, spec) in FORMATS.iter().enumerate() {
        let selected = app.formats_on.get(spec.key).copied().unwrap_or(false);
        // Selection reads from the box shape too, not only from colour.
        let chip_icon = if selected {
            Icon::SquareCheck
        } else {
            Icon::Square
        };
        let icon_colour = if selected { style::CYAN } else { style::SUBTLE };
        let chip = with_tip(
            button(
                row![
                    icons::view::<Message>(chip_icon, icon_colour, 16.0),
                    text(spec.key).size(size::BODY),
                ]
                .spacing(7)
                .align_y(Vertical::Center),
            )
            .style(style::chip(selected))
            .padding(style::pad(7.0, 12.0))
            .width(Length::Fixed(96.0))
            .on_press(Message::ToggleFormat(spec.key.to_string()))
            .into(),
            spec.tip,
        );
        current = current.push(chip);
        if (index + 1) % CHIPS_PER_ROW == 0 {
            chips = chips.push(current);
            current = row![].spacing(8);
        }
    }
    chips = chips.push(current);

    let formats_panel = panel(
        "file formats",
        column![
            chips,
            text(format!(
                "{} selected · each format writes to its own target directory",
                app.selected_formats().len()
            ))
            .size(size::CAPTION)
            .color(style::SUBTLE),
        ]
        .spacing(10)
        .into(),
    );

    let tools = row![
        button(btn_label(
            Icon::Folder,
            "Target directories",
            style::MUTED,
            size::BODY
        ))
        .style(style::secondary)
        .padding(style::pad(8.0, 12.0))
        .on_press(Message::Page(Page::Settings)),
        button(btn_label(
            Icon::Save,
            "Save settings",
            style::MUTED,
            size::BODY
        ))
        .style(style::secondary)
        .padding(style::pad(8.0, 12.0))
        .on_press(Message::Save),
        Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
        text("Purge files older than")
            .size(size::SMALL)
            .color(style::MUTED),
        text_input("7", &app.cleanup_days)
            .on_input(Message::CleanupDays)
            .padding(style::pad(6.0, 8.0))
            .size(size::BODY)
            .width(Length::Fixed(56.0))
            .style(style::input),
        text("days").size(size::SMALL).color(style::MUTED),
        button(btn_label(Icon::Trash2, "Purge", style::RED, size::BODY))
            .style(style::danger)
            .padding(style::pad(8.0, 12.0))
            .on_press_maybe((!app.busy).then_some(Message::RequestCleanup)),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    // A full bar at rest read as "still working". Empty when idle.
    let progress = column![
        progress_bar(0.0..=100.0, if app.busy { app.progress } else { 0.0 })
            .girth(Length::Fixed(6.0))
            .style(style::bar),
        text(if app.busy {
            format!("Working · {:.0}%", app.progress)
        } else {
            "Idle".to_string()
        })
        .size(size::CAPTION)
        .color(style::SUBTLE),
    ]
    .spacing(6);

    column![
        head,
        formats_panel,
        tools,
        progress,
        console(&app.log_lines, LOG_ID, "activity"),
    ]
    .spacing(14)
    .height(Length::Fill)
    .into()
}

fn airac_tab(app: &Wilco) -> Element<'_, Message> {
    let installed = &app.airac_installed;
    let state = app.state_of(installed);

    let installed_card = container(
        column![
            eyebrow("Installed cycle · X-Plane Custom Data"),
            row![
                text(cycle_text(installed))
                    .size(size::HERO)
                    .color(state.colour()),
                column![
                    text(state.label()).size(size::SMALL).color(state.colour()),
                    text(revision_text(installed))
                        .size(size::CAPTION)
                        .color(style::MUTED),
                ]
                .spacing(4),
            ]
            .spacing(14)
            .align_y(Vertical::Center),
        ]
        .spacing(8),
    )
    .style(style::strip)
    .padding(16)
    .width(Length::Fill);

    let reference_card = container(
        column![
            eyebrow("reference cycle"),
            row![
                text_input("2508", &app.reference_cycle)
                    .on_input(Message::ReferenceCycle)
                    .padding(style::pad(8.0, 10.0))
                    .size(size::HEADING)
                    .width(Length::Fixed(96.0))
                    .style(style::input),
                text("rev").size(size::CAPTION).color(style::MUTED),
                text_input("0", &app.reference_revision)
                    .on_input(Message::ReferenceRevision)
                    .padding(style::pad(8.0, 10.0))
                    .size(size::HEADING)
                    .width(Length::Fixed(64.0))
                    .style(style::input),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            text("Everything below is compared against this.")
                .size(size::CAPTION)
                .color(style::SUBTLE),
        ]
        .spacing(8),
    )
    .style(style::strip)
    .padding(16)
    .width(Length::Fixed(300.0));

    let source = row![
        column![
            eyebrow("Source folder with Navigraph ZIPs"),
            text_input(
                "folder holding xplane12_native_2508.zip and friends",
                &app.airac_source
            )
            .on_input(Message::AiracSource)
            .padding(style::pad(8.0, 10.0))
            .size(size::BODY)
            .style(style::input),
        ]
        .spacing(6)
        .width(Length::Fill),
        column![
            Space::new()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(16.0)),
            button(btn_label(Icon::Folder, "Browse", style::MUTED, size::BODY))
                .style(style::secondary)
                .padding(style::pad(8.0, 12.0))
                .on_press(Message::PickAiracSource),
        ],
    ]
    .spacing(10)
    .align_y(Vertical::Bottom);

    let actions = row![
        button(btn_label(
            Icon::Download,
            "Install all enabled",
            style::CYAN,
            size::BODY
        ))
        .style(style::primary)
        .padding(style::pad(8.0, 14.0))
        .on_press_maybe((!app.busy).then_some(Message::InstallAllAirac)),
        button(btn_label(
            Icon::RefreshCw,
            "Re-read installed",
            style::MUTED,
            size::BODY
        ))
        .style(style::secondary)
        .padding(style::pad(8.0, 12.0))
        .on_press(Message::RescanAirac),
        button(btn_label(
            Icon::Compass,
            "Check for updates",
            style::MUTED,
            size::BODY
        ))
        .style(style::secondary)
        .padding(style::pad(8.0, 12.0))
        .on_press(Message::CheckAiracUpdates),
        Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
        button(btn_label(
            Icon::Save,
            "Save settings",
            style::MUTED,
            size::BODY
        ))
        .style(style::secondary)
        .padding(style::pad(8.0, 12.0))
        .on_press(Message::Save),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let mut rows = Column::new().spacing(2);
    for (index, target) in AIRAC_TARGETS.iter().enumerate() {
        rows = rows.push(airac_row(app, target.name, index));
    }

    let table = panel(
        "targets",
        column![
            row![
                Space::new()
                    .width(Length::Fixed(26.0))
                    .height(Length::Fixed(0.0)),
                text("add-on")
                    .size(size::CAPTION)
                    .color(style::SUBTLE)
                    .width(Length::Fixed(196.0)),
                text("folder")
                    .size(size::CAPTION)
                    .color(style::SUBTLE)
                    .width(Length::Fill),
                Space::new()
                    .width(Length::Fixed(96.0))
                    .height(Length::Fixed(0.0)),
                Space::new()
                    .width(Length::Fixed(84.0))
                    .height(Length::Fixed(0.0)),
                text("cycle")
                    .size(size::CAPTION)
                    .color(style::SUBTLE)
                    .width(Length::Fixed(104.0)),
                Space::new()
                    .width(Length::Fixed(80.0))
                    .height(Length::Fixed(0.0)),
            ]
            .spacing(8),
            scrollable(rows)
                .height(Length::Fill)
                .direction(style::gutter())
                .style(style::scroller),
        ]
        .spacing(8)
        .into(),
    );

    column![
        row![installed_card, reference_card].spacing(12),
        source,
        actions,
        progress_bar(0.0..=100.0, if app.busy { app.progress } else { 0.0 })
            .girth(Length::Fixed(4.0))
            .style(style::bar),
        table,
        console(&app.airac_log_lines, AIRAC_LOG_ID, "airac activity"),
    ]
    .spacing(12)
    .height(Length::Fill)
    .into()
}

fn airac_row<'a>(app: &'a Wilco, name: &'static str, index: usize) -> Element<'a, Message> {
    let enabled = app.airac_enabled.get(name).copied().unwrap_or(true);
    let use_default = app.airac_use_default.get(name).copied().unwrap_or(true);
    let path = app.airac_dir_display(name);
    let scan = app.airac_scan.get(name).cloned().unwrap_or(TargetScan {
        name: name.to_string(),
        ..TargetScan::default()
    });
    let state = app.state_of(&scan);

    let mut folder = text_input("not set", &path)
        .padding(style::pad(6.0, 8.0))
        .size(size::SMALL)
        .style(style::input);
    if !use_default {
        folder = folder.on_input(move |value| Message::AiracDirEdited(name.to_string(), value));
    }

    let mut browse = button(btn_label(Icon::Folder, "Browse", style::MUTED, size::SMALL))
        .style(style::secondary)
        .padding(style::pad(5.0, 8.0))
        .width(Length::Fixed(92.0));
    if !use_default {
        browse = browse.on_press(Message::PickAiracDir(name.to_string()));
    }

    let cycle_label = if scan.cycle.is_some() {
        format!("{}{}", cycle_text(&scan), short_revision(&scan))
    } else {
        "—".to_string()
    };

    let body = row![
        container(
            checkbox(enabled)
                .label("")
                .on_toggle(move |value| Message::ToggleAiracEnabled(name.to_string(), value))
                .size(15)
                .style(style::toggle)
        )
        .width(Length::Fixed(26.0)),
        text(name)
            .size(size::BODY)
            .color(if enabled { style::TEXT } else { style::FAINT })
            .width(Length::Fixed(196.0)),
        container(folder).width(Length::Fill),
        container(
            checkbox(use_default)
                .label("Default")
                .on_toggle(move |value| Message::ToggleAiracDefault(name.to_string(), value))
                .size(15)
                .text_size(size::SMALL)
                .style(style::toggle)
        )
        .width(Length::Fixed(96.0)),
        browse,
        container(badge(cycle_label, state.colour())).width(Length::Fixed(104.0)),
        button(btn_label(
            Icon::Download,
            "Install",
            style::MUTED,
            size::SMALL
        ))
        .style(style::secondary)
        .padding(style::pad(5.0, 8.0))
        .width(Length::Fixed(88.0))
        .on_press_maybe(
            (!app.busy && enabled).then(|| Message::InstallAiracTarget(name.to_string()))
        ),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    container(body)
        .style(if index.is_multiple_of(2) {
            style::row_even
        } else {
            style::row_odd
        })
        .padding(style::pad(6.0, 8.0))
        .width(Length::Fill)
        .into()
}

fn ofp_tab(app: &Wilco) -> Element<'_, Message> {
    let id_field = column![
        row![
            icons::view::<Message>(Icon::User, style::FAINT, 15.0),
            eyebrow("SimBrief ID"),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
        text_input("numeric user id", &app.username)
            .on_input(Message::Username)
            .padding(style::pad(8.0, 10.0))
            .size(size::LABEL)
            .width(Length::Fixed(180.0))
            .style(style::input),
    ]
    .spacing(6);

    let load = button(btn_label(
        Icon::Download,
        if app.ofp_busy {
            "Loading…"
        } else {
            "Load briefing"
        },
        style::CYAN,
        size::LABEL,
    ))
    .style(style::primary)
    .padding(style::pad(10.0, 16.0))
    .on_press_maybe((!app.ofp_busy).then_some(Message::LoadOfp));

    let mut head = row![
        id_field,
        column![
            Space::new()
                .width(Length::Fixed(0.0))
                .height(Length::Fixed(16.0)),
            load
        ],
        Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
    ]
    .spacing(14)
    .align_y(Vertical::Bottom);
    if let Some(b) = &app.briefing {
        use crate::planner::Network;
        for (network, link) in [
            (Network::Vatsim, &b.vatsim_prefile),
            (Network::Ivao, &b.ivao_prefile),
        ] {
            if link.is_some() {
                head = head.push(
                    button(btn_label(
                        Icon::Send,
                        &format!("File on {}", network.label()),
                        style::MUTED,
                        size::BODY,
                    ))
                    .style(style::secondary)
                    .padding(style::pad(8.0, 12.0))
                    .on_press(Message::Prefile(network)),
                );
            }
        }
    }

    let Some(briefing) = &app.briefing else {
        return column![
            head,
            container(
                text("No briefing loaded. Enter your SimBrief ID and load one.")
                    .size(size::BODY)
                    .color(style::MUTED)
            )
            .style(style::strip)
            .padding(16)
            .width(Length::Fill),
        ]
        .spacing(14)
        .height(Length::Fill)
        .into();
    };

    let flight_info = panel(
        "flight info",
        row![
            icon_field(Icon::Calendar, "plan date", &briefing.date, None),
            icon_field(
                Icon::Plane,
                "acft",
                &briefing.aircraft,
                Some(format!(
                    "{} · {}",
                    briefing.aircraft_name, briefing.aircraft_reg
                )),
            ),
            icon_field(Icon::Tag, "callsign", &briefing.callsign, None),
            icon_field(Icon::Clock, "etd", &briefing.etd, None),
            icon_field(Icon::Clock, "eta", &briefing.eta, None),
        ]
        .spacing(24)
        .into(),
    );

    let route_panel = panel(
        "Route",
        column![
            row![
                route_airport(
                    "Departure",
                    &briefing.dep,
                    briefing.dep_name.as_deref(),
                    &briefing.dep_rwy,
                    ("SID", &briefing.sid),
                    Category::Departure,
                ),
                icons::arrival_bound_plane(style::CYAN),
                route_airport(
                    "Arrival",
                    &briefing.arr,
                    briefing.arr_name.as_deref(),
                    &briefing.arr_rwy,
                    ("STAR", &briefing.star),
                    Category::Arrival,
                ),
            ]
            .spacing(10)
            .align_y(Vertical::Center),
            row![
                route_detail("Air time", &briefing.air_time),
                route_detail("Air distance", &briefing.air_distance_nm),
                route_detail("Great-circle distance", &briefing.distance_nm),
                route_detail("Cruise", &briefing.cruise),
                route_detail("Mach", &briefing.cruise_mach),
                route_detail("True airspeed", &briefing.cruise_tas),
                route_detail("Cost index", &briefing.cost_index),
                column![
                    route_detail("Alternate", &briefing.altn),
                    text(briefing.altn_name.as_deref().unwrap_or(""))
                        .size(size::SMALL)
                        .color(style::SUBTLE),
                ]
                .spacing(2),
            ]
            .spacing(16)
            .wrap(),
            column![
                eyebrow("Planned route"),
                text(&briefing.route)
                    .size(size::LABEL)
                    .line_height(iced::widget::text::LineHeight::Relative(1.4))
                    .color(style::TEXT),
            ]
            .spacing(4),
        ]
        .spacing(16)
        .into(),
    );

    let weights_panel = panel(
        "weights",
        column![
            row![
                icon_field(
                    Icon::Scale,
                    "zfw",
                    &briefing.zfw,
                    Some(format!("max {}", briefing.max_zfw)),
                ),
                icon_field(
                    Icon::Scale,
                    "tow",
                    &briefing.tow,
                    Some(format!("max {}", briefing.max_tow)),
                ),
                icon_field(
                    Icon::Scale,
                    "ldw",
                    &briefing.est_ldw,
                    Some(format!("max {}", briefing.max_ldw)),
                ),
            ]
            .spacing(24),
            row![
                icon_field(Icon::Scale, "oew", &briefing.oew, None),
                icon_field(Icon::Scale, "payload", &briefing.payload, None),
                icon_field(Icon::Scale, "cargo", &briefing.cargo, None),
                icon_field(Icon::Users, "pax", &briefing.pax, None),
            ]
            .spacing(24),
        ]
        .spacing(14)
        .into(),
    );

    let fuel_panel = panel(
        "fuel",
        column![
            row![
                icon_field(Icon::Fuel, "taxi", &briefing.fuel_taxi, None),
                icon_field(Icon::Fuel, "trip", &briefing.fuel_trip, None),
                icon_field(Icon::Fuel, "contingency", &briefing.fuel_contingency, None),
                icon_field(Icon::Fuel, "alternate", &briefing.fuel_alternate, None),
            ]
            .spacing(24),
            row![
                icon_field(Icon::Fuel, "reserve", &briefing.fuel_reserve, None),
                icon_field(Icon::Fuel, "extra", &briefing.fuel_extra, None),
                icon_field(Icon::Fuel, "takeoff", &briefing.fuel_takeoff, None),
                icon_field(Icon::Fuel, "landing", &briefing.fuel_landing, None),
            ]
            .spacing(24),
            row![
                icon_field(Icon::Compass, "avg w/c", &briefing.wind_component, None),
                icon_field(Icon::Fuel, "block / ramp", &briefing.block_fuel, None),
            ]
            .spacing(24),
        ]
        .spacing(14)
        .into(),
    );

    let weather_panel = panel(
        "weather",
        column![
            weather_card(
                "dep",
                &briefing.dep,
                &[("metar", briefing.metar_dep.as_str())]
            ),
            weather_card(
                "arr",
                &briefing.arr,
                &[
                    ("metar", briefing.metar_arr.as_str()),
                    ("taf", briefing.taf_arr.as_str()),
                ],
            ),
            weather_card(
                "altn",
                &briefing.altn,
                &[("metar", briefing.metar_altn.as_str())]
            ),
        ]
        .spacing(14)
        .into(),
    );

    let mut sections = column![
        flight_info,
        route_panel,
        weights_panel,
        fuel_panel,
        weather_panel
    ]
    .spacing(12);
    if let Some(runway_panel) = runway_analysis_panel(briefing) {
        sections = sections.push(runway_panel);
    }

    column![
        head,
        scrollable(sections)
            .height(Length::Fill)
            .direction(style::gutter())
            .style(style::scroller),
    ]
    .spacing(14)
    .height(Length::Fill)
    .into()
}

//
// Renders the OFP briefing laid out like the pages of the real SimBrief
// PDF — same shape, same pagination — but built natively from the
// `Briefing` struct already parsed in `ofp.rs`, rather than rendering the
// PDF file itself. No bundled PDF library, no per-platform binary, and the
// content is real selectable/themeable text instead of a raster image.

fn document_tab(app: &Wilco) -> Element<'_, Message> {
    let Some(briefing) = &app.briefing else {
        return column![
            eyebrow("OFP document"),
            container(
                column![
                    text("No briefing loaded.")
                        .size(size::BODY)
                        .color(style::MUTED),
                    button(
                        text("Go load one")
                            .size(size::SMALL)
                            .wrapping(Wrapping::None)
                    )
                    .style(style::secondary)
                    .padding(style::pad(6.0, 10.0))
                    .on_press(Message::Tab(Tab::Ofp)),
                ]
                .spacing(10)
                .align_x(iced::alignment::Horizontal::Center)
                .width(Length::Fill),
            )
            .style(style::strip)
            .padding(24)
            .width(Length::Fill),
        ]
        .spacing(14)
        .height(Length::Fill)
        .into();
    };

    let page_index = app.document_page.min(DOCUMENT_PAGES - 1);
    let page_body = match page_index {
        0 => document_general_page(briefing),
        1 => document_weights_page(briefing),
        2 => document_weather_page(briefing),
        3 => document_profile_page(briefing),
        4 => document_nav_log_page(briefing),
        _ => document_runway_page(briefing),
    };

    let head = row![
        eyebrow("OFP document"),
        Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
        button(text("‹ Prev").size(size::SMALL).wrapping(Wrapping::None))
            .style(style::secondary)
            .padding(style::pad(6.0, 12.0))
            .on_press_maybe((page_index > 0).then(|| Message::DocumentPage(page_index - 1))),
        text(format!("Page {} of {}", page_index + 1, DOCUMENT_PAGES))
            .size(size::SMALL)
            .color(style::MUTED),
        button(text("Next ›").size(size::SMALL).wrapping(Wrapping::None))
            .style(style::secondary)
            .padding(style::pad(6.0, 12.0))
            .on_press_maybe(
                (page_index + 1 < DOCUMENT_PAGES).then(|| Message::DocumentPage(page_index + 1))
            ),
    ]
    .spacing(14)
    .align_y(Vertical::Center);

    column![
        head,
        scrollable(
            container(
                container(page_body)
                    .style(style::page)
                    .padding(28)
                    .width(Length::Fixed(620.0))
                    .height(Length::Fixed(802.0)),
            )
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .padding(style::pad(20.0, 0.0)),
        )
        .height(Length::Fill)
        .direction(style::gutter())
        .style(style::scroller),
    ]
    .spacing(14)
    .height(Length::Fill)
    .into()
}

/// Page 1 — general/route: identity, ETD/ETA, dep/arr/altn, runways,
/// SID/STAR, cruise, cost index, and the full route string.
fn document_general_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    column![
        column![
            text("OPERATIONAL FLIGHT PLAN")
                .size(size::VALUE)
                .color(style::INK),
            row![
                text(&b.callsign).size(size::DISPLAY).color(style::INK),
                Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
                text(&b.date).size(size::SMALL).color(style::INK_MUTED),
            ]
            .align_y(Vertical::Center),
        ]
        .spacing(6),
        page_rule(),
        row![
            page_field("aircraft", &b.aircraft),
            page_field("registration", &b.aircraft_reg),
            page_field("etd", &b.etd),
            page_field("eta", &b.eta),
        ]
        .spacing(28),
        page_rule(),
        row![
            page_field("dep", &b.dep),
            page_field("arr", &b.arr),
            page_field("altn", &b.altn),
        ]
        .spacing(28),
        row![
            page_field("dep rwy", &b.dep_rwy),
            page_field("sid", &b.sid),
            page_field("arr rwy", &b.arr_rwy),
            page_field("star", &b.star),
        ]
        .spacing(28),
        page_rule(),
        row![
            page_field("cruise", &b.cruise),
            page_field("mach", &b.cruise_mach),
            page_field("tas", &b.cruise_tas),
            page_field("cost index", &b.cost_index),
        ]
        .spacing(28),
        page_rule(),
        column![
            page_title("route"),
            text(&b.route).size(size::BODY).color(style::INK),
        ]
        .spacing(6),
    ]
    .spacing(18)
    .into()
}

/// Page 2 — weights & fuel: ZFW/TOW/LDW (est + max), OEW/payload/cargo/pax,
/// the full fuel breakdown, and the block/ramp total.
fn document_weights_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    column![
        text("WEIGHTS & FUEL").size(size::VALUE).color(style::INK),
        page_rule(),
        column![
            page_title("weights"),
            row![page_field("zfw", &b.zfw), page_field("max zfw", &b.max_zfw)].spacing(28),
            row![page_field("tow", &b.tow), page_field("max tow", &b.max_tow)].spacing(28),
            row![
                page_field("ldw", &b.est_ldw),
                page_field("max ldw", &b.max_ldw),
            ]
            .spacing(28),
            row![
                page_field("oew", &b.oew),
                page_field("payload", &b.payload),
                page_field("cargo", &b.cargo),
                page_field("pax", &b.pax),
            ]
            .spacing(28),
        ]
        .spacing(12),
        page_rule(),
        column![
            page_title("fuel"),
            row![
                page_field("taxi", &b.fuel_taxi),
                page_field("trip", &b.fuel_trip),
                page_field("contingency", &b.fuel_contingency),
            ]
            .spacing(28),
            row![
                page_field("alternate", &b.fuel_alternate),
                page_field("reserve", &b.fuel_reserve),
                page_field("extra", &b.fuel_extra),
            ]
            .spacing(28),
            row![
                page_field("takeoff", &b.fuel_takeoff),
                page_field("landing", &b.fuel_landing),
            ]
            .spacing(28),
        ]
        .spacing(12),
        page_rule(),
        row![
            page_title("block / ramp"),
            Space::new().width(Length::Fill).height(Length::Fixed(0.0)),
            text(&b.block_fuel).size(size::HEADING).color(style::INK),
        ]
        .align_y(Vertical::Center),
    ]
    .spacing(18)
    .into()
}

/// Page 3 — weather: dep METAR, arr METAR + TAF, altn METAR, each with the
/// decoded chips already built in `ofp::decode` / `ofp::WxCard`.
fn document_weather_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    column![
        text("WEATHER").size(size::VALUE).color(style::INK),
        page_rule(),
        document_weather_group("dep", &b.dep, &[("metar", b.metar_dep.as_str())]),
        page_rule(),
        document_weather_group(
            "arr",
            &b.arr,
            &[("metar", b.metar_arr.as_str()), ("taf", b.taf_arr.as_str())],
        ),
        page_rule(),
        document_weather_group("altn", &b.altn, &[("metar", b.metar_altn.as_str())]),
    ]
    .spacing(16)
    .into()
}

fn document_weather_group<'a>(
    role: &str,
    icao: &'a str,
    groups: &[(&'static str, &'a str)],
) -> Element<'a, Message> {
    let mut body = column![row![
        text(role.to_uppercase())
            .size(size::CAPTION)
            .color(style::INK_MUTED),
        text(icao).size(size::VALUE).color(style::INK),
    ]
    .spacing(10)
    .align_y(Vertical::Center)]
    .spacing(10);

    for &(kind, raw) in groups {
        if raw.trim().is_empty() || raw == "—" {
            continue;
        }

        body = body.push(
            column![
                text(kind.to_uppercase())
                    .size(size::CAPTION)
                    .color(style::INK_FAINT),
                text(raw).size(size::SMALL).color(style::INK),
            ]
            .spacing(3),
        );

        if let Some(card) = crate::ofp::decode(raw) {
            let mut chips = row![].spacing(8);
            if let Some(category) = card.category {
                chips = chips.push(document_accent_chip(
                    category.label().to_string(),
                    category.colour(),
                ));
            }
            if let Some((dir, speed)) = &card.wind {
                chips = chips.push(document_chip(format!("{dir} / {speed}")));
            }
            if card.cavok {
                chips = chips.push(document_chip("CAVOK".to_string()));
            } else if let Some(vis) = &card.visibility {
                chips = chips.push(document_chip(vis.clone()));
            }
            if !card.sky.is_empty() {
                let sky = card
                    .sky
                    .iter()
                    .map(|l| match l.height_ft {
                        Some(h) => format!("{} {h}ft", l.cover),
                        None => l.cover.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(" / ");
                chips = chips.push(document_chip(sky));
            }
            if let Some((t, d)) = card.temp_dewpoint {
                chips = chips.push(document_chip(format!("{t}°C / {d}°C")));
            }
            if let Some(qnh) = &card.altimeter {
                chips = chips.push(document_chip(qnh.clone()));
            }
            body = body.push(chips);
        }
    }

    body.into()
}

/// Page 4 — vertical profile: altitude vs. cumulative distance, drawn from
/// the navlog SimBrief provides. Falls back to a plain message if the OFP
/// has no navlog fixes with altitude data — e.g. Detailed Navlog wasn't
/// enabled when the plan was generated.
fn document_profile_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    let width = 560.0_f32;
    let height = 250.0_f32;

    let points: Vec<&crate::ofp::NavlogFix> = b
        .navlog
        .iter()
        .filter(|f| f.altitude_ft.is_some())
        .collect();
    let chart: Element<'_, Message> = if points.len() >= 2 {
        canvas(Profile { points })
            .width(Length::Fixed(width))
            .height(Length::Fixed(height))
            .into()
    } else {
        container(
            text("Not enough navlog data to draw a profile.")
                .size(size::SMALL)
                .color(style::INK_MUTED),
        )
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .padding(style::pad(110.0, 20.0))
        .align_x(iced::alignment::Horizontal::Center)
        .into()
    };

    column![
        text("VERTICAL PROFILE").size(size::VALUE).color(style::INK),
        page_rule(),
        container(chart)
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center),
        page_rule(),
        row![
            page_field_owned("waypoints", b.navlog.len().to_string()),
            page_field("cruise", &b.cruise),
            page_field("total distance", &b.distance_nm),
        ]
        .spacing(28),
    ]
    .spacing(18)
    .into()
}

/// Page 5 — nav log: every waypoint from SimBrief's navlog with the
/// altitude planned when crossing it. Unlike the other document pages,
/// this one's row count is unbounded (long routes can have dozens of
/// fixes), so it fills the remaining page height and scrolls internally
/// rather than risking overflow past the page's fixed 802px height.
fn document_nav_log_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    if b.navlog.is_empty() {
        return column![
            text("NAV LOG").size(size::VALUE).color(style::INK),
            page_rule(),
            text(
                "No navlog data in this OFP. Enable Detailed Navlog in SimBrief \
                  and reload the briefing."
            )
            .size(size::SMALL)
            .color(style::INK_MUTED),
        ]
        .spacing(14)
        .into();
    }

    let header = row![
        text("WAYPOINT")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(90.0)),
        text("STAGE")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(70.0)),
        text("DIST NM")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(70.0)),
        text("ALTITUDE").size(size::CAPTION).color(style::INK_FAINT),
    ]
    .spacing(8);

    let mut rows = Column::new().spacing(2);
    for (index, fix) in b.navlog.iter().enumerate() {
        rows = rows.push(nav_log_row(fix, index));
    }

    column![
        text("NAV LOG").size(size::VALUE).color(style::INK),
        page_rule(),
        header,
        scrollable(rows)
            .height(Length::Fill)
            .direction(style::gutter())
            .style(style::scroller),
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn nav_log_row(fix: &crate::ofp::NavlogFix, index: usize) -> Element<'static, Message> {
    let distance = format!("{:.0}", fix.distance_from_origin_nm);
    let stage = if fix.stage.trim().is_empty() {
        "—".to_string()
    } else {
        fix.stage.clone()
    };

    let body = row![
        text(fix.ident.clone())
            .size(size::SMALL)
            .color(style::INK)
            .width(Length::Fixed(90.0)),
        text(stage)
            .size(size::CAPTION)
            .color(style::INK_MUTED)
            .width(Length::Fixed(70.0)),
        text(distance)
            .size(size::SMALL)
            .color(style::INK)
            .width(Length::Fixed(70.0)),
        text(fix.altitude_label())
            .size(size::SMALL)
            .color(style::INK),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    container(body)
        .style(if index.is_multiple_of(2) {
            style::page_row_alt
        } else {
            style::row_odd
        })
        .padding(style::pad(4.0, 4.0))
        .width(Length::Fill)
        .into()
}

/// Page 6 — runway analysis: the planned runway/config for takeoff and
/// landing, and every runway SimBrief's TLR evaluated, with ILS frequency
/// and a heading derived from the runway identifier. See
/// `ofp::parse_tlr` for how this is sourced.
fn document_runway_page(b: &crate::ofp::Briefing) -> Element<'_, Message> {
    let Some(tlr) = &b.tlr else {
        return column![
            text("RUNWAY ANALYSIS").size(size::VALUE).color(style::INK),
            page_rule(),
            text(
                "No TLR data in this OFP. Enable Runway Analysis in SimBrief \
                 and reload the briefing."
            )
            .size(size::SMALL)
            .color(style::INK_MUTED),
        ]
        .spacing(14)
        .into();
    };

    let body = column![
        document_tlr_phase("takeoff", tlr.takeoff.as_ref()),
        page_rule(),
        document_tlr_phase("landing", tlr.landing.as_ref()),
    ]
    .spacing(14);

    column![
        text("RUNWAY ANALYSIS").size(size::VALUE).color(style::INK),
        page_rule(),
        scrollable(body)
            .height(Length::Fill)
            .direction(style::gutter())
            .style(style::scroller),
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn document_tlr_phase<'a>(
    label: &str,
    phase: Option<&'a crate::ofp::TlrPhase>,
) -> Element<'a, Message> {
    let Some(phase) = phase else {
        return column![
            page_title(label),
            text("No data for this phase.")
                .size(size::SMALL)
                .color(style::INK_MUTED),
        ]
        .spacing(6)
        .into();
    };

    let planned_runway = phase.planned_runway();
    let summary = row![
        page_field("planned rwy", &phase.conditions.planned_runway),
        page_field_owned(
            "config",
            planned_runway
                .map(tlr_planned_config)
                .unwrap_or_else(|| "—".to_string())
        ),
        page_field_owned("speeds", tlr_planned_speeds(phase)),
        page_field_owned("limit", tlr_planned_limit(planned_runway)),
    ]
    .spacing(24);

    let table: Element<'a, Message> = if phase.runways.is_empty() {
        text("No runway data.")
            .size(size::SMALL)
            .color(style::INK_MUTED)
            .into()
    } else {
        let mut rows = column![document_runway_table_header()].spacing(2);
        for (index, runway) in phase.runways.iter().enumerate() {
            rows = rows.push(document_runway_row(runway, index));
        }
        rows.into()
    };

    column![page_title(label), summary, table]
        .spacing(10)
        .into()
}

fn document_runway_table_header() -> Element<'static, Message> {
    row![
        text("RWY")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(50.0)),
        text("MAG CRS")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(56.0)),
        text("LENGTH")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(64.0)),
        text("MAX WT")
            .size(size::CAPTION)
            .color(style::INK_FAINT)
            .width(Length::Fixed(84.0)),
        text("ILS FREQ").size(size::CAPTION).color(style::INK_FAINT),
    ]
    .spacing(8)
    .into()
}

fn document_runway_row(runway: &crate::ofp::TlrRunway, index: usize) -> Element<'static, Message> {
    let heading = tlr_heading_label(runway.magnetic_course);
    let length = tlr_length_label(runway.length_ft);
    let weight = tlr_weight_label(runway);
    let ils = tlr_ils_label(&runway.ils_frequency);

    let body = row![
        text(runway.ident.clone())
            .size(size::SMALL)
            .color(style::INK)
            .width(Length::Fixed(50.0)),
        text(heading)
            .size(size::SMALL)
            .color(style::INK_MUTED)
            .width(Length::Fixed(56.0)),
        text(length)
            .size(size::SMALL)
            .color(style::INK)
            .width(Length::Fixed(64.0)),
        text(weight)
            .size(size::SMALL)
            .color(style::INK)
            .width(Length::Fixed(84.0)),
        text(ils).size(size::SMALL).color(style::INK),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    container(body)
        .style(if index.is_multiple_of(2) {
            style::page_row_alt
        } else {
            style::row_odd
        })
        .padding(style::pad(4.0, 4.0))
        .width(Length::Fill)
        .into()
}

fn document_chip(label: String) -> Element<'static, Message> {
    container(text(label).size(size::CAPTION).color(style::INK))
        .style(style::page_chip)
        .padding(style::pad(3.0, 7.0))
        .into()
}

fn document_accent_chip(label: String, colour: Color) -> Element<'static, Message> {
    container(text(label).size(size::CAPTION).color(colour))
        .style(style::page_accent_chip(colour))
        .padding(style::pad(3.0, 7.0))
        .into()
}

fn page_title(label: &str) -> Element<'static, Message> {
    text(style::sentence_case(label))
        .size(size::CAPTION)
        .color(style::INK_MUTED)
        .into()
}

fn page_rule() -> Element<'static, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .style(style::page_rule)
        .width(Length::Fill)
        .into()
}

fn page_field<'a>(label: &str, value: &'a str) -> Element<'a, Message> {
    column![
        page_title(label),
        text(value).size(size::BODY).color(style::INK),
    ]
    .spacing(3)
    .into()
}

/// Same as `page_field`, but for a freshly-computed `String` rather than
/// one borrowed from the `Briefing` — e.g. `b.navlog.len().to_string()`.
/// A plain `&str` can't be used there: the temporary `String` would be
/// dropped at the end of the statement while the returned `Element` still
/// held a reference into it. Taking the `String` by value sidesteps that.
fn page_field_owned(label: &str, value: String) -> Element<'static, Message> {
    column![
        page_title(label),
        text(value).size(size::BODY).color(style::INK),
    ]
    .spacing(3)
    .into()
}

/// An icon, an eyebrow label, the value in mono, and an optional muted
/// second line (a name, a "max ..." note, a secondary unit).
fn icon_field<'a>(
    icon: Icon,
    label: &str,
    value: &'a str,
    caption: Option<String>,
) -> Element<'a, Message> {
    let head = row![
        icons::view::<Message>(icon, style::CYAN, 19.0),
        eyebrow(label),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let mut stack = column![head, text(value).size(size::LABEL).color(style::TEXT)].spacing(4);
    if let Some(caption) = caption {
        if !caption.trim().is_empty() && caption != "—" {
            stack = stack.push(text(caption).size(size::CAPTION).color(style::SUBTLE));
        }
    }
    stack.width(Length::Fixed(150.0)).into()
}

/// Same as `icon_field`, but for a freshly-computed `String` rather than
/// one borrowed from the `Briefing` — same reasoning as
/// `page_field_owned` in the document view: a temporary `String` can't be
/// borrowed into an `Element` that outlives the statement it was built in.
fn icon_field_owned(
    icon: Icon,
    label: &str,
    value: String,
    caption: Option<String>,
) -> Element<'static, Message> {
    let head = row![
        icons::view::<Message>(icon, style::CYAN, 19.0),
        eyebrow(label),
    ]
    .spacing(6)
    .align_y(Vertical::Center);

    let mut stack = column![head, text(value).size(size::LABEL).color(style::TEXT)].spacing(4);
    if let Some(caption) = caption {
        if !caption.trim().is_empty() && caption != "—" {
            stack = stack.push(text(caption).size(size::CAPTION).color(style::SUBTLE));
        }
    }
    stack.width(Length::Fixed(150.0)).into()
}

fn weather_card<'a>(
    role: &str,
    icao: &'a str,
    groups: &[(&'static str, &'a str)],
) -> Element<'a, Message> {
    let mut body = column![row![
        text(role.to_uppercase())
            .size(size::CAPTION)
            .color(style::SUBTLE),
        text(icao).size(size::LABEL).color(style::CYAN),
    ]
    .spacing(8)
    .align_y(Vertical::Center)]
    .spacing(10);

    let mut any_decoded = false;
    for &(kind, raw) in groups {
        if raw.trim().is_empty() || raw == "—" {
            continue;
        }
        let decoded = crate::ofp::decode(raw);

        let mut group_box = column![row![
            text(kind.to_uppercase())
                .size(size::CAPTION)
                .color(style::MAGENTA),
            text(raw).size(size::CAPTION).color(style::MUTED),
        ]
        .spacing(8)]
        .spacing(8);

        if let Some(card) = &decoded {
            any_decoded = true;
            let mut pieces: Vec<Element<'a, Message>> = Vec::new();
            if let Some(category) = card.category {
                pieces.push(badge(category.label().to_string(), category.colour()));
            }
            if let Some((dir, speed)) = &card.wind {
                pieces.push(icon_chip(Icon::Wind, format!("{dir} / {speed}")));
            }
            if card.cavok {
                pieces.push(icon_chip(Icon::Sun, "CAVOK".to_string()));
            } else if let Some(vis) = &card.visibility {
                pieces.push(icon_chip(Icon::Eye, vis.clone()));
            }
            if !card.sky.is_empty() {
                let sky = card
                    .sky
                    .iter()
                    .map(|l| match l.height_ft {
                        Some(h) => format!("{} {h}ft", l.cover),
                        None => l.cover.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(" / ");
                pieces.push(icon_chip(Icon::Cloud, sky));
            }
            if !card.weather_codes.is_empty() {
                pieces.push(icon_chip(Icon::Cloud, card.weather_codes.join(" ")));
            }
            if let Some((t, d)) = card.temp_dewpoint {
                pieces.push(icon_chip(Icon::Thermometer, format!("{t}°C / {d}°C")));
            }
            if let Some(qnh) = &card.altimeter {
                pieces.push(icon_chip(Icon::Gauge, qnh.clone()));
            }

            const CHIPS_PER_LINE: usize = 4;
            let mut lines = Column::new().spacing(8);
            let mut current = row![].spacing(8);
            let total = pieces.len();
            for (index, piece) in pieces.into_iter().enumerate() {
                current = current.push(piece);
                if (index + 1) % CHIPS_PER_LINE == 0 || index + 1 == total {
                    lines = lines.push(current);
                    current = row![].spacing(8);
                }
            }
            group_box = group_box.push(lines);
        }

        body = body.push(group_box);
    }

    if !any_decoded {
        body = body.push(
            text("Not enough to decode.")
                .size(size::CAPTION)
                .color(style::SUBTLE),
        );
    }

    container(body)
        .style(style::strip)
        .padding(14)
        .width(Length::Fill)
        .into()
}

//
// Renders SimBrief's TLR (see `ofp::parse_tlr` for how it's sourced and
// why it's parsed as text rather than trusting a guessed JSON shape):
// the planned runway/config for each phase, and every runway the
// performance engine evaluated, with its ILS frequency and a heading
// derived from the runway identifier itself.

//
// See `ofp::parse_tlr` for how this is sourced: SimBrief's TLR is a fully
// structured `tlr.takeoff`/`tlr.landing` object, confirmed against a real
// payload, not free text. These small label helpers are shared between the
// Briefing tab's dark-styled panel and the Document view's paper-styled
// page — each just wraps the label in its own colour tokens.

fn tlr_heading_label(course: Option<u16>) -> String {
    course
        .map(|c| format!("{c:03}°"))
        .unwrap_or_else(|| "—".to_string())
}

fn tlr_length_label(length_ft: Option<u32>) -> String {
    length_ft
        .map(|l| format!("{l} ft"))
        .unwrap_or_else(|| "—".to_string())
}

fn tlr_ils_label(freq: &Option<String>) -> String {
    freq.clone().unwrap_or_else(|| "—".to_string())
}

fn tlr_weight_label(runway: &crate::ofp::TlrRunway) -> String {
    match (runway.max_weight, runway.max_weight_wet) {
        (Some(dry), Some(wet)) if dry != wet => format!("{dry} / {wet} wet"),
        (Some(dry), _) => dry.to_string(),
        (None, _) => "—".to_string(),
    }
}

/// The config string for the planned runway: takeoff shows thrust setting
/// + flex temp (e.g. "FLEX 53°"); landing has neither, so it falls back to
/// the flap setting SimBrief reports in `conditions`.
fn tlr_planned_config(runway: &crate::ofp::TlrRunway) -> String {
    match (&runway.thrust_setting, runway.flex_temperature) {
        (Some(thrust), Some(temp)) => format!("{thrust} {temp}°"),
        (Some(thrust), None) => thrust.clone(),
        (None, _) => runway
            .flap_setting
            .clone()
            .unwrap_or_else(|| "—".to_string()),
    }
}

/// V1/VR/V2 for takeoff; VREF (from whichever landing-distance block
/// matches the reported surface condition) for landing.
fn tlr_planned_speeds(phase: &crate::ofp::TlrPhase) -> String {
    let runway = phase.planned_runway();
    match runway.and_then(|r| r.speeds_v1) {
        Some(v1) => format!(
            "V1 {v1} / VR {} / V2 {}",
            runway
                .and_then(|r| r.speeds_vr)
                .map(|v| v.to_string())
                .unwrap_or_else(|| "—".to_string()),
            runway
                .and_then(|r| r.speeds_v2)
                .map(|v| v.to_string())
                .unwrap_or_else(|| "—".to_string()),
        ),
        None => phase
            .matching_distance()
            .and_then(|d| d.speeds_vref)
            .map(|v| format!("VREF {v}"))
            .unwrap_or_else(|| "—".to_string()),
    }
}

fn tlr_planned_limit(runway: Option<&crate::ofp::TlrRunway>) -> String {
    runway
        .and_then(|r| r.limit_code.clone())
        .unwrap_or_else(|| "—".to_string())
}

fn tlr_planned_weight_caption(phase: &crate::ofp::TlrPhase) -> Option<String> {
    phase
        .conditions
        .planned_weight
        .map(|w| format!("planned {w}"))
}

fn runway_analysis_panel(briefing: &crate::ofp::Briefing) -> Option<Element<'_, Message>> {
    let tlr = briefing.tlr.as_ref()?;

    Some(panel(
        "runway analysis",
        column![
            tlr_phase_panel("takeoff", tlr.takeoff.as_ref()),
            hairline(),
            tlr_phase_panel("landing", tlr.landing.as_ref()),
        ]
        .spacing(16)
        .into(),
    ))
}

fn tlr_phase_panel<'a>(
    label: &str,
    phase: Option<&'a crate::ofp::TlrPhase>,
) -> Element<'a, Message> {
    let Some(phase) = phase else {
        return column![
            eyebrow(label),
            text("No data for this phase.")
                .size(size::SMALL)
                .color(style::MUTED),
        ]
        .spacing(6)
        .into();
    };

    let planned_runway = phase.planned_runway();
    let summary = row![
        icon_field(
            if label == "takeoff" {
                Icon::PlaneTakeoff
            } else {
                Icon::PlaneLanding
            },
            "planned rwy",
            &phase.conditions.planned_runway,
            None
        ),
        icon_field_owned(
            Icon::Route,
            "config",
            planned_runway
                .map(tlr_planned_config)
                .unwrap_or_else(|| "—".to_string()),
            None
        ),
        icon_field_owned(Icon::Gauge, "speeds", tlr_planned_speeds(phase), None),
        icon_field_owned(
            Icon::Scale,
            "limit",
            tlr_planned_limit(planned_runway),
            tlr_planned_weight_caption(phase)
        ),
    ]
    .spacing(24);

    let table: Element<'a, Message> = if phase.runways.is_empty() {
        text("No runway data.")
            .size(size::SMALL)
            .color(style::MUTED)
            .into()
    } else {
        let mut rows = column![runway_table_header()].spacing(4);
        for (index, runway) in phase.runways.iter().enumerate() {
            rows = rows.push(runway_row(runway, index));
        }
        rows.into()
    };

    column![eyebrow(label), summary, table].spacing(10).into()
}

fn runway_table_header() -> Element<'static, Message> {
    row![
        text("RWY")
            .size(size::CAPTION)
            .color(style::SUBTLE)
            .width(Length::Fixed(56.0)),
        text("MAG CRS")
            .size(size::CAPTION)
            .color(style::SUBTLE)
            .width(Length::Fixed(60.0)),
        text("LENGTH")
            .size(size::CAPTION)
            .color(style::SUBTLE)
            .width(Length::Fixed(70.0)),
        text("MAX WT")
            .size(size::CAPTION)
            .color(style::SUBTLE)
            .width(Length::Fixed(90.0)),
        text("ILS FREQ").size(size::CAPTION).color(style::SUBTLE),
    ]
    .spacing(8)
    .into()
}

fn runway_row(runway: &crate::ofp::TlrRunway, index: usize) -> Element<'static, Message> {
    let heading = tlr_heading_label(runway.magnetic_course);
    let length = tlr_length_label(runway.length_ft);
    let weight = tlr_weight_label(runway);
    let ils = tlr_ils_label(&runway.ils_frequency);

    let body = row![
        text(runway.ident.clone())
            .size(size::SMALL)
            .color(style::TEXT)
            .width(Length::Fixed(56.0)),
        text(heading)
            .size(size::SMALL)
            .color(style::MUTED)
            .width(Length::Fixed(60.0)),
        text(length)
            .size(size::SMALL)
            .color(style::TEXT)
            .width(Length::Fixed(70.0)),
        text(weight)
            .size(size::SMALL)
            .color(style::TEXT)
            .width(Length::Fixed(90.0)),
        text(ils).size(size::SMALL).color(style::CYAN),
    ]
    .spacing(8)
    .align_y(Vertical::Center);

    container(body)
        .style(if index.is_multiple_of(2) {
            style::row_even
        } else {
            style::row_odd
        })
        .padding(style::pad(4.0, 4.0))
        .width(Length::Fill)
        .into()
}

fn icon_chip(icon: Icon, value: String) -> Element<'static, Message> {
    container(
        row![
            icons::view::<Message>(icon, style::MUTED, 17.0),
            text(value).size(size::SMALL).color(style::TEXT),
        ]
        .spacing(6)
        .align_y(Vertical::Center),
    )
    .style(|_t: &Theme| container::Style {
        background: Some(Background::Color(style::RAISED)),
        border: Border {
            color: style::HAIRLINE,
            width: 1.0,
            radius: 5.0.into(),
        },
        ..container::Style::default()
    })
    .padding(style::pad(5.0, 9.0))
    .into()
}

fn route_airport<'a>(
    label: &'static str,
    icao: &'a str,
    name: Option<&'a str>,
    runway: &'a str,
    (procedure_label, procedure): (&'static str, &'a str),
    category: Category,
) -> Element<'a, Message> {
    let mut airport = column![
        eyebrow(label),
        text(icao).size(size::DISPLAY).color(style::TEXT),
    ]
    .spacing(4);
    if let Some(name) = name {
        airport = airport.push(text(name).size(size::BODY).color(style::SUBTLE));
    }

    let mut details = row![
        route_detail("Runway", runway),
        route_detail(procedure_label, procedure),
    ]
    .spacing(16)
    .align_y(Vertical::Bottom);
    // "—", "NONE" and "DCT" have no chart.
    if procedure.chars().any(|c| c.is_ascii_digit()) {
        details = details.push(
            button(btn_label(
                Icon::Map,
                &format!("{procedure_label} chart"),
                style::MUTED,
                size::BODY,
            ))
            .style(style::secondary)
            .padding(style::pad(6.0, 10.0))
            .on_press(Message::Charts(crate::charts::Msg::Procedure(
                crate::charts::Procedure {
                    icao: icao.trim().to_ascii_uppercase(),
                    category,
                    ident: procedure.to_string(),
                    runway: runway.to_string(),
                },
            ))),
        );
    }

    container(column![airport, details.wrap()].spacing(12))
        .style(style::strip)
        .padding(12)
        .width(Length::Fill)
        .into()
}

fn route_detail<'a>(label: &'static str, value: &'a str) -> Element<'a, Message> {
    column![
        eyebrow(label),
        text(value).size(size::LABEL).color(style::TEXT),
    ]
    .spacing(3)
    .into()
}

/// The X-Plane folder: where AIRAC data, standard target directories and
/// airport layouts are found.
fn xplane_settings(app: &Wilco) -> Element<'_, Message> {
    let root = row![
        text("X-Plane root")
            .size(size::BODY)
            .color(style::MUTED)
            .width(Length::Fixed(120.0)),
        text_input("/path/to/X-Plane 12", &app.xplane_root)
            .on_input(Message::XplaneRoot)
            .padding(style::pad(7.0, 9.0))
            .size(size::BODY)
            .style(style::input),
        button(btn_label(Icon::Folder, "Browse", style::MUTED, size::SMALL))
            .style(style::secondary)
            .padding(style::pad(6.0, 10.0))
            .on_press(Message::PickXplaneRoot),
    ]
    .spacing(10)
    .align_y(Vertical::Center);

    let folder = crate::paths::expand(&app.xplane_root);
    let status = if app.xplane_root.trim().is_empty() {
        text("Not set. AIRAC installs, standard target directories and airport layouts need it.")
            .color(style::AMBER)
    } else if folder.join("Resources").is_dir() {
        text("X-Plane found. Used for AIRAC data, standard target directories and airport layouts on the map.")
            .color(style::SUBTLE)
    } else {
        text("No X-Plane installation in this folder. Pick the one that holds Resources and Custom Scenery.")
            .color(style::RED)
    };

    column![root, status.size(size::CAPTION)].spacing(8).into()
}

/// Where each flightplan format is written.
fn directory_settings(app: &Wilco) -> Element<'_, Message> {
    let mut rows = Column::new().spacing(2);
    for (index, spec) in FORMATS.iter().enumerate() {
        let key = spec.key;
        let standard = app.uses_standard(key);
        let value = app.format_dir_display(key);

        let mut field = text_input("not set", &value)
            .padding(style::pad(6.0, 8.0))
            .size(size::SMALL)
            .style(style::input);
        if !standard {
            field = field.on_input(move |v| Message::DirEdited(key.to_string(), v));
        }

        let mut browse = button(btn_label(Icon::Folder, "Browse", style::MUTED, size::SMALL))
            .style(style::secondary)
            .padding(style::pad(5.0, 8.0))
            .width(Length::Fixed(92.0));
        if !standard {
            browse = browse.on_press(Message::PickDir(key.to_string()));
        }

        let mut standard_toggle = checkbox(standard)
            .label("Standard")
            .size(15)
            .text_size(size::SMALL)
            .style(style::toggle);
        if spec.standard_path.is_some() {
            standard_toggle =
                standard_toggle.on_toggle(move |v| Message::ToggleStandardDir(key.to_string(), v));
        }

        let body = row![
            text(key)
                .size(size::BODY)
                .width(Length::Fixed(88.0))
                .color(style::TEXT),
            container(field).width(Length::Fill),
            container(standard_toggle).width(Length::Fixed(104.0)),
            browse,
        ]
        .spacing(8)
        .align_y(Vertical::Center);

        rows = rows.push(
            container(body)
                .style(if index.is_multiple_of(2) {
                    style::row_even
                } else {
                    style::row_odd
                })
                .padding(style::pad(6.0, 8.0))
                .width(Length::Fill),
        );
    }

    column![
        rows,
        text(
            "Standard resolves to X-Plane's own folders under the X-Plane root. \
             TDS has no standard folder, so set that one by hand."
        )
        .size(size::CAPTION)
        .color(style::SUBTLE),
    ]
    .spacing(8)
    .into()
}

fn settings_page(app: &Wilco) -> Element<'_, Message> {
    use crate::config::Graphics;

    let mut options = Column::new().spacing(8);
    for choice in Graphics::ALL {
        let selected = app.graphics == choice;
        let detail = match choice {
            Graphics::Integrated => {
                "Recommended. Draws on the low-power GPU, so on a laptop with two \
                 GPUs the dedicated one can stay asleep and save battery."
            }
            Graphics::Dedicated => {
                "Draws on the high-performance GPU. Only worth it if charts feel \
                 slow to pan and zoom on the integrated GPU."
            }
            Graphics::Software => {
                "Hardware acceleration off. The CPU draws everything, which gets \
                 heavy with a live chart open. Use it if the window is blank or \
                 glitches with your graphics driver."
            }
        };
        let (mark, mark_colour) = if selected {
            (Icon::SquareCheck, style::CYAN)
        } else {
            (Icon::Square, style::SUBTLE)
        };
        options = options.push(
            button(
                row![
                    icons::view::<Message>(mark, mark_colour, 16.0),
                    column![
                        text(choice.to_string()).size(size::LABEL),
                        text(detail).size(size::SMALL).color(style::MUTED),
                    ]
                    .spacing(3),
                ]
                .spacing(10)
                .align_y(Vertical::Center),
            )
            .style(style::chip(selected))
            .padding(style::pad(10.0, 12.0))
            .width(Length::Fill)
            .on_press(Message::Graphics(choice)),
        );
    }

    let status = if app.graphics == app.graphics_running {
        text("Saved. In use now.")
            .size(size::CAPTION)
            .color(style::SUBTLE)
    } else {
        text(format!(
            "Saved. wilco is still running on {} until you restart it.",
            app.graphics_running
        ))
        .size(size::CAPTION)
        .color(style::AMBER)
    };

    let sections = column![
        panel("X-Plane installation", xplane_settings(app)),
        panel("target directories", directory_settings(app)),
        panel("graphics", column![options, status].spacing(10).into()),
    ]
    .spacing(14);

    column![
        page_head("Settings"),
        text("Changes are saved as you make them.")
            .size(size::CAPTION)
            .color(style::SUBTLE),
        scrollable(sections)
            .height(Length::Fill)
            .direction(style::gutter())
            .style(style::scroller),
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

fn help_page() -> Element<'static, Message> {
    let block = |title: &'static str, lines: Vec<&'static str>| {
        let mut items = Column::new().spacing(6);
        for line in lines {
            items = items.push(
                row![
                    text("·").size(size::BODY).color(style::MAGENTA),
                    text(line).size(size::BODY).color(style::TEXT),
                ]
                .spacing(8),
            );
        }
        panel(title, items.into())
    };

    column![
        page_head("Help"),
        block(
            "flightplans",
            vec![
                "Enter your numeric SimBrief ID, then pick the formats you fly with.",
                "Set the X-Plane root once and most formats resolve their own folder.",
                "Fetch and download pulls the current plan for every selected format.",
                "Auto-update polls SimBrief every 30 seconds and offers new plans as they appear.",
                "Zibo always writes b738x.xml; every other format rotates 01, 02, 03…",
            ],
        ),
        block(
            "airac",
            vec![
                "Download the Navigraph ZIPs yourself, then point the source folder at them.",
                "Enable the add-ons you want and install all enabled in one pass.",
                "Cycle numbers come from each add-on's own .index or cycle.json file.",
                "Green matches the reference cycle, amber is behind it, blue is ahead of it.",
            ],
        ),
        Space::new().width(Length::Fill).height(Length::Fill),
    ]
    .spacing(14)
    .height(Length::Fill)
    .into()
}

fn license_page() -> Element<'static, Message> {
    let body = "";

    column![
        page_head("License · GPL v3 or later"),
        container(
            scrollable(text(body).size(size::BODY))
                .direction(style::gutter())
                .style(style::scroller)
        )
        .style(style::panel)
        .padding(16)
        .height(Length::Fill),
    ]
    .spacing(14)
    .height(Length::Fill)
    .into()
}

fn page_head(title: &'static str) -> Element<'static, Message> {
    row![
        button(text("Back").size(size::BODY).wrapping(Wrapping::None))
            .style(style::ghost)
            .padding(style::pad(4.0, 8.0))
            .on_press(Message::Page(Page::Main)),
        text(title).size(size::HEADING),
    ]
    .spacing(12)
    .align_y(Vertical::Center)
    .into()
}

fn panel<'a>(title: &str, body: Element<'a, Message>) -> Element<'a, Message> {
    let heading = text(style::sentence_case(title))
        .size(size::VALUE)
        .color(style::TEXT);
    container(column![heading, body].spacing(12))
        .style(style::panel)
        .padding(16)
        .width(Length::Fill)
        .into()
}

fn btn_label(icon: Icon, label: &str, colour: Color, size: u32) -> Element<'static, Message> {
    row![
        icons::view::<Message>(icon, colour, (size as f32) + 6.0),
        text(label.to_string()).size(size).wrapping(Wrapping::None),
    ]
    .spacing(7)
    .align_y(Vertical::Center)
    .into()
}

fn eyebrow(label: &str) -> Element<'static, Message> {
    text(style::sentence_case(label))
        .size(size::SMALL)
        .color(style::SUBTLE)
        .into()
}

fn badge(label: String, colour: Color) -> Element<'static, Message> {
    container(
        text(label)
            .size(size::CAPTION)
            .color(colour)
            .wrapping(Wrapping::None),
    )
    .style(style::badge(colour))
    .padding(style::pad(3.0, 7.0))
    .into()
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

fn hairline() -> Element<'static, Message> {
    container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
        .style(style::divider)
        .width(Length::Fill)
        .into()
}

fn vline() -> Element<'static, Message> {
    container(
        Space::new()
            .width(Length::Fixed(1.0))
            .height(Length::Fixed(34.0)),
    )
    .style(style::divider)
    .into()
}

fn with_tip<'a>(content: Element<'a, Message>, tip: &'static str) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(tip).size(size::SMALL))
            .style(style::tooltip_box)
            .padding(8)
            .max_width(320),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

fn console<'a>(lines: &'a [LogLine], id: &'static str, title: &str) -> Element<'a, Message> {
    let mut body = Column::new().spacing(3);
    if lines.is_empty() {
        body = body.push(
            text("Nothing logged yet.")
                .size(size::SMALL)
                .color(style::SUBTLE),
        );
    }
    for line in lines {
        body = body.push(
            row![
                text(&line.stamp)
                    .size(size::CAPTION)
                    .font(style::NUMERIC)
                    .color(style::SUBTLE)
                    .width(Length::Fixed(62.0)),
                text(&line.text).size(size::SMALL).color(line.kind.colour()),
            ]
            .spacing(8),
        );
    }

    column![
        eyebrow(title),
        container(
            scrollable(body)
                .id(iced::widget::Id::new(id))
                .height(Length::Fill)
                .width(Length::Fill)
                .direction(style::gutter())
                .style(style::scroller)
        )
        .style(style::console)
        .padding(10)
        .height(Length::Fill)
        .width(Length::Fill),
    ]
    .spacing(6)
    .height(Length::Fill)
    .into()
}

fn cycle_text(scan: &TargetScan) -> String {
    scan.cycle
        .map(|c| c.to_string())
        .unwrap_or_else(|| "----".to_string())
}

fn revision_text(scan: &TargetScan) -> String {
    match (scan.cycle, scan.revision) {
        (Some(_), Some(revision)) => format!("revision {revision}"),
        (Some(_), None) => "revision unknown".to_string(),
        _ => "nothing found on disk".to_string(),
    }
}

fn short_revision(scan: &TargetScan) -> String {
    scan.revision.map(|r| format!(" r{r}")).unwrap_or_default()
}

fn blank_to_dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_string()
    } else {
        value.to_string()
    }
}

/// The vertical profile on a canvas, so its labels render in the bundled
/// B612 Mono like every other value (an SVG only sees system fonts).
/// Holds at least two fixes, each with an altitude.
struct Profile<'a> {
    points: Vec<&'a crate::ofp::NavlogFix>,
}

impl<M> canvas::Program<M> for Profile<'_> {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        use canvas::{LineDash, Path, Stroke, Text};
        use iced::alignment::Horizontal;
        use iced::Point;

        let mut frame = canvas::Frame::new(renderer, bounds.size());
        let points = &self.points;
        let (left, right, top, bottom) = (40.0_f32, 10.0_f32, 24.0_f32, 20.0_f32);
        let plot_w = (bounds.width - left - right).max(1.0);
        let plot_h = (bounds.height - top - bottom).max(1.0);
        let max_dist = points
            .last()
            .map(|f| f.distance_from_origin_nm)
            .unwrap_or(1.0)
            .max(1.0);
        let max_alt = points
            .iter()
            .filter_map(|f| f.altitude_ft)
            .fold(0.0_f64, f64::max)
            .max(1000.0);
        let x_of = |d: f64| left + (d / max_dist) as f32 * plot_w;
        let y_of = |a: f64| top + plot_h - (a / max_alt) as f32 * plot_h;
        let at = |f: &crate::ofp::NavlogFix| {
            Point::new(
                x_of(f.distance_from_origin_nm),
                y_of(f.altitude_ft.unwrap_or(0.0)),
            )
        };
        let baseline = top + plot_h;
        let rule = |width: f32| {
            Stroke::default()
                .with_width(width)
                .with_color(style::PAPER_BORDER)
        };
        let label = |content: String, position: Point, align_x: Horizontal| Text {
            content,
            position,
            size: (size::CAPTION as f32).into(),
            color: style::INK_MUTED,
            font: style::NUMERIC,
            align_x: align_x.into(),
            align_y: Vertical::Bottom,
            ..Text::default()
        };

        // Ground baseline.
        frame.stroke(
            &Path::line(
                Point::new(left, baseline),
                Point::new(bounds.width - right, baseline),
            ),
            rule(1.0),
        );

        // Dashed markers at every climb/cruise/descent stage transition
        // (in practice: top of climb and top of descent).
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if !a.stage.is_empty() && !b.stage.is_empty() && a.stage != b.stage {
                let x = x_of(b.distance_from_origin_nm);
                frame.stroke(
                    &Path::line(Point::new(x, top), Point::new(x, baseline)),
                    Stroke {
                        line_dash: LineDash {
                            segments: &[3.0, 3.0],
                            offset: 0,
                        },
                        ..rule(1.0)
                    },
                );
            }
        }

        // Filled area under the profile, then the line itself.
        let line = Path::new(|p| {
            p.move_to(at(points[0]));
            for fix in &points[1..] {
                p.line_to(at(fix));
            }
        });
        let area = Path::new(|p| {
            p.move_to(Point::new(at(points[0]).x, baseline));
            for fix in points.iter() {
                p.line_to(at(fix));
            }
            p.line_to(Point::new(at(points[points.len() - 1]).x, baseline));
            p.close();
        });
        frame.fill(
            &area,
            Color {
                a: 0.10,
                ..style::INK
            },
        );
        frame.stroke(
            &line,
            Stroke::default().with_width(1.6).with_color(style::INK),
        );

        // Top-of-scale altitude.
        frame.fill_text(label(
            format!("FL{}", (max_alt / 100.0).round() as i64),
            Point::new(left, top - 8.0),
            Horizontal::Left,
        ));

        // A dot at every waypoint, its ident above. An ident is skipped
        // where it would overlap the last one placed, so dense navlogs stay
        // readable; departure and arrival are always labelled.
        // B612 Mono advances every glyph 0.65 em.
        let char_width = size::CAPTION as f32 * 0.65;
        let last_index = points.len() - 1;
        let mut placed_right: Option<f32> = None;
        let mut idents = Vec::new();
        for (index, fix) in points.iter().enumerate() {
            let p = at(fix);
            frame.fill(&Path::circle(p, 2.0), style::INK);

            let half = fix.ident.chars().count() as f32 * char_width / 2.0;
            let clear = placed_right.is_none_or(|r| p.x - half >= r + 4.0);
            if index == 0 || index == last_index || clear {
                placed_right = Some(p.x + half);
                // Keep the end labels inside the canvas.
                let x = p.x.clamp(half, bounds.width - half);
                idents.push(label(
                    fix.ident.clone(),
                    Point::new(x, (p.y - 6.0).max(top - 2.0)),
                    Horizontal::Center,
                ));
            }
        }
        // Over everything else, each on a patch of paper, so the line never
        // cuts through an ident.
        let caption = size::CAPTION as f32;
        for ident in idents {
            let width = ident.content.chars().count() as f32 * char_width + 4.0;
            frame.fill(
                &Path::rounded_rectangle(
                    Point::new(
                        ident.position.x - width / 2.0,
                        ident.position.y - caption - 1.0,
                    ),
                    iced::Size::new(width, caption + 2.0),
                    2.0.into(),
                ),
                style::PAPER,
            );
            frame.fill_text(ident);
        }

        vec![frame.into_geometry()]
    }
}
