//! Downloads files that are online only: those the person picked, after they saw
//! how much that is. Nothing starts this by itself.
use crate::app::{Bridge, Dialog};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::text::file_name;
use bridgecraft_core::background;
use crate::text::size_words;
use bridgecraft_core::entry::Kind;
use bridgecraft_core::files::{self, room};
use bridgecraft_core::meta::sidecar;
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// A disk with less than this left makes trouble for everything else.
pub const KEEP_FREE: u64 = 1_000_000_000;

/// What a download would bring, shown before it starts.
#[derive(Clone, Default)]
pub struct Plan { pub files: Vec<PathBuf>, pub bytes: u64, pub free: Option<u64> }

impl Plan {
    pub fn new(files: Vec<(PathBuf, u64)>) -> Plan {
        let folders: HashSet<&Path> = files.iter().filter_map(|f| f.0.parent()).collect();
        // With several disks, the fullest one decides.
        let free = folders.into_iter().filter_map(room).min();
        Plan { bytes: files.iter().map(|f| f.1).sum(), files: files.into_iter().map(|f| f.0).collect(), free }
    }
    pub fn fits(&self) -> bool { self.free.is_none_or(|f| self.bytes.saturating_add(KEEP_FREE) <= f) }
}

/// A download at work.
pub struct Fetching { stop: Arc<AtomicBool>, news: mpsc::Receiver<Result<(), String>>, all: usize, done: usize, problem: String }

impl Drop for Fetching { fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst) } }

impl Fetching {
    fn start(ctx: &egui::Context, files: Vec<PathBuf>) -> Fetching {
        let (stop, (tell, news), all) = (Arc::new(AtomicBool::new(false)), mpsc::channel(), files.len());
        let (halt, ctx) = (stop.clone(), ctx.clone());
        background::once("download", move || for f in files {
            let done = fetch(&f, &halt).map_err(|e| format!("{}: {e}", file_name(&f)));
            if halt.load(Ordering::SeqCst) || tell.send(done).is_err() { break }
            ctx.request_repaint();
        });
        Fetching { stop, news, all, done: 0, problem: String::new() }
    }
}

fn fetch(file: &Path, stop: &AtomicBool) -> Result<(), String> {
    // Other programs use the disk as well, so this is asked again for each file.
    let size = files::about(file).map_err(|e| e.to_string())?.0.len();
    if file.parent().and_then(room).is_some_and(|r| r < size.saturating_add(KEEP_FREE)) { return Err(t("the disk is almost full").into()) }
    files::fetch(file, stop).map(drop).map_err(|e| e.to_string())
}

impl Bridge {
    /// Selected files that aren't on this computer yet, with the `.xmp` files that belong to them.
    pub fn absent(&self) -> Vec<(PathBuf, u64)> {
        let mut all: Vec<_> = self.files.selection().filter(|e| e.kind != Kind::Folder).flat_map(|e| {
            let side = e.sidecar.filter(|_| e.sidecar_online_only).map(|s| (sidecar(&e.path), s.0));
            (e.online_only && !e.offline).then(|| (e.path.clone(), e.size)).into_iter().chain(side)
        }).collect();
        // RAW photos of one shot share their `.xmp` file.
        all.sort();
        all.dedup();
        all
    }
    pub fn any_absent(&self) -> bool { self.files.selection().any(|e| !e.offline && (e.online_only || e.sidecar_online_only)) }

    pub fn ask_download(&mut self) {
        let files = self.absent();
        if files.is_empty() || self.fetching.is_some() { return }
        (self.forms.dialog, self.forms.download) = (Dialog::Download, Plan::new(files));
    }

    pub fn download(&mut self) {
        let plan = std::mem::take(&mut self.forms.download);
        self.forms.dialog = Dialog::None;
        if plan.files.is_empty() || !plan.fits() { return }
        self.message.clear();
        self.fetching = Some(Fetching::start(&self.ctx, plan.files));
    }

    pub fn stop_download(&mut self) {
        if let Some(f) = self.fetching.take() { self.message = fill(&tn("Stopped after {done} of {n} file", "Stopped after {done} of {n} files", f.all), &[("done", &f.done.to_string())]) }
    }

    /// How far a download is, for the bar below the files.
    pub fn download_text(&self) -> Option<String> { self.fetching.as_ref().map(|f| tr!("Downloading {done} of {all}…", done = (f.done + 1).min(f.all), all = f.all)) }

    /// Takes in what was downloaded. The pictures and tags follow when the watcher sees it.
    pub fn collect_downloads(&mut self) {
        let Some(f) = &mut self.fetching else { return };
        while let Ok(one) = f.news.try_recv() {
            f.done += 1;
            if let Err(e) = one { f.problem = e }
        }
        if f.done < f.all { return }
        self.message = if f.problem.is_empty() { tn("Downloaded {n} file", "Downloaded {n} files", f.all) } else { tr!("Couldn't download {why}", why = f.problem) };
        self.fetching = None;
    }
}

pub fn plan_text(p: &Plan) -> String {
    let free = p.free.map_or_else(|| t("There's no telling how much room the disk has.").to_owned(), |f| tr!("The disk has {size} free.", size = size_words(f)));
    format!("{} {free}", tr!("{size} to download.", size = size_words(p.bytes)))
}
