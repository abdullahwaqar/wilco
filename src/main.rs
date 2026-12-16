#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod airac;
mod airport_layout;
mod airport_map;
mod annotate;
mod app;
mod atis;
mod atis_view;
mod chart_overlay;
mod chart_view;
mod chartfox;
mod charts;
mod config;
mod drag_pan;
mod formats;
mod georef;
mod icons;
mod live_map;
mod lookup;
mod lookup_view;
mod map_view;
mod navaids;
mod ofp;
mod paths;
mod planner;
mod planner_view;
mod radar_symbols;
mod simbrief;
mod style;
mod tile_style;
mod traffic;
mod traffic_view;
mod vatsim;
mod vatspy;
mod views;
mod xplane;

use app::Wilco;

fn main() -> iced::Result {
    config::load().config.graphics.apply();

    iced::application(Wilco::new, Wilco::update, Wilco::view)
        .title(Wilco::title)
        .theme(Wilco::theme)
        .font(style::UI_BYTES)
        .font(style::NUMERIC_BYTES)
        .font(icons::FONT_BYTES)
        .default_font(style::UI)
        .subscription(Wilco::subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(1240.0, 900.0),
            // The rail has no scroll; below ~370px tall its footer
            // (Settings, Help, License) would be clipped.
            min_size: Some(iced::Size::new(640.0, 480.0)),
            ..iced::window::Settings::default()
        })
        .antialiasing(true)
        .run()
}
