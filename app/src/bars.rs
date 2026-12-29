//! The menu bar, the path row under it, and the bar below the files.
use crate::act::Act;
use crate::app::{Bridge, Dialog, View};
use crate::commands::{Command, digit_act, DIGITS, item};
use crate::lang::{self, t, tn};
use crate::tr;
use crate::draw::{icon, Icon, icon_button};
use crate::streets::report;
use crate::text::{computer_name, facet_text, file_name, label_name, place_name};
use crate::theme::{color, LABELS};
use crate::thumbs::{SHARP, THUMB};
use crate::widgets::outlined;
use bridgecraft_core::meta::Edit;
use crate::text::size_words;
use bridgecraft_core::entry::{Kind, SortBy};
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use bridgecraft_core::locations::Locations;
use eframe::egui::{self, vec2, Align, Button, FontId, Layout, Popup, PopupCloseBehavior, RichText, Sense, Ui};
use std::path::Path;

pub const CELLS: std::ops::RangeInclusive<f32> = 100.0..=480.0;
pub const SORTS: [(SortBy, &str); 5] = [(SortBy::Manual, "Your own order"), (SortBy::Name, "Name"), (SortBy::Modified, "Date modified"), (SortBy::Size, "Size"), (SortBy::Type, "Type")];
/// How the timeline can go.
fn times() -> [(&'static str, bool); 2] { [(t("Newest first"), false), (t("Oldest first"), true)] }
/// The name that is kept from one start to the next, so it stays English. `sort_label` is what is shown.
pub fn sort_name(by: SortBy) -> &'static str { SORTS.iter().find(|s| s.0 == by).map_or("", |s| s.1) }
pub fn sort_label(by: SortBy) -> &'static str { match by { SortBy::Manual => t("Your own order"), SortBy::Name => t("Name"), SortBy::Modified => t("Date modified"), SortBy::Size => t("Size"), SortBy::Type => t("Type") } }
pub const VIEWS: [(View, Icon); 6] = [(View::Thumbnails, Icon::Grid), (View::Filmstrip, Icon::Filmstrip), (View::Details, Icon::Details), (View::List, Icon::List), (View::Timeline, Icon::Timeline), (View::Map, Icon::Map)];
pub fn view_name(v: View) -> &'static str { match v { View::Thumbnails => t("Thumbnails"), View::Filmstrip => t("Filmstrip"), View::Details => t("Details"), View::List => t("List"), View::Timeline => t("Timeline"), View::Map => t("Map") } }

impl Bridge {
    pub fn menu_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(t("File"), |ui| self.file_menu(ui, acts));
            ui.menu_button(t("Edit"), |ui| self.edit_menu(ui, acts));
            ui.menu_button(t("View"), |ui| self.view_menu(ui, acts));
            ui.menu_button(t("Label"), |ui| self.label_menu(ui, acts));
            ui.menu_button(t("Tools"), |ui| self.tools_menu(ui, acts));
            ui.menu_button(t("Window"), |ui| self.window_menu(ui, acts));
            ui.menu_button(t("Help"), |ui| self.help_menu(ui, acts));
        });
    }

    fn file_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.row(ui, acts, Command::Open);
        ui.add_enabled_ui(self.files.has_files(), |ui| ui.menu_button(t("Open in"), |ui| self.open_menu(ui, acts)));
        self.row(ui, acts, Command::Download);
        ui.separator();
        for c in [Command::NewFolder, Command::Rename, Command::MoveFiles, Command::Bin] { self.row(ui, acts, c) }
        if crate::WEB { return }
        ui.separator();
        if ui.button(t("Quit")).clicked() { acts.push(Act::Quit) }
    }

    fn edit_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.row(ui, acts, Command::Undo);
        ui.separator();
        for c in [Command::TurnLeft, Command::TurnRight] { self.row(ui, acts, c) }
        ui.separator();
        for c in [Command::Earlier, Command::Later] { self.row(ui, acts, c) }
        ui.separator();
        for c in [Command::SelectAll, Command::SelectNone] { self.row(ui, acts, c) }
        ui.separator();
        self.row(ui, acts, Command::Find);
    }

    fn view_menu(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (v, _) in VIEWS {
            let can = !matches!(v, View::Map | View::Timeline) || !self.at_computer();
            if outlined(ui, |ui| ui.add_enabled(can, egui::RadioButton::new(self.look.view == v, view_name(v)))).clicked() { acts.push(Act::View(v)); ui.close() }
        }
        ui.separator();
        ui.add_enabled_ui(matches!(self.look.view, View::Thumbnails | View::Filmstrip), |ui| self.captions_box(ui));
        outlined(ui, |ui| ui.checkbox(&mut self.look.grid_lines, t("Grid lines")));
        let mut sharp = self.look.thumb == SHARP;
        if outlined(ui, |ui| ui.checkbox(&mut sharp, t("Sharp thumbnails"))).changed() { self.look.thumb = if sharp { SHARP } else { THUMB } }
        let mut hidden = self.look.hidden_files;
        if outlined(ui, |ui| ui.checkbox(&mut hidden, t("Show hidden files"))).changed() { acts.push(Act::Hidden(hidden)) }
        let mut inside = self.open.inside;
        if outlined(ui, |ui| ui.add_enabled(self.in_folder(), egui::Checkbox::new(&mut inside, t("Show files of subfolders")))).changed() { acts.push(Act::Inside(inside)); ui.close() }
        ui.menu_button(t("Sort by"), |ui| self.sort_menu(ui, acts));
        if self.look.view == View::Map {
            ui.separator();
            for c in Command::MAP { self.row(ui, acts, c) }
        }
        if self.look.view == View::Map && !crate::WEB {
            let mut on = self.streets.is_on();
            if outlined(ui, |ui| ui.checkbox(&mut on, t("Street map from the internet"))).changed() { acts.push(street_act(on)); ui.close() }
            if self.streets.is_on() { ui.hyperlink_to(report().0, report().1); }
        }
        ui.separator();
        for c in [Command::Back, Command::Forward, Command::Up, Command::Refresh] { self.row(ui, acts, c) }
        ui.separator();
        self.row(ui, acts, Command::Review);
    }

    fn sort_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.look.view == View::Timeline {
            for (name, on) in times() { if outlined(ui, |ui| ui.radio(self.files.oldest_first == on, name)).clicked() { acts.push(Act::OldestFirst(on)) } }
            return;
        }
        let (by, down) = self.files.sort;
        for (s, _) in SORTS { if outlined(ui, |ui| ui.radio(by == s, sort_label(s))).clicked() { acts.push(Act::Sort(s, down)) } }
        ui.separator();
        let mut flip = down;
        if outlined(ui, |ui| ui.add_enabled(by != SortBy::Manual, egui::Checkbox::new(&mut flip, t("Descending")))).changed() { acts.push(Act::Sort(by, flip)) }
    }

    fn label_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let files = self.files.has_files();
        for (n, key) in DIGITS.iter().take(6).enumerate() { item(ui, acts, files, &facet_text(Facet::Rating, &n.to_string()), Some(*key), digit_act(n)) }
        item(ui, acts, files, t("Reject"), None, Act::Tag(Edit::Rating(-1)));
        ui.separator();
        item(ui, acts, files, t("No label"), None, Act::Tag(Edit::Label(String::new())));
        for (n, (name, _)) in LABELS.iter().enumerate() {
            item(ui, acts, files, label_name(name), DIGITS.get(n + 6).copied(), Act::Tag(Edit::Label((*name).into())));
        }
    }

    fn tools_menu(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.row_named(ui, acts, Command::Rename, t("Batch rename…"));
        for c in [Command::Duplicates, Command::Sharing, Command::Colors] { self.row(ui, acts, c) }
        if !crate::WEB { for c in [Command::Sight, Command::Similar, Command::Catalog, Command::Import] { self.row(ui, acts, c) } }
        self.row(ui, acts, Command::Droplet);
        self.row(ui, acts, Command::ClearKept);
        ui.separator();
        ui.add_enabled_ui(self.files.has_files(), |ui| ui.menu_button(t("Add to collection"), |ui| self.collection_menu(ui, acts)));
        self.row(ui, acts, Command::TakeOut);
        ui.separator();
        if !crate::WEB { self.row(ui, acts, Command::Together); ui.separator(); }
        outlined(ui, |ui| ui.checkbox(&mut self.files.keep_filter, t("Keep filters when changing folder")));
        self.clear_filter_row(ui);
    }

    fn window_menu(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        outlined(ui, |ui| ui.checkbox(&mut self.look.left_open, t("Left panels")));
        outlined(ui, |ui| ui.checkbox(&mut self.look.right_open, t("Right panels")));
        ui.separator();
        ui.menu_button(t("Language"), |ui| self.language_menu(ui, acts));
        if crate::WEB { return }
        ui.separator();
        let mut on = self.remote.is_on();
        let tip = t("An AI assistant that you set up with bridgecraft-mcp can then see what this window shows and change what it shows");
        if outlined(ui, |ui| ui.checkbox(&mut on, t("Let assistants use this window"))).on_hover_text(tip).changed() { acts.push(Act::Assistants(on)) }
        self.locations_choice(ui, acts);
        ui.separator();
        if crate::tray::THERE { self.tray_choices(ui, acts); ui.separator(); }
        if ui.button(t("Minimize")).clicked() { minimize(ui.ctx()); ui.close() }
    }

    /// Each by its own name if there are letters for it, so that people find theirs.
    fn language_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let chosen = lang::chosen(&self.config);
        if outlined(ui, |ui| ui.radio(chosen.is_none(), t("Same as the computer"))).clicked() { acts.push(Act::Language(None)); ui.close() }
        ui.separator();
        let font = egui::TextStyle::Button.resolve(ui.style());
        for l in lang::ALL {
            let name = if ui.fonts_mut(|f| f.has_glyphs(&font, l.name)) { l.name } else { l.english };
            if outlined(ui, |ui| ui.radio(chosen.is_some_and(|c| c.code == l.code), name)).clicked() { acts.push(Act::Language(Some(l))); ui.close() }
        }
    }

    fn tray_choices(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (mut stay, mut start) = (self.stays_in_tray(), self.starts_at_login());
        let tip = t("BridgeCraft then opens at once. Its icon beside the clock opens the window again, and has Quit");
        if outlined(ui, |ui| ui.checkbox(&mut stay, t("Stay in the tray when closed"))).on_hover_text(tip).changed() { acts.push(Act::StayInTray(stay)) }
        if outlined(ui, |ui| ui.checkbox(&mut start, t("Start with Windows, in the tray"))).changed() { acts.push(Act::StartAtLogin(start)) }
    }

    /// For every assistant that uses bridgecraft-mcp, with or without a window.
    fn locations_choice(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const WIDE: f32 = 270.0;
        let now = self.remote.locations();
        ui.add_space(4.0);
        ui.label(t("Photo locations for assistants"));
        for (l, name) in [(Locations::Private, t("Private")), (Locations::Full, t("Full"))] {
            if outlined(ui, |ui| ui.radio(now == l, name)).clicked() && now != l { acts.push(Act::Locations(l)) }
        }
        ui.set_max_width(WIDE.max(ui.min_rect().width()));
        ui.vertical(|ui| ui.add(egui::Label::new(RichText::new(full()).weak().size(12.0)).wrap()));
    }

    fn help_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.row(ui, acts, Command::Keys);
        self.update_rows(ui, acts);
        ui.separator();
        self.row(ui, acts, Command::About);
    }

    fn clear_filter_row(&mut self, ui: &mut Ui) {
        if ui.add_enabled(self.files.is_filtered(), Button::new(t("Clear filters"))).clicked() { self.clear_filter(); ui.close() }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if ui.button(t("Default app")).clicked() { acts.push(Act::Open); ui.close() }
        for (i, a) in self.apps.iter().enumerate() {
            if ui.button(&a.name).clicked() { acts.push(Act::OpenIn(i)); ui.close() }
        }
        for (i, p) in self.library.droplets.iter().enumerate() {
            let app = bridgecraft_core::handoff::droplet(p);
            let there = app.is_some();
            let name = app.map_or_else(|| crate::adding::named(p).name, |a| a.name);
            ui.horizontal(|ui| {
                if icon_button(ui, Icon::Clear, false, &tr!("Take {name} out of this menu", name)).clicked() { acts.push(Act::SwitchApp(p.clone())); ui.close() }
                let r = ui.add_enabled(there, Button::new(&name).truncate()).on_hover_text(p.display().to_string()).on_disabled_hover_text(tr!("{path} isn't there now", path = p.display()));
                if r.clicked() { acts.push(Act::OpenIn(self.apps.len() + i)); ui.close() }
            });
        }
        if self.apps.is_empty() && self.library.droplets.is_empty() { ui.weak(t("No Craft or Adobe apps found")); }
        else { ui.separator(); ui.weak(t("Opens every selected file")); }
        // A page has no other apps to open files in.
        if !crate::WEB && ui.button(t("Add an app…")).clicked() { acts.push(Act::Ask(Dialog::AddApp)); ui.close() }
    }

    pub fn collection_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for n in self.library.collections.keys() {
            if ui.add(Button::new(n).truncate()).clicked() { acts.push(Act::AddTo(n.clone())); ui.close() }
        }
        if self.library.collections.is_empty() { ui.weak(t("Create one in the Collections tab")); }
    }

    pub fn path_row(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (what, c) in [(Icon::Back, Command::Back), (Icon::Forward, Command::Forward), (Icon::Up, Command::Up), (Icon::Refresh, Command::Refresh)] {
                self.button(ui, acts, what, c);
            }
            // Controls first, from the right; the path gets what is left.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.button(ui, acts, Icon::Bin, Command::Bin);
                self.button(ui, acts, Icon::NewFolder, Command::NewFolder);
                self.recent_menu(ui, acts);
                self.sort_controls(ui, acts);
                self.filter_popup(ui);
                for (size, what, tip) in [(SHARP, Icon::Picture, t("Sharp thumbnails")), (THUMB, Icon::Quick, t("Quick thumbnails, for less memory"))] {
                    if icon_button(ui, what, self.look.thumb == size, tip).clicked() { self.look.thumb = size }
                }
                ui.add_space(4.0);
                self.find_box(ui);
                ui.add_space(4.0);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.path(ui, acts));
            });
        });
    }

    fn button(&self, ui: &mut Ui, acts: &mut Vec<Act>, what: Icon, c: Command) {
        let name = c.name();
        if ui.add_enabled_ui(c.enabled(self), |ui| icon_button(ui, what, false, name.trim_end_matches('…'))).inner.clicked() { acts.push(c.act(self)) }
    }

    fn recent_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let recent = icon_button(ui, Icon::Recent, false, t("Recent folders"));
        Popup::menu(&recent).show(|ui| {
            if ui.button(computer_name()).clicked() { acts.push(Act::Go(Place::Computer)); ui.close() }
            for p in &self.library.recent {
                if ui.button(file_name(p)).on_hover_text(p.display().to_string()).clicked() { acts.push(Act::Go(Place::Folder(p.clone()))); ui.close() }
            }
        });
    }

    fn sort_controls(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.look.view == View::Timeline {
            let old = self.files.oldest_first;
            if icon_button(ui, if old { Icon::Up } else { Icon::Down }, false, t("Click to reverse")).clicked() { acts.push(Act::OldestFirst(!old)) }
            egui::ComboBox::from_id_salt("sort").width(112.0).selected_text(times()[old as usize].0).show_ui(ui, |ui| for (name, on) in times() {
                if ui.selectable_label(old == on, name).clicked() { acts.push(Act::OldestFirst(on)) }
            }).response.on_hover_text(t("Sort by date taken"));
            return;
        }
        let (by, down) = self.files.sort;
        let (arrow, tip) = if down { (Icon::Down, t("Descending. Click to reverse")) } else { (Icon::Up, t("Ascending. Click to reverse")) };
        if ui.add_enabled_ui(by != SortBy::Manual, |ui| icon_button(ui, arrow, false, tip)).inner.clicked() { acts.push(Act::Sort(by, !down)) }
        egui::ComboBox::from_id_salt("sort").width(112.0).selected_text(sort_label(by)).show_ui(ui, |ui| for (s, _) in SORTS {
            if ui.selectable_label(by == s, sort_label(s)).clicked() { acts.push(Act::Sort(s, down)) }
        }).response.on_hover_text(t("Sort by"));
    }

    fn filter_popup(&mut self, ui: &mut Ui) {
        const WIDE: f32 = 190.0;
        let filter = icon_button(ui, Icon::Filter, !self.files.filter.is_empty(), t("Filter by rating or label"));
        Popup::menu(&filter).width(WIDE).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_max_width(WIDE);
            for f in [Facet::Rating, Facet::Label] { self.facet_rows(ui, f); ui.separator(); }
            self.clear_filter_row(ui);
        });
    }

    fn find_box(&mut self, ui: &mut Ui) {
        let wide = (ui.available_width() * 0.3).clamp(90.0, 210.0);
        let by_look = self.sight.on;
        let hint = if by_look { self.sight.hint() } else { t("Find in this view").into() };
        let text = if by_look { &mut self.sight.words } else { &mut self.files.filter.text };
        let find = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(wide));
        // This row goes from right to left.
        self.sight_button(ui);
        if find.changed() && !by_look { self.files.refilter() }
        if std::mem::take(&mut self.forms.find) { find.request_focus() }
    }

    /// The open folder as a path that starts with the computer and the drive. When it doesn't fit, the first folders move into a menu.
    fn path(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (what, p) = match &self.history.place {
            Place::Collection(n) => {
                paint_icon(ui, Icon::Collection);
                ui.add(egui::Label::new(n).truncate());
                return;
            }
            Place::Folder(p) => (Icon::Folder, Some(p.as_path())),
            Place::Catalog => { paint_icon(ui, Icon::Collection); ui.label(t("Catalog")); return }
            Place::Computer => (Icon::Computer, None),
        };
        const MENU: f32 = 34.0;
        const ARROW: f32 = 16.0;
        paint_icon(ui, what);
        if self.open.inside && ui.button(RichText::new(t("With subfolders")).color(color::GOLD)).on_hover_text(t("Files of all folders inside this one are shown. Click to show only its own")).clicked() { acts.push(Act::Inside(false)) }
        let root = p.and_then(|p| self.sidebar.drives.root_of(p));
        let mut parts: Vec<Place> = p.into_iter().flat_map(Path::ancestors).take_while(|a| root.as_ref().is_none_or(|r| a.starts_with(r))).map(|a| Place::Folder(a.into())).collect();
        parts.push(Place::Computer);
        parts.reverse();
        // Without the name of the drive's volume, which the heading below has.
        let name = |a: &Place| match a { Place::Folder(p) => file_name(p), other => place_name(other) };
        let font = egui::TextStyle::Button.resolve(ui.style());
        let width = |a: &Place| ui.painter().layout_no_wrap(name(a), font.clone(), color::TEXT).size().x + ARROW + 6.0;
        let mut room = ui.available_width() - MENU;
        let mut first = parts.len() - 1;
        room -= width(&parts[first]);
        while first > 0 && room >= width(&parts[first - 1]) { first -= 1; room -= width(&parts[first]) }
        if first > 0 {
            ui.menu_button("…", |ui| for a in parts[..first].iter().rev() {
                if ui.button(name(a)).clicked() { acts.push(Act::Go(a.clone())); ui.close() }
            }).response.on_hover_text(place_name(&self.history.place));
        }
        ui.spacing_mut().button_padding.x = 2.0;
        for (i, a) in parts.iter().enumerate().skip(first) {
            if i > first { ui.weak("›"); }
            if ui.add(Button::new(name(a)).frame(false).truncate()).clicked() { acts.push(Act::Go(a.clone())) }
        }
    }

    fn captions_box(&mut self, ui: &mut Ui) {
        let mut only = !self.look.captions;
        if outlined(ui, |ui| ui.checkbox(&mut only, t("Thumbnails only"))).on_hover_text(t("Hide names and ratings")).changed() { self.look.captions = !only }
    }

    pub fn status(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const ROOMY: f32 = 560.0;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if ui.available_width() > ROOMY {
                ui.add_enabled_ui(matches!(self.look.view, View::Thumbnails | View::Filmstrip), |ui| self.captions_box(ui));
                ui.add_space(6.0);
            }
            for (v, what) in VIEWS.into_iter().rev() {
                let can = !matches!(v, View::Map | View::Timeline) || !self.at_computer();
                if ui.add_enabled_ui(can, |ui| icon_button(ui, what, self.look.view == v, view_name(v))).inner.clicked() { acts.push(Act::View(v)) }
            }
            if icon_button(ui, Icon::Lines, self.look.grid_lines, t("Grid lines")).clicked() { self.look.grid_lines = !self.look.grid_lines }
            ui.add_space(4.0);
            ui.add_enabled_ui(!matches!(self.look.view, View::List | View::Map), |ui| self.size_controls(ui));
            ui.add_space(6.0);
            if self.fetching.is_some() && icon_button(ui, Icon::Clear, false, t("Stop downloading")).clicked() { acts.push(Act::StopDownload) }
            if self.open.walked().is_some() && icon_button(ui, Icon::Clear, false, t("Stop reading folders")).clicked() { acts.push(Act::StopReading) }
            if self.moving.is_busy() && icon_button(ui, Icon::Clear, false, t("Stop moving files")).clicked() { acts.push(Act::StopMoving) }
            self.update_button(ui, acts);
            let text = RichText::new(self.status_text()).font(FontId::proportional(13.0));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(text).truncate()));
        });
    }

    fn size_controls(&mut self, ui: &mut Ui) {
        const STEP: f32 = 40.0;
        const NARROW: f32 = 280.0;
        let mut to = self.look.cell;
        if icon_button(ui, Icon::Plus, false, t("Larger")).clicked() { to += STEP }
        ui.spacing_mut().slider_width = if ui.available_width() > NARROW { 80.0 } else { 50.0 };
        ui.add(egui::Slider::new(&mut to, CELLS).show_value(false)).on_hover_text(tr!("Thumbnail size: {size}", size = format!("{to:.0}")));
        if icon_button(ui, Icon::Minus, false, t("Smaller")).clicked() { to -= STEP }
        self.look.cell = to.clamp(*CELLS.start(), *CELLS.end());
    }

    /// How the last action went. It can name anything, such as a hidden folder that was put in the
    /// trash, so an assistant's picture is taken without it.
    pub fn said(&self) -> &str { if self.remote.is_posing() { "" } else { &self.message } }
    /// How the last action went, what is here, and what is selected.
    pub fn status_text(&self) -> String {
        let f = &self.files;
        // What matters most comes first, so that a narrow window doesn't cut it off.
        let mut text = if self.remote.is_on() { format!("{} ", t("Assistants allowed.")) } else { String::new() };
        if let Some(t) = self.download_text() { text += &format!("{t} ") }
        if let Some(n) = self.open.walked() { text += &format!("{} ", tn("Reading folders: {n} file so far.", "Reading folders: {n} files so far.", n)) }
        if let Some(t) = self.sight_words() { text += &format!("{t} ") }
        if let Some(t) = self.catalog.words() { text += &format!("{t} ") }
        if let Some(t) = self.moving.text() { text += &format!("{t} ") }
        if !self.said().is_empty() { text += &format!("{}. ", self.message.trim_end_matches('.')) }
        text += &tn("{n} item", "{n} items", f.shown.len());
        if f.left_out > 0 { text += &format!(", {}", tn("{n} not on the timeline", "{n} not on the timeline", f.left_out)) }
        let hidden = f.entries.len() - f.shown.len() - f.left_out;
        if hidden > 0 { text += &format!(", {}", tn("{n} hidden by filters", "{n} hidden by filters", hidden)) }
        if !f.selected.is_empty() {
            text += &format!(", {}", tn("{n} selected", "{n} selected", f.selected.len()));
            let size: u64 = f.selection().filter(|e| e.kind != Kind::Folder).map(|e| e.size).sum();
            if size > 0 { text += &format!(" ({})", size_words(size)) }
        }
        text += &self.update_words();
        if self.tagger.pending > 0 { text += &format!(". {}", tn("Saving {n} tag…", "Saving {n} tags…", self.tagger.pending)) }
        text
    }
}

/// Turning it on asks first, every time.
pub fn street_act(on: bool) -> Act { if on { Act::Ask(Dialog::Streets) } else { Act::Streets(false) } }

/// What the choice means, beside it, before anyone makes it.
pub fn full() -> &'static str { t("Full: assistants you connect can see exactly where your photos were taken, and may send that to the company that runs them.") }

fn paint_icon(ui: &mut Ui, what: Icon) {
    let (r, _) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::hover());
    icon(ui.painter(), what, r.center(), 16.0, color::MUTED);
}

/// On a Mac the system does it, as its yellow button does. Told to do it, eframe would go on believing that the
/// window is minimized once it is back, and draw nothing any more.
#[cfg(target_os = "macos")]
fn minimize(_: &egui::Context) { crate::mac_menu::minimize() }
#[cfg(not(target_os = "macos"))]
fn minimize(ctx: &egui::Context) { ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)) }
