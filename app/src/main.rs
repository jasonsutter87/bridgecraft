mod app;
mod draw;
mod panels;
mod tagger;
mod thumbs;
#[cfg(test)]
mod tests;

use eframe::egui;

fn main() -> eframe::Result {
    let start = std::env::args_os().nth(1).map(std::path::PathBuf::from).and_then(|p| p.canonicalize().ok());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1360.0, 860.0]).with_min_inner_size([820.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("BridgeCraft", options, Box::new(move |cc| Ok(Box::new(app::Bridge::new(&cc.egui_ctx, start)))))
}
