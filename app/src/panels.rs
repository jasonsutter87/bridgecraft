//! The window's layout, and the panels on either side of the files.
use crate::act::Act;
use crate::app::Bridge;
use crate::commands::Command;
use crate::draw::Icon;
use crate::text::{file_name, keys_text};
use crate::widgets::{block, bordered, tab, tabs, typed, wide_row};
use bridgecraft_core::entry::Kind;
use bridgecraft_core::library::Place;
use eframe::egui::{self, Align, Button, Frame, Layout, Margin, Panel, Ui};
use std::path::Path;

const PAD: Margin = Margin::same(8);

/// How narrow and how wide the left and right columns may be made.
fn side_limits(wide: f32, left_open: bool) -> [std::ops::RangeInclusive<f32>; 2] {
    /// The files never get less than this.
    const CENTER: f32 = 390.0;
    const LEFT: f32 = 180.0;
    const RIGHT: f32 = 230.0;
    /// What the left column takes at its narrowest, with its edges.
    const LEFT_IN_ALL: f32 = LEFT + 25.0;
    let left = if left_open { LEFT_IN_ALL } else { 0.0 };
    [LEFT..=(wide - CENTER - RIGHT).clamp(LEFT, 420.0), RIGHT..=(wide - CENTER - left).clamp(RIGHT, 900.0)]
}

/// Scrolls up and down, and fills the space it has.
fn rolling(id: impl egui::AsIdSalt) -> egui::ScrollArea { egui::ScrollArea::vertical().id_salt(id).min_scrolled_height(0.0).auto_shrink(false) }

impl Bridge {
    pub fn panels(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let wide = ui.available_width();
        let bar = |name| Panel::top(name).frame(block(Margin::symmetric(8, 3))).show_separator_line(false);
        let side = |p: Panel| p.frame(Frame::NONE).show_separator_line(false).resizable(true);
        bar("menus").show(ui, |ui| self.menu_bar(ui, acts));
        bar("path").show(ui, |ui| self.path_row(ui, acts));
        let [left, right] = side_limits(wide, self.look.left_open);
        if self.look.left_open {
            side(Panel::left("left")).default_size((wide * 0.1).max(200.0)).size_range(left).show(ui, |ui| self.left_column(ui, acts));
        }
        if self.look.right_open {
            side(Panel::right("right")).default_size(wide * 0.28).size_range(right).show(ui, |ui| self.right_column(ui, acts));
        }
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| self.middle_column(ui, acts));
    }

    fn left_column(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.upper_block(ui, "left_top", 0.52, |b, ui| {
            tabs(ui, &["Favorites", "Folders"], &mut b.look.left_top);
            egui::ScrollArea::both().id_salt(("places", b.look.left_top)).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                if b.look.left_top == 0 { b.favorites(ui, acts) }
                // It names folders that an assistant may not have been given.
                else if b.remote.is_posing() { ui.weak("Left out of pictures for assistants"); }
                else { let h = b.home.clone(); b.folder(ui, &h, acts) }
            });
        });
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            tabs(ui, &["Collections", "Filter"], &mut self.look.left_bottom);
            let filter = self.look.left_bottom == 1;
            if filter { Panel::bottom("filter_bar").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| self.filter_bar(ui)); }
            let frame = if filter { bordered() } else { Frame::NONE };
            frame.show(ui, |ui| rolling(("filter", filter)).show(ui, |ui| if filter { self.filters(ui) } else { self.collections(ui, acts) }));
        });
    }

    fn right_column(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        /// With room to spare, only the properties scroll, inside their own box.
        const ROOMY: f32 = 260.0;
        self.upper_block(ui, "right_top", 0.55, |b, ui| b.preview(ui, acts));
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            tabs(ui, &["Metadata", "Keywords"], &mut self.look.right_bottom);
            let metadata = self.look.right_bottom == 0;
            if metadata && ui.available_height() > ROOMY { return self.metadata(ui, acts, true) }
            rolling(("info", metadata)).show(ui, |ui| if metadata { self.metadata(ui, acts, false) } else { self.keywords(ui, acts) });
        });
    }

    fn middle_column(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        Panel::bottom("status").frame(block(Margin::symmetric(8, 3))).show_separator_line(false).exact_size(36.0).show(ui, |ui| self.status(ui, acts));
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            self.header(ui, acts);
            ui.add_space(6.0);
            self.content(ui, acts);
        });
    }

    /// The upper block of a side column. The edge below it can be dragged.
    fn upper_block(&mut self, ui: &mut Ui, name: &str, share: f32, add: impl FnOnce(&mut Self, &mut Ui)) {
        const LEAST: f32 = 120.0;
        let high = ui.available_height();
        Panel::top(name.to_owned()).frame(block(Margin::same(8))).show_separator_line(false).resizable(true)
            .default_size(high * share).size_range(LEAST..=(high - LEAST).max(LEAST)).show(ui, |ui| add(self, ui));
    }

    /// Names what is shown, with the most used actions beside it.
    fn header(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let name = match &self.history.place { Place::Folder(p) => file_name(p), Place::Collection(n) => n.clone() };
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (name, c) in [("Review", Command::Review), ("Rename…", Command::Rename)] {
                let tip = c.shortcut().map_or(String::new(), |k| format!("{}. {}", c.name().trim_end_matches('…'), keys_text(ui.ctx(), k)));
                if ui.add_enabled(c.enabled(self), Button::new(name)).on_hover_text(tip).clicked() { acts.push(c.act(self)) }
            }
            ui.add_enabled_ui(self.files.has_files(), |ui| ui.menu_button("Open in", |ui| self.open_menu(ui, acts)));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| tab(ui, &name, true));
        }));
    }

    fn favorites(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (icon, p) in self.standard.clone() { self.place_row(ui, icon, &p, acts) }
        if !self.library.favorites.is_empty() { ui.separator(); }
        for p in self.library.favorites.clone() { self.place_row(ui, Icon::Folder, &p, acts) }
        if let Place::Folder(p) = &self.history.place {
            if !self.standard.iter().any(|s| s.1 == *p) && !self.library.favorites.contains(p) {
                ui.add_space(6.0);
                if ui.button("Add this folder").clicked() { acts.push(Act::Favorite(p.clone())) }
            }
        }
    }

    /// A folder with its icon. The whole row is the button.
    fn place_row(&mut self, ui: &mut Ui, icon: Icon, p: &Path, acts: &mut Vec<Act>) {
        let here = self.history.place == Place::Folder(p.to_path_buf());
        let name = file_name(p);
        let system = self.thumbs.icon(p, Kind::Folder);
        let r = wide_row(ui, (icon, system), &name, "", here).on_hover_text(p.display().to_string());
        if r.clicked() { acts.push(Act::Go(Place::Folder(p.to_path_buf()))) }
        let kept = self.library.favorites.iter().any(|f| f == p);
        if !kept && self.standard.iter().any(|s| s.1 == p) { return }
        r.context_menu(|ui| {
            if ui.button(if kept { "Remove from Favorites" } else { "Add to Favorites" }).clicked() { acts.push(Act::Favorite(p.to_path_buf())); ui.close() }
        });
    }

    fn folder(&mut self, ui: &mut Ui, p: &Path, acts: &mut Vec<Act>) {
        let id = ui.make_persistent_id(p);
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, p == self.home);
        let open = state.is_open();
        state.show_header(ui, |ui| self.place_row(ui, Icon::Folder, p, acts)).body(|ui| {
            if !open { return }
            let hidden = self.look.hidden_files;
            let kids = self.tree.entry(p.to_path_buf()).or_insert_with(|| bridgecraft_core::entry::folders(p, hidden).unwrap_or_default()).clone();
            for k in kids { self.folder(ui, &k, acts) }
        });
    }

    fn collections(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (n, files) in &self.library.collections {
            let here = self.history.place == Place::Collection(n.clone());
            let r = wide_row(ui, (Icon::Collection, None), n, &files.len().to_string(), here).on_hover_text(n);
            if r.clicked() { acts.push(Act::Go(Place::Collection(n.clone()))) }
            r.context_menu(|ui| {
                if ui.button("Delete collection").on_hover_text("Your files stay where they are").clicked() { acts.push(Act::DeleteCollection(n.clone())); ui.close() }
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 70.0).max(60.0);
            if typed(ui, &mut self.forms.new_collection, "New collection", "Create", wide).1 {
                acts.push(Act::NewCollection(std::mem::take(&mut self.forms.new_collection)));
            }
        });
        ui.weak("Starts with the files you have selected.");
    }
}
