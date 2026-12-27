//! Folders and files dragged in from the Finder, File Explorer or another app.
//! A folder opens. Files open the folder they are in, and are selected there.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::t;
use crate::theme::color;
use bridgecraft_core::{background, disk, library::Place};
use eframe::egui::{self, Align2, FontId, Id, LayerId, Order, Stroke, StrokeKind};
use std::path::PathBuf;
use std::time::Duration;

impl Bridge {
    /// Takes in what was dropped, and shows that it can be while it is held over the window.
    /// Not behind an open dialog: it is about the files that are selected now.
    pub fn drops(&self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        // A page isn't told where a file is.
        if crate::WEB || self.forms.dialog != Dialog::None { return }
        let (held, dropped) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        if held { invite(ctx) }
        if dropped.is_empty() { return }
        // The keyboard would still be with the app they came from.
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        acts.push(Act::Dropped(dropped));
    }

    /// Of several folders, the first opens.
    pub fn take_dropped(&mut self, all: Vec<PathBuf>) {
        /// They could be on a drive that no longer answers.
        const PATIENCE: Duration = Duration::from_secs(1);
        let answer = crate::opening::away(&self.ctx, move || {
            if let Some(folder) = all.iter().find(|p| disk::is_dir(p)) { return Some((folder.clone(), vec![])) }
            let files: Vec<_> = all.into_iter().filter(|p| disk::is_file(p)).collect();
            Some((files.first()?.parent()?.to_path_buf(), files))
        });
        let Ok(Some((folder, files))) = background::wait(&answer, PATIENCE) else { return self.message = t("What you dropped can't be opened now").into() };
        self.act(Act::Go(Place::Folder(folder)));
        self.review = false;
        self.open.to_pick = files;
        if self.open.opening.is_none() { self.pick_dropped() }
    }

    /// Selects the files that were dropped, once their folder is listed.
    pub fn pick_dropped(&mut self) {
        let wanted: std::collections::HashSet<PathBuf> = std::mem::take(&mut self.open.to_pick).into_iter().collect();
        if wanted.is_empty() { return }
        let all: Vec<usize> = (0..self.files.shown.len()).filter(|&i| self.files.at(i).is_some_and(|e| wanted.contains(&e.path))).collect();
        let Some(&first) = all.first() else {
            if self.open.trouble.is_none() { self.message = t("What you dropped is in this folder, but isn't shown now").into() }
            return
        };
        self.act(Act::PickAll(all, first));
        self.look.reveal = true;
    }
}

fn invite(ctx: &egui::Context) {
    let (over, all) = (ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("drop here"))), ctx.content_rect());
    over.rect_filled(all, 0.0, color::BG.gamma_multiply(0.8));
    over.rect_stroke(all.shrink(8.0), 8.0, Stroke::new(3.0, color::GOLD), StrokeKind::Inside);
    over.text(all.center(), Align2::CENTER_CENTER, t("Drop to open"), FontId::proportional(26.0), color::TEXT);
}
