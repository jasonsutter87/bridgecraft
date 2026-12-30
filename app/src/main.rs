// Release builds on Windows open without a console window behind them.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Some of what only the desktop needs has nobody to call it in the browser version.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

mod about;
mod act;
mod adding;
mod app;
mod arrange;
mod bars;
mod closeup;
mod collections;
mod commands;
mod cut_off;
mod dialogs;
mod draw;
mod dropped;
mod duplicates;
mod fetch;
mod filmstrip;
mod filters;
mod fonts;
mod history;
mod info;
mod lang;
pub(crate) use bridgecraft_core::tr;
mod listing;
#[cfg(target_os = "macos")]
mod mac_menu;
mod map;
#[cfg(not(target_arch = "wasm32"))]
mod net;
#[cfg(not(target_arch = "wasm32"))]
mod graphics;
mod moving;
mod open_in;
mod opening;
mod pages;
mod playing;
mod share;
mod shared_colors;
mod panels;
#[cfg_attr(target_arch = "wasm32", path = "web/import.rs")]
mod import;
#[cfg_attr(target_arch = "wasm32", path = "web/remote.rs")]
mod remote;
mod renaming;
mod review;
mod catalog;
mod only_in;
#[cfg_attr(target_arch = "wasm32", path = "web/sight.rs")]
mod sight;
#[cfg(debug_assertions)]
mod shot;
mod side_by_side;
mod saver;
mod squares;
#[cfg_attr(target_arch = "wasm32", path = "web/streets.rs")]
mod streets;
mod tagger;
mod tagging;
mod text;
#[cfg_attr(target_arch = "wasm32", path = "web/together.rs")]
mod together;
mod theme;
mod thumbs;
mod timeline;
mod trash;
mod tray;
mod tree;
#[cfg_attr(target_arch = "wasm32", path = "web/updates.rs")]
mod updates;
mod views;
mod watch;
#[cfg(target_arch = "wasm32")]
mod web;
mod widgets;
#[cfg(test)]
mod tests;

use eframe::egui;
#[cfg(not(target_arch = "wasm32"))]
use bridgecraft_core::two_cards;

/// Whether this is the version for trying out in a browser. It leaves out what a page can't do.
const WEB: bool = cfg!(target_arch = "wasm32");

fn app_icon() -> egui::IconData {
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).expect("the bundled icon is a valid PNG").into_rgba8();
    egui::IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() }
}

/// The page starts the app itself, with `web::start`.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    // Started by itself, only to draw a page of a PDF or to take a video apart.
    let asked: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(done) = bridgecraft_core::pdf::is_asked(&asked).or_else(|| bridgecraft_core::play::is_asked(&asked)) { std::process::exit(if done { 0 } else { 1 }) }
    let (card, args) = two_cards::asked(std::env::args_os().skip(1));
    let asked = card.and_then(|c| two_cards::ask_for(c, &args));
    let mut args = args.into_iter().peekable();
    let updated = args.next_if(|a| a == bridgecraft_core::update::place::UPDATED).is_some();
    let in_tray = args.next_if(|a| a == bridgecraft_core::at_login::IN_TRAY).is_some();
    let start = args.next().map(std::path::PathBuf::from).and_then(|p| std::path::absolute(p).ok());
    std::thread::spawn(|| if let Ok(exe) = std::env::current_exe() { bridgecraft_core::update::listed::say_version(&exe, env!("CARGO_PKG_VERSION")) });
    lang::start(&bridgecraft_core::places::config(&bridgecraft_core::places::home()));
    if in_tray && !tray::wait_there() { return Ok(()) }
    // Someone starts it while it rests in the tray. An update starts it too, and the old one is about to go.
    if !in_tray && !updated && start.is_none() && bridgecraft_core::tray::wake_another() { return Ok(()) }
    let setup = app::Setup::on_this_computer(start, updated);
    let options = eframe::NativeOptions {
        // It remembers the window there, and `Bridge::save` adds the size of the thumbnails.
        persistence_path: Some(setup.config.join("window.ron")),
        #[cfg(debug_assertions)]
        persist_window: std::env::var_os("BRIDGECRAFT_SHOT").is_none() || std::env::var_os("BRIDGECRAFT_SHOT_WINDOW").is_some(),
        viewport: egui::ViewportBuilder::default().with_inner_size([views::USUAL_WINDOW, 860.0]).with_min_inner_size([820.0, 520.0]).with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("BridgeCraft", options, Box::new(move |cc| {
        if let Some(a) = asked { a.done() }
        #[cfg(target_os = "macos")]
        mac_menu::take_over_about(&cc.egui_ctx);
        let mut b = app::Bridge::new(&cc.egui_ctx, setup);
        if let Some(s) = cc.storage { b.recall_look(s) }
        b.graphics = cc.gl.as_deref().and_then(graphics::card);
        Ok(Box::new(b))
    }))
}
