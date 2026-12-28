//! Tools > Find duplicates: looks for copies, shows them side by side, and moves the ones that
//! aren't kept to the trash, once the person says so.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::opening::away;
use crate::text::{facet_text, file_name, label_name, moment_words, trash_name};
use crate::theme::{color, label_color};
use crate::thumbs::THUMB;
use crate::widgets::{middle, outlined};
use bridgecraft_core::duplicates::{self, Cleared, Copy, Found, Progress, Set};
use crate::text::size_words;
use bridgecraft_core::entry::moment;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use bridgecraft_core::xmp::Tags;
use bridgecraft_core::rename::Step;
use bridgecraft_core::background;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How wide the window is while it shows what was found.
pub const WIDE: f32 = 760.0;
const CARD: egui::Vec2 = vec2(176.0, 206.0);
/// The line above the copies of a set, and how high a set is with the space below it.
const SET_HEAD: f32 = 26.0;
const SET_HIGH: f32 = SET_HEAD + CARD.y + 20.0;

/// A search that is going on. It ends when this is dropped.
pub struct Search { stop: Arc<AtomicBool>, progress: Arc<Mutex<Progress>>, answer: Receiver<Option<Found>> }
impl Drop for Search { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

#[derive(Default)]
pub struct Duplicates {
    pub folder: PathBuf,
    pub inside: bool,
    search: Option<Search>,
    pub found: Option<Found>,
    /// For each set, whether its duplicates go.
    chosen: Vec<bool>,
    /// The button was pressed, and waits for a yes.
    pub sure: bool,
    clearing: Option<Receiver<Cleared>>,
    pub problem: String,
}

impl Duplicates {
    /// Files are on their way to the trash.
    pub fn is_clearing(&self) -> bool { self.clearing.is_some() }
    pub fn is_wide(&self) -> bool { self.found.as_ref().is_some_and(|f| !f.sets.is_empty()) }
    fn picked(&self) -> Vec<Set> { self.found.iter().flat_map(|f| picked_sets(&f.sets, &self.chosen)).cloned().collect() }
}

/// The sets whose duplicates go.
fn picked_sets<'a>(sets: &'a [Set], on: &'a [bool]) -> impl Iterator<Item = &'a Set> { sets.iter().zip(on).filter(|(_, on)| **on).map(|(s, _)| s) }

/// Puts the name of the system's trash in.
fn with_trash(words: &str) -> String { fill(words, &[("trash", trash_name())]) }

/// What wasn't compared, to go after what was found.
fn left_out(found: &Found) -> String {
    let mut out = String::new();
    if found.online_only > 0 { out += &format!(" {}", tn("{n} online only and left out.", "{n} online only and left out.", found.online_only)) }
    if found.unread > 0 { out += &format!(" {}", tn("{n} couldn't be read.", "{n} couldn't be read.", found.unread)) }
    out
}

/// The folder a copy is in, from the one that was looked through, since that part is the same for all.
fn place_words(copy: &Path, top: &Path) -> String {
    let folder = copy.parent().unwrap_or(top);
    folder.strip_prefix(top).ok().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| file_name(folder), |p| bridgecraft_core::fsutil::shown(&p.to_string_lossy()))
}

fn tags_words(tags: &Option<Tags>) -> String {
    match tags {
        None => t("Tags can't be read").into(),
        Some(tags) => [(tags.rating != 0).then(|| facet_text(Facet::Rating, &tags.rating.to_string())), (!tags.label.is_empty()).then(|| label_name(&tags.label).to_owned()), (!tags.keywords.is_empty()).then(|| tn("{n} keyword", "{n} keywords", tags.keywords.len()))].into_iter().flatten().collect::<Vec<_>>().join(", "),
    }
}

/// Says on a picture whether it stays.
fn mark_badge(p: &egui::Painter, at: egui::Pos2, mark: &str, kept: bool, chosen: bool) {
    let tag = p.layout_no_wrap(mark.into(), FontId::proportional(12.0), if kept { color::BG } else { Color32::WHITE });
    let back = Rect::from_min_size(at, tag.size() + vec2(12.0, 6.0));
    p.rect_filled(back, 4.0, if kept { color::GOLD } else if chosen { Color32::from_rgb(160, 52, 48) } else { color::BORDER });
    p.galley(back.min + vec2(6.0, 3.0), tag, color::TEXT);
}

impl Bridge {
    /// Opens the window for the folder that is open.
    pub fn ask_duplicates(&mut self) {
        // One that is moving files is shown until it is done.
        if self.duplicates.clearing.is_none() {
            let Place::Folder(folder) = self.history.place.clone() else { return };
            self.duplicates = Duplicates { folder, inside: true, ..Default::default() };
        }
        self.forms.dialog = Dialog::Duplicates;
    }

    pub fn find_duplicates(&mut self) {
        if duplicates::is_in_package(&self.duplicates.folder) { self.duplicates.problem = t("This folder belongs to an app. Taking files out of it would break it").into(); return }
        let (stop, progress) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Progress::Listing(0))));
        let (folder, inside, ctx) = (self.duplicates.folder.clone(), self.duplicates.inside, self.ctx.clone());
        let (halt, tell) = (stop.clone(), progress.clone());
        let answer = away(&self.ctx, move || duplicates::find(&folder, inside, &halt, |p| { *tell.lock().unwrap() = p; ctx.request_repaint_after(Duration::from_millis(100)) }));
        self.duplicates.problem.clear();
        self.duplicates.search = Some(Search { stop, progress, answer });
        self.take_duplicates(self.patience.files);
    }

    /// The window closed: a search ends, and moving files goes on.
    pub fn leave_duplicates(&mut self) { if self.duplicates.clearing.is_none() { self.duplicates = Duplicates::default() } }

    pub fn clear_duplicates(&mut self) {
        if self.duplicates.clearing.is_some() || !self.duplicates.sure || self.still_saving() { return }
        let sets = self.duplicates.picked();
        if sets.is_empty() { return }
        self.duplicates.clearing = Some(away(&self.ctx, move || duplicates::clear(&sets)));
        self.take_duplicates(self.patience.files);
    }

    /// Takes in what a search found, or how the clearing went.
    pub fn take_duplicates(&mut self, wait: Duration) {
        if let Some(s) = &self.duplicates.search {
            match background::wait(&s.answer, wait) {
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Some(found)) => {
                    self.duplicates.search = None;
                    self.duplicates.chosen = vec![true; found.sets.len()];
                    self.duplicates.found = Some(found);
                }
                _ => { self.duplicates.search = None; self.duplicates.problem = t("Couldn't look through this folder").into() }
            }
        }
        let Some(answer) = &self.duplicates.clearing else { return };
        let done = match background::wait(answer, wait) {
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Cleared { problems: vec![t("BridgeCraft stopped halfway. Look again to see what is left").into()], ..Default::default() },
            Ok(done) => done,
        };
        self.after_clearing(done);
    }

    pub fn after_clearing(&mut self, done: Cleared) {
        self.duplicates = Duplicates::default();
        let mut order = None;
        if self.forms.dialog == Dialog::Duplicates { self.forms.dialog = Dialog::None }
        if !done.moved.is_empty() {
            // Where a duplicate was in a collection, the kept file takes its place.
            let steps: Vec<Step> = done.moved.iter().map(|(from, to)| Step { from: from.clone(), to: to.clone() }).collect();
            // The order only decides how they are shown.
            order = self.forget(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>()).err();
            self.catalog.follow(&steps);
            self.change_library(move |l| {
                l.follow(&steps);
                for c in l.collections.values_mut() { let mut had = HashSet::new(); c.retain(|p| had.insert(p.clone())) }
            });
            self.load();
        }
        let moved = with_trash(&tn("Moved {n} duplicate to the {trash}", "Moved {n} duplicates to the {trash}", done.moved.len()));
        self.message = match &done.problems[..] {
            [] => moved,
            [one] => format!("{moved}. {}", tr!("One stayed: {why}", why = one)),
            [first, ..] => format!("{moved}. {}", fill(&tn("{n} stayed. The first: {why}", "{n} stayed. The first: {why}", done.problems.len()), &[("why", first)])),
        };
        self.say_order(order);
        self.keep_reviewing();
    }

    pub fn duplicates_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.duplicates.clearing.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(tr!("Moving duplicates to the {trash}…", trash = trash_name())); }); return }
        if let Some(s) = &self.duplicates.search {
            let now = *s.progress.lock().unwrap();
            match now {
                Progress::Listing(n) => { ui.label(tr!("Looking for photos and videos: {n} so far", n)); ui.add(egui::ProgressBar::new(0.0)); }
                Progress::Comparing(n, all) => { ui.label(tr!("Comparing {n} of {all} that have the same size as another", n, all)); ui.add(egui::ProgressBar::new(n as f32 / all.max(1) as f32)); }
            }
            if ui.button(t("Stop")).clicked() { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        let Some(found) = self.duplicates.found.take() else { return self.start_box(ui, acts) };
        let found = self.found_box(ui, acts, found);
        self.duplicates.found = Some(found);
    }

    fn start_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(tr!("Look in “{folder}” for photos and videos that are there more than once.", folder = file_name(&self.duplicates.folder)));
        outlined(ui, |ui| ui.checkbox(&mut self.duplicates.inside, t("Also in the folders inside it")));
        ui.weak(t("Only exact copies count, whatever they are called. One that was resized, edited or saved again is another photo."));
        if !self.duplicates.problem.is_empty() { ui.colored_label(color::REJECTED, &self.duplicates.problem); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(t("Look")).clicked() { acts.push(Act::FindDuplicates) }
            if ui.button(t("Cancel")).clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    fn found_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, mut found: Found) -> Found {
        const TALLEST: f32 = 470.0;
        let left_out = left_out(&found);
        if found.sets.is_empty() {
            ui.label(format!("{}{left_out}", tn("No exact copies among {n} file.", "No exact copies among {n} files.", found.looked)));
            if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) }
            return found;
        }
        let (sets, files) = (tn("{n} set", "{n} sets", found.sets.len()), tn("{n} file", "{n} files", found.looked));
        ui.label(format!("{}{left_out}", tr!("{sets} of exact copies, among {files}. Click a photo to keep that one instead.", sets, files)));
        ui.add_space(4.0);
        let folder = self.duplicates.folder.clone();
        let all = found.sets.len();
        ScrollArea::vertical().max_height(TALLEST.min(ui.ctx().content_rect().height() - 230.0)).auto_shrink([false, true]).show_rows(ui, SET_HIGH, all, |ui, range| {
            for n in range { self.set_row(ui, n, &mut found.sets[n], &folder) }
        });
        ui.separator();
        self.clear_bar(ui, acts, &found.sets);
        found
    }

    /// The copies of the `n`th set side by side, under whether its duplicates go.
    fn set_row(&mut self, ui: &mut Ui, n: usize, set: &mut Set, top: &Path) {
        let high = SET_HIGH - ui.spacing().item_spacing.y;
        ui.allocate_ui(vec2(ui.available_width(), high), |ui| {
            ui.set_min_height(high);
            ui.horizontal(|ui| {
                ui.set_height(SET_HEAD - 4.0);
                if outlined(ui, |ui| ui.checkbox(&mut self.duplicates.chosen[n], fill(&tn("{n} copy, {size} each", "{n} copies, {size} each", set.copies.len()), &[("size", &size_words(set.copies[0].entry.size))]))).changed() { self.duplicates.sure = false }
                if set.tags_differ() { ui.colored_label(color::GOLD, t("Their stars, labels or keywords differ. Only those of the kept one stay.")); }
            });
            ScrollArea::horizontal().id_salt(n).max_height(CARD.y + 12.0).show(ui, |ui| ui.horizontal(|ui| {
                for i in 0..set.copies.len() {
                    if self.copy_card(ui, &set.copies[i], i == set.kept(), self.duplicates.chosen[n], top) { set.keep(i); self.duplicates.sure = false }
                }
            }));
        });
    }

    /// The button that moves the duplicates, or the question whether it is meant.
    fn clear_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, sets: &[Set]) {
        let (going, frees) = picked_sets(sets, &self.duplicates.chosen).fold((0, 0), |(n, b), s| (n + s.copies.len() - 1, b + s.frees()));
        ui.horizontal(|ui| {
            if self.duplicates.sure {
                ui.label(with_trash(&tn("Move {n} duplicate to the {trash}? One of each stays.", "Move {n} duplicates to the {trash}? One of each stays.", going)));
                if ui.button(t("Yes, move")).clicked() { acts.push(Act::ClearDuplicates) }
                if ui.button(t("No")).clicked() { self.duplicates.sure = false }
                return;
            }
            if ui.add_enabled(going > 0, egui::Button::new(with_trash(&tn("Move {n} duplicate to the {trash}…", "Move {n} duplicates to the {trash}…", going)))).clicked() { self.duplicates.sure = true }
            for (name, on) in [(t("All"), true), (t("None"), false)] { if ui.button(name).clicked() { self.duplicates.chosen.fill(on) } }
            ui.weak(tr!("{size} to win back when you empty the {trash}", size = size_words(frees), trash = trash_name()));
        });
    }

    /// One copy, with whether it stays. True if the person wants to keep this one.
    fn copy_card(&mut self, ui: &mut Ui, c: &Copy, kept: bool, chosen: bool, top: &Path) -> bool {
        const PICTURE: f32 = 112.0;
        const PAD: f32 = 6.0;
        let (r, resp) = ui.allocate_exact_size(CARD, Sense::click());
        let mark = if kept { t("Keep") } else if chosen { t("Duplicate") } else { t("Stays") };
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, kept, tr!("{mark}: {name}", mark, name = c.entry.name)));
        if !ui.is_rect_visible(r) { return false }
        let edge = if resp.has_focus() || resp.hovered() { color::TEXT } else if kept { color::GOLD } else { color::BORDER };
        ui.painter().rect(r, 5.0, color::PANEL, Stroke::new(if kept { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
        let inner = r.shrink(PAD);
        let area = Rect::from_min_size(inner.min, vec2(inner.width(), PICTURE));
        self.picture(ui, &c.entry, THUMB, area);
        mark_badge(ui.painter(), area.min, mark, kept, chosen);
        let (place, tags) = (place_words(&c.entry.path, top), tags_words(&c.tags));
        let lines = [(c.entry.name.clone(), 13.0, color::TEXT), (place, 12.0, color::MUTED), (c.entry.modified.and_then(moment).map(moment_words).unwrap_or_default(), 12.0, color::MUTED), (tags, 12.0, color::GOLD)];
        let mut y = area.max.y + 5.0;
        for (text, size, tint) in lines {
            let text = middle(ui, &text, size, inner.width());
            ui.painter().text(pos2(inner.min.x, y), Align2::LEFT_TOP, text, FontId::proportional(size), tint);
            y += size + 6.0;
        }
        if let Some(dot) = c.tags.as_ref().and_then(|t| label_color(&t.label)) { ui.painter().circle_filled(pos2(inner.max.x - 5.0, area.max.y + 12.0), 4.5, dot); }
        resp.on_hover_text(RichText::new(c.entry.path.display().to_string())).clicked() && !kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_says_where_it_is_from_the_folder_looked_through() {
        let top = Path::new("/photos");
        assert_eq!(place_words(&top.join("a.jpg"), top), "photos");
        assert_eq!(place_words(&top.join("trip/a.jpg"), top), "trip");
        assert_eq!(place_words(Path::new("/elsewhere/a.jpg"), top), "elsewhere");
    }
}
