//! Tools > Import from another app: stars, labels and keywords from its catalog, for the photos it is about, and its albums as collections.
//! The catalog is only read. What to do with a photo that has something already is for the person to say.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::dialogs::cancel;
use crate::lang::{fill, t, tn};
use crate::moving::typed_path;
use crate::opening::away;
use crate::text::{file_name, label_name};
use crate::theme::color;
use crate::tr;
use crate::widgets::{first_few, outlined, typed, wide_row};
use bridgecraft_catalogs::places::{self, Found};
use bridgecraft_catalogs::plan::{edits, Choice, Outlook};
use bridgecraft_catalogs::{read, usual, App, Catalog, Refused};
use bridgecraft_core::entry::{stamp, Stamp};
use bridgecraft_core::library::Library;
use bridgecraft_core::xmp::Tags;
use bridgecraft_core::{background, files, meta};
use eframe::egui::{self, RichText, ScrollArea, Ui};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// A catalog beside the photos as they are now.
pub struct Looked { all: Arc<Catalog>, found: Arc<Found>, /** Where those are that were found, since a catalog can name any folder. */ folders: Vec<PathBuf>, pub outlook: Outlook, /** With the files that are here. */ pub albums: Vec<(String, Vec<PathBuf>)> }
type Changed = (PathBuf, Option<Stamp>, Option<Stamp>);
#[derive(Default)]
pub struct Done { changed: Vec<Changed>, problems: Vec<String>, /** How many collections got photos. */ pub collections: usize }
enum Answer { Looked(Result<Looked, Refused>), Done(Done) }
/// It ends when this is dropped. The total is 0 until it is known.
struct Work { stop: Arc<AtomicBool>, count: Arc<Count>, saving: bool, answer: Receiver<Answer> }
#[derive(Default)]
struct Count { done: AtomicUsize, total: AtomicUsize }
impl Drop for Work { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

#[derive(Default)]
pub struct Import {
    /// What is typed: the catalog, and the folder that has its photos now.
    pub from: String,
    pub now_in: String,
    usual: Vec<(App, PathBuf)>,
    work: Option<Work>,
    pub looked: Option<Looked>,
    pub choice: Choice,
    pub without_albums: bool,
    /// What the collections don't have yet.
    pub new_albums: Vec<(String, Vec<PathBuf>)>,
    pub done: Option<Done>,
    pub problem: String,
}
impl Import {
    pub fn is_busy(&self) -> bool { self.work.is_some() }
    pub fn is_saving(&self) -> bool { self.work.as_ref().is_some_and(|w| w.saving) }
}

impl Bridge {
    pub fn ask_import(&mut self) {
        let usual = usual(&self.home);
        let from = usual.first().map(|u| u.1.display().to_string()).unwrap_or_default();
        self.import = Import { from, usual, ..Default::default() };
        self.forms.dialog = Dialog::Import;
    }

    /// The window closed. An import ends after the photo it is at.
    pub fn leave_import(&mut self) {
        if self.import.is_saving() { self.message = t("Stopped importing. What is imported already stays").into(); self.load() }
        self.import = Import::default();
    }

    /// Reads the catalog, or only looks for its photos again when it was read before.
    pub fn look_at_catalog(&mut self) {
        if self.import.is_busy() { return }
        self.import.problem.clear();
        let Some(from) = typed_path(&self.import.from, &self.home) else { self.import.problem = refused_words(&Refused::Missing); return };
        let now_in = typed_path(&self.import.now_in, &self.home);
        if now_in.is_none() && !self.import.now_in.trim().is_empty() { self.import.problem = t("There is no such folder").into(); return }
        let known = self.import.looked.take().map(|l| l.all);
        let mut drives: Vec<PathBuf> = self.sidebar.drives.list().into_iter().map(|d| d.path).collect();
        if cfg!(unix) { drives.push("/".into()) }
        self.import_work(false, move |n, stop| Answer::Looked(look(known, &from, &drives, now_in.as_deref(), n, stop)));
    }

    pub fn import_tags(&mut self) {
        if self.import.is_busy() || self.still_saving() { return }
        let (Some(l), choice) = (&self.import.looked, self.import.choice) else { return };
        let (all, found) = (l.all.clone(), l.found.clone());
        let albums = if self.import.without_albums { vec![] } else { std::mem::take(&mut self.import.new_albums) };
        let collections = albums.len();
        if collections > 0 { self.change_library(move |l| for (name, files) in &albums { l.add(name, files); }) }
        self.import_work(true, move |n, stop| Answer::Done(Done { collections, ..save(&all, &found, choice, n, stop) }));
    }

    fn import_work(&mut self, saving: bool, work: impl FnOnce(&Count, &Arc<AtomicBool>) -> Answer + Send + 'static) {
        let (stop, count) = (Arc::new(AtomicBool::new(false)), Arc::new(Count::default()));
        let (halt, tell) = (stop.clone(), count.clone());
        let answer = away(&self.ctx, move || work(&tell, &halt));
        self.import.work = Some(Work { stop, count, saving, answer });
        self.take_import(self.patience.files);
    }

    /// Imports until it is stopped, for a test that has to be there while it does.
    #[cfg(test)]
    pub fn import_without_end(&mut self) {
        self.import_work(true, |_, stop| { while !stop.load(SeqCst) { std::thread::sleep(Duration::from_millis(5)) } Answer::Done(Done::default()) });
    }

    pub fn take_import(&mut self, wait: Duration) {
        const AGAIN: Duration = Duration::from_millis(100);
        let Some(w) = &self.import.work else { return };
        let answer = background::wait(&w.answer, wait);
        if matches!(answer, Err(RecvTimeoutError::Timeout)) { return self.ctx.request_repaint_after(AGAIN) }
        self.import.work = None;
        match answer {
            Ok(Answer::Looked(Ok(l))) => { self.import.new_albums = not_in(&self.library, &l.albums); self.import.looked = Some(l) }
            Ok(Answer::Looked(Err(why))) => self.import.problem = refused_words(&why),
            Ok(Answer::Done(d)) => {
                // Only their tags are new, so their pictures needn't be looked at again.
                for (p, before, after) in &d.changed { if let (Some(b), Some(a)) = (before, after) { self.sight.tagged(p, *b, *a); self.thumbs.tagged(p, *b, *a) } }
                // The catalog reads again what is different now.
                self.catalog.check_all();
                self.import.done = Some(d);
                self.load()
            }
            Err(_) => self.import.problem = t("BridgeCraft stopped halfway. Look again to see what is left").into(),
        }
    }

    pub fn import_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if let Some(w) = &self.import.work { return work_box(ui, acts, w) }
        if let Some(d) = &self.import.done { return done_box(ui, acts, d) }
        // For the window's title, its edges and the buttons.
        const AROUND: f32 = 150.0;
        let Some(l) = self.import.looked.take() else { return self.ask_where_box(ui, acts) };
        ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - AROUND).auto_shrink([false, true]).show(ui, |ui| {
            catalog_words(ui, &l, !self.import.new_albums.is_empty());
            self.missing_box(ui, acts, &l.found);
            if l.outlook.change != [0; 3] { self.choice_box(ui, l.all.app, &l.outlook) }
            self.albums_box(ui);
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let n = l.outlook.changes(self.import.choice);
            if n == 0 && self.brings_albums() && ui.button(t("Import albums")).clicked() { acts.push(Act::ImportTags) }
            if n > 0 && ui.button(tn("Import to {n} photo", "Import to {n} photos", n)).clicked() { acts.push(Act::ImportTags) }
            cancel(ui, acts);
        });
        self.import.looked = Some(l);
    }

    fn brings_albums(&self) -> bool { !self.import.without_albums && !self.import.new_albums.is_empty() }

    fn albums_box(&mut self, ui: &mut Ui) {
        let n = self.import.new_albums.len();
        if n == 0 { return }
        ui.add_space(6.0);
        let mut bring = !self.import.without_albums;
        ui.checkbox(&mut bring, tn("Bring {n} album along as a collection", "Bring {n} albums along as collections", n));
        self.import.without_albums = !bring;
        first_few(ui, self.import.new_albums.iter().map(|(name, files)| RichText::new(format!("{name} ({})", files.len())).weak()));
        ui.weak(t("If you have a collection of that name, its photos stay and the album's photos are added."));
    }

    /// Asks where the catalog is.
    fn ask_where_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(t("Bring your stars, labels and keywords along from digiKam or darktable, or your stars and albums from Capture One. The catalog is only read. Close that app first."));
        ui.add_space(4.0);
        for (app, path) in &self.import.usual {
            let text = path.display().to_string();
            let around = path.parent().map(file_name).unwrap_or_default();
            if wide_row(ui, (crate::draw::Icon::Folder, None), app.name(), &around, self.import.from == text).on_hover_text(&text).clicked() { self.import.from = text }
        }
        ui.horizontal(|ui| {
            let (line, ready) = typed(ui, &mut self.import.from, t("The catalog, or the folder it is in"), t("Look"), 330.0);
            if ui.memory(|m| m.focused().is_none()) { line.request_focus() }
            if ready { acts.push(Act::LookAtCatalog) }
        });
        ui.weak(t("digiKam keeps digikam4.db with your photos. darktable keeps library.db with its settings. A catalog of Capture One ends in .cocatalog."));
        if !self.import.problem.is_empty() { ui.colored_label(color::REJECTED, &self.import.problem); }
        ui.add_space(6.0);
        cancel(ui, acts);
    }

    fn missing_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, found: &Found) {
        if found.missing.is_empty() { return }
        ui.add_space(6.0);
        ui.colored_label(color::GOLD, tn("{n} photo isn't where the catalog says:", "{n} photos aren't where the catalog says:", found.missing.len()));
        first_few(ui, found.missing.iter().map(|p| RichText::new(p.display().to_string()).weak()));
        ui.horizontal(|ui| if typed(ui, &mut self.import.now_in, t("The folder they are in now"), t("Look again"), 300.0).1 { acts.push(Act::LookAtCatalog) });
        if !self.import.problem.is_empty() { ui.colored_label(color::REJECTED, &self.import.problem); }
    }

    fn choice_box(&mut self, ui: &mut Ui, app: App, o: &Outlook) {
        ui.add_space(6.0);
        ui.label(t("When a photo already has stars, a label or keywords:"));
        outlined(ui, |ui| for (choice, words) in [
            (Choice::Fill, t("Only add what it doesn't have").to_owned()),
            (Choice::Leave, t("Leave that photo as it is").to_owned()),
            (Choice::Replace, tr!("Use the stars and label from {app}", app = app.name())),
        ] { ui.radio_value(&mut self.import.choice, choice, words); });
        if o.differ > 0 { ui.weak(tn("{n} photo has other stars or another label than the catalog.", "{n} photos have other stars or another label than the catalog.", o.differ)); }
        ui.weak(t("Keywords are added, and never taken away. All of it is saved in the photos or beside them, as when you do it here yourself."));
    }
}

fn work_box(ui: &mut Ui, acts: &mut Vec<Act>, w: &Work) {
    let (n, total) = (w.count.done.load(SeqCst), w.count.total.load(SeqCst));
    let words = if total == 0 { t("Reading the catalog…").into() }
        else if w.saving { tn("Importing: {done} of {n} photo", "Importing: {done} of {n} photos", total) }
        else { tn("Looking into {done} of {n} file", "Looking into {done} of {n} files", total) };
    ui.label(fill(&words, &[("done", &n.to_string())]));
    ui.add(egui::ProgressBar::new(n as f32 / total.max(1) as f32));
    if ui.button(t("Stop")).clicked() { acts.push(Act::Ask(Dialog::None)) }
}

fn done_box(ui: &mut Ui, acts: &mut Vec<Act>, d: &Done) {
    ui.label(tn("Imported to {n} photo.", "Imported to {n} photos.", d.changed.len()));
    if d.collections > 0 { ui.label(tn("{n} collection has photos from an album.", "{n} collections have photos from albums.", d.collections)); }
    if !d.problems.is_empty() {
        ui.colored_label(color::REJECTED, tn("{n} photo stayed as it was:", "{n} photos stayed as they were:", d.problems.len()));
        first_few(ui, d.problems.iter().map(RichText::new));
    }
    ui.add_space(6.0);
    if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) }
}

/// What the catalog has, and what of it can't come along.
fn catalog_words(ui: &mut Ui, l: &Looked, new_albums: bool) {
    let (all, o) = (&l.all, &l.outlook);
    ui.label(fill(&tn("{app} has something for {n} photo.", "{app} has something for {n} photos.", all.photos.len()), &[("app", all.app.name())]));
    if !l.found.files.is_empty() {
        ui.label(tr!("Found here: {stars} with stars, {labels} with a label, {keywords} with keywords.", stars = o.stars, labels = o.labels, keywords = o.keywords));
        first_few(ui, l.folders.iter().map(|f| RichText::new(f.display().to_string()).weak()));
    }
    if !l.found.files.is_empty() && o.change == [0; 3] && o.unread == 0 && !new_albums { ui.label(t("Your photos have all of that already.")); }
    if o.unread > 0 { ui.colored_label(color::GOLD, tn("{n} photo can't be read, and stays as it is.", "{n} photos can't be read, and stay as they are.", o.unread)); }
    if all.no_words { ui.colored_label(color::GOLD, t("Without keywords: darktable keeps them in data.db, and that isn't beside its catalog.")); }
    if !all.other_labels.is_empty() {
        let list = all.other_labels.iter().map(|(l, n)| format!("{} ({n})", label_name(l))).collect::<Vec<_>>().join(", ");
        ui.weak(tr!("These labels stay behind: {list}. BridgeCraft doesn't have them, or the photo has another one too.", list));
    }
    if all.no_albums { ui.colored_label(color::GOLD, t("Without albums: this catalog doesn't keep them where BridgeCraft looks.")); }
    if all.app == App::CaptureOne { ui.weak(t("So far, only stars and albums come along from Capture One. Color tags and keywords stay behind.")); }
    if l.found.inside > 0 { ui.colored_label(color::GOLD, tn("{n} photo is inside a catalog of Capture One, so it is left alone.", "{n} photos are inside a catalog of Capture One, so they are left alone.", l.found.inside)); }
    if all.versions > 0 { ui.weak(tn("{n} more version of a photo stays behind. The first one counts.", "{n} more versions of photos stay behind. The first one counts.", all.versions)); }
}

fn refused_words(why: &Refused) -> String {
    match why {
        Refused::Missing => t("There is no catalog here").into(),
        Refused::Unknown => t("This isn't a catalog of digiKam, darktable or Capture One").into(),
        Refused::Session => t("Sessions of Capture One can't be imported, only its catalogs").into(),
        Refused::InUse => t("The app still has this catalog open, or didn't close it well. Close the app and look again").into(),
        Refused::Version(app, n) => tr!("BridgeCraft doesn't know this version of a {app} catalog yet: {number}", app = app.name(), number = n),
        Refused::TooLarge => t("This catalog is too large").into(),
        Refused::Damaged(why) => tr!("Couldn't read this catalog: {why}", why),
        Refused::Stopped => String::new(),
    }
}

/// Reading one that is online only would download it, which nobody asked for.
fn tags_of(p: &Path) -> Result<Tags, String> { if files::is_online_only(p) { Err(files::online_only().into()) } else { meta::read(p) } }

fn look(known: Option<Arc<Catalog>>, from: &Path, drives: &[PathBuf], now_in: Option<&Path>, n: &Count, stop: &Arc<AtomicBool>) -> Result<Looked, Refused> {
    let all = match known { Some(all) => all, None => Arc::new(read(from, stop)?) };
    let found = places::find(&all, drives, now_in, stop);
    n.total.store(found.files.len(), SeqCst);
    let mut outlook = Outlook::default();
    for (i, p) in &found.files {
        if stop.load(SeqCst) { return Err(Refused::Stopped) }
        // One that is only in an album gets nothing itself, so it needn't be read.
        if all.photos[*i].has_something() { outlook.add(&all, &all.photos[*i], tags_of(p).ok().as_ref()) }
        n.done.fetch_add(1, SeqCst);
    }
    let folders: BTreeSet<&Path> = found.files.iter().filter_map(|(_, p)| p.parent()).collect();
    let folders = folders.into_iter().map(Path::to_path_buf).collect();
    let files: HashMap<usize, &PathBuf> = found.files.iter().map(|(i, p)| (*i, p)).collect();
    let albums = all.albums.iter().map(|a| (a.name.clone(), a.photos.iter().filter_map(|p| files.get(&(*p as usize)).map(|f| f.to_path_buf())).collect())).collect();
    Ok(Looked { all, found: Arc::new(found), folders, outlook, albums })
}

/// The files of each album that the collection of its name doesn't have.
fn not_in(library: &Library, albums: &[(String, Vec<PathBuf>)]) -> Vec<(String, Vec<PathBuf>)> {
    albums.iter().filter_map(|(name, files)| {
        let has: HashSet<&PathBuf> = library.collections.get(name).into_iter().flatten().collect();
        let new: Vec<PathBuf> = files.iter().filter(|f| !has.contains(f)).cloned().collect();
        (!new.is_empty()).then(|| (name.clone(), new))
    }).collect()
}

fn save(all: &Catalog, found: &Found, choice: Choice, n: &Count, stop: &AtomicBool) -> Done {
    let mut done = Done::default();
    n.total.store(found.files.len(), SeqCst);
    for (i, p) in &found.files {
        if stop.load(SeqCst) { break }
        if !all.photos[*i].has_something() { n.done.fetch_add(1, SeqCst); continue }
        match save_one(all, *i, p, choice) {
            Ok(Some(c)) => done.changed.push(c),
            Ok(None) => {}
            Err(why) => done.problems.push(format!("{}: {why}", file_name(p))),
        }
        n.done.fetch_add(1, SeqCst);
    }
    done
}

/// Looks at the photo once more, since it may have changed after the numbers were shown.
fn save_one(all: &Catalog, i: usize, p: &Path, choice: Choice) -> Result<Option<Changed>, String> {
    let edits = edits(all, &all.photos[i], &tags_of(p)?, choice);
    if edits.is_empty() { return Ok(None) }
    let before = stamp(p);
    meta::edit(p, &edits)?;
    Ok(Some((p.into(), before, stamp(p))))
}
