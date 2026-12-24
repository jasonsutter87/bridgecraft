//! The window's layout, and the panels on either side of the files.
use crate::app::{color, count, Act, Bridge, Dialog};
use crate::bars::outlined;
use crate::draw::{self, Icon};
use bridgecraft_core::meta::Edit;
use crate::thumbs::{can_show, PREVIEW};
use crate::views::{middle, rating_buttons, small_icon};
use bridgecraft_core::entry::{moment, size_text, Entry, Kind};
use bridgecraft_core::facts::{named, Facts};
use bridgecraft_core::filter::Facet;
use bridgecraft_core::library::Place;
use eframe::egui::{self, pos2, vec2, Align, Align2, Button, Color32, FontId, Frame, Label, Layout, Margin, Panel, Response, RichText, Sense, Stroke, StrokeKind, Ui};
use std::path::{Path};

/// Standard colour words, so other apps that match labels by text agree.
pub const LABELS: [(&str, Color32); 5] = [
    ("Red", Color32::from_rgb(214, 72, 66)), ("Yellow", Color32::from_rgb(222, 178, 52)),
    ("Green", Color32::from_rgb(86, 168, 92)), ("Blue", Color32::from_rgb(74, 134, 214)),
    ("Purple", Color32::from_rgb(150, 100, 200)),
];

pub fn label_color(name: &str) -> Option<Color32> {
    if name.is_empty() { return None }
    Some(LABELS.iter().find(|l| l.0 == name).map_or(Color32::GRAY, |l| l.1))
}

/// How a filter value reads on screen.
pub fn facet_text(f: Facet, value: &str) -> String {
    match (f, value) {
        (Facet::Rating, "-1") => "Rejected".into(),
        (Facet::Rating, "0") => "No rating".into(),
        (Facet::Rating, n) => count(n.parse().unwrap_or(0), "star"),
        (Facet::Label, "") => "No label".into(),
        (_, v) => v.into(),
    }
}

pub fn place_name(p: &Path) -> String { p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned()) }

/// A panel a little lighter than the gaps around it, so it reads as its own block.
fn block(pad: Margin) -> Frame { Frame::new().fill(color::PANEL).corner_radius(6).inner_margin(pad).outer_margin(2) }

/// One tab. The one in use has a gold line under it.
fn tab(ui: &mut Ui, name: &str, on: bool) -> Response {
    let r = ui.add(Button::selectable(false, egui::RichText::new(name).color(if on { color::TEXT } else { color::MUTED })).truncate());
    if on { ui.painter().hline(r.rect.shrink2(vec2(4.0, 0.0)).x_range(), r.rect.max.y + 1.0, Stroke::new(2.0, color::GOLD)); }
    r
}

fn tabs(ui: &mut Ui, names: &[&str], at: &mut usize) {
    ui.horizontal(|ui| for (i, n) in names.iter().enumerate() { if tab(ui, n, *at == i).clicked() { *at = i } });
    ui.add_space(6.0);
}

/// A thin line around a group of things.
fn bordered() -> Frame { Frame::new().stroke(Stroke::new(1.0, color::BORDER)).corner_radius(4).inner_margin(Margin::symmetric(6, 4)) }

/// One line of metadata: a grey name on the right of its column, then the value.
/// A long value is shortened, never allowed to widen the panel; pointing at it
/// shows all of it.
fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        let names = (ui.available_width() * 0.36).clamp(74.0, 110.0);
        ui.allocate_ui_with_layout(vec2(names, 16.0), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(names);
            ui.add(Label::new(RichText::new(name).size(12.5).weak()).truncate());
        });
        ui.add(Label::new(RichText::new(value).size(12.5)).truncate());
    });
}

impl Bridge {
    pub fn panels(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const PAD: Margin = Margin::same(8);
        /// The files never get less than this.
        const CENTER: f32 = 390.0;
        const MIN_LEFT: f32 = 180.0;
        const MIN_RIGHT: f32 = 230.0;
        let wide = ui.available_width();
        let bar = |name| Panel::top(name).frame(block(Margin::symmetric(8, 3))).show_separator_line(false);
        let side = |p: Panel| p.frame(Frame::NONE).show_separator_line(false).resizable(true);
        bar("menus").show(ui, |ui| self.menu_bar(ui, acts));
        bar("path").show(ui, |ui| self.path_row(ui, acts));
        if self.left_open {
            let most = (wide - CENTER - MIN_RIGHT).clamp(MIN_LEFT, 420.0);
            side(Panel::left("left")).default_size((wide * 0.1).max(200.0)).size_range(MIN_LEFT..=most).show(ui, |ui| {
                self.half(ui, "left_top", 0.52, |b, ui| {
                    tabs(ui, &["Favorites", "Folders"], &mut b.left_top);
                    egui::ScrollArea::both().id_salt(("places", b.left_top)).auto_shrink(false).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if b.left_top == 0 { b.favorites(ui, acts) } else { let h = b.home.clone(); b.folder(ui, &h, acts) }
                    });
                });
                egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
                    tabs(ui, &["Collections", "Filter"], &mut self.left_bottom);
                    if self.left_bottom == 1 { Panel::bottom("filter_bar").frame(Frame::NONE).show_separator_line(false).show(ui, |ui| self.filter_bar(ui)); }
                    let frame = if self.left_bottom == 1 { bordered() } else { Frame::NONE };
                    frame.show(ui, |ui| egui::ScrollArea::vertical().id_salt(("filter", self.left_bottom)).min_scrolled_height(0.0).auto_shrink(false).show(ui, |ui| {
                        if self.left_bottom == 1 { self.filters(ui) } else { self.collections(ui, acts) }
                    }));
                });
            });
        }
        if self.right_open {
            let left = if self.left_open { MIN_LEFT + 25.0 } else { 0.0 };
            let most = (wide - CENTER - left).clamp(MIN_RIGHT, 900.0);
            side(Panel::right("right")).default_size(wide * 0.28).size_range(MIN_RIGHT..=most).show(ui, |ui| {
                self.half(ui, "right_top", 0.55, |b, ui| b.preview(ui, acts));
                egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
                    tabs(ui, &["Metadata", "Keywords"], &mut self.right_bottom);
                    // With room to spare, only the properties scroll, inside their own box.
                    const ROOMY: f32 = 260.0;
                    if self.right_bottom == 0 && ui.available_height() > ROOMY { return self.metadata(ui, acts, true) }
                    egui::ScrollArea::vertical().id_salt(("info", self.right_bottom)).min_scrolled_height(0.0).auto_shrink(false).show(ui, |ui| {
                        if self.right_bottom == 0 { self.metadata(ui, acts, false) } else { self.keywords(ui, acts) }
                    });
                });
            });
        }
        egui::CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
            Panel::bottom("status").frame(block(Margin::symmetric(8, 3))).show_separator_line(false).exact_size(36.0).show(ui, |ui| self.status(ui, acts));
            egui::CentralPanel::default().frame(block(PAD)).show(ui, |ui| {
                self.header(ui, acts);
                ui.add_space(6.0);
                self.content(ui, acts);
            });
        });
    }

    /// The upper block of a side column. The edge below it can be dragged.
    fn half(&mut self, ui: &mut Ui, name: &str, share: f32, add: impl FnOnce(&mut Self, &mut Ui)) {
        const LEAST: f32 = 120.0;
        let high = ui.available_height();
        Panel::top(name.to_owned()).frame(block(Margin::same(8))).show_separator_line(false).resizable(true)
            .default_size(high * share).size_range(LEAST..=(high - LEAST).max(LEAST)).show(ui, |ui| add(self, ui));
    }

    /// Names what is shown, with the most used actions beside it.
    fn header(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let name = match &self.place { Place::Folder(p) => place_name(p), Place::Collection(n) => n.clone() };
        let files = self.selection().any(|e| e.kind != Kind::Folder);
        ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled(self.can_review(), Button::new("Review")).on_hover_text("Full-size view. Space").clicked() { acts.push(Act::Review(true)) }
            if ui.add_enabled(files, Button::new("Rename…")).clicked() { acts.push(Act::Ask(Dialog::Rename)) }
            ui.add_enabled_ui(files, |ui| ui.menu_button("Open in", |ui| self.open_menu(ui, acts)));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| tab(ui, &name, true));
        }));
    }

    fn preview(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const CAPTION: f32 = 22.0;
        tabs(ui, &["Preview"], &mut 0);
        let (area, r) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let Some(e) = self.current().cloned() else {
            ui.painter().text(area.center(), Align2::CENTER_CENTER, "Select a file to preview it", FontId::proportional(13.0), color::MUTED);
            return;
        };
        let (top, bottom) = area.split_top_bottom_at_y(area.max.y - CAPTION);
        self.picture(ui, &e, PREVIEW, top);
        ui.painter().text(bottom.center(), Align2::CENTER_CENTER, middle(ui, &e.name, 13.0, bottom.width()), FontId::proportional(13.0), color::TEXT);
        let tip = if self.can_review() { format!("{}\nClick to view full size", e.name) } else { e.name };
        if r.on_hover_text(tip).clicked() { acts.push(Act::Review(true)) }
    }

    fn favorites(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (icon, p) in self.standard.clone() { self.place_row(ui, icon, &p, acts) }
        if !self.library.favorites.is_empty() { ui.separator(); }
        for p in self.library.favorites.clone() { self.place_row(ui, Icon::Folder, &p, acts) }
        if let Place::Folder(p) = &self.place {
            if !self.standard.iter().any(|s| s.1 == *p) && !self.library.favorites.contains(p) {
                ui.add_space(6.0);
                if ui.button("Add this folder").clicked() { acts.push(Act::Favorite(p.clone())) }
            }
        }
    }

    /// A folder with its icon. The whole row is the button.
    fn place_row(&mut self, ui: &mut Ui, icon: Icon, p: &Path, acts: &mut Vec<Act>) {
        let here = self.place == Place::Folder(p.to_path_buf());
        let name = place_name(p);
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
            let kids = self.tree.entry(p.to_path_buf()).or_insert_with(|| {
                bridgecraft_core::entry::scan(p).unwrap_or_default().into_iter()
                    .filter(|e| e.kind == Kind::Folder && e.path.extension().is_none_or(|x| x != "app")).map(|e| e.path).collect()
            }).clone();
            for k in kids { self.folder(ui, &k, acts) }
        });
    }

    fn filters(&mut self, ui: &mut Ui) {
        const INDENT: f32 = 20.0;
        for (i, f) in Facet::ALL.into_iter().enumerate() {
            let title = match f {
                Facet::Label => "Labels", Facet::Rating => "Ratings", Facet::Type => "File type", Facet::Keyword => "Keywords", Facet::Copyright => "Copyright",
                Facet::Created => "Date created", Facet::Modified => "Date modified", Facet::Orientation => "Orientation", Facet::Aspect => "Aspect ratio",
            };
            if i > 0 { ui.separator(); }
            let open = matches!(f, Facet::Label | Facet::Rating | Facet::Type);
            egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(open).show_unindented(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(INDENT);
                    ui.vertical(|ui| {
                        if self.counts.get(&f).is_none_or(Vec::is_empty) { ui.weak("None here"); }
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
        for (value, n) in self.counts.get(&f).into_iter().flatten() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let mut on = self.filter.has(f, value);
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
        if let Some(v) = flip { self.filter.toggle(f, &v); self.refilter() }
    }

    pub fn clear_filter(&mut self) { self.filter.clear(); self.refilter() }

    fn filter_bar(&mut self, ui: &mut Ui) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.add_enabled_ui(!self.filter.is_empty(), |ui| draw::icon_button(ui, Icon::Clear, false, "Clear filters")).inner.clicked() { self.clear_filter() }
            if draw::icon_button(ui, Icon::Pin, self.keep_filter, "Keep filters when changing folder").clicked() { self.keep_filter = !self.keep_filter }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let all = outlined(ui, |ui| ui.checkbox(&mut self.filter.all_keywords, RichText::new("All keywords").size(13.0)));
                if all.on_hover_text("Files must have every checked keyword, not just one").changed() { self.refilter() }
            });
        });
    }

    fn collections(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        for (n, files) in &self.library.collections {
            let here = self.place == Place::Collection(n.clone());
            let r = wide_row(ui, (Icon::Collection, None), n, &files.len().to_string(), here).on_hover_text(n);
            if r.clicked() { acts.push(Act::Go(Place::Collection(n.clone()))) }
            r.context_menu(|ui| {
                if ui.button("Delete collection").on_hover_text("Your files stay where they are").clicked() { acts.push(Act::DeleteCollection(n.clone())); ui.close() }
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.new_collection).hint_text("New collection").desired_width((ui.available_width() - 70.0).max(60.0)));
            if ui.add_enabled(!self.new_collection.trim().is_empty(), egui::Button::new("Create")).clicked() {
                acts.push(Act::NewCollection(std::mem::take(&mut self.new_collection)));
            }
        });
        ui.weak("Starts with the files you have selected.");
    }

    fn metadata(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, roomy: bool) {
        let Some(e) = self.current().cloned() else { ui.weak("Nothing selected"); return };
        let t = self.tags_of(&e.path);
        if e.kind != Kind::Folder {
            ui.horizontal(|ui| {
                rating_buttons(ui, t.rating, acts);
                ui.add_space(6.0);
                if ui.selectable_label(t.rating == -1, "Reject").clicked() { acts.push(Act::Tag(Edit::Rating(if t.rating == -1 { 0 } else { -1 }))) }
            });
            ui.horizontal(|ui| for (name, color) in LABELS {
                let (r, resp) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, t.label == name, name));
                ui.painter().rect_filled(r, 4.0, color);
                if t.label == name { ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside); }
                if resp.on_hover_text(name).clicked() { acts.push(Act::Tag(Edit::Label(if t.label == name { String::new() } else { name.into() }))) }
            });
            if self.selected.len() > 1 { ui.weak(format!("Changes apply to all {} selected.", self.selected.len())); }
            ui.add_space(4.0);
        }
        let unread = Facts::default();
        let f = self.facts.get(&e.path).unwrap_or(&unread);
        if e.kind != Kind::Folder { summary(ui, &e, f) }
        if !roomy { return groups(ui, &e, f, &t.keywords) }
        bordered().show(ui, |ui| egui::ScrollArea::vertical().id_salt("properties").auto_shrink(false).show(ui, |ui| groups(ui, &e, f, &t.keywords)));
    }

    fn keywords(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(e) = self.current().cloned() else { ui.weak("Select files to add keywords"); return };
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.new_keyword).hint_text("Add a keyword").desired_width((ui.available_width() - 60.0).clamp(60.0, 240.0)));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Add").clicked() || enter) && !self.new_keyword.trim().is_empty() {
                acts.push(Act::Tag(Edit::AddKeyword(std::mem::take(&mut self.new_keyword).trim().into())));
            }
        });
        ui.horizontal_wrapped(|ui| for k in self.tags_of(&e.path).keywords {
            if ui.add(Button::new(format!("{k}  ×")).truncate()).on_hover_text(format!("Remove {k}")).clicked() { acts.push(Act::Tag(Edit::RemoveKeyword(k))) }
        });
        if self.selected.len() > 1 { ui.weak(format!("Changes apply to all {} selected.", self.selected.len())); }
    }

    pub fn review_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        egui::Panel::bottom("review").show(ui, |ui| ui.horizontal(|ui| {
            if let Some(e) = self.current().cloned() {
                let t = self.tags_of(&e.path);
                ui.label(middle(ui, &e.name, 14.0, 340.0)).on_hover_text(&e.name);
                ui.colored_label(color::GOLD, facet_text(Facet::Rating, &t.rating.to_string()));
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

/// A row across the whole panel, highlighted when it is the current one.
fn wide_row(ui: &mut Ui, (icon, system): (Icon, Option<egui::TextureId>), name: &str, note: &str, here: bool) -> Response {
    const HIGH: f32 = 25.0;
    let wide = ui.available_width().max(80.0);
    let (r, resp) = ui.allocate_exact_size(vec2(wide, HIGH), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, name));
    if here || resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, 4.0, if here { color::TEAL } else { color::BORDER }); }
    let quiet = if here { Color32::WHITE } else { color::MUTED };
    small_icon(ui, system, icon, pos2(r.min.x + 13.0, r.center().y), quiet);
    let note = ui.painter().text(r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, note, FontId::proportional(12.0), quiet);
    let left = r.min.x + 26.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), FontId::proportional(13.5), if here { Color32::WHITE } else { color::TEXT });
    job.wrap = egui::text::TextWrapping::truncate_at_width((note.min.x - left - 4.0).max(1.0));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(left, r.center().y - g.size().y / 2.0), g, color::TEXT);
    resp
}

fn dpi_text(d: [f64; 2]) -> String {
    let (x, y) = (d[0].round(), d[1].round());
    if x == y { format!("{x} ppi") } else { format!("{x} × {y} ppi") }
}

/// Two small boxes: how the picture was taken, and what it is. A dash means the
/// file doesn't say.
fn summary(ui: &mut Ui, e: &Entry, f: &Facts) {
    let cell = |ui: &mut Ui, value: Option<String>, tip: &str| {
        ui.add(Label::new(RichText::new(value.as_deref().unwrap_or("–")).size(12.5)).truncate()).on_hover_text(tip);
    };
    let shot = |name| named(&f.camera, name).map(str::to_owned);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
        ui.columns(2, |c| {
            bordered().show(&mut c[0], |ui| {
                ui.set_min_width(ui.available_width());
                for (a, b) in [("Aperture", "Shutter"), ("Exposure bias", "ISO"), ("Focal length", "White balance")] {
                    ui.columns(2, |c| {
                        let iso = |n| if n == "ISO" { shot(n).map(|v| format!("ISO {v}")) } else { shot(n) };
                        cell(&mut c[0], shot(a), a);
                        cell(&mut c[1], iso(b), b);
                    });
                }
            });
            bordered().show(&mut c[1], |ui| {
                ui.set_min_width(ui.available_width());
                cell(ui, f.size.map(|[w, h]| format!("{w} × {h}")), "Width and height in pixels");
                ui.columns(2, |c| {
                    cell(&mut c[0], Some(size_text(e.size)), "File size");
                    cell(&mut c[1], f.dpi.map(dpi_text), "Resolution");
                });
                let color: Vec<&str> = f.mode.into_iter().chain(f.profile.as_deref()).collect();
                cell(ui, (!color.is_empty()).then(|| color.join(", ")), "Color mode and profile");
            });
        });
    });
    ui.add_space(4.0);
}

/// Everything known about a file, in groups that fold.
fn groups(ui: &mut Ui, e: &Entry, f: &Facts, keywords: &[String]) {
    const CM: f64 = 2.54;
    ui.spacing_mut().item_spacing.y = 4.0;
    let group = |ui: &mut Ui, title: &str, rows: &[(&str, Option<String>)]| {
        if rows.iter().all(|r| r.1.is_none()) { return }
        egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(true).show_unindented(ui, |ui| {
            for (name, value) in rows { if let Some(v) = value { fact(ui, name, v) } }
        });
    };
    let printed = f.size.zip(f.dpi).map(|(s, d)| [s[0] as f64 / d[0], s[1] as f64 / d[1]]);
    group(ui, "File properties", &[
        ("Name", Some(e.name.clone())),
        ("Type", Some(e.type_name.clone())),
        ("Date taken", f.taken.clone()),
        ("File created", e.created.and_then(moment)),
        ("File modified", e.modified.and_then(moment)),
        ("File size", (e.kind != Kind::Folder).then(|| size_text(e.size))),
        ("Dimensions", f.size.map(|[w, h]| format!("{w} × {h} pixels"))),
        ("In inches", printed.map(|[w, h]| format!("{w:.1} × {h:.1} in"))),
        ("In centimeters", printed.map(|[w, h]| format!("{:.1} × {:.1} cm", w * CM, h * CM))),
        ("Resolution", f.dpi.map(dpi_text)),
        ("Bit depth", f.bits.map(|b| format!("{b} bits per channel"))),
        ("Color mode", f.mode.map(str::to_owned)),
        ("Color profile", f.profile.clone()),
        ("Folder", e.path.parent().map(|d| d.display().to_string())),
    ]);
    let copy = |list: &[(&'static str, String)]| list.iter().map(|(n, v)| (*n, Some(v.clone()))).collect::<Vec<_>>();
    let mut credits = copy(&f.credits);
    credits.push(("Keywords", (!keywords.is_empty()).then(|| keywords.join(", "))));
    group(ui, "Title and credits", &credits);
    group(ui, "Camera", &copy(&f.camera));
}
