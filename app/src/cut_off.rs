//! When a rename was cut off, say because the computer lost power, some files are left with
//! a new name, or hidden halfway. Whoever opens that folder next can put the old names back.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::text::{count, short};
use crate::widgets::first_few;
use bridgecraft_core::fsutil::is_temporary;
use bridgecraft_core::library::Place;
use bridgecraft_core::rename::{self, CutOff};
use eframe::egui::Ui;

impl Bridge {
    /// The one in the open folder, if there is one.
    pub fn cut_off_here(&self) -> Option<&CutOff> { self.cut_off.as_ref().filter(|c| matches!(&self.history.place, Place::Folder(p) if *p == c.dir)) }

    /// A line above the files, for as long as it matters.
    pub fn cut_off_line(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.cut_off_here().is_none() { return }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("A rename in this folder was cut off before it was done.");
            if ui.button("Put the old names back…").clicked() { acts.push(Act::Ask(Dialog::PutBack)) }
        });
    }

    pub fn put_back_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(c) = self.cut_off_here() else { return acts.push(Act::Ask(Dialog::None)) };
        ui.label(if c.names.is_empty() { "Only tag files were renamed so far. Put their old names back?".into() } else { format!("Give {} the old name back?", count(c.names.len(), "file")) });
        first_few(ui, c.names.iter().map(|(now, was)| if is_temporary(now) { format!("{}  (hidden now)", short(was)) } else { format!("{}  to  {}", short(now), short(was)) }.into()));
        ui.weak("Tags stay with their files, and nothing is replaced. Then you can rename again.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Put back").clicked() { acts.push(Act::PutBack) }
            if ui.button("Later").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    pub fn put_names_back(&mut self) {
        self.forms.dialog = Dialog::None;
        let (Some(c), false) = (self.cut_off_here().cloned(), self.still_saving()) else { return };
        let left = rename::put_back(&c.dir).text();
        self.message = if left.is_empty() { "The old names are back".into() } else { left };
        self.load();
    }
}
