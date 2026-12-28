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
use bridgecraft_core::rename::{self, CutOff, Step};
use eframe::egui::{self, Ui};
use std::collections::HashSet;
use std::path::PathBuf;

type Plan = Result<Vec<Step>, String>;

pub struct RenameBox { pub pattern: String, pub start: usize, preview: Option<Preview> }
impl Default for RenameBox { fn default() -> Self { RenameBox { pattern: "{name}_{n:3}".into(), start: 1, preview: None } } }

/// What the buttons put at the end of the new name.
pub fn pieces() -> [(&'static str, &'static str); 2] { [(t("Add number"), "{n:3}"), (t("Add current name"), "{name}")] }

/// The plan on screen, and what it was made from.
struct Preview { files: Vec<PathBuf>, pattern: String, start: usize, version: u64, plan: Plan }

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
    pub fn rename_plan(&self) -> Plan { rename::plan(&self.files.selected_files(), &self.forms.rename.pattern, self.forms.rename.start) }

    /// The plan to show. Making one reads the folder, so it stays until something it depends on changes.
    fn shown_plan(&mut self) -> &Plan {
        let files = self.files.selected_files();
        let RenameBox { pattern, start, preview } = &self.forms.rename;
        let still_right = preview.as_ref().is_some_and(|p| p.version == self.files.version && p.start == *start && p.pattern == *pattern && p.files == files);
        if !still_right {
            #[cfg(test)]
            tests::PLANS.set(tests::PLANS.get() + 1);
            let made = Preview { plan: self.rename_plan(), files, pattern: pattern.clone(), start: *start, version: self.files.version };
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
        ui.horizontal(|ui| {
            ui.label(t("New name"));
            ui.text_edit_singleline(&mut self.forms.rename.pattern);
            if ui.button(t("Save as default")).clicked() { let _ = std::fs::write(self.config.join("rename-default"), self.forms.rename.pattern.as_bytes()); }
        });
        ui.horizontal(|ui| { ui.label(t("Start at")); ui.add(egui::DragValue::new(&mut self.forms.rename.start).range(0..=999_999)); });
        ui.horizontal(|ui| for (what, code) in pieces() { if ui.button(what).clicked() { self.forms.rename.pattern.push_str(code) } });
        ui.horizontal(|ui| for code in ["{folder}", "{date}", "{camera}", "{lens}", "{iso}", "{rating}", "{title}", "{creator}", "{ext}", "{num}", "{seq:3}"] { if ui.button(code).clicked() { self.forms.rename.pattern.push_str(code) } });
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
