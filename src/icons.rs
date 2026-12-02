use iced::widget::{svg, Svg};
use iced::{Color, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Aircraft,
    Callsign,
    Calendar,
    Clock,
    Runway,
    Route,
    Fuel,
    Scale,
    Passengers,
    Compass,
    Wind,
    Visibility,
    Cloud,
    Thermometer,
    Gauge,
    Alternate,
    Sun,
    Folder,
    Disk,
    Trash,
    Refresh,
    Download,
    Pilot,
    ArrowLeftRight,
    ArrowRight,
    Chart,
    Crosshair,
    Plus,
    Minus,
    Fit,
    Check,
    Unchecked,
    Pen,
    Highlighter,
    Eraser,
    Undo,
    Redo,
    Close,
}

fn body(icon: Icon) -> &'static str {
    match icon {
        Icon::Aircraft => {
            r##"<path d="M12 2 L13.1 3.3 L13.1 8.7 L21 13 L21 14.7 L13.1 12.4 L13.1 17.1 L15.6 18.8 L15.6 20.2 L12 19.2 L8.4 20.2 L8.4 18.8 L10.9 17.1 L10.9 12.4 L3 14.7 L3 13 L10.9 8.7 L10.9 3.3 Z"/>"##
        }
        Icon::Callsign => r##"<path d="M4 6 H16 L20 12 L16 18 H4 Z"/>"##,
        Icon::Calendar => {
            r##"<path d="M3.5 5 H20.5 A1.8 1.8 0 0 1 22.3 6.8 V19 A1.8 1.8 0 0 1 20.5 20.8 H3.5 A1.8 1.8 0 0 1 1.7 19 V6.8 A1.8 1.8 0 0 1 3.5 5 Z M1.7 9.6 H22.3 V11 H1.7 Z" fill-rule="evenodd"/>
                <rect x="7" y="2" width="2.2" height="4.4" rx="1.1"/>
                <rect x="14.8" y="2" width="2.2" height="4.4" rx="1.1"/>
                <rect x="6.5" y="14" width="3.2" height="3.2" rx="0.6"/>"##
        }
        Icon::Clock => {
            r##"<path d="M12 3.5 A8.5 8.5 0 1 0 12.01 3.5 Z M12 12 L12 6.5 L16.2 14.8 Z" fill-rule="evenodd"/>"##
        }
        Icon::Runway => {
            r##"<path d="M9 2 H15 A1 1 0 0 1 16 3 V21 A1 1 0 0 1 15 22 H9 A1 1 0 0 1 8 21 V3 A1 1 0 0 1 9 2 Z M11 5 H13 V8 H11 Z M11 11 H13 V14 H11 Z M11 17 H13 V20 H11 Z" fill-rule="evenodd"/>"##
        }
        Icon::Route => {
            // Two curves sharing the same endpoints (3,19) and (21,19) — one
            // bulging up to y=8, the other bulging up to y=12 — form a
            // simple, non-self-intersecting crescent/arc band.
            r##"<path d="M3 19 C 6 8, 18 8, 21 19 C 18 12, 6 12, 3 19 Z"/>
                <circle cx="3" cy="19" r="1.8"/>
                <circle cx="21" cy="19" r="1.8"/>"##
        }
        Icon::Fuel => {
            // A gas-pump glyph: body with a display + keypad cut-out, and a
            // hose looping out to a nozzle.
            r##"<path d="M5 7 H14 A1 1 0 0 1 15 8 V21 A1 1 0 0 1 14 22 H5 A1 1 0 0 1 4 21 V8 A1 1 0 0 1 5 7 Z M6.4 9 H12.6 V13 H6.4 Z M6.4 15.4 H9 V17 H6.4 Z M10.4 15.4 H13 V17 H10.4 Z" fill-rule="evenodd"/>
                <path d="M15 9.5 C 18.4 9.5, 19.6 11, 19.6 13.6 V17.8 A1.4 1.4 0 0 1 18.2 19.2 H17.3 A1.4 1.4 0 0 1 15.9 17.8 V17 H17.6 V13.8 C 17.6 12.1, 17 11.4, 15 11.4 Z"/>
                <path d="M15.9 19.2 H18.2 L17.6 21.4 H16.5 Z"/>"##
        }
        Icon::Scale => {
            r##"<rect x="11.2" y="4" width="1.6" height="15"/>
                <rect x="6" y="19" width="12" height="1.8" rx="0.9"/>
                <rect x="3.5" y="7.2" width="17" height="1.6" rx="0.8"/>
                <path d="M4 8.8 L7 13.3 A3.6 3.6 0 0 1 1 13.3 Z"/>
                <path d="M20 8.8 L23 13.3 A3.6 3.6 0 0 1 17 13.3 Z"/>"##
        }
        Icon::Passengers => {
            r##"<circle cx="9" cy="7" r="3"/>
                <path d="M3 20 C 3 15.5, 6 13.5, 9 13.5 C 12 13.5, 15 15.5, 15 20 Z"/>
                <circle cx="17" cy="8.5" r="2.4"/>
                <path d="M15.4 20 C 15.6 16.4, 17.7 14.7, 20.2 15 C 21 15.1, 21 20, 21 20 Z"/>"##
        }
        Icon::Compass => {
            r##"<path d="M12 3.5 A8.5 8.5 0 1 0 12.01 3.5 Z M12 6.3 A5.7 5.7 0 1 1 11.99 6.3 Z" fill-rule="evenodd"/>
                <path d="M15 9 L11 13 L9 17 L13 13 Z"/>"##
        }
        Icon::Wind => {
            r##"<path d="M3 7.2 H14 A3.2 3.2 0 1 0 10.4 4.6 L11.6 6.1 A1.4 1.4 0 1 1 14 8.8 H3 Z"/>
                <path d="M3 12.2 H17 A3.2 3.2 0 1 1 13.4 17.4 L14.6 15.9 A1.4 1.4 0 1 0 17 13.6 H3 Z"/>
                <rect x="3" y="17.2" width="7" height="1.6" rx="0.8"/>"##
        }
        Icon::Visibility => {
            r##"<path d="M2 12 C 5 5.5, 19 5.5, 22 12 C 19 18.5, 5 18.5, 2 12 Z M12 9.4 A2.6 2.6 0 1 0 12.01 9.4 Z" fill-rule="evenodd"/>"##
        }
        Icon::Cloud => {
            r##"<path d="M7 18 A4 4 0 0 1 6.5 10 A5 5 0 0 1 16 8.5 A4.2 4.2 0 0 1 17 18 Z"/>"##
        }
        Icon::Thermometer => {
            r##"<path d="M12 3.5 A2 2 0 0 0 10 5.5 V15.3 A3.6 3.6 0 1 0 14 15.3 V5.5 A2 2 0 0 0 12 3.5 Z"/>"##
        }
        Icon::Gauge => {
            r##"<path d="M4 16 A8 8 0 1 1 20 16 L17.8 16 A5.8 5.8 0 1 0 6.2 16 Z" fill-rule="evenodd"/>
                <path d="M12 16 L16.3 10.1 L17.3 11 L13.2 17.1 Z"/>
                <circle cx="12" cy="16" r="1.6"/>"##
        }
        Icon::Alternate => r##"<path d="M12 3 L20 12 L12 21 L4 12 Z"/>"##,
        Icon::Sun => {
            r##"<circle cx="12" cy="12" r="4.2"/>
                <rect x="11.2" y="1.5" width="1.6" height="3.2" rx="0.8"/>
                <rect x="11.2" y="19.3" width="1.6" height="3.2" rx="0.8"/>
                <rect x="1.5" y="11.2" width="3.2" height="1.6" rx="0.8"/>
                <rect x="19.3" y="11.2" width="3.2" height="1.6" rx="0.8"/>
                <rect x="11.2" y="1.5" width="1.6" height="3.2" rx="0.8" transform="rotate(45 12 12)"/>
                <rect x="11.2" y="19.3" width="1.6" height="3.2" rx="0.8" transform="rotate(45 12 12)"/>
                <rect x="1.5" y="11.2" width="3.2" height="1.6" rx="0.8" transform="rotate(45 12 12)"/>
                <rect x="19.3" y="11.2" width="3.2" height="1.6" rx="0.8" transform="rotate(45 12 12)"/>"##
        }
        Icon::Folder => {
            r##"<path d="M3 7.5 A1.2 1.2 0 0 1 4.2 6.3 H9.5 L11.3 8.3 H19.8 A1.2 1.2 0 0 1 21 9.5 V18 A1.2 1.2 0 0 1 19.8 19.2 H4.2 A1.2 1.2 0 0 1 3 18 Z"/>"##
        }
        Icon::Disk => {
            r##"<path d="M4 4 H20 A1.4 1.4 0 0 1 21.4 5.4 V18.6 A1.4 1.4 0 0 1 20 20 H4 A1.4 1.4 0 0 1 2.6 18.6 V5.4 A1.4 1.4 0 0 1 4 4 Z M8.4 13 H15.6 V19.2 H8.4 Z" fill-rule="evenodd"/>
                <rect x="8" y="4" width="8" height="5.5"/>"##
        }
        Icon::Trash => {
            r##"<path d="M5 7 H19 V9 H5 Z M9.5 4.2 H14.5 A1 1 0 0 1 15.5 5.2 V7 H8.5 V5.2 A1 1 0 0 1 9.5 4.2 Z M7 9 L7.9 20.2 A1.2 1.2 0 0 0 9.1 21.4 H14.9 A1.2 1.2 0 0 0 16.1 20.2 L17 9 Z M10.3 11 H11.3 V18 H10.3 Z M12.7 11 H13.7 V18 H12.7 Z" fill-rule="evenodd"/>"##
        }
        Icon::Refresh => {
            r##"<path d="M4.5 12.5 A7.5 7.5 0 1 1 8.2 18.7 L7 16.9 A5.7 5.7 0 1 0 6.2 12.5 Z" fill-rule="evenodd"/>
                <path d="M3.6 15.6 L4.4 19.6 L8.4 18.7 Z"/>"##
        }
        Icon::Download => {
            r##"<path d="M11 3 H13 V13.2 L15.3 10.9 L16.7 12.3 L12 17 L7.3 12.3 L8.7 10.9 L11 13.2 Z M4.5 17.5 H6.5 V19 A1 1 0 0 0 7.5 20 H16.5 A1 1 0 0 0 17.5 19 V17.5 H19.5 V19 A3 3 0 0 1 16.5 22 H7.5 A3 3 0 0 1 4.5 19 Z" fill-rule="evenodd"/>"##
        }
        Icon::Pilot => {
            r##"<circle cx="12" cy="8.2" r="3.4"/>
                <path d="M5 20 C 5 15, 8.4 12.8, 12 12.8 C 15.6 12.8, 19 15, 19 20 Z"/>"##
        }
        Icon::ArrowLeftRight => {
            r##"<path d="M2 12 L6.5 7.5 V10.4 H17.5 V7.5 L22 12 L17.5 16.5 V13.6 H6.5 V16.5 Z"/>"##
        }
        Icon::ArrowRight => {
            r##"<path d="M3 11.1 H16.6 L12.4 6.9 L13.7 5.6 L20.1 12 L13.7 18.4 L12.4 17.1 L16.6 12.9 H3 Z"/>"##
        }
        Icon::Chart => {
            // A folded approach plate: sheet with a dog-ear and a runway
            // centreline crossing a range ring.
            r##"<path d="M5 3 H15 L19 7 V21 H5 Z M15 3 V7 H19 Z M11.2 9 H12.8 V19 H11.2 Z M12 10.6 A3.4 3.4 0 1 0 12.01 10.6 Z M12 12 A2 2 0 1 1 11.99 12 Z" fill-rule="evenodd"/>"##
        }
        Icon::Crosshair => {
            r##"<path d="M12 4.5 A7.5 7.5 0 1 0 12.01 4.5 Z M12 6.3 A5.7 5.7 0 1 1 11.99 6.3 Z" fill-rule="evenodd"/>
                <rect x="11.1" y="1.5" width="1.8" height="5"/>
                <rect x="11.1" y="17.5" width="1.8" height="5"/>
                <rect x="1.5" y="11.1" width="5" height="1.8"/>
                <rect x="17.5" y="11.1" width="5" height="1.8"/>
                <circle cx="12" cy="12" r="1.8"/>"##
        }
        Icon::Plus => r##"<path d="M11 5 H13 V11 H19 V13 H13 V19 H11 V13 H5 V11 H11 Z"/>"##,
        Icon::Close => {
            r##"<path d="M6.4 5 L12 10.6 L17.6 5 L19 6.4 L13.4 12 L19 17.6 L17.6 19 L12 13.4 L6.4 19 L5 17.6 L10.6 12 L5 6.4 Z"/>"##
        }
        Icon::Minus => r##"<rect x="5" y="11" width="14" height="2"/>"##,
        Icon::Fit => {
            r##"<path d="M3 3 H9 V5 H5 V9 H3 Z M15 3 H21 V9 H19 V5 H15 Z M3 15 H5 V19 H9 V21 H3 Z M19 15 H21 V21 H15 V19 H19 Z"/>"##
        }
        Icon::Check => {
            r##"<path d="M5 3 H19 A2 2 0 0 1 21 5 V19 A2 2 0 0 1 19 21 H5 A2 2 0 0 1 3 19 V5 A2 2 0 0 1 5 3 Z M10.3 15.9 L17.6 8.6 L16.2 7.2 L10.3 13.1 L7.8 10.6 L6.4 12 Z" fill-rule="evenodd"/>"##
        }
        Icon::Pen => {
            r##"<path d="M3.5 20.5 L4.8 15.4 L14 6.2 L17.8 10 L8.6 19.2 Z M15.2 5 L17 3.2 L20.8 7 L19 8.8 Z"/>"##
        }
        Icon::Highlighter => {
            r##"<path d="M9 11.5 L16 3.5 L20.5 7.5 L13.5 15.5 Z M8 12.8 L12.2 16.6 L10.5 17.6 H6 Z"/>
                <rect x="3" y="19.2" width="18" height="2.4"/>"##
        }
        Icon::Eraser => {
            r##"<path d="M9.2 8.8 L14 4 L20.5 10.5 L15.7 15.3 Z M8 10 L14.5 16.5 L12 19 H7.5 L3.5 15 Z"/>
                <rect x="7.5" y="19.5" width="13.5" height="1.8"/>"##
        }
        Icon::Undo => {
            r##"<path d="M9 4 V8 H14 A6 6 0 0 1 14 20 H7 V18 H14 A4 4 0 0 0 14 10 H9 V14 L3 9 Z"/>"##
        }
        Icon::Redo => {
            r##"<path d="M15 4 V8 H10 A6 6 0 0 0 10 20 H17 V18 H10 A4 4 0 0 1 10 10 H15 V14 L21 9 Z"/>"##
        }
        Icon::Unchecked => {
            r##"<path d="M5 3 H19 A2 2 0 0 1 21 5 V19 A2 2 0 0 1 19 21 H5 A2 2 0 0 1 3 19 V5 A2 2 0 0 1 5 3 Z M5 4.8 A0.2 0.2 0 0 0 4.8 5 V19 A0.2 0.2 0 0 0 5 19.2 H19 A0.2 0.2 0 0 0 19.2 19 V5 A0.2 0.2 0 0 0 19 4.8 Z" fill-rule="evenodd"/>"##
        }
    }
}

/// Every icon is parsed once and tinted at draw time through the svg style,
/// rather than re-generating markup with the colour baked in on every frame.
fn handle(icon: Icon) -> svg::Handle {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<Icon, svg::Handle>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    map.entry(icon)
        .or_insert_with(|| {
            let markup = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#000">{}</svg>"##,
                body(icon)
            );
            svg::Handle::from_memory(markup.into_bytes())
        })
        .clone()
}

/// Renders an icon at `size` logical pixels, tinted with `colour`.
pub fn view<'a, Message: 'a>(icon: Icon, colour: Color, size: f32) -> iced::Element<'a, Message> {
    Svg::new(handle(icon))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_theme, _status| svg::Style {
            color: Some(colour),
        })
        .into()
}
