//! Batch renaming and taking it back. The window shows what will happen before anything does.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::cut_off::PuttingBack;
use crate::lang::{t, tn};
use crate::tr;
use crate::text::file_name;
use crate::theme::color;
use crate::widgets::first_few;
use bridgecraft_core::arranged::{self, Left};
use bridgecraft_core::entry::Kind;
use bridgecraft_core::rename::{self, CutOff, Details, Step};
use bridgecraft_core::{disk, files, fsutil};
use eframe::egui::{self, Ui};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

type Plan = Result<Vec<Step>, String>;

pub struct RenameBox { pub pattern: String, pub start: usize, preview: Option<Preview> }
const PATTERN: &str = "{name}_{n:3}";
impl Default for RenameBox { fn default() -> Self { RenameBox { pattern: PATTERN.into(), start: 1, preview: None } } }

/// Where the pattern is kept that someone wants to start with.
fn saved_pattern(config: &Path) -> PathBuf { config.join("rename-pattern") }
impl RenameBox {
    pub fn starting(config: &Path) -> RenameBox {
        const LONGEST: u64 = 1000;
        let saved = files::read(&saved_pattern(config), LONGEST).ok().and_then(|b| String::from_utf8(b).ok()).filter(|p| !p.trim().is_empty() && !p.contains(char::is_control));
        RenameBox { pattern: saved.unwrap_or_else(|| PATTERN.into()), ..RenameBox::default() }
    }
}

/// What the buttons put at the end of the new name.
pub fn pieces() -> [(&'static str, &'static str); 2] { [(t("Add number"), "{n:3}"), (t("Add current name"), "{name}")] }
/// Those in the menu.
fn more_pieces() -> [(&'static str, &'static str); 10] {
    [(t("Date taken"), "{date}"), (t("Date and time taken"), "{date:%Y-%m-%d_%H%M%S}"), (t("Camera"), "{camera}"), (t("Lens"), "{lens}"), ("ISO", "{iso}"), (t("Rating"), "{rating}"), (t("Title"), "{title}"), (t("Creator"), "{creator}"),
        (t("Folder"), "{folder}"), (t("Number in the current name"), "{num}")]
}

/// The plan on screen, and what it was made from.
struct Preview { files: Vec<PathBuf>, pattern: String, start: usize, version: u64, /** When it depends on that: how new the details are, and none if some are missing. */ details: Option<u64>, plan: Plan }

/// What can still be taken back: the last rename or move, or one that was cut off.
#[derive(Default)]
pub struct TakingBack {
    /// Set together with `places`, by `remember` and `came_back`, since both are about the last move.
    pub undo: Vec<Step>,
    /// The places that moved files had in their folder's own order.
    places: Vec<Left>,
    /// A rename that stopped halfway in the folder last opened.
    pub cut_off: Option<CutOff>,
    pub putting_back: Option<PuttingBack>,
}

impl TakingBack {
    pub fn remember(&mut self, undo: Vec<Step>, places: Vec<Left>) { (self.undo, self.places) = (undo, places) }
    /// These files are where they were. If the move back stopped halfway, the rest can still come.
    pub fn came_back(&mut self, moved: &[Step]) -> std::io::Result<()> {
        let came: HashSet<&PathBuf> = moved.iter().map(|s| &s.from).collect();
        self.undo.retain(|s| !came.contains(&s.from));
        // The order only decides how they are shown, so it can't make a move fail.
        self.places = arranged::remember(std::mem::take(&mut self.places))?;
        Ok(())
    }
    /// A move is one that changed folders.
    fn was_a_move(&self) -> bool { self.undo.iter().any(|s| s.from.parent() != s.to.parent()) }
}

impl Bridge {
    /// Always a new one, since the folder may just have changed.
    pub fn rename_plan(&self) -> Plan {
        let RenameBox { pattern, start, .. } = &self.forms.rename;
        let files = self.files.selected_files();
        if self.details_of(&files, pattern).is_none() { return Err(t("Still reading the details of these files…").into()) }
        rename::plan_knowing(&files, pattern, *start, |p| self.files.facts.get(p).map(|f| Details::of(f, self.files.tags_of(p).rating)).unwrap_or_default())
    }
    /// How new the details are that a pattern needs, or None until all of them have been read. The window
    /// reads them in the background anyway, so nobody has to wait for each letter that is typed.
    fn details_of(&self, files: &[PathBuf], pattern: &str) -> Option<u64> {
        if !rename::needs_details(pattern) { return Some(0) }
        let f = &self.files;
        // Nobody reads these, so there is nothing to wait for.
        let unread: HashSet<&PathBuf> = f.entries.iter().filter(|e| e.kind == Kind::Folder || e.online_only || e.offline).map(|e| &e.path).collect();
        let known = |p: &PathBuf| f.facts.contains_key(p) && (f.tags.contains_key(p) || f.problems.contains_key(p));
        files.iter().all(|p| known(p) || unread.contains(p)).then_some(f.facts_version)
    }

    /// Keeps the pattern for the next time, or forgets the one that was kept.
    pub fn save_pattern(&mut self) {
        let (at, pattern) = (saved_pattern(&self.config), &self.forms.rename.pattern);
        let done = if pattern.trim().is_empty() || pattern == PATTERN { fsutil::remove_if_there(&at) }
            else { disk::create_dir_all(&self.config).and_then(|()| fsutil::replace(&at, pattern.as_bytes())) };
        self.message = match done { Ok(()) => t("Renaming starts with this name from now on").into(), Err(why) => tr!("This won't be remembered: {why}", why) };
    }

    /// The plan to show. Making one reads the folder, so it stays until something it depends on changes.
    fn shown_plan(&mut self) -> &Plan {
        let files = self.files.selected_files();
        let RenameBox { pattern, start, preview } = &self.forms.rename;
        let details = self.details_of(&files, pattern);
        let still_right = preview.as_ref().is_some_and(|p| p.version == self.files.version && p.details == details && p.start == *start && p.pattern == *pattern && p.files == files);
        if !still_right {
            #[cfg(test)]
            tests::PLANS.set(tests::PLANS.get() + 1);
            let made = Preview { plan: self.rename_plan(), files, pattern: pattern.clone(), start: *start, version: self.files.version, details };
            self.forms.rename.preview = Some(made);
        }
        &self.forms.rename.preview.as_ref().expect("made above").plan
    }

    /// Renames the selected files, if nothing in the folder is in the way by now.
    pub fn rename_selected(&mut self) {
        self.forms.rename.preview = None;
        match self.rename_plan() { Ok(s) => self.run_rename(s, false), Err(e) => self.message = e }
    }

    pub fn run_rename(&mut self, steps: Vec<rename::Step>, undoing: bool) {
        if self.still_saving() { return }
        if let Err(e) = rename::apply(&steps, &self.config) { self.load(); self.message = e; return }
        self.files.follow(&steps);
        self.catalog.follow(&steps);
        if let Some(k) = &self.thumbs.kept { k.forget(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>()) }
        let lost = arranged::follow(&steps).err();
        self.files.selected = steps.iter().map(|s| s.to.clone()).collect();
        self.message = if undoing { tn("Restored {n} file", "Restored {n} files", steps.len()) } else { tn("Renamed {n} file", "Renamed {n} files", steps.len()) };
        // A rename has no places to give back: it stays in its folder, and the order follows it.
        self.taking_back.remember(if undoing { vec![] } else { rename::undo(&steps) }, vec![]);
        self.change_library(move |l| l.follow(&steps));
        self.forms.dialog = Dialog::None;
        self.load();
        self.say_order(lost);
    }

    /// Takes back the last rename or move.
    pub fn undo_last(&mut self) {
        if self.taking_back.was_a_move() { self.move_back() } else if !self.taking_back.undo.is_empty() { self.run_rename(self.taking_back.undo.clone(), true) }
    }

    pub fn rename_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| { ui.label(t("New name")); ui.text_edit_singleline(&mut self.forms.rename.pattern); });
        ui.horizontal(|ui| { ui.label(t("Start at")); ui.add(egui::DragValue::new(&mut self.forms.rename.start).range(0..=999_999)); });
        ui.horizontal(|ui| {
            for (what, code) in pieces() { if ui.button(what).clicked() { self.forms.rename.pattern.push_str(code) } }
            ui.menu_button(t("Add more"), |ui| for (what, code) in more_pieces() { if ui.button(what).on_hover_text(code).clicked() { self.forms.rename.pattern.push_str(code) } });
            if ui.button(t("Save as default")).clicked() { self.save_pattern() }
        });
        ui.weak(t("{name} is the current name, {n} counts up, {n:3} counts 001, 002…"));
        ui.separator();
        match self.shown_plan() {
            Err(e) => { ui.colored_label(color::REJECTED, e); }
            Ok(s) if s.is_empty() => { ui.weak(t("Select some files first.")); }
            Ok(s) => {
                first_few(ui, s.iter().map(|x| tr!("{from}  to  {to}", from = file_name(&x.from), to = file_name(&x.to)).into()));
                ui.add_space(6.0);
                if ui.button(tn("Rename {n} file", "Rename {n} files", s.len())).clicked() { acts.push(Act::Rename) }
            }
        }
    }
}

#[cfg(test)]
pub mod tests { thread_local! { /** How many previews were made. */ pub static PLANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; } }
