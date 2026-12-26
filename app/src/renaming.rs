//! The batch rename window. It shows what will happen before anything does.
use crate::act::Act;
use crate::app::Bridge;
use crate::text::{count, file_name};
use crate::theme::color;
use crate::widgets::first_few;
use bridgecraft_core::rename::{self, Step};
use eframe::egui::{self, Ui};
use std::path::PathBuf;

type Plan = Result<Vec<Step>, String>;

pub struct RenameBox { pub pattern: String, pub start: usize, preview: Option<Preview> }
impl Default for RenameBox { fn default() -> Self { RenameBox { pattern: "{name}_{n:3}".into(), start: 1, preview: None } } }

/// What the buttons put at the end of the new name.
pub const PIECES: [(&str, &str); 2] = [("Add number", "{n:3}"), ("Add current name", "{name}")];

/// The plan on screen, and what it was made from.
struct Preview { files: Vec<PathBuf>, pattern: String, start: usize, version: u64, plan: Plan }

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

    pub fn rename_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| { ui.label("New name"); ui.text_edit_singleline(&mut self.forms.rename.pattern); });
        ui.horizontal(|ui| { ui.label("Start at"); ui.add(egui::DragValue::new(&mut self.forms.rename.start).range(0..=999_999)); });
        ui.horizontal(|ui| for (what, code) in PIECES { if ui.button(what).clicked() { self.forms.rename.pattern.push_str(code) } });
        ui.weak("{name} is the current name, {n} counts up, {n:3} counts 001, 002…");
        ui.separator();
        match self.shown_plan() {
            Err(e) => { ui.colored_label(color::REJECTED, e); }
            Ok(s) if s.is_empty() => { ui.weak("Select some files first."); }
            Ok(s) => {
                first_few(ui, s.iter().map(|x| format!("{}  to  {}", file_name(&x.from), file_name(&x.to)).into()));
                ui.add_space(6.0);
                if ui.button(format!("Rename {}", count(s.len(), "file"))).clicked() { acts.push(Act::Rename) }
            }
        }
    }
}

#[cfg(test)]
pub mod tests { thread_local! { /** How many previews were made. */ pub static PLANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; } }
