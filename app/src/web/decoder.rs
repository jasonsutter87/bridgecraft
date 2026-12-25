//! Decoding away from the page. A large picture takes a while, and a strange one
//! could stop the program that reads it. So a second copy of BridgeCraft, in a
//! worker of the browser, does it. If that stops or takes too long, the page starts
//! another one, and only that picture is lost. `web/app.js` carries things between the two.
use bridgecraft_core::entry::{ext_of, Kind};
use bridgecraft_core::meta::{self, Edit};
use bridgecraft_core::pictures::{self, Ours};
use bridgecraft_core::{disk, facts, files};
use eframe::egui::ColorImage;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use wasm_bindgen::prelude::*;

/// Each holds a whole file.
const AT_ONCE: usize = 2;

type Answer = Box<dyn FnOnce(Option<ColorImage>)>;
#[derive(Default)]
struct Waiting { answers: HashMap<u32, Answer>, last: u32 }
thread_local! { static WAITING: RefCell<Waiting> = RefCell::default(); }

pub fn is_free() -> bool { WAITING.with_borrow(|w| w.answers.len() < AT_ONCE) }

/// In the page: asks the worker for a picture no wider or higher than `side`.
pub fn decode(file: &Path, side: u32, answer: impl FnOnce(Option<ColorImage>) + 'static) {
    let Ok(bytes) = files::read(file, super::MOST_BYTES) else { return answer(None) };
    let id = WAITING.with_borrow_mut(|w| { w.last += 1; let id = w.last; w.answers.insert(id, Box::new(answer)); id });
    super::with_host(|h| h.decode(id, &format!("picture.{}", ext_of(file)), bytes, side));
}

/// The page passes on what the worker made. No pixels means that it couldn't.
#[wasm_bindgen]
pub fn decoded(id: u32, width: usize, height: usize, pixels: Option<Vec<u8>>) {
    let Some(answer) = WAITING.with_borrow_mut(|w| w.answers.remove(&id)) else { return };
    answer(pixels.filter(|p| p.len() == width * height * 4).map(|p| ColorImage::from_rgba_unmultiplied([width, height], &p)));
}

#[wasm_bindgen]
pub struct Picture { pub width: u32, pub height: u32, pixels: Vec<u8> }
#[wasm_bindgen]
impl Picture { pub fn pixels(self) -> Vec<u8> { self.pixels } }

/// In the worker: the only file on its disk, for as long as this lasts.
struct Only(PathBuf);
impl Only { fn new(name: &str, bytes: &[u8]) -> Option<Only> { let p = Path::new("/").join(name); disk::write(&p, bytes).ok().map(|_| Only(p)) } }
impl Drop for Only { fn drop(&mut self) { for p in [&self.0, &meta::sidecar(&self.0)] { let _ = disk::remove_file(p); } } }

/// In the worker.
#[wasm_bindgen]
pub fn picture(name: &str, bytes: &[u8], side: u32) -> Option<Picture> {
    let file = Only::new(name, bytes)?;
    let Ours::Done(Some(p)) = pictures::decode_ourselves(&file.0, side) else { return None };
    Some(Picture { width: p.width(), height: p.height(), pixels: p.into_raw() })
}

/// In the worker: does everything with a visitor's file that the page will do later.
/// The page only takes the file if this comes to an end. Says why not, or nothing.
#[wasm_bindgen]
pub fn check(name: &str, bytes: &[u8]) -> Option<String> {
    let Some(file) = Only::new(name, bytes) else { return Some("it can't be read".into()) };
    if !Kind::of(&file.0).is_photo() { return Some("it isn't a picture".into()) }
    let _ = facts::read(&file.0);
    if !matches!(pictures::decode_ourselves(&file.0, crate::thumbs::THUMB), Ours::Done(Some(_))) {
        return Some("it is damaged, too large, or of a kind that only the desktop app shows".into());
    }
    let _ = meta::read(&file.0);
    let _ = meta::edit(&file.0, &[Edit::Rating(1), Edit::AddKeyword("test".into())]);
    None
}
