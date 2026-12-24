//! The files themselves: thumbnails, details or a list.
use crate::act::Act;
use crate::app::{Bridge, Dialog, View};
use crate::draw::{self, Icon};
use crate::theme::{color, label_color};
use crate::thumbs::{has_thumbnail, Pic};
use bridgecraft_core::meta::Edit;
use bridgecraft_core::bin;
use bridgecraft_core::entry::{day, size_text, Entry, Kind, SortBy};
use bridgecraft_core::xmp::Tags;
use bridgecraft_core::library::Place;
use eframe::egui::{self, pos2, vec2, Align2, Button, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

/// All of a texture.
const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };
const GAP: f32 = 8.0;
const NAME: f32 = 13.0;
const SMALL: f32 = 12.0;
/// Two lines of `NAME` text.
const NAME_ROWS: f32 = 36.0;
const RATING_ROW: f32 = 22.0;
const LIST_ROW: f32 = 26.0;
pub const USUAL_WINDOW: f32 = 1360.0;

fn fit(size: Vec2, into: Rect) -> Rect {
    let s = (into.width() / size.x).min(into.height() / size.y);
    Rect::from_center_size(into.center(), size * s)
}

/// Text cut to `rows` lines, ending in "…" when it doesn't fit.
fn cut(ui: &Ui, text: &str, size: f32, tint: Color32, wide: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(size), tint, wide);
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    ui.painter().layout_job(job)
}

/// Shortens the middle of a name, so its ending stays readable.
pub fn middle(ui: &Ui, text: &str, size: f32, wide: f32) -> String {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), FontId::proportional(size), color::TEXT).size().x <= wide;
    if fits(text) { return text.to_owned() }
    let all: Vec<char> = text.chars().collect();
    let short = |keep: usize| -> String { all[..keep.div_ceil(2)].iter().chain(['…'].iter()).chain(&all[all.len() - keep / 2..]).collect() };
    let (mut low, mut high) = (0, all.len());
    while low + 1 < high { let mid = (low + high) / 2; if fits(&short(mid)) { low = mid } else { high = mid } }
    short(low)
}

/// The square at the top of a thumbnail, without the stars and name.
fn picture_cell(r: Rect) -> Rect { Rect::from_min_size(r.min, vec2(r.width(), r.width())) }

/// The system's icon at text size, or ours while there is none.
pub fn small_icon(ui: &Ui, system: Option<egui::TextureId>, ours: Icon, center: egui::Pos2, tint: Color32) {
    const SIDE: f32 = 18.0;
    match system {
        Some(t) => { ui.painter().image(t, Rect::from_center_size(center, vec2(SIDE, SIDE)), WHOLE, Color32::WHITE); }
        None => draw::icon(ui.painter(), ours, center, 16.0, tint),
    }
}

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Folder => Icon::Folder,
        Kind::Image | Kind::Raw | Kind::Layered => Icon::Picture,
        Kind::Video => Icon::Film,
        Kind::Audio => Icon::Sound,
        _ => Icon::Page,
    }
}

/// List columns that fit, left to right. The name takes what the rest leave.
fn columns(area: Rect) -> Vec<(&'static str, Option<SortBy>, Rect)> {
    const NAMES: f32 = 170.0;
    let mut room = area.width() - NAMES;
    let mut kept = vec![];
    for (name, by, wide) in [("Date modified", Some(SortBy::Modified), 104.0), ("Size", Some(SortBy::Size), 78.0), ("Type", Some(SortBy::Type), 150.0), ("Rating", None, 100.0)] {
        if room < wide { break }
        room -= wide;
        kept.push((name, by, wide));
    }
    let mut x = area.min.x + NAMES + room;
    let mut out = vec![("Name", Some(SortBy::Name), Rect::from_min_max(area.min, pos2(x - 8.0, area.max.y)))];
    for (name, by, wide) in kept {
        out.push((name, by, Rect::from_min_size(pos2(x, area.min.y), vec2(wide - 8.0, area.height()))));
        x += wide;
    }
    out
}

impl Bridge {
    /// Draws a picture, the system's icon for the file, or a card of our own.
    pub fn picture(&mut self, ui: &Ui, e: &Entry, size: u32, area: Rect) {
        let painter = ui.painter_at(area);
        if has_thumbnail(e.kind) {
            let mut coming = false;
            // Show a smaller version while the large one loads.
            let small = self.look.thumb;
            for s in if size > small { vec![size, small] } else { vec![size] } {
                match self.thumbs.get(&e.path, s) {
                    Pic::Ready(t) => {
                        painter.image(t.id(), fit(t.resolution_vec2(), area), WHOLE, Color32::WHITE);
                        return;
                    }
                    Pic::Loading => coming = true,
                    Pic::Failed => {}
                }
            }
            if coming { return }
        }
        let side = area.width().min(area.height());
        if let Some(icon) = self.thumbs.icon_of(e) {
            painter.image(icon, Rect::from_center_size(area.center(), vec2(side, side) * 0.8), WHOLE, Color32::WHITE);
        } else if e.kind == Kind::Folder {
            let side = side * 0.62;
            let r = Rect::from_center_size(area.center(), vec2(side, side * 0.7));
            painter.rect_filled(Rect::from_min_size(r.min - vec2(0.0, side * 0.08), vec2(side * 0.42, side * 0.2)), 4.0, Color32::from_rgb(120, 98, 74));
            painter.rect_filled(r, 5.0, Color32::from_rgb(160, 128, 92));
        } else {
            let ext = e.path.extension().map_or("FILE".into(), |x| x.to_string_lossy().to_uppercase());
            draw::card(&painter, area, e.kind, &ext);
        }
    }

    pub fn content(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.files.shown.is_empty() {
            ui.centered_and_justified(|ui| ui.weak(if self.files.entries.is_empty() { "Nothing here yet" } else { "No files match your filters" }));
            return;
        }
        if self.look.view == View::List { self.list_header(ui, acts) }
        let gap = if self.look.view == View::List { 0.0 } else { GAP };
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        let room = ui.available_width() - 14.0;
        // The slider sets the smallest width, which grows with the window so that a
        // big screen shows bigger pictures. Cells then stretch to fill the row.
        let least = self.look.cell * (ui.ctx().content_rect().width() / USUAL_WINDOW).clamp(0.6, 1.5);
        self.look.columns = if self.look.view == View::Thumbnails { (((room + GAP) / (least + GAP)) as usize).max(1) } else { 1 };
        let wide = (room + gap) / self.look.columns as f32 - gap;
        let cell = vec2(wide, match self.look.view {
            View::Thumbnails => wide + if self.look.captions { RATING_ROW + NAME_ROWS + 4.0 } else { 0.0 },
            View::Details => (self.look.cell * 0.45).max(84.0),
            View::List => LIST_ROW,
        });
        let rows = self.files.shown.len().div_ceil(self.look.columns);
        let mut scroll = egui::ScrollArea::vertical().id_salt(("files", self.look.view as u8)).auto_shrink(false);
        if std::mem::take(&mut self.look.reveal) {
            let row = (self.files.cursor / self.look.columns) as f32 * (cell.y + gap);
            scroll = scroll.vertical_scroll_offset((row - (ui.available_height() - cell.y) * 0.5).max(0.0));
        }
        scroll.show_rows(ui, cell.y, rows, |ui, range| for row in range {
            ui.horizontal(|ui| for at in row * self.look.columns..((row + 1) * self.look.columns).min(self.files.shown.len()) {
                self.item(ui, at, cell, acts);
            });
        });
    }

    fn list_header(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width() - 14.0, 22.0), Sense::hover());
        for (name, by, r) in columns(area.shrink2(vec2(6.0, 0.0))) {
            let on = by == Some(self.files.sort.0);
            let left = r.left_center() + vec2(if name == "Name" { 24.0 } else { 0.0 }, 0.0);
            let t = ui.painter().text(left, Align2::LEFT_CENTER, name, FontId::proportional(SMALL), if on { color::GOLD } else { color::MUTED });
            let Some(by) = by else { continue };
            if on { draw::icon(ui.painter(), if self.files.sort.1 { Icon::Down } else { Icon::Up }, t.right_center() + vec2(10.0, 0.0), 11.0, color::GOLD) }
            let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Sort by {name}")));
            if resp.clicked() { acts.push(Act::Sort(by, on && !self.files.sort.1)) }
        }
        ui.painter().hline(area.x_range(), area.max.y, Stroke::new(1.0, color::BORDER));
    }

    fn item(&mut self, ui: &mut Ui, at: usize, size: Vec2, acts: &mut Vec<Act>) {
        let e = self.files.entries[self.files.shown[at]].clone();
        let t = self.files.tags_of(&e.path);
        let on = self.files.selected.contains(&e.path);
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &e.name));
        if self.look.grid_lines {
            let line = Stroke::new(1.0, color::BORDER);
            if self.look.view == View::Thumbnails { ui.painter().rect_stroke(r.expand(GAP / 2.0), 0.0, line, StrokeKind::Middle); }
            else { ui.painter().hline(r.x_range(), r.max.y, line); }
        }
        match self.look.view {
            View::Thumbnails => self.cell_face(ui, &e, &t, on, r, acts),
            View::Details => self.details_face(ui, &e, &t, on, r, acts),
            View::List => { let icon = self.thumbs.icon_of(&e); list_face(ui, &e, &t, icon, r) }
        }
        // An outline marks the item, never a fill, so pictures keep their surroundings.
        let edge = if self.look.view == View::Thumbnails { picture_cell(r) } else { r };
        let outline = |r: Rect, wide, tint| { ui.painter().rect_stroke(r, 6.0, Stroke::new(wide, tint), StrokeKind::Inside); };
        if on { outline(edge, 2.0, color::GOLD) } else if resp.hovered() { outline(edge, 1.0, color::CONTROL) }
        if resp.has_focus() { outline(edge.shrink(if on { 3.0 } else { 0.0 }), 1.5, color::TEXT) }
        self.item_events(ui, at, on, resp.on_hover_text(&e.name), acts);
    }

    fn cell_face(&mut self, ui: &mut Ui, e: &Entry, t: &Tags, on: bool, r: Rect, acts: &mut Vec<Act>) {
        let square = picture_cell(r);
        ui.painter().rect_filled(square, 6.0, color::SURFACE);
        self.picture(ui, e, self.look.thumb, square.shrink(8.0));
        if !self.look.captions { return }
        let row = Rect::from_min_size(pos2(r.min.x + 6.0, square.max.y), vec2(r.width() - 12.0, RATING_ROW));
        rating_row(ui, e, t, on, row, acts);
        let name = cut(ui, &e.name, NAME, color::TEXT, row.width(), 2);
        ui.painter_at(r).galley(row.left_bottom(), name, color::TEXT);
    }

    fn details_face(&mut self, ui: &mut Ui, e: &Entry, t: &Tags, on: bool, r: Rect, acts: &mut Vec<Act>) {
        let side = r.height();
        self.picture(ui, e, self.look.thumb, Rect::from_min_size(r.min, vec2(side, side)).shrink(6.0));
        let left = r.min.x + side + 8.0;
        let wide = (r.max.x - left - 8.0).max(1.0);
        let p = ui.painter_at(r);
        let mut y = r.min.y + 7.0;
        let name = cut(ui, &e.name, NAME, color::TEXT, wide, 2);
        let high = name.size().y;
        p.galley(pos2(left, y), name, color::TEXT);
        y += high + 2.0;
        let mut facts = vec![e.type_name.clone()];
        if e.kind != Kind::Folder { facts.push(size_text(e.size)) }
        facts.extend(e.modified.and_then(day));
        facts.extend((!t.keywords.is_empty()).then(|| t.keywords.join(", ")));
        p.galley(pos2(left, y), cut(ui, &facts.join("   "), SMALL, color::MUTED, wide, 1), color::MUTED);
        rating_row(ui, e, t, on, Rect::from_min_size(pos2(left, y + 17.0), vec2(wide, RATING_ROW)), acts);
    }

    fn item_events(&mut self, ui: &Ui, at: usize, on: bool, resp: Response, acts: &mut Vec<Act>) {
        if resp.clicked() { acts.push(Act::Click(at, ui.input(|i| i.modifiers))) }
        if resp.double_clicked() { acts.push(Act::Pick(at)); acts.push(Act::Open) }
        if resp.secondary_clicked() && !on { acts.push(Act::Pick(at)) }
        resp.context_menu(|ui| {
            let files = self.files.has_files();
            if ui.button("Open").clicked() { acts.push(Act::Open); ui.close() }
            if self.can_review() && ui.button("Review full size").clicked() { acts.push(Act::Review(true)); ui.close() }
            ui.add_enabled_ui(files, |ui| {
                ui.menu_button("Open in", |ui| self.open_menu(ui, acts));
                if ui.button("Rename…").clicked() { acts.push(Act::Ask(Dialog::Rename)); ui.close() }
                ui.menu_button("Add to collection", |ui| self.collection_menu(ui, acts));
            });
            if matches!(self.history.place, Place::Collection(_)) && ui.button("Remove from collection").clicked() { acts.push(Act::TakeOut); ui.close() }
            ui.separator();
            if ui.add(Button::new(format!("Move to {}…", bin::NAME))).clicked() { acts.push(Act::Ask(Dialog::Bin)); ui.close() }
        });
    }
}

/// The label and rating. On a selected file every star can be clicked.
fn rating_row(ui: &mut Ui, e: &Entry, t: &Tags, on: bool, row: Rect, acts: &mut Vec<Act>) {
    if e.kind == Kind::Folder { return }
    let dot = label_color(&t.label);
    if let Some(c) = dot { ui.painter().circle_filled(row.right_center() - vec2(6.0, 0.0), 5.0, c); }
    if !on {
        if t.rating < 0 { ui.painter().text(row.left_center(), Align2::LEFT_CENTER, "Rejected", FontId::proportional(SMALL), color::REJECTED); }
        else { draw::stars(ui.painter(), row.left_center(), t.rating, color::GOLD) }
        return;
    }
    // A child of its own, so the next item isn't pushed along.
    let mut over = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    rating_buttons(&mut over, t.rating, acts);
}

pub fn rating_buttons(ui: &mut Ui, rating: i8, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.x = 0.0;
    if draw::no_star_button(ui, rating).clicked() { acts.push(Act::Tag(Edit::Rating(if rating == 0 { -1 } else { 0 }))) }
    for n in 1..=5 {
        if draw::star_button(ui, n, rating >= n, color::GOLD).clicked() { acts.push(Act::Tag(Edit::Rating(if rating == n { 0 } else { n }))) }
    }
}

fn list_face(ui: &Ui, e: &Entry, t: &Tags, icon: Option<egui::TextureId>, r: Rect) {
    for (name, _, c) in columns(r.shrink2(vec2(6.0, 0.0))) {
        let write = |x: f32, text: &str, tint| {
            let g = cut(ui, text, NAME, tint, c.max.x - x, 1);
            ui.painter().galley(pos2(x, c.center().y - g.size().y / 2.0), g, tint);
        };
        match name {
            "Name" => {
                small_icon(ui, icon, kind_icon(e.kind), pos2(c.min.x + 9.0, c.center().y), color::MUTED);
                write(c.min.x + 24.0, &e.name, color::TEXT);
            }
            "Type" => write(c.min.x, &e.type_name, color::MUTED),
            "Size" => if e.kind != Kind::Folder { write(c.min.x, &size_text(e.size), color::MUTED) },
            "Date modified" => write(c.min.x, &e.modified.and_then(day).unwrap_or_default(), color::MUTED),
            _ => {
                if let Some(l) = label_color(&t.label) { ui.painter().circle_filled(c.right_center() - vec2(8.0, 0.0), 5.0, l); }
                if t.rating < 0 { write(c.min.x, "Rejected", color::REJECTED) } else { draw::stars(ui.painter(), c.left_center(), t.rating, color::GOLD) }
            }
        }
    }
}
