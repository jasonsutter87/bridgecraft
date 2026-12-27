//! Tools > Shared color settings: the same Adobe color settings on every computer, from a folder that
//! all of them can open. Files are only copied after a click, and what they replace can be put back.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{t, tn};
use crate::opening::away;
use crate::text::file_name;
use crate::theme::color;
use crate::tr;
use crate::widgets::first_few;
use bridgecraft_core::background;
use bridgecraft_core::library::Place;
use bridgecraft_core::shared_colors::{self as core, Back, Brought, Item, Places, State};
use eframe::egui::{RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

type Compared = Result<Vec<Item>, String>;
enum Answer { Compared(Compared), Brought(Brought, Compared), /** What couldn't be put back. */ Back(Back, Compared) }

#[derive(Default)]
pub struct Colors {
    /// Where Adobe's apps look. `None` where there are none, as on Linux.
    pub places: Option<Places>,
    work: Option<Receiver<Answer>>,
    /// Whether that work changes files. Only looking can take very long, if a network doesn't answer.
    changes: bool,
    compared: Option<Compared>,
    brought: Option<Brought>,
    back: Option<Back>,
    /// Whether the last time can be undone.
    can_undo: bool,
}
impl Colors {
    pub fn new(home: &Path) -> Colors { Colors { places: Places::of(home), ..Default::default() } }
    pub fn is_busy(&self) -> bool { self.work.is_some() }
    pub fn is_changing(&self) -> bool { self.is_busy() && self.changes }
    fn news(&self) -> Vec<String> { self.with(&[State::Missing, State::Different]) }
    fn with(&self, states: &[State]) -> Vec<String> {
        self.compared.iter().flatten().flatten().filter(|i| states.contains(&i.state)).map(|i| i.name.clone()).collect()
    }
}

impl Bridge {
    /// Holds what was replaced, and what it takes to undo that.
    fn kept_colors(&self) -> PathBuf { self.config.join("colors before") }

    pub fn ask_colors(&mut self) {
        self.forms.dialog = Dialog::Colors;
        // Something is being copied, and its answer is still to come.
        if self.colors.is_busy() { return }
        self.colors = Colors { places: self.colors.places.take(), can_undo: core::can_undo(&self.kept_colors()), ..Default::default() };
        self.compare_colors();
    }

    /// Looks whether this computer has what the shared folder has. Changes nothing.
    pub fn compare_colors(&mut self) {
        self.color_work(false, |shared, here, _| Answer::Compared(compare(&shared, &here)));
    }

    /// The open folder is the shared one from now on, or none is.
    pub fn use_color_folder(&mut self, on: bool) {
        let folder = match &self.history.place { Place::Folder(p) if on => Some(p.clone()), _ => None };
        self.change_library(move |l| l.color_folder = folder.clone());
        self.ask_colors();
    }

    pub fn bring_colors(&mut self) {
        let names = self.colors.news();
        if names.is_empty() { return }
        self.color_work(true, move |shared, here, keep| { let b = core::bring(&shared, &here, &names, &keep); Answer::Brought(b, compare(&shared, &here)) });
    }

    pub fn put_colors_back(&mut self) {
        self.color_work(true, |shared, here, keep| { let b = core::take_back(&here, &keep); Answer::Back(b, compare(&shared, &here)) });
    }

    /// The folder is often on a network, which can take long to answer.
    fn color_work(&mut self, changes: bool, work: impl FnOnce(PathBuf, Places, PathBuf) -> Answer + Send + 'static) {
        if self.colors.is_busy() { return }
        let (Some(shared), Some(here)) = (self.library.color_folder.clone(), self.colors.places.clone()) else { return };
        let keep = self.kept_colors();
        self.colors.changes = changes;
        self.colors.work = Some(away(&self.ctx, move || work(shared, here, keep)));
        self.take_colors(self.patience.files);
    }

    pub fn take_colors(&mut self, wait: Duration) {
        let Some(work) = &self.colors.work else { return };
        let answer = background::wait(work, wait);
        if matches!(answer, Err(RecvTimeoutError::Timeout)) { return }
        self.colors.work = None;
        let compared = match answer {
            Ok(Answer::Compared(c)) => c,
            Ok(Answer::Brought(b, c)) => { (self.colors.brought, self.colors.back) = (Some(b), None); c }
            Ok(Answer::Back(b, c)) => { (self.colors.brought, self.colors.back) = (None, Some(b)); c }
            Err(_) => Err(t("BridgeCraft couldn't finish that").into()),
        };
        self.colors.can_undo = core::can_undo(&self.kept_colors());
        self.colors.compared = Some(compared);
        // As when the app starts: a word about it, and nothing in the way.
        if self.forms.dialog != Dialog::Colors && self.message.is_empty() && !self.colors.news().is_empty() {
            self.message = t("The shared color settings are different from this computer's. See Tools > Shared color settings").into();
        }
    }

    pub fn colors_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        match &self.library.color_folder {
            None => self.choose_colors(ui, acts),
            Some(shared) => {
                ui.label(tr!("Shared folder: “{folder}”", folder = file_name(shared))).on_hover_text(shared.display().to_string());
                if self.colors.is_busy() { ui.horizontal(|ui| { ui.spinner(); ui.label(t("Comparing…")); }); } else { self.colors_found(ui, acts) }
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let idle = !self.colors.is_busy();
            if idle && self.library.color_folder.is_some() && ui.button(t("Use another folder")).clicked() { acts.push(Act::ColorFolder(false)) }
            if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    fn choose_colors(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(t("For computers that should all use the same Adobe color settings. Put the settings files (.csf) and profiles (.icc) in a folder that all of them can open. Then open that folder in BridgeCraft and choose it here."));
        ui.add_space(4.0);
        match &self.history.place {
            Place::Folder(p) if self.can_add_folder() => if ui.button(tr!("Use “{folder}”", folder = file_name(p))).clicked() { acts.push(Act::ColorFolder(true)) },
            _ => { ui.colored_label(color::MUTED, t("Open that folder first.")); }
        }
    }

    fn colors_found(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let c = &self.colors;
        match &c.compared {
            Some(Err(why)) => { ui.colored_label(color::REJECTED, tr!("That folder can't be read: {why}", why)); }
            Some(Ok(all)) if all.is_empty() => { ui.colored_label(color::MUTED, t("There are no color settings or profiles in it.")); }
            _ => {}
        }
        for (state, title, shade) in [
            (State::Missing, t("Not on this computer yet:"), color::TEXT), (State::Different, t("Different on this computer:"), color::GOLD),
            (State::Unusable, t("Can't be used:"), color::REJECTED), (State::Same, t("The same on this computer:"), color::MUTED),
        ] {
            let names = c.with(&[state]);
            if !names.is_empty() { ui.colored_label(shade, title); first_few(ui, names.iter().map(RichText::new)); }
        }
        if let Some(b) = &c.brought {
            if b.count > 0 {
                ui.label(tn("Copied {n} file.", "Copied {n} files.", b.count));
                ui.label(t("An Adobe app uses settings only after you choose them in it once, under Edit > Color Settings."));
            }
            not_copied(ui, &b.failed);
        }
        if let Some(b) = &c.back {
            if *b == Back::default() { ui.label(t("Everything is as it was before.")); }
            if !b.left.is_empty() { ui.colored_label(color::REJECTED, t("Left alone, because they changed since then or the old ones are gone:")); first_few(ui, b.left.iter().map(RichText::new)); }
            not_copied(ui, &b.failed);
        }
        let n = c.news().len();
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if n > 0 && ui.button(tn("Copy {n} file to this computer", "Copy {n} files to this computer", n)).clicked() { acts.push(Act::BringColors) }
            if c.can_undo && ui.button(t("Put the old ones back")).clicked() { acts.push(Act::PutColorsBack) }
        });
        ui.weak(t("Nothing is copied until you click. What is replaced is kept, so you can put it back."));
    }
}

/// Which ones, and why.
fn not_copied(ui: &mut Ui, failed: &[(String, String)]) {
    if failed.is_empty() { return }
    ui.colored_label(color::REJECTED, t("Couldn't copy:"));
    first_few(ui, failed.iter().map(|(n, why)| RichText::new(format!("{n}: {why}"))));
}

fn compare(shared: &Path, here: &Places) -> Compared { core::compare(shared, here).map_err(|e| e.to_string()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_looking_holds_nothing_up() {
        let (_answer, work) = std::sync::mpsc::channel();
        let mut c = Colors { work: Some(work), ..Default::default() };
        assert!(c.is_busy() && !c.is_changing());
        c.changes = true;
        assert!(c.is_changing());
        c.work = None;
        assert!(!c.is_changing());
    }
}
