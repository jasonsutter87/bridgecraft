//! One picture at a time, as large as the window.
use crate::act::Act;
use crate::app::Bridge;
use crate::lang::t;
use crate::text::{facet_text, label_name};
use crate::theme::{color, label_color};
use crate::thumbs::PREVIEW;
use crate::widgets::middle;
use bridgecraft_core::filter::Facet;
use bridgecraft_core::pictures::can_show;
use eframe::egui::{self, Ui};

impl Bridge {
    pub fn review_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        egui::Panel::bottom("review").show(ui, |ui| ui.horizontal(|ui| {
            if let Some(e) = self.files.current().cloned() {
                let tags = self.files.tags_of(&e.path);
                ui.label(middle(ui, &e.name, 14.0, 340.0)).on_hover_text(&e.name);
                ui.colored_label(color::GOLD, facet_text(Facet::Rating, &tags.rating.to_string()));
                if let Some(c) = label_color(&tags.label) { ui.colored_label(c, label_name(&tags.label)); }
            }
            if !self.closeup.says.is_empty() { ui.label(&self.closeup.says); }
            ui.weak(&self.message);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(t("Close")).clicked() { acts.push(Act::Review(false)) }
                ui.weak(t("Click zooms   Arrow keys move   1–5 stars   0 clears   6–9 labels"));
            });
        }));
        egui::CentralPanel::default().show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            if let Some(e) = self.files.current().cloned() { self.reviewed(ui, &e, area) }
            // Load the neighbours early so flipping feels instant.
            for at in [self.files.cursor.wrapping_sub(1), self.files.cursor + 1] {
                if let Some(e) = self.files.shown.get(at).map(|&i| self.files.entries[i].clone()) { if can_show(e.kind) && !e.online_only { self.thumbs.get(&e.path, PREVIEW); } }
            }
        });
    }
}
