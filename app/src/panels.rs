//! The window's layout: bars on top, three columns, status bar below.
use crate::app::{Act, Bridge, Place};
use crate::draw::{self, Icon};
use crate::tagger::Edit;
use crate::thumbs::{can_show, Pic, PREVIEW, THUMB};
use bridgecraft_core::entry::{Entry, Kind, SortBy};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Standard colour words, so other apps that match labels by text agree.
pub const LABELS: [(&str, Color32); 5] = [
    ("Red", Color32::from_rgb(214, 72, 66)), ("Yellow", Color32::from_rgb(222, 178, 52)),
    ("Green", Color32::from_rgb(86, 168, 92)), ("Blue", Color32::from_rgb(74, 134, 214)),
    ("Purple", Color32::from_rgb(150, 100, 200)),
];
/// "Golden coat", from brand/tokens.
const ACCENT: Color32 = Color32::from_rgb(243, 200, 119);
const CARD: Color32 = Color32::from_gray(38);
const CAPTION: f32 = 44.0;

const KINDS: [(Kind, &str); 9] = [
    (Kind::Folder, "Folders"), (Kind::Image, "Images"), (Kind::Raw, "RAW photos"), (Kind::Layered, "Layered images"),
    (Kind::Video, "Video"), (Kind::Audio, "Audio"), (Kind::Document, "Documents"), (Kind::Project, "Projects"), (Kind::Other, "Other"),
];

fn label_color(name: &str) -> Option<Color32> {
    if name.is_empty() { return None }
    Some(LABELS.iter().find(|l| l.0 == name).map_or(Color32::GRAY, |l| l.1))
}

fn stars(n: i8) -> String {
    match n { -1 => "Rejected".into(), 0 => "No rating".into(), 1 => "1 star".into(), n => format!("{n} stars") }
}

fn size_text(b: u64) -> String {
    const K: f64 = 1000.0;
    let b = b as f64;
    if b < K { format!("{b} {}", if b == 1.0 { "byte" } else { "bytes" }) } else if b < K * K { format!("{:.0} KB", b / K) }
    else if b < K * K * K { format!("{:.1} MB", b / K / K) } else { format!("{:.2} GB", b / K / K / K) }
}

fn place_name(p: &Path) -> String { p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()) }

fn tabs(ui: &mut Ui, names: &[&str], at: &mut usize) {
    ui.horizontal(|ui| for (i, n) in names.iter().enumerate() { ui.selectable_value(at, i, *n); });
    ui.separator();
}

/// One line of metadata. A long value is shortened, never allowed to widen the
/// panel; pointing at it shows all of it.
fn fact(ui: &mut Ui, name: &str, value: &str) {
    const NAMES: f32 = 78.0;
    ui.horizontal(|ui| {
        let left = ui.cursor().min.x;
        ui.weak(name);
        ui.add_space((left + NAMES - ui.cursor().min.x).max(0.0));
        ui.add(egui::Label::new(value).truncate());
    });
}

fn fit(size: egui::Vec2, into: Rect) -> Rect {
    let s = (into.width() / size.x).min(into.height() / size.y);
    Rect::from_center_size(into.center(), size * s)
}

impl Bridge {
    /// Draws a picture, or a plain card naming the file type.
    fn picture(&mut self, ui: &Ui, e: &Entry, size: u32, area: Rect) {
        let painter = ui.painter_at(area);
        if can_show(e.kind) {
            if let Pic::Ready(t) = self.thumbs.get(&e.path, size) {
                painter.image(t.id(), fit(t.resolution_vec2(), area), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                return;
            }
            // Show the small version while the large one loads.
            if size != THUMB {
                if let Pic::Ready(t) = self.thumbs.get(&e.path, THUMB) {
                    painter.image(t.id(), fit(t.resolution_vec2(), area), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    return;
                }
            }
        }
        let side = area.width().min(area.height()) * 0.62;
        if e.kind == Kind::Folder {
            let r = Rect::from_center_size(area.center(), vec2(side, side * 0.7));
            painter.rect_filled(Rect::from_min_size(r.min - vec2(0.0, side * 0.08), vec2(side * 0.42, side * 0.2)), 4.0, Color32::from_rgb(120, 98, 74));
            painter.rect_filled(r, 5.0, Color32::from_rgb(160, 128, 92));
        } else {
            let r = Rect::from_center_size(area.center(), vec2(side * 0.78, side));
            painter.rect_filled(r, 5.0, Color32::from_gray(70));
            let ext = e.path.extension().map_or("FILE".into(), |x| x.to_string_lossy().to_uppercase());
            painter.text(r.center(), Align2::CENTER_CENTER, ext, FontId::proportional((side * 0.16).max(10.0)), Color32::from_gray(215));
        }
    }

    pub fn panels(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        egui::Panel::top("app_bar").show(ui, |ui| self.app_bar(ui, acts));
        egui::Panel::top("path_bar").show(ui, |ui| self.path_bar(ui, acts));
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::left("left").resizable(true).default_size(240.0).size_range(180.0..=420.0).show(ui, |ui| {
            let half = ui.available_height() * 0.5;
            egui::Panel::top("left_top").resizable(true).default_size(half).show(ui, |ui| {
                tabs(ui, &["Favorites", "Folders"], &mut self.left_top);
                egui::ScrollArea::both().id_salt("places").auto_shrink(false).show(ui, |ui| {
                    if self.left_top == 0 { self.favorites(ui, acts) } else { let h = self.home.clone(); self.folder(ui, &h, acts) }
                });
            });
            tabs(ui, &["Filter", "Collections"], &mut self.left_bottom);
            egui::ScrollArea::vertical().id_salt("filter").auto_shrink(false).show(ui, |ui| {
                if self.left_bottom == 0 { self.filters(ui) } else { self.collections(ui, acts) }
            });
        });
        egui::Panel::right("right").resizable(true).default_size(320.0).size_range(220.0..=700.0).show(ui, |ui| {
            let half = ui.available_height() * 0.5;
            egui::Panel::top("right_top").resizable(true).default_size(half).show(ui, |ui| {
                ui.label("Preview");
                ui.separator();
                let (area, r) = ui.allocate_exact_size(ui.available_size(), Sense::click());
                match self.current().cloned() {
                    Some(e) => { self.picture(ui, &e, PREVIEW, area); if r.on_hover_text("Click to view full size").clicked() { acts.push(Act::Review(true)) } }
                    None => { ui.painter().text(area.center(), Align2::CENTER_CENTER, "Select a file to preview it", FontId::proportional(13.0), Color32::GRAY); }
                }
            });
            tabs(ui, &["Metadata", "Keywords"], &mut self.right_bottom);
            egui::ScrollArea::vertical().id_salt("info").auto_shrink(false).show(ui, |ui| {
                if self.right_bottom == 0 { self.metadata(ui, acts) } else { self.keywords(ui, acts) }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| self.content(ui, acts));
        self.rename_window(ui, acts);
    }

    fn app_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            for (icon, tip, act) in [(Icon::Back, "Back", Act::Back), (Icon::Forward, "Forward", Act::Forward), (Icon::Up, "Up one folder", Act::Up), (Icon::Refresh, "Refresh", Act::Refresh)] {
                if draw::icon_button(ui, icon, tip).clicked() { acts.push(act) }
            }
            ui.separator();
            let any = !self.selected.is_empty();
            ui.add_enabled_ui(any, |ui| {
                ui.menu_button("Open in", |ui| self.open_menu(ui, acts));
                if ui.button("Rename…").clicked() { self.rename.open = true }
                if ui.button("Review").on_hover_text("Full-size view. Space").clicked() { acts.push(Act::Review(true)) }
            });
            if !self.undo.is_empty() && ui.button("Undo rename").clicked() { acts.push(Act::UndoRename) }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.filter.text).hint_text("Find in this view").desired_width(210.0));
                if r.changed() { self.refilter() }
            });
        });
    }

    fn open_menu(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if ui.button("Default app").clicked() { acts.push(Act::Open); ui.close() }
        for (i, a) in self.apps.iter().enumerate() {
            if ui.button(&a.name).clicked() { acts.push(Act::OpenIn(i)); ui.close() }
        }
        if self.apps.is_empty() { ui.weak("No Craft or Adobe apps found") }
        else { ui.separator(); ui.weak("Opens every selected file") };
    }

    fn path_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            match self.place.clone() {
                Place::Collection(n) => { ui.label(format!("Collection: {n}")); }
                Place::Folder(p) => {
                    let mut parts: Vec<&Path> = p.ancestors().collect();
                    parts.reverse();
                    for (i, a) in parts.iter().enumerate() {
                        if i > 0 { ui.weak("›"); }
                        if ui.add(egui::Button::new(place_name(a)).frame(false)).clicked() { acts.push(Act::Go(Place::Folder(a.to_path_buf()))) }
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (mut by, mut down) = self.sort;
                if draw::icon_button(ui, if down { Icon::Down } else { Icon::Up }, "Reverse the order").clicked() { down = !down }
                let name = |s| match s { SortBy::Name => "Name", SortBy::Size => "Size", SortBy::Modified => "Date changed", SortBy::Type => "Type" };
                egui::ComboBox::from_id_salt("sort").selected_text(format!("Sort: {}", name(by))).show_ui(ui, |ui| {
                    for s in [SortBy::Name, SortBy::Modified, SortBy::Size, SortBy::Type] { ui.selectable_value(&mut by, s, name(s)); }
                });
                if (by, down) != self.sort { acts.push(Act::Sort(by, down)) }
            });
        });
    }

    fn status(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(format!("{} items", self.shown.len()));
            if self.shown.len() != self.entries.len() { ui.weak(format!("{} hidden by filters", self.entries.len() - self.shown.len())); }
            if !self.selected.is_empty() { ui.label(format!("{} selected", self.selected.len())); }
            if self.tagger.pending > 0 { ui.label(format!("Saving {} tags…", self.tagger.pending)); }
            ui.weak(&self.message);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(egui::Slider::new(&mut self.cell, 100.0..=340.0).show_value(false)).on_hover_text("Thumbnail size");
            });
        });
    }

    fn favorites(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let standard: Vec<PathBuf> = ["", "Desktop", "Documents", "Downloads", "Movies", "Pictures"].iter()
            .map(|n| if n.is_empty() { self.home.clone() } else { self.home.join(n) }).collect();
        for p in &standard { self.place_row(ui, p, acts); }
        if !self.library.favorites.is_empty() { ui.separator(); }
        for p in self.library.favorites.clone() { self.place_row(ui, &p, acts); }
        if let Place::Folder(p) = &self.place {
            if !standard.contains(p) && !self.library.favorites.contains(p) {
                ui.add_space(6.0);
                if ui.button("+ Add this folder").clicked() { acts.push(Act::Favorite(p.clone())) }
            }
        }
    }

    fn place_row(&self, ui: &mut Ui, p: &Path, acts: &mut Vec<Act>) {
        let here = self.place == Place::Folder(p.to_path_buf());
        let r = ui.add(egui::Button::selectable(here, place_name(p)).truncate());
        if r.clicked() { acts.push(Act::Go(Place::Folder(p.to_path_buf()))) }
        let kept = self.library.favorites.iter().any(|f| f == p);
        r.context_menu(|ui| {
            if ui.button(if kept { "Remove from Favorites" } else { "Add to Favorites" }).clicked() { acts.push(Act::Favorite(p.to_path_buf())); ui.close() }
        });
    }

    fn folder(&mut self, ui: &mut Ui, p: &Path, acts: &mut Vec<Act>) {
        let id = ui.make_persistent_id(p);
        let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, p == self.home);
        let open = state.is_open();
        state.show_header(ui, |ui| self.place_row(ui, p, acts)).body(|ui| {
            if !open { return }
            let kids = self.tree.entry(p.to_path_buf()).or_insert_with(|| {
                bridgecraft_core::entry::scan(p).unwrap_or_default().into_iter()
                    .filter(|e| e.kind == Kind::Folder && e.path.extension().is_none_or(|x| x != "app")).map(|e| e.path).collect()
            }).clone();
            for k in kids { self.folder(ui, &k, acts) }
        });
    }

    fn filters(&mut self, ui: &mut Ui) {
        let (mut ratings, mut labels, mut kinds, mut words) = (BTreeMap::new(), BTreeMap::new(), Vec::new(), BTreeMap::new());
        for e in &self.entries {
            match kinds.iter_mut().find(|(k, _)| *k == e.kind) { Some((_, n)) => *n += 1, None => kinds.push((e.kind, 1)) }
            if e.kind == Kind::Folder { continue }
            let t = self.tags.get(&e.path).cloned().unwrap_or_default();
            *ratings.entry(t.rating).or_insert(0) += 1;
            if !t.label.is_empty() { *labels.entry(t.label).or_insert(0) += 1 }
            for k in t.keywords { *words.entry(k).or_insert(0) += 1 }
        }
        let mut changed = false;
        fn row(ui: &mut Ui, on: bool, text: String, n: i32) -> bool { ui.selectable_label(on, format!("{text}  ({n})")).clicked() }
        let title = |ui: &mut Ui, t: &str| { ui.add_space(4.0); ui.strong(t); };
        if !ratings.is_empty() { title(ui, "Rating") }
        for (r, n) in ratings.iter().rev() {
            if row(ui, self.filter.ratings.contains(r), stars(*r), *n) {
                if !self.filter.ratings.remove(r) { self.filter.ratings.insert(*r); }
                changed = true;
            }
        }
        if !labels.is_empty() { title(ui, "Label") }
        for (l, n) in &labels {
            if row(ui, self.filter.labels.contains(l), l.clone(), *n) {
                if !self.filter.labels.remove(l) { self.filter.labels.insert(l.clone()); }
                changed = true;
            }
        }
        if !kinds.is_empty() { title(ui, "File type") }
        for (k, name) in KINDS {
            let Some((_, n)) = kinds.iter().find(|(x, _)| *x == k) else { continue };
            if row(ui, self.filter.kinds.contains(&k), name.into(), *n) {
                if !self.filter.kinds.remove(&k) { self.filter.kinds.insert(k); }
                changed = true;
            }
        }
        if !words.is_empty() { title(ui, "Keywords") }
        for (w, n) in &words {
            if row(ui, self.filter.keywords.contains(w), w.clone(), *n) {
                if !self.filter.keywords.remove(w) { self.filter.keywords.insert(w.clone()); }
                changed = true;
            }
        }
        if self.shown.len() != self.entries.len() {
            ui.add_space(8.0);
            if ui.button("Clear filters").clicked() { self.filter = Default::default(); changed = true }
        }
        if changed { self.refilter() }
    }

    fn collections(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (n, files) in &self.library.collections {
            let r = ui.add(egui::Button::selectable(self.place == Place::Collection(n.clone()), format!("{n}  ({})", files.len())).truncate());
            if r.clicked() { acts.push(Act::Go(Place::Collection(n.clone()))) }
            r.context_menu(|ui| {
                if ui.button("Delete collection").on_hover_text("Your files stay where they are").clicked() { acts.push(Act::DeleteCollection(n.clone())); ui.close() }
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_collection).hint_text("New collection").desired_width(130.0));
            if ui.add_enabled(!self.new_collection.trim().is_empty(), egui::Button::new("Create")).clicked() {
                acts.push(Act::NewCollection(std::mem::take(&mut self.new_collection)));
            }
        });
        ui.weak("Starts with the files you have selected.");
    }

    fn metadata(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(e) = self.current().cloned() else { ui.weak("Nothing selected"); return };
        let t = self.tags_of(&e.path);
        fact(ui, "Name", &e.name);
        fact(ui, "Type", &e.type_name);
        if e.kind != Kind::Folder { fact(ui, "Size", &size_text(e.size)) }
        if !t.keywords.is_empty() { fact(ui, "Keywords", &t.keywords.join(", ")) }
        if e.kind == Kind::Folder { return }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for n in 1..=5 {
                if draw::star_button(ui, n, t.rating >= n, ACCENT).clicked() {
                    acts.push(Act::Tag(Edit::Rating(if t.rating == n { 0 } else { n })));
                }
            }
            if ui.selectable_label(t.rating == -1, "Reject").clicked() { acts.push(Act::Tag(Edit::Rating(if t.rating == -1 { 0 } else { -1 }))) }
        });
        ui.horizontal(|ui| for (name, color) in LABELS {
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click());
            ui.painter().rect_filled(r, 4.0, color);
            if t.label == name { ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside); }
            if resp.on_hover_text(name).clicked() { acts.push(Act::Tag(Edit::Label(if t.label == name { String::new() } else { name.into() }))) }
        });
        if self.selected.len() > 1 { ui.weak(format!("Changes apply to all {} selected.", self.selected.len())); }
    }

    fn keywords(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(e) = self.current().cloned() else { ui.weak("Select files to add keywords"); return };
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.new_keyword).hint_text("Add a keyword").desired_width(170.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !self.new_keyword.trim().is_empty() {
                acts.push(Act::Tag(Edit::AddKeyword(std::mem::take(&mut self.new_keyword).trim().into())));
            }
        });
        ui.horizontal_wrapped(|ui| for k in self.tags_of(&e.path).keywords {
            if ui.button(format!("{k}  ×")).on_hover_text("Remove").clicked() { acts.push(Act::Tag(Edit::RemoveKeyword(k))) }
        });
        if self.selected.len() > 1 { ui.weak(format!("Changes apply to all {} selected.", self.selected.len())); }
    }

    fn content(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.shown.is_empty() {
            ui.centered_and_justified(|ui| ui.weak(if self.entries.is_empty() { "Nothing here yet" } else { "No files match your filters" }));
            return;
        }
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        // The slider sets the smallest width; cards then stretch to fill the row.
        let room = ui.available_width() - 14.0;
        self.columns = (((room + 8.0) / (self.cell + 8.0)) as usize).max(1);
        let wide = (room + 8.0) / self.columns as f32 - 8.0;
        let cell = vec2(wide, wide + CAPTION);
        let rows = self.shown.len().div_ceil(self.columns);
        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if std::mem::take(&mut self.reveal) {
            let row = (self.cursor / self.columns) as f32 * (cell.y + 8.0);
            scroll = scroll.vertical_scroll_offset((row - (ui.available_height() - cell.y) * 0.5).max(0.0));
        }
        scroll.show_rows(ui, cell.y, rows, |ui, range| for row in range {
            ui.horizontal(|ui| for at in row * self.columns..((row + 1) * self.columns).min(self.shown.len()) {
                self.card(ui, at, cell, acts);
            });
        });
    }

    fn card(&mut self, ui: &mut Ui, at: usize, cell: egui::Vec2, acts: &mut Vec<Act>) {
        let e = self.entries[self.shown[at]].clone();
        let t = self.tags_of(&e.path);
        let on = self.selected.contains(&e.path);
        let (r, resp) = ui.allocate_exact_size(cell, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &e.name));
        let p = ui.painter();
        p.rect_filled(r, 6.0, if on { Color32::from_gray(62) } else if resp.hovered() { Color32::from_gray(46) } else { CARD });
        if on { p.rect_stroke(r, 6.0, Stroke::new(1.5, ACCENT), StrokeKind::Inside); }
        self.picture(ui, &e, THUMB, Rect::from_min_size(r.min, vec2(cell.x, cell.x)).shrink(8.0));
        let caption = Rect::from_min_max(pos2(r.min.x + 6.0, r.max.y - CAPTION), r.max - vec2(6.0, 4.0));
        let p = ui.painter_at(caption);
        let mut job = egui::text::LayoutJob::simple_singleline(e.name.clone(), FontId::proportional(12.0), Color32::from_gray(225));
        job.wrap = egui::text::TextWrapping::truncate_at_width(caption.width());
        let g = ui.painter().layout_job(job);
        p.galley(pos2(caption.center().x - g.size().x / 2.0, caption.min.y), g, Color32::WHITE);
        let low = pos2(caption.center().x, caption.max.y - 9.0);
        if t.rating < 0 { p.text(low, Align2::CENTER_CENTER, stars(t.rating), FontId::proportional(11.0), LABELS[0].1); }
        else { draw::stars(&p, low, t.rating, ACCENT) }
        if let Some(c) = label_color(&t.label) { p.circle_filled(pos2(caption.min.x + 6.0, low.y), 5.0, c); }

        if resp.clicked() { acts.push(Act::Click(at, ui.input(|i| i.modifiers))) }
        if resp.double_clicked() { acts.push(Act::Pick(at)); acts.push(Act::Open) }
        if resp.secondary_clicked() && !on { acts.push(Act::Pick(at)) }
        resp.context_menu(|ui| {
            ui.menu_button("Open in", |ui| self.open_menu(ui, acts));
            if ui.button("Rename…").clicked() { self.rename.open = true; ui.close() }
            ui.menu_button("Add to collection", |ui| {
                for n in self.library.collections.keys() { if ui.button(n).clicked() { acts.push(Act::AddTo(n.clone())); ui.close() } }
                if self.library.collections.is_empty() { ui.weak("Create one in the Collections tab"); }
            });
            if matches!(self.place, Place::Collection(_)) && ui.button("Remove from collection").clicked() { acts.push(Act::TakeOut); ui.close() }
        });
    }

    fn rename_window(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if !self.rename.open { return }
        const LISTED: usize = 8;
        let mut open = true;
        egui::Window::new("Rename files").open(&mut open).collapsible(false).resizable(false).default_width(430.0).show(ui.ctx(), |ui| {
            ui.horizontal(|ui| { ui.label("New name"); ui.text_edit_singleline(&mut self.rename.pattern); });
            ui.horizontal(|ui| { ui.label("Start at"); ui.add(egui::DragValue::new(&mut self.rename.start).range(0..=999_999)); });
            ui.weak("{name} is the current name, {n} counts up, {n:3} counts 001, 002…");
            ui.separator();
            match self.rename_plan() {
                Err(e) => { ui.colored_label(LABELS[0].1, e); }
                Ok(s) if s.is_empty() => { ui.weak("Select some files first."); }
                Ok(s) => {
                    for x in s.iter().take(LISTED) { ui.label(format!("{}  to  {}", place_name(&x.from), place_name(&x.to))); }
                    if s.len() > LISTED { ui.weak(format!("and {} more", s.len() - LISTED)); }
                    ui.add_space(6.0);
                    if ui.button(format!("Rename {} files", s.len())).clicked() { acts.push(Act::Rename) }
                }
            }
        });
        if !open { self.rename.open = false }
    }

    pub fn review_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        egui::Panel::bottom("review").show(ui, |ui| ui.horizontal(|ui| {
            if let Some(e) = self.current().cloned() {
                let t = self.tags_of(&e.path);
                ui.label(&e.name);
                ui.colored_label(ACCENT, stars(t.rating));
                if let Some(c) = label_color(&t.label) { ui.colored_label(c, &t.label); }
            }
            ui.weak(&self.message);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() { acts.push(Act::Review(false)) }
                ui.weak("Arrow keys move   1–5 stars   0 clears   6–9 labels");
            });
        }));
        egui::CentralPanel::default().show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            if let Some(e) = self.current().cloned() { self.picture(ui, &e, PREVIEW, area) }
            // Load the neighbours early so flipping feels instant.
            for at in [self.cursor.wrapping_sub(1), self.cursor + 1] {
                if let Some(e) = self.shown.get(at).map(|&i| self.entries[i].clone()) { if can_show(e.kind) { self.thumbs.get(&e.path, PREVIEW); } }
            }
        });
    }
}
