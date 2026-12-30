//! The files themselves: thumbnails, details or a list. The map has its own file.
use crate::act::{Act, rate};
use crate::app::{Bridge, View};
use crate::bars::sort_label;
use crate::lang::t;
use crate::tr;
use crate::commands::Command;
use crate::draw::{self, Icon};
use crate::text::{keyword_line, type_words};
use crate::theme::{color, label_color};
use crate::thumbs::{Pic, THUMB};
use crate::widgets::{small_icon, WHOLE};
use bridgecraft_core::drives::State;
use bridgecraft_core::library::Place;
use bridgecraft_core::meta::Edit;
use crate::text::size_words;
use bridgecraft_core::entry::{day, Entry, Kind, SortBy};
use bridgecraft_core::xmp::Tags;
use bridgecraft_core::pictures::has_thumbnail;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

pub const GAP: f32 = 8.0;
pub const NAME: f32 = 13.0;
const SMALL: f32 = 12.0;
/// Two lines of `NAME` text.
pub const NAME_ROWS: f32 = 36.0;
pub const RATING_ROW: f32 = 22.0;
const LIST_ROW: f32 = 26.0;
/// Room for the icon before a name in the list.
const NAME_INSET: f32 = 24.0;
/// The scroll bar and its margin.
pub const SCROLL_BAR: f32 = 14.0;
pub const USUAL_WINDOW: f32 = 1360.0;

pub fn fit(size: Vec2, into: Rect) -> Rect {
    let s = (into.width() / size.x).min(into.height() / size.y);
    Rect::from_center_size(into.center(), size * s)
}

/// What a pointer and a screen reader are told about a file.
pub fn told(e: &Entry) -> String {
    if e.offline { tr!("{name}, offline", name = e.name) } else if e.online_only { tr!("{name}, online only", name = e.name) } else if is_away(e) { format!("{}, {}", e.name, type_midway(&e.type_name)) } else { e.name.clone() }
}

/// A drive that can't be used now is greyed.
fn is_away(e: &Entry) -> bool { matches!(e.drive, Some(State::NotReady | State::Slow)) }
fn name_tint(e: &Entry) -> Color32 { if is_away(e) { color::MUTED } else { color::TEXT } }

/// Text cut to `rows` lines, ending in "…" when it doesn't fit.
pub fn cut(ui: &Ui, text: &str, size: f32, tint: Color32, wide: f32, rows: usize) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), FontId::proportional(size), tint, wide);
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = rows == 1;
    ui.painter().layout_job(job)
}

/// "JPG", for a card.
/// English goes on in small letters after a name. Other languages keep their own capitals.
fn type_midway(name: &str) -> String { let words = type_words(name); if words == name { words.to_lowercase() } else { words } }

fn ending(e: &Entry) -> String { e.path.extension().map_or_else(|| t("FILE").into(), |x| x.to_string_lossy().to_uppercase()) }

/// The square at the top of a thumbnail, without the stars and name.
fn picture_cell(r: Rect) -> Rect { Rect::from_min_size(r.min, vec2(r.width(), r.width())) }

fn kind_icon(kind: Kind) -> Icon {
    match kind {
        Kind::Folder => Icon::Folder,
        Kind::Image | Kind::Raw | Kind::Layered => Icon::Picture,
        Kind::Video => Icon::Film,
        Kind::Audio => Icon::Sound,
        _ => Icon::Page,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Column { Name, Modified, Size, Type, Rating }

impl Column {
    /// There is no sorting by rating.
    fn sorts(self) -> Option<SortBy> {
        match self {
            Column::Name => Some(SortBy::Name), Column::Modified => Some(SortBy::Modified),
            Column::Size => Some(SortBy::Size), Column::Type => Some(SortBy::Type), Column::Rating => None,
        }
    }
    fn title(self) -> &'static str { self.sorts().map_or_else(|| t("Rating"), sort_label) }
}

/// List columns that fit, left to right. The name takes what the rest leave.
fn columns(area: Rect) -> Vec<(Column, Rect)> {
    const NAMES: f32 = 170.0;
    let mut room = area.width() - NAMES;
    let mut kept = vec![];
    for (column, wide) in [(Column::Modified, 104.0), (Column::Size, 78.0), (Column::Type, 150.0), (Column::Rating, 100.0)] {
        if room < wide { break }
        room -= wide;
        kept.push((column, wide));
    }
    let mut x = area.min.x + NAMES + room;
    let mut out = vec![(Column::Name, Rect::from_min_max(area.min, pos2(x - 8.0, area.max.y)))];
    for (column, wide) in kept {
        out.push((column, Rect::from_min_size(pos2(x, area.min.y), vec2(wide - 8.0, area.height()))));
        x += wide;
    }
    out
}

impl Bridge {
    /// Draws a picture, the system's icon for the file, or a card of our own.
    pub fn picture(&mut self, ui: &Ui, e: &Entry, size: u32, area: Rect) {
        let painter = ui.painter_at(area);
        if e.online_only { return self.picture_away(&painter, e, area) }
        if e.drive.is_some() {
            let side = area.width().min(area.height()) * 0.4;
            return draw::icon(&painter, Icon::Drive, area.center(), side, if is_away(e) { color::BORDER } else { color::MUTED });
        }
        if has_thumbnail(&e.path, e.kind) {
            let mut coming = false;
            // Show a smaller version while the large one loads.
            let small = self.look.thumb;
            for s in if size > small { vec![size, small] } else { vec![size] } {
                match self.thumbs.get_entry(e, s) {
                    Pic::Ready(t) => {
                        painter.image(t.id(), fit(t.resolution_vec2(), area), WHOLE, Color32::WHITE);
                        return;
                    }
                    Pic::Loading => coming = true,
                    Pic::Failed | Pic::Pieces(..) => {}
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
            draw::card(&painter, area, e.kind, &ending(e));
        }
    }

    /// The mark for a file that isn't on this computer or whose drive isn't there, with the picture we had
    /// before it went away, or the one in the catalog, or else a card.
    fn picture_away(&mut self, painter: &egui::Painter, e: &Entry, area: Rect) {
        const WORDS: f32 = 96.0;
        const HIGH: f32 = 20.0;
        const SIDE: f32 = 16.0;
        let roomy = area.width() >= WORDS + SIDE && area.height() >= WORDS;
        let (top, row) = if roomy { area.split_top_bottom_at_y(area.max.y - HIGH) } else { (area, area) };
        let (words, icon) = if e.offline { (t("Offline"), Icon::Drive) } else { (t("Online only"), Icon::Cloud) };
        let known = self.catalog.picture(&e.path).filter(|_| e.offline).cloned();
        let known = known.and_then(|p| if let Pic::Ready(t) = self.thumbs.get(&p, THUMB) { Some(t.clone()) } else { None });
        if let Some(t) = known.as_ref().or_else(|| self.thumbs.had(&e.path)) { painter.image(t.id(), fit(t.resolution_vec2(), top), WHOLE, Color32::WHITE); }
        else { draw::card(painter, top, e.kind, &ending(e)) }
        if roomy {
            let g = painter.layout_no_wrap(words.into(), FontId::proportional(SMALL), color::MUTED);
            let left = row.center().x - (SIDE + 5.0 + g.size().x) / 2.0;
            draw::icon(painter, icon, pos2(left + SIDE / 2.0, row.center().y), SIDE, color::MUTED);
            painter.galley(pos2(left + SIDE + 5.0, row.center().y - g.size().y / 2.0), g, color::MUTED);
        } else {
            let at = area.right_bottom() - vec2(10.0, 10.0);
            painter.circle(at, 10.0, color::BG, Stroke::new(1.0, color::CONTROL));
            draw::icon(painter, icon, at, 14.0, color::TEXT);
        }
    }

    pub fn content(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.files.shown.is_empty() {
            let empty = if self.files.entries.is_empty() { t("Nothing here yet") } else { t("No files match your filters") };
            let text = self.opening_text().or_else(|| self.nothing_like_that()).or_else(|| self.nothing_for_timeline()).unwrap_or_else(|| empty.into());
            let Some(page) = self.open.settings.filter(|_| self.open.opening.is_none()) else { ui.centered_and_justified(|ui| ui.weak(text)); return };
            ui.add_space(ui.available_height() * 0.4);
            ui.vertical_centered(|ui| {
                ui.weak(text);
                ui.add_space(8.0);
                if ui.button(t("Open System Settings")).clicked() { acts.push(Act::AllowFolder(page)) }
            });
            return;
        }
        if self.look.view == View::Map { return self.map_view(ui, acts) }
        if self.look.view == View::Timeline { return self.timeline_view(ui, acts) }
        if self.look.view == View::Filmstrip { return self.filmstrip_view(ui, acts) }
        if self.look.view == View::List { self.list_header(ui, acts) }
        let gap = if self.look.view == View::List { 0.0 } else { GAP };
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        let room = ui.available_width() - SCROLL_BAR;
        // The slider sets the smallest width, which grows with the window so that a
        // big screen shows bigger pictures. Cells then stretch to fill the row.
        let least = self.look.cell * (ui.ctx().content_rect().width() / USUAL_WINDOW).clamp(0.6, 1.5);
        self.look.columns = if self.look.view == View::Thumbnails { (((room + GAP) / (least + GAP)) as usize).max(1) } else { 1 };
        let wide = (room + gap) / self.look.columns as f32 - gap;
        let cell = vec2(wide, match self.look.view {
            View::Thumbnails => wide + if self.look.captions { RATING_ROW + NAME_ROWS + 4.0 } else { 0.0 },
            View::Details => (self.look.cell * 0.45).max(84.0),
            View::List | View::Filmstrip | View::Map | View::Timeline => LIST_ROW,
        });
        let rows = self.files.shown.len().div_ceil(self.look.columns);
        let mut scroll = egui::ScrollArea::vertical().id_salt(("files", self.look.view as u8)).auto_shrink(false);
        if std::mem::take(&mut self.look.reveal) {
            let row = (self.files.cursor / self.look.columns) as f32 * (cell.y + gap);
            scroll = scroll.vertical_scroll_offset((row - (ui.available_height() - cell.y) * 0.5).max(0.0));
        }
        scroll.show_rows(ui, cell.y, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| for at in row * self.look.columns..((row + 1) * self.look.columns).min(self.files.shown.len()) {
                    self.item(ui, at, cell, acts);
                });
            }
            self.drag_on(ui, acts);
        });
    }

    fn list_header(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width() - SCROLL_BAR, 22.0), Sense::hover());
        for (column, r) in columns(area.shrink2(vec2(6.0, 0.0))) {
            let (name, by) = (column.title(), column.sorts());
            let on = by == Some(self.files.sort.0);
            let left = r.left_center() + vec2(if column == Column::Name { NAME_INSET } else { 0.0 }, 0.0);
            let t = ui.painter().text(left, Align2::LEFT_CENTER, name, FontId::proportional(SMALL), if on { color::GOLD } else { color::MUTED });
            let Some(by) = by else { continue };
            if on { draw::icon(ui.painter(), if self.files.sort.1 { Icon::Down } else { Icon::Up }, t.right_center() + vec2(10.0, 0.0), 11.0, color::GOLD) }
            let resp = ui.interact(r, ui.scope_id().with(("column", column as u8)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Sort by {name}", name)));
            if resp.clicked() { acts.push(Act::Sort(by, on && !self.files.sort.1)) }
        }
        ui.painter().hline(area.x_range(), area.max.y, Stroke::new(1.0, color::BORDER));
    }

    pub fn item(&mut self, ui: &mut Ui, at: usize, size: Vec2, acts: &mut Vec<Act>) {
        let e = self.files.entries[self.files.shown[at]].clone();
        let tags = self.files.tags_to_show(&e.path);
        let on = self.files.selected.contains(&e.path);
        // The filmstrip slides, and has its own way to pick up a file.
        let drag = self.can_drag() && self.look.view != View::Filmstrip;
        let folder = self.folder_of(&e);
        let grid = self.in_squares();
        let (r, resp) = ui.allocate_exact_size(size, if drag { Sense::click_and_drag() } else { Sense::click() });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, told(&e)));
        if self.look.grid_lines {
            let line = Stroke::new(1.0, color::BORDER);
            if grid { ui.painter().rect_stroke(r.expand(GAP / 2.0), 0.0, line, StrokeKind::Middle); }
            else { ui.painter().hline(r.x_range(), r.max.y, line); }
        }
        match self.look.view {
            View::Thumbnails | View::Filmstrip => self.cell_face(ui, &e, &tags, on, r, acts),
            View::Details => self.details_face(ui, &e, &tags, on, r, acts),
            View::List | View::Map | View::Timeline => { let icon = self.thumbs.icon_of(&e); list_face(ui, &e, &tags, icon, r, folder.as_deref()) }
        }
        self.outline(ui, if grid { picture_cell(r) } else { r }, on, &resp);
        if drag { self.dragging(ui, at, on, &e, r, &resp, acts) }
        self.item_events(ui, at, on, resp.on_hover_text(match &folder { Some(f) => format!("{}\n{}", told(&e), tr!("in {folder}", folder = f)), None => told(&e) }), acts);
    }

    /// Whether each file is a square with its name below, one beside the other.
    fn in_squares(&self) -> bool { matches!(self.look.view, View::Thumbnails | View::Filmstrip) }

    /// Dragging files to another place in the view, with a line where they would go.
    #[allow(clippy::too_many_arguments)]
    fn dragging(&mut self, ui: &Ui, at: usize, on: bool, e: &Entry, r: Rect, resp: &Response, acts: &mut Vec<Act>) {
        if resp.drag_started_by(egui::PointerButton::Primary) && e.kind != Kind::Folder {
            if !on { acts.push(Act::Pick(at)) }
            self.look.drag = Some(None);
        }
        if !self.can_arrange() { return }
        let grid = self.in_squares();
        let Some(to) = &mut self.look.drag else { return };
        let Some(p) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let near = r.expand2(if grid { vec2(GAP / 2.0, GAP / 2.0) } else { vec2(0.0, GAP / 2.0) });
        if !near.contains(p) || !ui.clip_rect().contains(p) || e.kind == Kind::Folder { return }
        let after = if grid { p.x > r.center().x } else { p.y > r.center().y };
        *to = Some(at + after as usize);
        let line = Stroke::new(3.0, color::GOLD);
        if grid { ui.painter().vline(if after { near.max.x } else { near.min.x }, r.y_range(), line); }
        else { ui.painter().hline(r.x_range(), if after { r.max.y } else { r.min.y }, line); }
    }

    /// Scrolls while something is held near an edge, and lets go of it.
    pub fn drag_on(&mut self, ui: &Ui, acts: &mut Vec<Act>) {
        const EDGE: f32 = 40.0;
        const SPEED: f32 = 900.0;
        let Some(to) = self.look.drag else { return };
        let (pos, held, dt) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.stable_dt.min(0.1)));
        // Escape ends a drag while the button is still down.
        if held && ui.ctx().dragged_id().is_none() || !self.can_drag() { self.look.drag = None; return }
        if let Some(folder) = self.look.drag_to.take() {
            if !held { self.look.drag = None; acts.push(Act::MoveFiles(folder, ui.input(|i| i.modifiers.alt))); return }
            self.look.drag = Some(None);
            return self.say_drag(ui, &folder);
        }
        if !held { self.look.drag = None; if let Some(to) = to { acts.push(Act::MoveTo(to)) } return }
        let (Some(p), clip) = (pos, ui.clip_rect()) else { return };
        if !clip.expand(EDGE).contains(p) { self.look.drag = Some(None); return }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        // Its row stays where it is.
        if self.look.view == View::Filmstrip { return }
        let push = ((clip.min.y + EDGE - p.y).max(0.0) - (p.y - clip.max.y + EDGE).max(0.0)) / EDGE;
        if push != 0.0 { ui.scroll_with_delta(vec2(0.0, push * SPEED * dt)); ui.ctx().request_repaint() }
    }

    /// An outline marks the item, never a fill, so pictures keep their surroundings.
    pub fn outline(&self, ui: &Ui, edge: Rect, on: bool, resp: &Response) {
        let outline = |r: Rect, wide, tint| { ui.painter().rect_stroke(r, 6.0, Stroke::new(wide, tint), StrokeKind::Inside); };
        if on { outline(edge, 2.0, color::GOLD) } else if resp.hovered() { outline(edge, 1.0, color::CONTROL) }
        if resp.has_focus() { outline(edge.shrink(if on { 3.0 } else { 0.0 }), 1.5, color::TEXT) }
    }

    fn cell_face(&mut self, ui: &mut Ui, e: &Entry, tags: &Tags, on: bool, r: Rect, acts: &mut Vec<Act>) {
        let square = picture_cell(r);
        ui.painter().rect_filled(square, 6.0, color::SURFACE);
        self.picture(ui, e, self.look.thumb, square.shrink(8.0));
        if e.kind == Kind::Raw { raw_mark(ui, square) }
        if !self.look.captions { return }
        let row = Rect::from_min_size(pos2(r.min.x + 6.0, square.max.y), vec2(r.width() - 12.0, RATING_ROW));
        rating_row(ui, e, tags, on, row, acts);
        let folder = self.folder_of(e);
        let name = cut(ui, &e.name, NAME, name_tint(e), row.width(), if folder.is_some() { 1 } else { 2 });
        let below = row.left_bottom() + vec2(0.0, name.size().y);
        ui.painter_at(r).galley(row.left_bottom(), name, color::TEXT);
        if let Some(f) = folder { ui.painter_at(r).galley(below, cut(ui, &f, SMALL, color::MUTED, row.width(), 1), color::MUTED); }
    }

    fn details_face(&mut self, ui: &mut Ui, e: &Entry, tags: &Tags, on: bool, r: Rect, acts: &mut Vec<Act>) {
        let side = r.height();
        self.picture(ui, e, self.look.thumb, Rect::from_min_size(r.min, vec2(side, side)).shrink(6.0));
        let left = r.min.x + side + 8.0;
        let wide = (r.max.x - left - 8.0).max(1.0);
        let p = ui.painter_at(r);
        let mut y = r.min.y + 7.0;
        let name = cut(ui, &e.name, NAME, name_tint(e), wide, 2);
        let high = name.size().y;
        p.galley(pos2(left, y), name, color::TEXT);
        y += high + 2.0;
        let mut facts = vec![type_words(&e.type_name)];
        if e.offline { facts.insert(0, t("Offline").into()) } else if e.online_only { facts.insert(0, t("Online only").into()) }
        facts.splice(0..0, self.folder_of(e));
        if e.kind != Kind::Folder { facts.push(size_words(e.size)) }
        facts.extend(e.modified.and_then(day));
        facts.extend((!tags.keywords.is_empty()).then(|| keyword_line(&tags.keywords)));
        p.galley(pos2(left, y), cut(ui, &facts.join("   "), SMALL, color::MUTED, wide, 1), color::MUTED);
        rating_row(ui, e, tags, on, Rect::from_min_size(pos2(left, y + 17.0), vec2(wide, RATING_ROW)), acts);
    }

    pub fn item_events(&mut self, ui: &Ui, at: usize, on: bool, resp: Response, acts: &mut Vec<Act>) {
        if resp.clicked() { acts.push(Act::Click(at, ui.input(|i| i.modifiers))) }
        if resp.double_clicked() { acts.push(Act::Pick(at)); acts.push(Act::Open) }
        if resp.secondary_clicked() && !on { acts.push(Act::Pick(at)) }
        resp.context_menu(|ui| {
            self.row(ui, acts, Command::Open);
            if self.can_review() { self.row(ui, acts, Command::Review) }
            if self.any_absent() { self.row(ui, acts, Command::Download) }
            ui.add_enabled_ui(self.files.has_files(), |ui| {
                ui.menu_button(t("Open in"), |ui| self.open_menu(ui, acts));
                for c in [Command::TurnLeft, Command::TurnRight] { self.row(ui, acts, c) }
                for c in [Command::Rename, Command::MoveFiles] { self.row(ui, acts, c) }
                ui.menu_button(t("Add to collection"), |ui| self.collection_menu(ui, acts));
            });
            if self.can_find_similar() { self.row(ui, acts, Command::Similar) }
            if matches!(self.history.place, Place::Collection(_)) { self.row(ui, acts, Command::TakeOut) }
            ui.separator();
            self.row(ui, acts, Command::Bin);
        });
    }
}

/// In the corner of a thumbnail, since a RAW photo looks like the JPEG that is often beside it.
fn raw_mark(ui: &Ui, square: Rect) {
    let words = ui.painter().layout_no_wrap("RAW".into(), FontId::proportional(10.0), color::TEXT);
    let r = Align2::RIGHT_BOTTOM.anchor_size(square.max - vec2(5.0, 5.0), words.size() + vec2(8.0, 4.0));
    ui.painter().rect_filled(r, 3.0, color::BG.gamma_multiply(0.8));
    ui.painter().galley(r.min + vec2(4.0, 2.0), words, color::TEXT);
}

/// The label and rating. On a selected file every star can be clicked.
pub fn rating_row(ui: &mut Ui, e: &Entry, tags: &Tags, on: bool, row: Rect, acts: &mut Vec<Act>) {
    if is_away(e) { ui.painter().text(row.left_center(), Align2::LEFT_CENTER, type_words(&e.type_name), FontId::proportional(SMALL), color::MUTED); }
    if e.kind == Kind::Folder { return }
    let dot = label_color(&tags.label);
    if let Some(c) = dot { ui.painter().circle_filled(row.right_center() - vec2(6.0, 0.0), 5.0, c); }
    if !on {
        if tags.rating < 0 { ui.painter().text(row.left_center(), Align2::LEFT_CENTER, t("Rejected"), FontId::proportional(SMALL), color::REJECTED); }
        else { draw::stars(ui.painter(), row.left_center(), tags.rating, color::GOLD) }
        return;
    }
    // A child of its own, so the next item isn't pushed along.
    let mut over = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
    rating_buttons(&mut over, tags.rating, acts);
}

pub fn rating_buttons(ui: &mut Ui, rating: i8, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.x = 0.0;
    if draw::no_star_button(ui, rating).clicked() { acts.push(Act::Tag(Edit::Rating(if rating == 0 { -1 } else { 0 }))) }
    for n in 1..=5 {
        if draw::star_button(ui, n, rating >= n, color::GOLD).clicked() { acts.push(rate(rating, n)) }
    }
}

fn list_face(ui: &Ui, e: &Entry, tags: &Tags, icon: Option<egui::TextureId>, r: Rect, folder: Option<&str>) {
    for (column, c) in columns(r.shrink2(vec2(6.0, 0.0))) {
        let write = |x: f32, text: &str, tint| {
            let g = cut(ui, text, NAME, tint, c.max.x - x, 1);
            ui.painter().galley(pos2(x, c.center().y - g.size().y / 2.0), g, tint);
        };
        match column {
            Column::Name => {
                small_icon(ui, icon, if e.offline { Icon::Drive } else if e.online_only { Icon::Cloud } else if e.drive.is_some() { Icon::Drive } else { kind_icon(e.kind) }, pos2(c.min.x + 9.0, c.center().y), color::MUTED);
                let left = c.min.x + NAME_INSET;
                write(left, &e.name, name_tint(e));
                // The name matters more, so the folder only gets what is left.
                let end = left + cut(ui, &e.name, NAME, name_tint(e), c.max.x - left, 1).size().x + 12.0;
                if let Some(f) = folder.filter(|_| end + 24.0 < c.max.x) { write(end, f, color::MUTED) }
            }
            Column::Type if e.offline => write(c.min.x, &format!("{} · {}", t("Offline"), type_words(&e.type_name)), color::MUTED),
            Column::Type if e.online_only => write(c.min.x, &tr!("Online only · {kind}", kind = type_words(&e.type_name)), color::MUTED),
            Column::Type => write(c.min.x, &type_words(&e.type_name), color::MUTED),
            Column::Size => if e.kind != Kind::Folder { write(c.min.x, &size_words(e.size), color::MUTED) },
            Column::Modified => write(c.min.x, &e.modified.and_then(day).unwrap_or_default(), color::MUTED),
            Column::Rating => {
                if let Some(l) = label_color(&tags.label) { ui.painter().circle_filled(c.right_center() - vec2(8.0, 0.0), 5.0, l); }
                if tags.rating < 0 { write(c.min.x, t("Rejected"), color::REJECTED) } else { draw::stars(ui.painter(), c.left_center(), tags.rating, color::GOLD) }
            }
        }
    }
}
