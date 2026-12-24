//! The menu bar, the path row under it, and the bar below the files.
use crate::act::Act;
use crate::app::{Bridge, Dialog, shortcut, View};
use crate::draw::{icon, Icon, icon_button};
use crate::text::{count, facet_text, file_name, keys_text};
use crate::theme::{color, LABELS};
use crate::thumbs::{SHARP, THUMB};
use bridgecraft_core::meta::Edit;
use bridgecraft_core::entry::{size_text, Kind, SortBy};
use bridgecraft_core::{bin, filter::Facet};
use bridgecraft_core::library::Place;
use eframe::egui::{self, vec2, Align, Button, FontId, KeyboardShortcut, Layout, Popup, PopupCloseBehavior, Sense, Ui};
use std::path::Path;

pub const CELLS: std::ops::RangeInclusive<f32> = 100.0..=480.0;
const SORTS: [(SortBy, &str); 4] = [(SortBy::Name, "Name"), (SortBy::Modified, "Date modified"), (SortBy::Size, "Size"), (SortBy::Type, "Type")];
pub const VIEWS: [(View, Icon, &str); 3] = [(View::Thumbnails, Icon::Grid, "Thumbnails"), (View::Details, Icon::Details, "Details"), (View::List, Icon::List, "List")];

/// A menu row that does `act`, with its shortcut beside it.
fn item(ui: &mut Ui, acts: &mut Vec<Act>, on: bool, name: &str, key: Option<KeyboardShortcut>, act: Act) {
    let mut b = Button::new(name);
    if let Some(k) = key { b = b.shortcut_text(keys_text(ui.ctx(), k)) }
    if ui.add_enabled(on, b).clicked() { acts.push(act); ui.close() }
}

impl Bridge {
    pub fn menu_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let some = !self.files.selected.is_empty();
        let files = self.files.has_files();
        let in_folder = self.can_add_folder();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                item(ui, acts, self.files.current().is_some(), "Open", Some(shortcut::OPEN), Act::Open);
                ui.add_enabled_ui(files, |ui| ui.menu_button("Open in", |ui| self.open_menu(ui, acts)));
                ui.separator();
                item(ui, acts, in_folder, "New folder…", Some(shortcut::NEW_FOLDER), Act::Ask(Dialog::NewFolder));
                item(ui, acts, files, "Rename…", Some(shortcut::RENAME), Act::Ask(Dialog::Rename));
                item(ui, acts, some, &format!("Move to {}…", bin::NAME), Some(shortcut::BIN), Act::Ask(Dialog::Bin));
                ui.separator();
                if ui.button("Quit").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close) }
            });
            ui.menu_button("Edit", |ui| {
                item(ui, acts, !self.undo.is_empty(), "Undo rename", Some(shortcut::UNDO), Act::UndoRename);
                ui.separator();
                item(ui, acts, !self.files.shown.is_empty(), "Select all", Some(shortcut::SELECT_ALL), Act::SelectAll);
                item(ui, acts, some, "Select none", None, Act::SelectNone);
                ui.separator();
                item(ui, acts, true, "Find in this view", Some(shortcut::FIND), Act::Find);
            });
            ui.menu_button("View", |ui| {
                for (v, _, name) in VIEWS {
                    if outlined(ui, |ui| ui.radio(self.look.view == v, name)).clicked() { acts.push(Act::View(v)); ui.close() }
                }
                ui.separator();
                ui.add_enabled_ui(self.look.view == View::Thumbnails, |ui| self.captions_box(ui));
                outlined(ui, |ui| ui.checkbox(&mut self.look.grid_lines, "Grid lines"));
                let mut sharp = self.look.thumb == SHARP;
                if outlined(ui, |ui| ui.checkbox(&mut sharp, "Sharp thumbnails")).changed() { self.look.thumb = if sharp { SHARP } else { THUMB } }
                ui.menu_button("Sort by", |ui| {
                    let (by, down) = self.files.sort;
                    for (s, name) in SORTS { if outlined(ui, |ui| ui.radio(by == s, name)).clicked() { acts.push(Act::Sort(s, down)) } }
                    ui.separator();
                    let mut flip = down;
                    if outlined(ui, |ui| ui.checkbox(&mut flip, "Descending")).changed() { acts.push(Act::Sort(by, flip)) }
                });
                ui.separator();
                item(ui, acts, self.history.can_go(false), "Back", Some(shortcut::BACK), Act::Back);
                item(ui, acts, self.history.can_go(true), "Forward", Some(shortcut::FORWARD), Act::Forward);
                item(ui, acts, in_folder, "Up one folder", Some(shortcut::UP), Act::Up);
                item(ui, acts, true, "Refresh", Some(shortcut::REFRESH), Act::Refresh);
                ui.separator();
                item(ui, acts, self.can_review(), "Review full size", Some(shortcut::REVIEW), Act::Review(true));
            });
            ui.menu_button("Label", |ui| {
                for n in 0..=5i8 {
                    item(ui, acts, files, &facet_text(Facet::Rating, &n.to_string()), Some(shortcut::DIGITS[n as usize]), Act::Tag(Edit::Rating(n)));
                }
                item(ui, acts, files, "Reject", None, Act::Tag(Edit::Rating(-1)));
                ui.separator();
                item(ui, acts, files, "No label", None, Act::Tag(Edit::Label(String::new())));
                for (n, (name, _)) in LABELS.iter().enumerate() {
                    item(ui, acts, files, name, shortcut::DIGITS.get(n + 6).copied(), Act::Tag(Edit::Label((*name).into())));
                }
            });
            ui.menu_button("Tools", |ui| {
                item(ui, acts, files, "Batch rename…", Some(shortcut::RENAME), Act::Ask(Dialog::Rename));
                ui.separator();
                ui.add_enabled_ui(files, |ui| ui.menu_button("Add to collection", |ui| self.collection_menu(ui, acts)));
                item(ui, acts, some && !in_folder, "Remove from collection", None, Act::TakeOut);
                ui.separator();
                outlined(ui, |ui| ui.checkbox(&mut self.files.keep_filter, "Keep filters when changing folder"));
                if ui.add_enabled(!self.files.filter.is_empty(), Button::new("Clear filters")).clicked() { self.clear_filter(); ui.close() }
            });
            ui.menu_button("Window", |ui| {
                outlined(ui, |ui| ui.checkbox(&mut self.look.left_open, "Left panels"));
                outlined(ui, |ui| ui.checkbox(&mut self.look.right_open, "Right panels"));
                ui.separator();
                if ui.button("Minimize").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true)); ui.close() }
            });
            ui.menu_button("Help", |ui| {
                item(ui, acts, true, "Keyboard shortcuts", None, Act::Ask(Dialog::Keys));
                ui.hyperlink_to("BridgeCraft on GitHub", "https://github.com/jasonsutter87/bridgecraft");
                ui.separator();
                ui.weak(concat!("Version ", env!("CARGO_PKG_VERSION")));
            });
        });
    }

    pub fn open_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if ui.button("Default app").clicked() { acts.push(Act::Open); ui.close() }
        for (i, a) in self.apps.iter().enumerate() {
            if ui.button(&a.name).clicked() { acts.push(Act::OpenIn(i)); ui.close() }
        }
        if self.apps.is_empty() { ui.weak("No Craft or Adobe apps found"); }
        else { ui.separator(); ui.weak("Opens every selected file"); }
    }

    pub fn collection_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for n in self.library.collections.keys() {
            if ui.add(Button::new(n).truncate()).clicked() { acts.push(Act::AddTo(n.clone())); ui.close() }
        }
        if self.library.collections.is_empty() { ui.weak("Create one in the Collections tab"); }
    }

    pub fn path_row(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (what, tip, on, act) in [
                (Icon::Back, "Back", self.history.can_go(false), Act::Back), (Icon::Forward, "Forward", self.history.can_go(true), Act::Forward),
                (Icon::Up, "Up one folder", self.can_add_folder(), Act::Up),
                (Icon::Refresh, "Refresh", true, Act::Refresh),
            ] {
                if ui.add_enabled_ui(on, |ui| icon_button(ui, what, false, tip)).inner.clicked() { acts.push(act) }
            }
            // Controls first, from the right; the path gets what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let tip = format!("Move to {}", bin::NAME);
                if ui.add_enabled_ui(!self.files.selected.is_empty(), |ui| icon_button(ui, Icon::Bin, false, &tip)).inner.clicked() { acts.push(Act::Ask(Dialog::Bin)) }
                if ui.add_enabled_ui(self.can_add_folder(), |ui| icon_button(ui, Icon::NewFolder, false, "New folder")).inner.clicked() { acts.push(Act::Ask(Dialog::NewFolder)) }
                let recent = icon_button(ui, Icon::Recent, false, "Recent folders");
                Popup::menu(&recent).show(|ui| for p in &self.library.recent {
                    if ui.button(file_name(p)).on_hover_text(p.display().to_string()).clicked() { acts.push(Act::Go(Place::Folder(p.clone()))); ui.close() }
                });
                let (by, down) = self.files.sort;
                let (arrow, tip) = if down { (Icon::Down, "Descending. Click to reverse") } else { (Icon::Up, "Ascending. Click to reverse") };
                if icon_button(ui, arrow, false, tip).clicked() { acts.push(Act::Sort(by, !down)) }
                let name = SORTS.iter().find(|s| s.0 == by).map_or("", |s| s.1);
                egui::ComboBox::from_id_salt("sort").width(112.0).selected_text(name).show_ui(ui, |ui| for (s, name) in SORTS {
                    if ui.selectable_label(by == s, name).clicked() { acts.push(Act::Sort(s, down)) }
                }).response.on_hover_text("Sort by");
                let filter = icon_button(ui, Icon::Filter, !self.files.filter.is_empty(), "Filter by rating or label");
                Popup::menu(&filter).width(190.0).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    ui.set_max_width(190.0);
                    self.facet_rows(ui, Facet::Rating);
                    ui.separator();
                    self.facet_rows(ui, Facet::Label);
                    ui.separator();
                    if ui.add_enabled(!self.files.filter.is_empty(), Button::new("Clear filters")).clicked() { self.clear_filter(); ui.close() }
                });
                for (size, what, tip) in [(SHARP, Icon::Picture, "Sharp thumbnails"), (THUMB, Icon::Quick, "Quick thumbnails, for less memory")] {
                    if icon_button(ui, what, self.look.thumb == size, tip).clicked() { self.look.thumb = size }
                }
                ui.add_space(4.0);
                let wide = (ui.available_width() * 0.3).clamp(90.0, 210.0);
                let find = ui.add(egui::TextEdit::singleline(&mut self.files.filter.text).hint_text("Find in this view").desired_width(wide));
                if find.changed() { self.files.refilter() }
                if std::mem::take(&mut self.forms.find) { find.request_focus() }
                ui.add_space(4.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.path(ui, acts));
            });
        });
    }

    /// The open folder as a path. When it doesn't fit, the first folders move into a menu.
    fn path(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = match &self.history.place {
            Place::Collection(n) => {
                paint_icon(ui, Icon::Collection);
                ui.add(egui::Label::new(n).truncate());
                return;
            }
            Place::Folder(p) => p,
        };
        const MENU: f32 = 34.0;
        const ARROW: f32 = 16.0;
        paint_icon(ui, Icon::Folder);
        let mut parts: Vec<&Path> = p.ancestors().collect();
        parts.reverse();
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |a: &Path| ui.painter().layout_no_wrap(file_name(a), font.clone(), color::TEXT).size().x + ARROW + 6.0;
        let mut room = ui.available_width() - MENU;
        let mut first = parts.len() - 1;
        room -= width(parts[first]);
        while first > 0 && room >= width(parts[first - 1]) { first -= 1; room -= width(parts[first]) }
        if first > 0 {
            ui.menu_button("…", |ui| for a in parts[..first].iter().rev() {
                if ui.button(file_name(a)).clicked() { acts.push(Act::Go(Place::Folder(a.to_path_buf()))); ui.close() }
            }).response.on_hover_text(p.display().to_string());
        }
        ui.spacing_mut().button_padding.x = 2.0;
        for (i, a) in parts.iter().enumerate().skip(first) {
            if i > first { ui.weak("›"); }
            if ui.add(Button::new(file_name(a)).frame(false).truncate()).clicked() { acts.push(Act::Go(Place::Folder(a.to_path_buf()))) }
        }
    }

    fn captions_box(&mut self, ui: &mut Ui) {
        let mut only = !self.look.captions;
        if outlined(ui, |ui| ui.checkbox(&mut only, "Thumbnails only")).on_hover_text("Hide names and ratings").changed() { self.look.captions = !only }
    }

    pub fn status(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const ROOMY: f32 = 560.0;
        const STEP: f32 = 40.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if ui.available_width() > ROOMY {
                ui.add_enabled_ui(self.look.view == View::Thumbnails, |ui| self.captions_box(ui));
                ui.add_space(6.0);
            }
            for (v, what, name) in VIEWS.into_iter().rev() {
                if icon_button(ui, what, self.look.view == v, name).clicked() { acts.push(Act::View(v)) }
            }
            if icon_button(ui, Icon::Lines, self.look.grid_lines, "Grid lines").clicked() { self.look.grid_lines = !self.look.grid_lines }
            ui.add_space(4.0);
            ui.add_enabled_ui(self.look.view != View::List, |ui| {
                let mut to = self.look.cell;
                if icon_button(ui, Icon::Plus, false, "Larger").clicked() { to += STEP }
                ui.spacing_mut().slider_width = 80.0;
                ui.add(egui::Slider::new(&mut to, CELLS).show_value(false)).on_hover_text("Thumbnail size");
                if icon_button(ui, Icon::Minus, false, "Smaller").clicked() { to -= STEP }
                self.look.cell = to.clamp(*CELLS.start(), *CELLS.end());
            });
            ui.add_space(6.0);
            let mut text = count(self.files.shown.len(), "item");
            let hidden = self.files.entries.len() - self.files.shown.len();
            if hidden > 0 { text += &format!(", {hidden} hidden by filters") }
            if !self.files.selected.is_empty() {
                text += &format!(", {} selected", self.files.selected.len());
                let size: u64 = self.files.selection().filter(|e| e.kind != Kind::Folder).map(|e| e.size).sum();
                if size > 0 { text += &format!(" ({})", size_text(size)) }
            }
            if self.tagger.pending > 0 { text += &format!(". Saving {}…", count(self.tagger.pending, "tag")) }
            if !self.message.is_empty() { text += &format!(". {}", self.message) }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(egui::RichText::new(text).font(FontId::proportional(13.0))).truncate()));
        });
    }
}

fn paint_icon(ui: &mut Ui, what: Icon) {
    let (r, _) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::hover());
    icon(ui.painter(), what, r.center(), 16.0, color::MUTED);
}

/// Gives an empty checkbox an edge that shows on a dark panel.
pub fn outlined<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0, color::CONTROL);
        add(ui)
    }).inner
}
