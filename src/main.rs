#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod airac;
mod app;
mod config;
mod formats;
mod icons;
mod ofp;
mod paths;
mod simbrief;
mod style;
mod views;

use app::Wilco;

fn main() -> iced::Result {
    iced::application(Wilco::title, Wilco::update, Wilco::view)
        .theme(Wilco::theme)
        .subscription(Wilco::subscription)
        .window_size(iced::Size::new(1240.0, 900.0))
        .antialiasing(true)
        .run_with(Wilco::new)
}
