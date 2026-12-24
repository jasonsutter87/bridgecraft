//! Pictures are decoded on background threads; the window only uploads them.
use crate::icons::Session;
use bridgecraft_core::entry::{ext_of, Entry, Kind};
use eframe::egui::{self, ColorImage, TextureFilter, TextureHandle, TextureOptions};
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};

pub const THUMB: u32 = 360;
/// For large thumbnails and high-density screens.
pub const SHARP: u32 = 720;
pub const PREVIEW: u32 = 1800;
/// Two decoders keep memory in check: one large photo can need over 100 MB.
const WORKERS: usize = 2;
const KEEP_THUMBS: usize = 400;
const KEEP_SHARP: usize = 100;
const KEEP_PREVIEWS: usize = 6;
/// The size system icons are fetched at. No picture is decoded at this size.
const ICON: u32 = 256;
const KEEP_ICONS: usize = 200;

/// What to show and how large. An icon that a whole file type shares has a
/// relative name, `*.txt`, which no real path here has.
type Key = (PathBuf, u32);
/// A picture to make, the file to make it from, and which request it answers.
type Job = (Key, PathBuf, u64);
type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;

pub enum Pic { Loading, Failed, Ready(TextureHandle) }
struct Slot { pic: Pic, used: u64, request: u64 }

pub struct Thumbs {
    queue: Queue,
    results: mpsc::Receiver<(Key, u64, Option<ColorImage>)>,
    slots: HashMap<Key, Slot>,
    clock: u64,
    requests: u64,
}

pub fn can_show(kind: Kind) -> bool { matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) }
/// Windows also makes thumbnails of videos.
pub fn has_thumbnail(kind: Kind) -> bool { can_show(kind) || (cfg!(windows) && kind == Kind::Video) }

/// Programs, shortcuts and folders each have their own icon. So may files with
/// no ending. Everything else shares one with its type.
fn has_own_icon(path: &Path, kind: Kind) -> bool {
    kind == Kind::Folder || matches!(ext_of(path).as_str(), "" | "app" | "cur" | "exe" | "ico" | "lnk" | "msi" | "scr" | "url")
}

impl Thumbs {
    pub fn new(ctx: &egui::Context) -> Self {
        let queue: Queue = Default::default();
        let (tx, results) = mpsc::channel();
        for _ in 0..WORKERS {
            let (queue, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            std::thread::spawn(move || { let session = Session::start(); loop {
                let (key, from, request) = {
                    let mut q = queue.0.lock().unwrap();
                    loop {
                        // Newest first: what is on screen now matters most.
                        if let Some(k) = q.pop_back() { break k }
                        q = queue.1.wait(q).unwrap();
                    }
                };
                let img = std::panic::catch_unwind(|| decode(&session, &from, key.1)).ok().flatten();
                if tx.send((key, request, img)).is_err() { return }
                ctx.request_repaint();
            } });
        }
        Thumbs { queue, results, slots: HashMap::new(), clock: 0, requests: 0 }
    }

    pub fn get(&mut self, path: &Path, size: u32) -> &Pic { self.request((path.to_path_buf(), size), path) }

    /// The icon the system uses for a file.
    pub fn icon(&mut self, path: &Path, kind: Kind) -> Option<egui::TextureId> {
        let name = if has_own_icon(path, kind) { path.to_path_buf() } else { format!("*.{}", ext_of(path)).into() };
        if let Pic::Ready(t) = self.request((name, ICON), path) { Some(t.id()) } else { None }
    }
    pub fn icon_of(&mut self, e: &Entry) -> Option<egui::TextureId> { self.icon(&e.path, e.kind) }

    fn request(&mut self, key: Key, from: &Path) -> &Pic {
        let clock = self.clock;
        let (queue, requests) = (&self.queue, &mut self.requests);
        let slot = self.slots.entry(key.clone()).or_insert_with(|| {
            *requests += 1;
            queue.0.lock().unwrap().push_back((key, from.to_path_buf(), *requests));
            queue.1.notify_one();
            Slot { pic: Pic::Loading, used: clock, request: *requests }
        });
        slot.used = clock;
        &slot.pic
    }

    /// The file has changed. What is on screen stays until its new picture is
    /// ready; the rest is made again when it is next shown.
    pub fn refresh(&mut self, path: &Path) {
        let clock = self.clock;
        self.slots.retain(|k, s| k.0 != path || s.used + 1 >= clock);
        let mut queue = self.queue.0.lock().unwrap();
        queue.retain(|job| job.0.0 != path);
        for (key, slot) in self.slots.iter_mut().filter(|(k, _)| k.0 == path) {
            self.requests += 1;
            slot.request = self.requests;
            queue.push_back((key.clone(), path.to_path_buf(), slot.request));
        }
        self.queue.1.notify_all();
    }

    /// Call once a frame.
    pub fn update(&mut self, ctx: &egui::Context) {
        self.clock += 1;
        while let Ok((key, request, img)) = self.results.try_recv() {
            let Some(slot) = self.slots.get_mut(&key).filter(|s| s.request == request) else { continue };
            // A picture that can't be made again is better old than missing.
            if img.is_none() && matches!(slot.pic, Pic::Ready(_)) { continue }
            // Icons are often drawn far smaller than they are; mipmaps keep them smooth.
            let how = if key.1 == ICON { TextureOptions::LINEAR.with_mipmap_mode(Some(TextureFilter::Linear)) } else { TextureOptions::LINEAR };
            slot.pic = img.map_or(Pic::Failed, |i| Pic::Ready(ctx.load_texture("picture", i, how)));
        }
        for (size, keep) in [(THUMB, KEEP_THUMBS), (SHARP, KEEP_SHARP), (ICON, KEEP_ICONS), (PREVIEW, KEEP_PREVIEWS)] {
            let mut ready: Vec<(u64, Key)> = self.slots.iter()
                .filter(|(k, s)| k.1 == size && matches!(s.pic, Pic::Ready(_)))
                .map(|(k, s)| (s.used, k.clone())).collect();
            if ready.len() > keep {
                ready.sort_by_key(|(used, _)| *used);
                let extra = ready.len() - keep;
                for (used, k) in ready.into_iter().take(extra) {
                    if used + 1 < self.clock { self.slots.remove(&k); }
                }
            }
        }
    }

    /// Drops the pictures. Icons that are ready stay, since folders share them.
    pub fn clear(&mut self) {
        self.queue.0.lock().unwrap().clear();
        self.slots.retain(|k, s| k.1 == ICON && !matches!(s.pic, Pic::Loading));
    }
    pub fn clear_all(&mut self) { self.clear(); self.slots.clear() }
}

fn decode(session: &Session, path: &Path, size: u32) -> Option<ColorImage> {
    let native = Kind::of(path) == Kind::Image && !matches!(ext_of(path).as_str(), "heic" | "avif" | "jxl" | "svg" | "exr" | "hdr");
    let rgba = if size == ICON { session.icon(path, size)? } else {
        let own = if native { open(path) } else { None };
        own.or_else(|| system(path, size)).or_else(|| session.thumbnail(path, size).map(DynamicImage::from))?.thumbnail(size, size).to_rgba8()
    };
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

fn open(path: &Path) -> Option<DynamicImage> {
    let mut d = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).ok()?;
    img.apply_orientation(turn);
    Some(img)
}

/// On a Mac, RAW, layered and HEIC files go through its own image converter.
fn system(path: &Path, size: u32) -> Option<DynamicImage> {
    static N: AtomicU64 = AtomicU64::new(0);
    if !cfg!(target_os = "macos") { return None }
    let tmp = std::env::temp_dir().join(format!("bridgecraft-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let ok = Command::new("/usr/bin/sips").args(["-s", "format", "png", "-Z", &size.to_string()])
        .arg(path).arg("--out").arg(&tmp).output().is_ok_and(|o| o.status.success());
    let img = if ok { open(&tmp) } else { None };
    let _ = std::fs::remove_file(&tmp);
    img
}
