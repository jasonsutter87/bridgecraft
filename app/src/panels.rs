//! The window's layout, and the panels on either side of the files.
use crate::act::Act;
use crate::app::{Bridge, View};
use crate::commands::Command;
use crate::draw::Icon;
use crate::lang::t;
use crate::tr;
use crate::text::{computer_name, file_name, keys_text, trash_name, type_words};
use crate::theme::color;
use crate::tree::Count;
use crate::widgets::{block, bordered, tab, tabs, tinted_row, typed, wide_row};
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
        self.look.drag_to = None;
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
            tabs(ui, &[t("Favorites"), t("Folders")], &mut b.look.left_top);
            // It names folders that an assistant may not have been given.
            if b.look.left_top == 1 && b.remote.is_posing() { ui.weak(t("Left out of screenshots for assistants")); }
            else if b.look.left_top == 1 { b.tree_panel(ui, acts) }
            else {
                egui::ScrollArea::both().id_salt("places").auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    b.favorites(ui, acts)
                });
            }
        });
        self.count_photos();
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            tabs(ui, &[t("Collections"), t("Filter")], &mut self.look.left_bottom);
            let filter = self.look.left_bottom == 1;
            if filter { Panel::bottom("filter_bar").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| self.filter_bar(ui)); }
            let frame = if filter { bordered() } else { Frame::NONE };
            frame.show(ui, |ui| rolling(("filter", filter)).show(ui, |ui| if filter { self.filters(ui) } else { self.collections(ui, acts) }));
        });
    }

    fn right_column(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        /// With room to spare, only the properties scroll, inside their own box.
        const ROOMY: f32 = 260.0;
        // The filmstrip has it larger.
        if self.look.view != View::Filmstrip { self.upper_block(ui, "right_top", 0.55, |b, ui| b.preview(ui, acts)) }
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            tabs(ui, &[t("Metadata"), t("Keywords")], &mut self.look.right_bottom);
            let metadata = self.look.right_bottom == 0;
            if metadata && ui.available_height() > ROOMY { return self.metadata(ui, acts, true) }
            rolling(("info", metadata)).show(ui, |ui| if metadata { self.metadata(ui, acts, false) } else { self.keywords(ui, acts) });
        });
    }

    fn middle_column(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        Panel::bottom("status").frame(block(Margin::symmetric(8, 3))).show_separator_line(false).exact_size(36.0).show(ui, |ui| self.status(ui, acts));
        egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
            self.header(ui, acts);
            self.cut_off_line(ui, acts);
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
        let name = self.name_of(&self.history.place);
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (name, c) in [(t("Review"), Command::Review), (t("Rename…"), Command::Rename)] {
                let tip = c.shortcut().map_or(String::new(), |k| format!("{}. {}", c.name().trim_end_matches('…'), keys_text(ui.ctx(), k)));
                if ui.add_enabled(c.enabled(self), Button::new(name)).on_hover_text(tip).clicked() { acts.push(c.act(self)) }
            }
            ui.add_enabled_ui(self.files.has_files(), |ui| ui.menu_button(t("Open in"), |ui| self.open_menu(ui, acts)));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| tab(ui, &name, true));
        }));
    }

    fn favorites(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.computer_row(ui, acts);
        self.catalog_row(ui, acts);
        for (icon, p) in self.sidebar.standard.clone() { self.place_row(ui, icon, &p, false, "", acts) }
        if !self.library.favorites.is_empty() { ui.separator(); }
        for p in self.library.favorites.clone() { self.place_row(ui, Icon::Folder, &p, false, "", acts) }
        if let Place::Folder(p) = &self.history.place {
            if !self.sidebar.standard.iter().any(|s| s.1 == *p) && !self.library.favorites.contains(p) {
                ui.add_space(6.0);
                if ui.button(t("Add this folder")).clicked() { acts.push(Act::Favorite(p.clone())) }
            }
        }
    }

    pub fn computer_row(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if wide_row(ui, (Icon::Computer, None), computer_name(), "", self.at_computer()).clicked() { acts.push(Act::Go(Place::Computer)) }
    }

    /// All files of the catalog, for those who have one.
    pub fn catalog_row(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.catalog.is_empty() { return }
        if wide_row(ui, (Icon::Collection, None), t("Catalog"), &self.catalog.files().to_string(), self.at_catalog()).clicked() { acts.push(Act::Go(Place::Catalog)) }
    }

    /// A folder with its icon. The whole row is the button. Only the tree offers to delete one:
    /// among the favorites it could be taken for taking it off the list. Without a `note`, the row has the number of its photos.
    pub fn place_row(&mut self, ui: &mut Ui, icon: Icon, p: &Path, in_tree: bool, note: &str, acts: &mut Vec<Act>) {
        let here = self.history.place == Place::Folder(p.to_path_buf());
        let r = if let Some(d) = self.sidebar.drives.get(p) {
            // The system isn't asked for an icon, because it might have to wait for the drive.
            let (note, tint) = if d.is_away() { (type_words(d.says()), color::MUTED) } else { (String::new(), color::TEXT) };
            tinted_row(ui, (Icon::Drive, None), &self.name_of(&Place::Folder(p.into())), &note, here, tint)
        } else {
            let system = self.thumbs.icon(p, Kind::Folder);
            let seen = ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, egui::vec2(10.0, 25.0)));
            let (count, tint) = match self.count_of(p, seen) {
                Some(Count::Gone) => (type_words("Not ready"), color::MUTED),
                Some(Count::Photos(n)) if n > 0 && !self.remote.is_posing() => (n.to_string(), color::TEXT),
                _ => (String::new(), color::TEXT),
            };
            tinted_row(ui, (icon, system), &file_name(p), if note.is_empty() { &count } else { note }, here, tint)
        };
        if self.sidebar.drives.get(p).is_none_or(|d| !d.is_away()) { self.drop_here(ui, &r, p) }
        let r = r.on_hover_ui(|ui| self.about_folder(ui, p));
        if r.clicked() { acts.push(Act::Go(Place::Folder(p.to_path_buf()))) }
        let kept = self.library.favorites.iter().any(|f| f == p);
        let can_go = in_tree && self.can_bin_folder(p);
        // The row has the keyboard after Tab, and then the usual key is about this folder.
        if can_go && r.has_focus() && Command::Bin.shortcut().is_some_and(|k| ui.input_mut(|i| i.consume_shortcut(&k))) { acts.push(Act::AskBinFolder(p.to_path_buf())) }
        let can_keep = kept || !self.sidebar.standard.iter().any(|s| s.1 == p);
        if !can_keep && !in_tree { return }
        r.context_menu(|ui| {
            if can_keep && ui.button(if kept { t("Remove from Favorites") } else { t("Add to Favorites") }).clicked() { acts.push(Act::Favorite(p.to_path_buf())); ui.close() }
            if in_tree && note.is_empty() && ui.button(t("Open with all folders inside")).clicked() { self.unfold(p); ui.close() }
            if in_tree && !crate::WEB && !self.catalog.has(p) && ui.button(t("Add to the catalog")).clicked() { acts.push(Act::Catalog(crate::catalog::Do::Add(p.to_path_buf()))); ui.close() }
            if can_go {
                ui.separator();
                if ui.button(tr!("Move folder to {trash}…", trash = trash_name())).clicked() { acts.push(Act::AskBinFolder(p.to_path_buf())); ui.close() }
            }
        });
    }

    fn collections(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (n, files) in &self.library.collections {
            let here = self.history.place == Place::Collection(n.clone());
            // Its menu belongs to its name, not to its place in the list, which can change.
            let r = ui.scope_builder(egui::UiBuilder::new().scope_id(ui.scope_id().with(n)), |ui| wide_row(ui, (Icon::Collection, None), n, &files.len().to_string(), here)).inner.on_hover_text(n);
            if r.clicked() { acts.push(Act::Go(Place::Collection(n.clone()))) }
            r.context_menu(|ui| {
                // It can't be undone, so it takes a second click.
                ui.menu_button(t("Delete collection"), |ui| {
                    if ui.button(t("Delete it, and leave the files")).clicked() { acts.push(Act::DeleteCollection(n.clone())); ui.close() }
                });
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 70.0).max(60.0);
            if typed(ui, &mut self.forms.new_collection, t("New collection"), t("Create"), wide).1 {
                acts.push(Act::NewCollection(std::mem::take(&mut self.forms.new_collection)));
            }
        });
        ui.weak(t("Starts with the files you have selected."));
    }
}
