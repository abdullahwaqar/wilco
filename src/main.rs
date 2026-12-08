#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod airac;
mod annotate;
mod app;
mod chart_view;
mod chartfox;
mod charts;
mod config;
mod formats;
mod georef;
mod icons;
mod ofp;
mod paths;
mod simbrief;
mod style;
mod views;
mod xplane;

use app::Wilco;

fn main() -> iced::Result {
    // Must run before the window and its GPU device exist. With antialiasing
    // on, iced asks wgpu for the high-performance adapter by default, which
    // on a hybrid laptop wakes the dedicated GPU for a 2D app.
    config::load().config.graphics.apply();

    iced::application(Wilco::title, Wilco::update, Wilco::view)
        .theme(Wilco::theme)
        // Pin the bundled face. Left to the generic sans-serif, each OS
        // picked its own font, and some had no arrow glyph (rendered as tofu).
        .default_font(style::UI)
        .subscription(Wilco::subscription)
        .window_size(iced::Size::new(1240.0, 900.0))
        .antialiasing(true)
        .run_with(Wilco::new)
}
