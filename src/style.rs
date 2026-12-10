use iced::widget::{button, checkbox, container, pick_list, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

macro_rules! rgb {
    ($r:expr, $g:expr, $b:expr) => {
        Color {
            r: $r as f32 / 255.0,
            g: $g as f32 / 255.0,
            b: $b as f32 / 255.0,
            a: 1.0,
        }
    };
}

pub const BASE: Color = rgb!(0x0a, 0x0f, 0x14);
pub const RAIL: Color = rgb!(0x07, 0x0b, 0x0f);
pub const PANEL: Color = rgb!(0x10, 0x18, 0x21);
pub const RAISED: Color = rgb!(0x16, 0x20, 0x2b);
pub const SUNKEN: Color = rgb!(0x08, 0x0d, 0x12);
pub const HAIRLINE: Color = rgb!(0x22, 0x30, 0x40);

pub const TEXT: Color = rgb!(0xdc, 0xe6, 0xf0);
pub const MUTED: Color = rgb!(0x7e, 0x8f, 0xa3);
/// Labels and captions that carry information. At least 4.6:1 on every
/// dark surface, so small text stays readable where FAINT (2.7:1) did not.
pub const SUBTLE: Color = rgb!(0x78, 0x8a, 0x9f);
/// Decoration only: icons beside a label, separators, disabled text.
pub const FAINT: Color = rgb!(0x55, 0x64, 0x76);

pub const CYAN: Color = rgb!(0x4a, 0xa3, 0xff);
pub const GREEN: Color = rgb!(0x3f, 0xbf, 0x6f);
pub const AMBER: Color = rgb!(0xf0, 0xc2, 0x4b);
pub const MAGENTA: Color = rgb!(0xd9, 0x8c, 0xc8);
pub const RED: Color = rgb!(0xe5, 0x73, 0x73);
pub const LAMP_OFF: Color = rgb!(0x4a, 0x55, 0x63);
/// Own-ship marker on charts. The FMS magenta, deepened until it holds
/// 4.5:1 against white chart paper and 4.2:1 against the dark well.
pub const OWNSHIP: Color = rgb!(0xd0, 0x34, 0x9c);

/// B612, the typeface Airbus and ENAC drew for cockpit displays, bundled so
/// every OS renders the same face. Named explicitly everywhere: `Font::DEFAULT`
/// is the *generic* sans-serif, which each OS resolves to its own font.
pub const UI: Font = Font::with_name("B612");
/// B612 Mono, for values that change while you watch (live position, speed,
/// progress, log timestamps) and for codes and idents. Every glyph is one
/// width, so a readout does not shimmy as it updates.
pub const NUMERIC: Font = Font::with_name("B612 Mono");

pub const UI_BYTES: &[u8] = include_bytes!("../assets/fonts/B612-Regular.ttf");
pub const NUMERIC_BYTES: &[u8] = include_bytes!("../assets/fonts/B612Mono-Regular.ttf");

/// Chart category accents. GEO green, warning amber and error red are taken,
/// so these stay clear of them.
pub fn category(category: crate::chartfox::Category) -> Color {
    use crate::chartfox::Category;
    match category {
        Category::Ground => CYAN,
        Category::Departure => MAGENTA,
        Category::Arrival => rgb!(0x4c, 0xc9, 0xc9),
        Category::Approach => rgb!(0xf0, 0x9a, 0x5a),
        Category::Reference => rgb!(0xa9, 0x9b, 0xf0),
        Category::Other => MUTED,
    }
}

/// Drawing inks: each holds at least 3:1 against white chart paper.
pub fn ink(ink: crate::annotate::Ink) -> Color {
    use crate::annotate::Ink;
    match ink {
        Ink::Green => rgb!(0x12, 0x8a, 0x45),
        Ink::Blue => rgb!(0x1f, 0x6f, 0xe0),
        Ink::Orange => rgb!(0xd0, 0x6a, 0x00),
        Ink::Red => rgb!(0xd9, 0x30, 0x30),
    }
}

/// Capitalize interface labels while preserving acronyms and proper names.
pub fn sentence_case(label: &str) -> String {
    let mut chars = label.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Type scale. Each role is one decision; nothing in the UI should sit
/// outside it.
pub mod size {
    /// Eyebrows, captions, metadata. The floor: nothing renders smaller.
    pub const CAPTION: u32 = 11;
    /// Secondary UI text, small buttons, console lines.
    pub const SMALL: u32 = 12;
    /// Default body and control text.
    pub const BODY: u32 = 13;
    /// Navigation, primary buttons, field values.
    pub const LABEL: u32 = 14;
    /// Emphasised values (callsign, aircraft type).
    pub const VALUE: u32 = 15;
    /// Section headings.
    pub const HEADING: u32 = 20;
    /// Airport codes in the route header.
    pub const DISPLAY: u32 = 26;
    /// The one hero number per view (installed AIRAC cycle).
    pub const HERO: u32 = 34;
}

// The native OFP document view is deliberately paper-toned rather than
// matching the avionics-panel dark theme above: it is meant to read as
// "this is a page," floating on the dark canvas, not as another panel.
pub const PAPER: Color = rgb!(0xf4, 0xef, 0xe3);
pub const PAPER_RAISED: Color = rgb!(0xe9, 0xe2, 0xd0);
pub const PAPER_BORDER: Color = rgb!(0xc9, 0xbf, 0xa6);

pub const INK: Color = rgb!(0x1e, 0x1a, 0x14);
pub const INK_MUTED: Color = rgb!(0x6b, 0x62, 0x52);
pub const INK_FAINT: Color = rgb!(0x9a, 0x90, 0x7c);

/// Vertical/horizontal padding, spelled out so there is no ambiguity about
/// which numeric conversion is in play.
pub fn pad(vertical: f32, horizontal: f32) -> iced::Padding {
    iced::Padding {
        top: vertical,
        right: horizontal,
        bottom: vertical,
        left: horizontal,
    }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Wilco".to_string(),
        iced::theme::Palette {
            background: BASE,
            text: TEXT,
            primary: CYAN,
            success: GREEN,
            warning: AMBER,
            danger: RED,
        },
    )
}

pub fn rail(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(RAIL)),
        border: Border {
            color: HAIRLINE,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn panel(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PANEL)),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn strip(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(RAISED)),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

/// Flight strip when the fetched plan differs from the stored one.
pub fn strip_new(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(RAISED)),
        border: Border {
            color: MAGENTA,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn console(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SUNKEN)),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn row_even(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color { a: 0.35, ..RAISED })),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn row_odd(_t: &Theme) -> container::Style {
    container::Style::default()
}

pub fn divider(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(HAIRLINE)),
        ..container::Style::default()
    }
}

pub fn lamp(colour: Color) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(colour)),
        border: Border {
            color: Color { a: 0.35, ..colour },
            width: 3.0,
            radius: 7.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn notice(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(Color { a: 0.10, ..accent })),
        border: Border {
            color: Color { a: 0.55, ..accent },
            width: 1.0,
            radius: 8.0.into(),
        },
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

pub fn badge(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(Color { a: 0.14, ..accent })),
        border: Border {
            color: Color { a: 0.45, ..accent },
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(accent),
        ..container::Style::default()
    }
}

fn shadow_none() -> Shadow {
    Shadow {
        color: Color::TRANSPARENT,
        offset: Vector::ZERO,
        blur_radius: 0.0,
    }
}

/// Filled action. Used once per screen for the thing the screen exists to do.
pub fn primary(_t: &Theme, status: button::Status) -> button::Style {
    let base = CYAN;
    let (bg, fg) = match status {
        button::Status::Active => (Color { a: 0.16, ..base }, base),
        button::Status::Hovered => (Color { a: 0.26, ..base }, Color::WHITE),
        button::Status::Pressed => (Color { a: 0.34, ..base }, Color::WHITE),
        button::Status::Disabled => (Color { a: 0.05, ..base }, FAINT),
    };
    button::Style {
        snap: false,
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            color: Color {
                a: if matches!(status, button::Status::Disabled) {
                    0.15
                } else {
                    0.7
                },
                ..base
            },
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: shadow_none(),
    }
}

pub fn secondary(_t: &Theme, status: button::Status) -> button::Style {
    let (bg, border, fg) = match status {
        button::Status::Active => (RAISED, HAIRLINE, TEXT),
        button::Status::Hovered => (
            Color {
                r: 0.13,
                g: 0.18,
                b: 0.24,
                a: 1.0,
            },
            CYAN,
            TEXT,
        ),
        button::Status::Pressed => (SUNKEN, CYAN, TEXT),
        button::Status::Disabled => (Color { a: 0.4, ..RAISED }, HAIRLINE, FAINT),
    };
    button::Style {
        snap: false,
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            color: border,
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: shadow_none(),
    }
}

pub fn ghost(_t: &Theme, status: button::Status) -> button::Style {
    let fg = match status {
        button::Status::Hovered | button::Status::Pressed => TEXT,
        button::Status::Disabled => FAINT,
        button::Status::Active => MUTED,
    };
    button::Style {
        snap: false,
        background: None,
        text_color: fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        shadow: shadow_none(),
    }
}

pub fn danger(_t: &Theme, status: button::Status) -> button::Style {
    let (bg, fg) = match status {
        button::Status::Active => (Color { a: 0.10, ..RED }, RED),
        button::Status::Hovered | button::Status::Pressed => {
            (Color { a: 0.22, ..RED }, Color::WHITE)
        }
        button::Status::Disabled => (Color { a: 0.04, ..RED }, FAINT),
    };
    button::Style {
        snap: false,
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            color: Color { a: 0.55, ..RED },
            width: 1.0,
            radius: 7.0.into(),
        },
        shadow: shadow_none(),
    }
}

/// Navigation entry in the left rail. Active state gets a magenta bar via
/// a thick left border, the way an FMS marks the active page.
pub fn nav(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            snap: false,
            background: Some(Background::Color(if selected {
                Color { a: 0.10, ..MAGENTA }
            } else if hovered {
                Color { a: 0.5, ..RAISED }
            } else {
                Color::TRANSPARENT
            })),
            text_color: if selected {
                TEXT
            } else if hovered {
                TEXT
            } else {
                MUTED
            },
            border: Border {
                color: if selected {
                    Color { a: 0.6, ..MAGENTA }
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: shadow_none(),
        }
    }
}

/// Format selector chip.
pub fn chip(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            snap: false,
            background: Some(Background::Color(if selected {
                Color { a: 0.16, ..CYAN }
            } else if hovered {
                RAISED
            } else {
                Color { a: 0.55, ..RAISED }
            })),
            text_color: if selected { Color::WHITE } else { MUTED },
            border: Border {
                color: if selected {
                    CYAN
                } else if hovered {
                    HAIRLINE
                } else {
                    Color { a: 0.6, ..HAIRLINE }
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: shadow_none(),
        }
    }
}

pub fn input(_t: &Theme, status: text_input::Status) -> text_input::Style {
    let (bg, border) = match status {
        text_input::Status::Active => (SUNKEN, HAIRLINE),
        text_input::Status::Hovered => (SUNKEN, Color { a: 0.6, ..CYAN }),
        text_input::Status::Focused { .. } => (SUNKEN, CYAN),
        text_input::Status::Disabled => (Color { a: 0.5, ..SUNKEN }, HAIRLINE),
    };
    text_input::Style {
        background: Background::Color(bg),
        border: Border {
            color: border,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: MUTED,
        placeholder: FAINT,
        value: if matches!(status, text_input::Status::Disabled) {
            MUTED
        } else {
            TEXT
        },
        selection: Color { a: 0.35, ..CYAN },
    }
}

pub fn toggle(_t: &Theme, status: checkbox::Status) -> checkbox::Style {
    let checked = matches!(
        status,
        checkbox::Status::Active { is_checked: true }
            | checkbox::Status::Hovered { is_checked: true }
    );
    checkbox::Style {
        background: Background::Color(if checked {
            Color { a: 0.9, ..CYAN }
        } else {
            SUNKEN
        }),
        icon_color: BASE,
        border: Border {
            color: if checked { CYAN } else { HAIRLINE },
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(TEXT),
    }
}

pub fn bar(_t: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(SUNKEN),
        bar: Background::Color(CYAN),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 3.0.into(),
        },
    }
}

/// Vertical scrolling with the bar in its own gutter beside the content, so
/// it never covers card borders, badges or text.
pub fn gutter() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(6)
            .scroller_width(6)
            .spacing(6),
    )
}

pub fn scroller(_t: &Theme, _status: scrollable::Status) -> scrollable::Style {
    let rail = scrollable::Rail {
        background: Some(Background::Color(Color::TRANSPARENT)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        scroller: scrollable::Scroller {
            background: Background::Color(HAIRLINE),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 3.0.into(),
            },
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(Color { a: 0.9, ..RAISED }),
            border: Border {
                color: HAIRLINE,
                width: 1.0,
                radius: 999.0.into(),
            },
            shadow: shadow_none(),
            icon: TEXT,
        },
    }
}

/// The document page itself: paper background, a hairline paper-toned
/// border, and a soft drop shadow so it visually lifts off the dark canvas
/// behind it, the way a printed sheet would.
pub fn page(_t: &Theme) -> container::Style {
    container::Style {
        snap: false,
        background: Some(Background::Color(PAPER)),
        text_color: Some(INK),
        border: Border {
            color: PAPER_BORDER,
            width: 1.0,
            radius: 3.0.into(),
        },
        shadow: Shadow {
            color: Color { a: 0.55, ..BASE },
            offset: Vector::new(0.0, 10.0),
            blur_radius: 28.0,
        },
    }
}

/// Hairline divider between sections on a document page.
pub fn page_rule(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PAPER_BORDER)),
        ..container::Style::default()
    }
}

/// Muted background chip for weather / metadata values on a document page.
pub fn page_chip(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PAPER_RAISED)),
        border: Border {
            color: PAPER_BORDER,
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(INK),
        ..container::Style::default()
    }
}

/// Accent chip for flight-category badges (VFR/MVFR/IFR/LIFR) on a
/// document page — same accent colours as the rest of the app, just
/// legible against the paper background.
pub fn page_accent_chip(accent: Color) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(Color { a: 0.16, ..accent })),
        border: Border {
            color: Color { a: 0.55, ..accent },
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(accent),
        ..container::Style::default()
    }
}

/// Zebra-striping for alternating rows in the nav log table.
pub fn page_row_alt(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color {
            a: 0.5,
            ..PAPER_RAISED
        })),
        ..container::Style::default()
    }
}

pub fn tooltip_box(_t: &Theme) -> container::Style {
    container::Style {
        snap: false,
        background: Some(Background::Color(RAISED)),
        text_color: Some(TEXT),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 6.0.into(),
        },
        shadow: Shadow {
            color: Color { a: 0.5, ..BASE },
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
    }
}

/// Chart list entry in the Charts sidebar. Selection is carried by the
/// background and a cyan edge, not by colour alone: text also brightens.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_t, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            snap: false,
            background: Some(Background::Color(if selected {
                Color { a: 0.14, ..CYAN }
            } else if hovered {
                Color { a: 0.6, ..RAISED }
            } else {
                Color::TRANSPARENT
            })),
            text_color: if selected || hovered { TEXT } else { MUTED },
            border: Border {
                color: if selected {
                    Color { a: 0.55, ..CYAN }
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: shadow_none(),
        }
    }
}

/// Ink sample in the drawing toolbar.
pub fn swatch(colour: Color) -> impl Fn(&Theme) -> container::Style {
    move |_t| container::Style {
        background: Some(Background::Color(colour)),
        border: Border {
            radius: 7.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// The chart viewer frame: toolbar, well and footer share one surface.
pub fn stage(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(PANEL)),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

/// The dark well the chart sheet floats in. Square corners: it runs edge to
/// edge inside the stage, between the toolbar and footer rules.
pub fn canvas_well(_t: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SUNKEN)),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

pub fn select(_t: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border = match status {
        pick_list::Status::Active => HAIRLINE,
        pick_list::Status::Hovered => Color { a: 0.6, ..CYAN },
        pick_list::Status::Opened { .. } => CYAN,
    };
    pick_list::Style {
        text_color: TEXT,
        placeholder_color: FAINT,
        handle_color: MUTED,
        background: Background::Color(SUNKEN),
        border: Border {
            color: border,
            width: 1.0,
            radius: 6.0.into(),
        },
    }
}

pub fn select_menu(_t: &Theme) -> iced::overlay::menu::Style {
    iced::overlay::menu::Style {
        background: Background::Color(RAISED),
        border: Border {
            color: HAIRLINE,
            width: 1.0,
            radius: 6.0.into(),
        },
        text_color: TEXT,
        selected_text_color: TEXT,
        selected_background: Background::Color(Color { a: 0.25, ..CYAN }),
        shadow: shadow_none(),
    }
}
