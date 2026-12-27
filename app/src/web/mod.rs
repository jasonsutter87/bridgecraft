//! BridgeCraft in a browser, to try it out. The page (`web/` at the top of this
//! project) starts it with sample photos, and the visitor can add pictures. All of
//! that stays in the page's memory: there is no server, and nothing is sent anywhere.
pub mod decoder;
mod samples;

use crate::app::{Bridge, Setup};
use crate::bars::view_name;
use crate::lang::{t, tn};
use crate::tr;
use crate::streets::Web;
use crate::text::{facet_text, label_name};
use crate::updates::Source;
use bridgecraft_core::entry::Kind;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use bridgecraft_core::fsutil::free_name;
use bridgecraft_core::{background, disk, drives, files, fsutil, meta};
use eframe::egui::{self, Ui};
use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use wasm_bindgen::prelude::*;

const ADDED: &str = "/Samples/Your pictures";
const DESKTOP_APP: &str = "https://trybridgecraft.com/#get";
/// On a page less wide than this, the side panels start closed, so the photos have room.
const NARROW: i32 = 700;
/// The largest file a visitor can add.
pub const MOST_BYTES: u64 = 64 * 1024 * 1024;

#[wasm_bindgen]
extern "C" {
    /// What `web/app.js` does for us.
    pub type Host;
    /// Has the worker decode a file, and calls `decoded` with what came of it.
    #[wasm_bindgen(method)]
    pub fn decode(this: &Host, id: u32, name: &str, bytes: Vec<u8>, side: u32);
    /// Lets the visitor keep a file.
    #[wasm_bindgen(method)]
    fn save(this: &Host, name: &str, bytes: Vec<u8>);
    /// Opens a link in another tab.
    #[wasm_bindgen(method)]
    fn open(this: &Host, url: &str);
}
thread_local! {
    static HOST: OnceCell<Host> = const { OnceCell::new() };
    static CTX: OnceCell<egui::Context> = const { OnceCell::new() };
    /// What to say about files that were added since the last frame.
    static NEWS: RefCell<Option<String>> = const { RefCell::new(None) };
    static SHOWN: RefCell<String> = const { RefCell::new(String::new()) };
}
fn with_host(f: impl FnOnce(&Host)) { HOST.with(|h| if let Some(h) = h.get() { f(h) }) }

#[wasm_bindgen]
pub async fn start(canvas: web_sys::HtmlCanvasElement, host: Host) -> Result<(), JsValue> {
    HOST.with(|h| { let _ = h.set(host); });
    samples::lay_out().map_err(|e| JsValue::from_str(&e))?;
    let is_narrow = canvas.client_width() < NARROW;
    let app = move |cc: &eframe::CreationContext| Ok(Box::new(Page::new(&cc.egui_ctx, is_narrow)) as Box<dyn eframe::App>);
    eframe::WebRunner::new().start(canvas, eframe::WebOptions::default(), Box::new(app)).await
}

/// Puts a visitor's file on the disk, after `check` in the worker. Says why not, or nothing.
#[wasm_bindgen]
pub fn add(name: &str, bytes: &[u8], modified: f64) -> Option<String> { put(name, bytes, modified).err() }

fn put(name: &str, bytes: &[u8], modified: f64) -> Result<(), String> {
    if bytes.len() as u64 > MOST_BYTES { return Err("it is too large to try here".into()) }
    let folder = Path::new(ADDED);
    disk::create_dir_all(folder).map_err(|e| e.to_string())?;
    let p = free_name(folder, tidy(name).as_ref());
    disk::write(&p, bytes).map_err(|e| { let _ = fsutil::remove_if_there(&p); e.to_string() })?;
    // A date from long before or after now would be the browser's mistake.
    let since = Duration::try_from_secs_f64(modified / 1000.0).ok().and_then(|d| SystemTime::UNIX_EPOCH.checked_add(d));
    if let (Some(t), Ok(f)) = (since, disk::File::open(&p)) { let _ = f.set_modified(t); }
    Ok(())
}

/// A name that is only a name, whatever the file was called.
fn tidy(name: &str) -> String {
    const LONGEST: usize = 120;
    let name: String = name.chars().filter(|c| !fsutil::unseen(*c)).map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    let name = name.trim_start_matches(['.', ' ']).trim_end();
    // The ending says what it is, so a long name loses its beginning.
    let extra = name.chars().count().saturating_sub(LONGEST);
    let name: String = name.chars().skip(extra).collect();
    if name.is_empty() { "Untitled".into() } else { name }
}

/// Shows the visitor's files, with a word on how that went.
#[wasm_bindgen]
pub fn show_added(message: String) {
    NEWS.set(Some(message));
    CTX.with(|c| if let Some(c) = c.get() { c.request_repaint() });
}

/// What the window shows, in words. It is drawn as one picture, so the page tells this
/// to screen readers, and to its tests. Empty until the first frame is there.
#[wasm_bindgen]
pub fn shown() -> String { SHOWN.with_borrow(String::clone) }

/// The language of the app, for the page around it.
#[wasm_bindgen]
pub fn language() -> String { crate::lang::now().code.into() }

struct Page { app: Bridge }

impl Page {
    fn new(ctx: &egui::Context, is_narrow: bool) -> Page {
        CTX.with(|c| { let _ = c.set(ctx.clone()); });
        let setup = Setup { start: Some(samples::START.into()), home: samples::HOME.into(), config: "/.bridgecraft".into(), thumbnails: None, web: Web, drives: Arc::new(drives::System::new()), updates: Source, sight: crate::sight::Source::real() };
        let mut app = Bridge::new(ctx, setup);
        if is_narrow { (app.look.left_open, app.look.right_open) = (false, false) }
        Page { app }
    }

    fn in_words(&self, ctx: &egui::Context) -> String {
        let app = &self.app;
        let view = if app.review { t("Review") } else { view_name(app.look.view) };
        let current = app.files.current().map_or(String::new(), |e| {
            let has = app.files.tags_to_show(&e.path);
            let tags = [Some(facet_text(Facet::Rating, &has.rating.to_string())), (!has.label.is_empty()).then(|| label_name(&has.label).to_owned())].into_iter().flatten().chain(has.keywords);
            format!(". {}", tr!("Now at {name}: {tags}", name = e.name, tags = tags.collect::<Vec<_>>().join(", ")))
        });
        let menu = if egui::Popup::is_any_open(ctx) { format!(". {}", t("A menu is open")) } else { String::new() };
        format!("{}, {view}. {}{current}{menu}", app.name_of(&app.history.place), app.status_text())
    }

    fn take_news(&mut self) {
        let Some(message) = NEWS.take() else { return };
        if self.app.history.go(Place::Folder(ADDED.into())) { self.app.enter() } else { self.app.load() }
        self.app.message = message;
    }
}

impl eframe::App for Page {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        /// Leaves most of a frame to drawing.
        const WORK: Duration = Duration::from_millis(6);
        /// So that what waits for its time gets it.
        const IDLE: Duration = Duration::from_millis(800);
        self.take_news();
        let busy = background::turns(WORK);
        self.app.frame(ui);
        open_links(ui.ctx());
        ui.ctx().request_repaint_after(if busy { Duration::ZERO } else { IDLE });
        SHOWN.set(self.in_words(ui.ctx()));
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { crate::theme::color::BG.to_normalized_gamma_f32() }
}

impl Bridge {
    /// In place of the other apps, which no page can reach.
    pub fn open_menu(&self, ui: &mut Ui, _: &mut [crate::act::Act]) {
        const WIDE: f32 = 250.0;
        ui.set_max_width(WIDE);
        if ui.button(t("Download a copy")).clicked() { keep(&self.files.selection().filter(|e| e.kind != Kind::Folder).map(|e| e.path.clone()).collect::<Vec<_>>()); ui.close() }
        ui.separator();
        ui.weak(tn("The desktop app opens {n} file in PhotoCraft, Photoshop and the other Craft and Adobe apps you have.", "The desktop app opens {n} files in PhotoCraft, Photoshop and the other Craft and Adobe apps you have.", self.files.selected_files().len()));
        ui.hyperlink_to(t("Get the free desktop app"), DESKTOP_APP);
    }
}

/// Links go through the page, which keeps the new tab apart from this one.
fn open_links(ctx: &egui::Context) {
    let all = ctx.output_mut(|o| std::mem::take(&mut o.commands));
    for c in all { if let egui::OutputCommand::OpenUrl(to) = c { with_host(|h| h.open(&to.url)) } else { ctx.send_cmd(c) } }
}

/// Hands files to the visitor, each with the sidecar that holds its tags if it has one.
fn keep(all: &[PathBuf]) {
    for p in all.iter().flat_map(|p| [p.clone(), meta::sidecar(p)]) {
        if let (Ok(b), Some(name)) = (files::read(&p, files::LARGEST), p.file_name()) { with_host(|h| h.save(&name.to_string_lossy(), b)) }
    }
}
