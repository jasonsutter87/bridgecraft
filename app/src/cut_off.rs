//! When a rename was cut off, say because the computer lost power, some files are left with
//! a new name, or hidden halfway. Opening that folder again offers to put the old names back.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::opening::away;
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
pub fn title(c: Option<&CutOff>) -> &'static str { if c.is_none_or(|c| c.is_known) { t("Put the old names back") } else { t("Show hidden files again") } }

fn change_text((now, then): &(String, Option<String>)) -> String {
    match then {
        None => tr!("{name}  (a copy of tags, goes away)", name = shown(now)),
        Some(then) if is_temporary(now) => tr!("{name}  (hidden now)", name = shown(then)),
        Some(then) => tr!("{from}  to  {to}", from = shown(now), to = shown(then)),
    }
}

impl Bridge {
    /// The one in the open folder, if there is one.
    pub fn cut_off_here(&self) -> Option<&CutOff> { self.taking_back.cut_off.as_ref().filter(|c| matches!(&self.history.place, Place::Folder(p) if *p == c.dir)) }

    /// A line above the files, for as long as it matters.
    pub fn cut_off_line(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(c) = self.cut_off_here() else { return };
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(if c.is_known { t("A rename in this folder was cut off before it was done.") } else { t("Some files here are hidden, since a rename was cut off.") });
            if ui.button(format!("{}…", title(Some(c)))).clicked() { acts.push(Act::Ask(Dialog::PutBack)) }
        });
    }

    /// Lists every change, those to tag files too.
    pub fn put_back_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const TALLEST: f32 = 220.0;
        let Some(c) = self.cut_off_here() else { return acts.push(Act::Ask(Dialog::None)) };
        let is_empty = c.changes.is_empty();
        ui.label(if is_empty { t("No name can be put back.").into() } else { tn("This changes {n} file, tag files included:", "This changes {n} files, tag files included:", c.changes.len()) });
        let row = ui.text_style_height(&TextStyle::Body);
        ScrollArea::vertical().max_height(TALLEST).auto_shrink([false, true]).show_rows(ui, row, c.changes.len(), |ui, range| {
            for change in &c.changes[range] { ui.add(Label::new(change_text(change)).truncate()); }
        });
        if c.left > 0 { ui.label(tn("{n} file keeps the name now in place, because of a change since, or because BridgeCraft can't tell which is which.", "{n} files keep the name now in place, because of a change since, or because BridgeCraft can't tell which is which.", c.left)); }
        if !c.parted.is_empty() {
            const MOST: usize = 3;
            let more = c.parted.len().saturating_sub(MOST);
            let names = c.parted.iter().take(MOST).map(|n| shown(n)).collect::<Vec<_>>().join(", ");
            ui.label(if more == 0 { tr!("Not beside their tags: {names}. The tag files stay under another name, unless they were deleted.", names) }
                else { fill(&tn("Not beside their tags: {names} and {n} more. The tag files stay under another name, unless they were deleted.", "Not beside their tags: {names} and {n} more. The tag files stay under another name, unless they were deleted.", more), &[("names", &names)]) });
        }
        ui.weak(if c.is_known && c.left == 0 && c.parted.is_empty() { t("Tags stay with their files, and nothing is replaced.") } else { t("Nothing is replaced.") });
        if c.can_keep { ui.weak(t("If you keep these names, the old ones are forgotten.")); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if !is_empty && ui.button(if c.is_known { t("Put back") } else { t("Show again") }).clicked() { acts.push(Act::PutBack) }
            if c.can_keep && ui.button(t("Keep these names")).clicked() { acts.push(Act::KeepNames) }
            if ui.button(t("Later")).clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    pub fn put_names_back(&mut self) {
        let done = match self.cut_off_here() {
            Some(c) if !c.is_known => t("The hidden files are here again").into(),
            Some(c) if c.left > 0 => tn("The old names are back, but not for {n} file", "The old names are back, but not for {n} files", c.left),
            _ => t("The old names are back").to_owned(),
        };
        self.end_cut_off(move |c, home| rename::put_back(c, home).map(|_| done));
    }
    pub fn keep_names(&mut self) {
        let done = t("The names stay as they are").to_owned();
        self.end_cut_off(move |c, home| rename::keep(c, home).map(|_| done));
    }

    fn end_cut_off(&mut self, work: impl FnOnce(&CutOff, &Path) -> Result<String, String> + Send + 'static) {
        self.forms.dialog = Dialog::None;
        let (Some(c), false) = (self.cut_off_here().cloned(), self.still_saving()) else { return };
        self.message = t("Putting the names back…").into();
        let home = self.config.clone();
        self.taking_back.putting_back = Some(away(&self.ctx, move || work(&c, &home)));
        self.take_put_back(self.patience.files);
    }

    /// Takes in how that went, once it is done.
    pub fn take_put_back(&mut self, wait: Duration) {
        let Some(answer) = &self.taking_back.putting_back else { return };
        let done = match background::wait(answer, wait) {
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Err(t("Couldn't put the names back").into()),
            Ok(done) => done,
        };
        self.taking_back.putting_back = None;
        self.load();
        self.message = done.unwrap_or_else(|e| e);
    }
}
