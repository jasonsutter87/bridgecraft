//! Tools > Find duplicates: looks for copies, shows them side by side, and moves the ones that
//! aren't kept to the trash, once the person says so.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::opening::away;
use crate::text::{count, facet_text, file_name};
use crate::theme::{color, label_color};
use crate::thumbs::THUMB;
use crate::widgets::{middle, outlined};
use bridgecraft_core::duplicates::{self, Cleared, Copy, Found, Progress, Set};
use bridgecraft_core::entry::{moment, size_text};
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use bridgecraft_core::rename::Step;
use bridgecraft_core::{background, discard};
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
    pub fn is_wide(&self) -> bool { self.found.as_ref().is_some_and(|f| !f.sets.is_empty()) }
    fn picked(&self) -> Vec<Set> { self.found.iter().flat_map(|f| f.sets.iter().zip(&self.chosen)).filter(|(_, on)| **on).map(|(s, _)| s.clone()).collect() }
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
                _ => { self.duplicates.search = None; self.duplicates.problem = "Couldn't look through this folder".into() }
            }
        }
        let Some(answer) = &self.duplicates.clearing else { return };
        let done = match background::wait(answer, wait) {
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Cleared { problems: vec!["BridgeCraft stopped halfway. Look again to see what is left".into()], ..Default::default() },
            Ok(done) => done,
        };
        self.after_clearing(done);
    }

    pub fn after_clearing(&mut self, done: Cleared) {
        self.duplicates = Duplicates::default();
        if self.forms.dialog == Dialog::Duplicates { self.forms.dialog = Dialog::None }
        if !done.moved.is_empty() {
            // Where a duplicate was in a collection, the kept file takes its place.
            let steps: Vec<Step> = done.moved.iter().map(|(from, to)| Step { from: from.clone(), to: to.clone() }).collect();
            // The order only decides how they are shown.
            let _ = self.forget(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>());
            self.change_library(move |l| {
                l.follow(&steps);
                for c in l.collections.values_mut() { let mut had = HashSet::new(); c.retain(|p| had.insert(p.clone())) }
            });
            self.load();
        }
        let moved = format!("Moved {} to the {}", count(done.moved.len(), "duplicate"), discard::NAME);
        self.message = match &done.problems[..] {
            [] => moved,
            [one] => format!("{moved}. One stayed: {one}"),
            [first, ..] => format!("{moved}. {} stayed. The first: {first}", done.problems.len()),
        };
        self.keep_reviewing();
    }

    pub fn duplicates_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.duplicates.clearing.is_some() { ui.horizontal(|ui| { ui.spinner(); ui.label(format!("Moving duplicates to the {}…", discard::NAME)); }); return }
        if let Some(s) = &self.duplicates.search {
            let now = *s.progress.lock().unwrap();
            match now {
                Progress::Listing(n) => { ui.label(format!("Looking for photos and videos: {n} so far")); ui.add(egui::ProgressBar::new(0.0)); }
                Progress::Comparing(n, all) => { ui.label(format!("Comparing {n} of {all} that have the same size as another")); ui.add(egui::ProgressBar::new(n as f32 / all.max(1) as f32)); }
            }
            if ui.button("Stop").clicked() { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        let Some(found) = self.duplicates.found.take() else { return self.start_box(ui, acts) };
        let found = self.found_box(ui, acts, found);
        self.duplicates.found = Some(found);
    }

    fn start_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(format!("Look in “{}” for photos and videos that are there more than once.", file_name(&self.duplicates.folder)));
        outlined(ui, |ui| ui.checkbox(&mut self.duplicates.inside, "Also in the folders inside it"));
        ui.weak("Only exact copies count, whatever they are called. One that was resized, edited or saved again is another photo.");
        if !self.duplicates.problem.is_empty() { ui.colored_label(color::REJECTED, &self.duplicates.problem); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Look").clicked() { acts.push(Act::FindDuplicates) }
            if ui.button("Cancel").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    fn found_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, mut found: Found) -> Found {
        const TALLEST: f32 = 470.0;
        const HEAD: f32 = 26.0;
        const GAP: f32 = 20.0;
        let left_out = [(found.online_only, "online only and left out"), (found.unread, "couldn't be read")].into_iter().filter(|n| n.0 > 0).map(|(n, why)| format!(" {n} {why}.")).collect::<String>();
        if found.sets.is_empty() {
            ui.label(format!("No exact copies among {}.{left_out}", count(found.looked, "file")));
            if ui.button("Close").clicked() { acts.push(Act::Ask(Dialog::None)) }
            return found;
        }
        ui.label(format!("{} of exact copies, among {}. Click a photo to keep that one instead.{left_out}", count(found.sets.len(), "set"), count(found.looked, "file")));
        ui.add_space(4.0);
        let folder = self.duplicates.folder.clone();
        let all = found.sets.len();
        ScrollArea::vertical().max_height(TALLEST.min(ui.ctx().content_rect().height() - 230.0)).auto_shrink([false, true]).show_rows(ui, HEAD + CARD.y + GAP, all, |ui, range| {
            for n in range {
                let set = &mut found.sets[n];
                ui.allocate_ui(vec2(ui.available_width(), HEAD + CARD.y + GAP - ui.spacing().item_spacing.y), |ui| {
                    ui.set_min_height(HEAD + CARD.y + GAP - ui.spacing().item_spacing.y);
                    ui.horizontal(|ui| {
                        ui.set_height(HEAD - 4.0);
                        if outlined(ui, |ui| ui.checkbox(&mut self.duplicates.chosen[n], format!("{}, {} each", count(set.copies.len(), "copy").replace("copys", "copies"), size_text(set.copies[0].entry.size)))).changed() { self.duplicates.sure = false }
                        if set.tags_differ() { ui.colored_label(color::GOLD, "Their stars, labels or keywords differ. Only those of the kept one stay."); }
                    });
                    ScrollArea::horizontal().id_salt(n).max_height(CARD.y + 12.0).show(ui, |ui| ui.horizontal(|ui| {
                        for i in 0..set.copies.len() {
                            if self.copy_card(ui, &set.copies[i], i == set.kept(), self.duplicates.chosen[n], &folder) { set.keep(i); self.duplicates.sure = false }
                        }
                    }));
                });
            }
        });
        ui.separator();
        let picked = found.sets.iter().zip(&self.duplicates.chosen).filter(|(_, on)| **on).map(|(s, _)| s);
        let (going, frees) = picked.fold((0, 0), |(n, b), s| (n + s.copies.len() - 1, b + s.frees()));
        ui.horizontal(|ui| {
            if self.duplicates.sure {
                ui.label(format!("Move {} to the {}? One of each stays.", count(going, "duplicate"), discard::NAME));
                if ui.button("Yes, move").clicked() { acts.push(Act::ClearDuplicates) }
                if ui.button("No").clicked() { self.duplicates.sure = false }
                return;
            }
            if ui.add_enabled(going > 0, egui::Button::new(format!("Move {} to the {}…", count(going, "duplicate"), discard::NAME))).clicked() { self.duplicates.sure = true }
            for (name, on) in [("All", true), ("None", false)] { if ui.button(name).clicked() { self.duplicates.chosen.fill(on) } }
            ui.weak(format!("{} to win back when you empty the {}", size_text(frees), discard::NAME));
        });
        found
    }

    /// One copy, with whether it stays. True if the person wants to keep this one.
    fn copy_card(&mut self, ui: &mut Ui, c: &Copy, kept: bool, chosen: bool, top: &Path) -> bool {
        const PICTURE: f32 = 112.0;
        const PAD: f32 = 6.0;
        let (r, resp) = ui.allocate_exact_size(CARD, Sense::click());
        let mark = if kept { "Keep" } else if chosen { "Duplicate" } else { "Stays" };
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, kept, format!("{mark}: {}", c.entry.name)));
        if !ui.is_rect_visible(r) { return false }
        let edge = if resp.has_focus() || resp.hovered() { color::TEXT } else if kept { color::GOLD } else { color::BORDER };
        ui.painter().rect(r, 5.0, color::PANEL, Stroke::new(if kept { 2.0 } else { 1.0 }, edge), StrokeKind::Inside);
        let inner = r.shrink(PAD);
        let area = Rect::from_min_size(inner.min, vec2(inner.width(), PICTURE));
        self.picture(ui, &c.entry, THUMB, area);
        let p = ui.painter();
        let tag = p.layout_no_wrap(mark.into(), FontId::proportional(12.0), if kept { color::BG } else { Color32::WHITE });
        let back = Rect::from_min_size(area.min, tag.size() + vec2(12.0, 6.0));
        p.rect_filled(back, 4.0, if kept { color::GOLD } else if chosen { Color32::from_rgb(160, 52, 48) } else { color::BORDER });
        p.galley(back.min + vec2(6.0, 3.0), tag, color::TEXT);
        // From the folder that was looked through, since that part is the same for all.
        let folder = c.entry.path.parent().unwrap_or(top);
        let place = folder.strip_prefix(top).ok().filter(|p| !p.as_os_str().is_empty()).map_or_else(|| file_name(folder), |p| bridgecraft_core::fsutil::shown(&p.to_string_lossy()));
        let tags = match &c.tags {
            None => "Tags can't be read".into(),
            Some(t) => [(t.rating != 0).then(|| facet_text(Facet::Rating, &t.rating.to_string())), (!t.label.is_empty()).then(|| t.label.clone()), (!t.keywords.is_empty()).then(|| count(t.keywords.len(), "keyword"))].into_iter().flatten().collect::<Vec<_>>().join(", "),
        };
        let lines = [(c.entry.name.clone(), 13.0, color::TEXT), (place, 12.0, color::MUTED), (c.entry.modified.and_then(moment).unwrap_or_default(), 12.0, color::MUTED), (tags, 12.0, color::GOLD)];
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
