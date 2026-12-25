//! When a rename was cut off, say because the computer lost power, some files are left with
//! a new name, or hidden halfway. Opening that folder again offers to put the old names back.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::opening::away;
use crate::text::count;
use bridgecraft_core::background;
use bridgecraft_core::fsutil::{is_temporary, shown};
use bridgecraft_core::library::Place;
use bridgecraft_core::rename::{self, CutOff};
use eframe::egui::{Label, ScrollArea, TextStyle, Ui};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Names that are on their way back, on a thread of their own.
pub type PuttingBack = Receiver<Result<String, String>>;

/// What the window and the button that opens it are called.
pub fn title(c: Option<&CutOff>) -> &'static str { if c.is_none_or(|c| c.is_known) { "Put the old names back" } else { "Show hidden files again" } }

fn change_text((now, then): &(String, Option<String>)) -> String {
    match then {
        None => format!("{}  (a copy of tags, goes away)", shown(now)),
        Some(then) if is_temporary(now) => format!("{}  (hidden now)", shown(then)),
        Some(then) => format!("{}  to  {}", shown(now), shown(then)),
    }
}

impl Bridge {
    /// The one in the open folder, if there is one.
    pub fn cut_off_here(&self) -> Option<&CutOff> { self.cut_off.as_ref().filter(|c| matches!(&self.history.place, Place::Folder(p) if *p == c.dir)) }

    /// A line above the files, for as long as it matters.
    pub fn cut_off_line(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(c) = self.cut_off_here() else { return };
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(if c.is_known { "A rename in this folder was cut off before it was done." } else { "Some files here are hidden, since a rename was cut off." });
            if ui.button(format!("{}…", title(Some(c)))).clicked() { acts.push(Act::Ask(Dialog::PutBack)) }
        });
    }

    /// Lists every change, those to tag files too.
    pub fn put_back_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const TALLEST: f32 = 220.0;
        let Some(c) = self.cut_off_here() else { return acts.push(Act::Ask(Dialog::None)) };
        let is_empty = c.changes.is_empty();
        ui.label(if is_empty { "No name can be put back.".into() } else { format!("This changes {}, tag files included:", count(c.changes.len(), "file")) });
        let row = ui.text_style_height(&TextStyle::Body);
        ScrollArea::vertical().max_height(TALLEST).auto_shrink([false, true]).show_rows(ui, row, c.changes.len(), |ui, range| {
            for change in &c.changes[range] { ui.add(Label::new(change_text(change)).truncate()); }
        });
        if c.left > 0 { ui.label(format!("{} the name now in place, because of a change since, or because BridgeCraft can't tell which is which.", if c.left == 1 { "1 file keeps".into() } else { format!("{} files keep", c.left) })); }
        if !c.parted.is_empty() {
            const MOST: usize = 3;
            let more = c.parted.len().saturating_sub(MOST);
            let names = c.parted.iter().take(MOST).map(|n| shown(n)).collect::<Vec<_>>().join(", ");
            ui.label(format!("Not beside their tags: {names}{}. The tag files stay under another name, unless they were deleted.", if more > 0 { format!(" and {more} more") } else { String::new() }));
        }
        ui.weak(if c.is_known && c.left == 0 && c.parted.is_empty() { "Tags stay with their files, and nothing is replaced." } else { "Nothing is replaced." });
        if c.can_keep { ui.weak("If you keep these names, the old ones are forgotten."); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !is_empty && ui.button(if c.is_known { "Put back" } else { "Show again" }).clicked() { acts.push(Act::PutBack) }
            if c.can_keep && ui.button("Keep these names").clicked() { acts.push(Act::KeepNames) }
            if ui.button("Later").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    pub fn put_names_back(&mut self) {
        let done = match self.cut_off_here() {
            Some(c) if !c.is_known => "The hidden files are here again".into(),
            Some(c) if c.left > 0 => format!("The old names are back, but not for {}", count(c.left, "file")),
            _ => "The old names are back".to_owned(),
        };
        self.end_cut_off(move |c, home| rename::put_back(c, home).map(|_| done));
    }
    pub fn keep_names(&mut self) { self.end_cut_off(|c, home| rename::keep(c, home).map(|_| "The names stay as they are".into())) }

    fn end_cut_off(&mut self, work: impl FnOnce(&CutOff, &Path) -> Result<String, String> + Send + 'static) {
        self.forms.dialog = Dialog::None;
        let (Some(c), false) = (self.cut_off_here().cloned(), self.still_saving()) else { return };
        self.message = "Putting the names back…".into();
        let home = self.config.clone();
        self.putting_back = Some(away(&self.ctx, move || work(&c, &home)));
        self.take_put_back(self.patience.files);
    }

    /// Takes in how that went, once it is done.
    pub fn take_put_back(&mut self, wait: Duration) {
        let Some(answer) = &self.putting_back else { return };
        let done = match background::wait(answer, wait) {
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Err("Couldn't put the names back".into()),
            Ok(done) => done,
        };
        self.putting_back = None;
        self.load();
        self.message = done.unwrap_or_else(|e| e);
    }
}
