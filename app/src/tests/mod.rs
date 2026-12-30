//! Drives the app's own actions on real files, without opening a window.
use crate::act::Act;
use crate::app::{Bridge, Dialog, Setup, View};
use crate::tagger::Done;
use bridgecraft_core::meta::{self, Edit};
use crate::commands::{Command, DIGITS};
use crate::renaming::tests::PLANS;
use crate::theme::color;
use crate::thumbs::{Pic, Thumbs, THUMB};
use bridgecraft_core::entry::Kind;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use bridgecraft_core::xmp::Change;
use eframe::egui::{self, pos2, vec2, Rect};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod about;
mod catalog;
mod acts;
mod adding;
mod drives;
mod duplicates;
mod filmstrip;
mod hidden;
mod keys;
mod language;
mod layout;
mod live;
mod map;
mod moving;
mod online;
mod pages;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod playing;
mod place;
mod remote;
mod review;
mod selection;
mod import;
mod network_previews;
mod inside;
mod share;
mod shared_colors;
mod sidebar;
mod sight;
mod streets;
mod together;
mod arranged;
#[cfg(target_os = "linux")]
mod dbus;
mod droplets;
mod dropped;
mod timeline;
mod startup;
mod tray;
mod tree;
mod updates;
mod window;
mod work;

const WAIT: Duration = Duration::from_secs(20);

/// A temporary folder, removed when the test ends however it ends.
pub struct Scratch { path: PathBuf, _keep: tempfile::TempDir }
impl std::ops::Deref for Scratch { type Target = PathBuf; fn deref(&self) -> &PathBuf { &self.path } }
fn scratch() -> Scratch {
    let keep = tempfile::tempdir().unwrap();
    Scratch { path: keep.path().canonicalize().unwrap(), _keep: keep }
}

/// The app on `start`, with its home and its library in `home`, away from the real ones.
fn open(ctx: &egui::Context, start: &Path, home: &Path) -> Bridge {
    Bridge::new(ctx, Setup { start: Some(start.into()), home: home.into(), config: home.join("config"), thumbnails: None, web: no_web(), drives: std::sync::Arc::new(NoDrives), updates: updates::none(), sight: crate::sight::Source::real() })
}
/// Most tests are about other things than drives.
struct NoDrives;
impl bridgecraft_core::drives::Source for NoDrives {
    fn roots(&self) -> Vec<PathBuf> { vec![] }
    fn about(&self, _: &Path) -> Option<bridgecraft_core::drives::About> { None }
}
/// No test may use the internet, and only those about the street map expect a question.
fn no_web() -> crate::streets::Web { std::sync::Arc::new(|a| panic!("asked the internet for {}", a.url)) }

fn picture(p: &Path) {
    image::RgbImage::from_fn(360, 240, |x, y| image::Rgb([x as u8, y as u8, 90])).save(p).unwrap();
}

fn settle(b: &mut Bridge) {
    let start = Instant::now();
    while b.tagger.pending > 0 || b.files.entries.iter().any(|e| !b.files.tags.contains_key(&e.path)) {
        b.collect_tags();
        assert!(start.elapsed() < WAIT, "tags never settled");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The whole window without a screen: every piece of text, where it is, and what clips it.
struct Screen { ctx: egui::Context, size: egui::Vec2 }
struct Block { at: Rect, fill: egui::Color32, edge: egui::Color32 }
struct Text { text: String, at: Rect, clip: Rect }

impl Screen {
    fn shapes(&self, b: &mut Bridge, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)), events, ..Default::default() };
        let mut out = self.ctx.run_ui(input, |ui| b.frame(ui));
        out.textures_delta.clear();
        std::mem::take(&mut out.shapes)
    }
    fn frame(&self, b: &mut Bridge, events: Vec<egui::Event>) -> Vec<Text> {
        let mut found = vec![];
        for s in self.shapes(b, events) {
            if let egui::Shape::Text(t) = &s.shape {
                found.push(Text { text: t.galley.text().into(), at: t.galley.rect.translate(t.pos.to_vec2()), clip: s.clip_rect });
            }
        }
        found
    }
    /// Every plain rectangle on screen.
    fn blocks(&self, b: &mut Bridge) -> Vec<Block> {
        self.rest(b);
        self.shapes(b, vec![]).into_iter().filter_map(|s| match s.shape {
            egui::Shape::Rect(r) => Some(Block { at: r.rect, fill: r.fill, edge: r.stroke.color }),
            _ => None,
        }).collect()
    }
    /// A few frames, so sizes and animations come to rest.
    fn rest(&self, b: &mut Bridge) -> Vec<Text> {
        for _ in 0..4 { self.frame(b, vec![]); }
        self.frame(b, vec![])
    }
}

impl Screen {
    fn new(size: egui::Vec2) -> Screen { Screen { ctx: egui::Context::default(), size } }
    /// Clicks a point the way a mouse does: move, press, release.
    fn click(&self, b: &mut Bridge, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        self.frame(b, vec![egui::Event::PointerMoved(at)]);
        self.frame(b, vec![button(true)]);
        self.frame(b, vec![button(false)]);
    }
    fn click_text(&self, b: &mut Bridge, text: &str) {
        let t = self.rest(b);
        let t = t.iter().find(|t| t.text == text).unwrap_or_else(|| panic!("{text} is not on screen"));
        self.click(b, t.at.center());
    }
    fn press(&self, b: &mut Bridge, s: egui::KeyboardShortcut) {
        self.frame(b, vec![egui::Event::Key { key: s.logical_key, physical_key: None, pressed: true, repeat: false, modifiers: s.modifiers }]);
    }
}

/// Lets the background work arrive until `ok`, as frames would. Never refreshes.
fn until(b: &mut Bridge, what: &str, mut ok: impl FnMut(&mut Bridge) -> bool) {
    let start = Instant::now();
    loop {
        b.thumbs.update(&egui::Context::default());
        b.collect_news();
        b.collect_tags();
        if ok(b) { return }
        assert!(start.elapsed() < WAIT, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// The same for a fixed time, checking that `ok` holds all along.
fn throughout(b: &mut Bridge, what: &str, ok: impl Fn(&mut Bridge) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(2600) { until(b, "", |_| true); assert!(ok(b), "{what}"); std::thread::sleep(Duration::from_millis(20)) }
}
fn names(b: &Bridge) -> Vec<&str> { b.files.shown.iter().map(|&i| b.files.entries[i].name.as_str()).collect() }
/// Like `settle`, in a folder that has folders, which carry no tags.
fn settle_files(b: &mut Bridge) {
    until(b, "tags", |b| b.tagger.pending == 0 && b.files.entries.iter().all(|e| e.kind == Kind::Folder || b.files.tags.contains_key(&e.path)));
}
/// The names of the selected files, in the order shown.
fn picked(b: &Bridge) -> Vec<&str> { b.files.selection().map(|e| e.name.as_str()).collect() }
/// The file Preview and Metadata are about.
fn current(b: &Bridge) -> &str { b.files.current().map_or("", |e| &e.name) }
/// What to press for a command.
fn keys_of(c: Command) -> egui::KeyboardShortcut { c.shortcut().unwrap() }
