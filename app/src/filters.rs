//! The Filter tab, and the filter rows that the filter button shows too.
use crate::app::Bridge;
use crate::draw::{self, Icon};
use crate::lang::{t, tn};
use crate::text::facet_text;
use crate::theme::{color, label_color};
use crate::widgets::outlined;
use bridgecraft_core::filter::Facet;
use eframe::egui::{self, vec2, Align, FontId, Layout, RichText, Sense, Ui};

/// A photo can carry any number of keywords, and each row takes time to draw.
pub const MOST_ROWS: usize = 300;

impl Bridge {
    pub fn filters(&mut self, ui: &mut Ui) {
        const INDENT: f32 = 20.0;
        self.folder_filter(ui);
        for (i, f) in Facet::ALL.into_iter().enumerate() {
            let title = match f {
                Facet::Label => t("Labels"), Facet::Rating => t("Ratings"), Facet::Type => t("File type"), Facet::Keyword => t("Keywords"), Facet::Copyright => t("Copyright"),
                Facet::Created => t("Date created"), Facet::Modified => t("Date modified"), Facet::Orientation => t("Orientation"), Facet::Aspect => t("Aspect ratio"), Facet::Mode => t("Color mode"),
            };
            if i > 0 { ui.separator(); }
            let open = matches!(f, Facet::Label | Facet::Rating | Facet::Type);
            egui::CollapsingHeader::new(RichText::new(title).strong()).id_salt(("filter", f as u8)).default_open(open).show_unindented(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(INDENT);
                    ui.vertical(|ui| {
                        if self.files.counts.get(&f).is_none_or(Vec::is_empty) { ui.weak(t("None here")); }
                        self.facet_rows(ui, f);
                    });
                });
            });
        }
    }

    /// For each value: a checkbox, its name, and the count in brackets.
    pub fn facet_rows(&mut self, ui: &mut Ui, f: Facet) {
        const DOT: f32 = 20.0;
        let mut flip = None;
        let all = self.files.counts.get(&f).map_or(&[][..], Vec::as_slice);
        // What is ticked stays in sight, so that it can be unticked.
        let shown = all.iter().enumerate().filter(|(i, (value, _))| *i < MOST_ROWS || self.files.filter.has(f, value)).map(|(_, row)| row);
        for (value, n) in shown {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let mut on = self.files.filter.has(f, value);
                let count = format!("({n})");
                let font = FontId::proportional(13.0);
                let after = ui.painter().layout_no_wrap(count.clone(), font, color::MUTED).size().x + DOT;
                ui.scope(|ui| {
                    ui.set_max_width((ui.available_width() - after).max(40.0));
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    if outlined(ui, |ui| ui.checkbox(&mut on, RichText::new(facet_text(f, value)).size(13.0))).changed() { flip = Some(value.clone()) }
                });
                ui.label(RichText::new(count).size(13.0).weak());
                if let Some(c) = (f == Facet::Label).then(|| label_color(value)).flatten() {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 4.5, c);
                }
            });
        }
        if all.len() > MOST_ROWS { ui.weak(tn("{n} in all. Search to find others.", "{n} in all. Search to find others.", all.len())); }
        if let Some(v) = flip { self.files.filter.toggle(f, &v); self.files.refilter() }
    }

    pub fn clear_filter(&mut self) { self.files.filter.clear(); self.files.only_in.clear(); self.sight.clear(); self.files.refilter() }

    pub fn filter_bar(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled_ui(self.files.is_filtered(), |ui| draw::icon_button(ui, Icon::Clear, false, t("Clear filters"))).inner.clicked() { self.clear_filter() }
            if draw::icon_button(ui, Icon::Pin, self.files.keep_filter, t("Keep filters when changing folder")).clicked() { self.files.keep_filter = !self.files.keep_filter }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let all = outlined(ui, |ui| ui.checkbox(&mut self.files.filter.all_keywords, RichText::new(t("All keywords")).size(13.0)));
                if all.on_hover_text(t("Files must have every checked keyword, not just one")).changed() { self.files.refilter() }
            });
        });
    }
}
