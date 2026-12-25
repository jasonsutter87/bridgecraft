// Release builds on Windows open without a console window behind them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod act;
mod app;
mod bars;
mod commands;
mod dialogs;
mod draw;
mod fetch;
mod filters;
mod history;
mod info;
mod listing;
#[cfg(target_os = "macos")]
mod mac_menu;
mod map;
mod net;
mod opening;
mod panels;
mod remote;
mod review;
#[cfg(debug_assertions)]
mod shot;
mod squares;
mod streets;
mod tagger;
mod text;
mod theme;
mod thumbs;
mod updates;
mod views;
mod watch;
mod widgets;
#[cfg(test)]
mod tests;

use eframe::egui;

fn app_icon() -> egui::IconData { eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("the bundled icon is a valid PNG") }

fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1).peekable();
    let updated = args.next_if(|a| a == bridgecraft_core::update::place::UPDATED).is_some();
    let start = args.next().map(std::path::PathBuf::from).and_then(|p| std::path::absolute(p).ok());
    let setup = app::Setup::on_this_computer(start, updated);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([views::USUAL_WINDOW, 860.0]).with_min_inner_size([820.0, 520.0]).with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("BridgeCraft", options, Box::new(move |cc| {
        #[cfg(target_os = "macos")]
        mac_menu::take_over_about(&cc.egui_ctx);
        Ok(Box::new(app::Bridge::new(&cc.egui_ctx, setup)))
    }))
}
