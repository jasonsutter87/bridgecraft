//! "Open in" > Add an app: the apps of this computer by name, or any other by its path.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::dialogs::cancel;
use crate::draw::Icon;
use crate::lang::t;
use crate::opening::away;
use crate::theme::color;
use crate::widgets::wide_row;
use bridgecraft_core::background;
use bridgecraft_core::handoff::{self, App};
use eframe::egui::{self, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

#[derive(Default)]
pub struct Adding { answer: Option<Receiver<Vec<App>>>, pub found: Vec<App>, pub find: String }
impl Adding { pub fn is_busy(&self) -> bool { self.answer.is_some() } }

/// By its file, for one that isn't there now.
pub fn named(p: &Path) -> App { App { name: p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), path: p.into() } }

impl Bridge {
    pub fn ask_app(&mut self) {
        self.forms.dialog = Dialog::AddApp;
        self.adding = Adding { answer: Some(away(&self.ctx, handoff::all_apps)), ..Default::default() };
        self.take_apps(self.patience.files);
    }

    pub fn take_apps(&mut self, wait: Duration) {
        let Some(answer) = &self.adding.answer else { return };
        let found = background::wait(answer, wait);
        if matches!(found, Err(RecvTimeoutError::Timeout)) { return }
        self.adding.answer = None;
        self.adding.found = found.unwrap_or_default();
    }

    pub fn app_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const TALL: f32 = 260.0;
        ui.label(t("Pick an app. Then \"Open in\" can give it the files you select."));
        let line = ui.add(egui::TextEdit::singleline(&mut self.adding.find).hint_text(t("Name, or where the program is")).desired_width(f32::INFINITY));
        if ui.memory(|m| m.focused().is_none()) { line.request_focus() }
        let find = self.adding.find.trim().to_lowercase();
        let has = |a: &App| self.apps.iter().any(|x| x.path == a.path) || self.library.droplets.contains(&a.path);
        let mut fits: Vec<App> = self.adding.found.iter().filter(|a| a.name.to_lowercase().contains(&find) && !has(a)).cloned().collect();
        // One that isn't in the list.
        let typed = PathBuf::from(self.adding.find.trim());
        if typed.is_absolute() { fits.extend(handoff::droplet(&typed).filter(|a| !has(a))) }
        ScrollArea::vertical().max_height(TALL).auto_shrink([false, true]).show(ui, |ui| for a in &fits {
            if wide_row(ui, (Icon::Picture, None), &a.name, "", false).on_hover_text(a.path.display().to_string()).clicked() { acts.push(Act::SwitchApp(a.path.clone())) }
        });
        if self.adding.is_busy() { ui.horizontal(|ui| { ui.spinner(); ui.label(t("Looking for apps…")); }); }
        else if fits.is_empty() { ui.colored_label(color::MUTED, t("No app like that. You can also type where the program is.")); }
        ui.weak(t("BridgeCraft only starts it when you choose it, and an AI assistant can't add or start it."));
        ui.add_space(4.0);
        cancel(ui, acts);
    }
}
