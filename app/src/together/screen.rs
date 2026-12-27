//! What a room looks like: the photos with both people's stars, and what they say.
use super::{spaced, Room};
use crate::act::Act;
use crate::app::Bridge;
use crate::draw::{no_star_button, star_button, stars};
use crate::lang::{t, tn};
use crate::tr;
use crate::theme::color;
use crate::thumbs::{Pic, PREVIEW, THUMB};
use crate::widgets::{block, middle, WHOLE};
use eframe::egui::{self, pos2, vec2, Align, Align2, Button, Color32, FontId, Label, Layout, Margin, Panel, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};

const CELL: f32 = 210.0;
const PICTURE: f32 = 150.0;
const HIGH: f32 = PICTURE + 74.0;
const GAP: f32 = 8.0;
/// Where stars begin, after whose they are.
const AFTER_NAME: f32 = 76.0;

impl Room {
    /// Keeps a picture from the friend for drawing, and lets go of those not looked at for longest.
    pub(super) fn keep(&mut self, ctx: &egui::Context, key: (usize, bool), p: Option<egui::ColorImage>) {
        const MOST: [usize; 2] = [240, 6];
        self.clock += 1;
        let t = p.map(|p| ctx.load_texture("friend", p, TextureOptions::LINEAR));
        self.textures.insert(key, (t, self.clock));
        let alike = |k: &(usize, bool)| k.1 == key.1;
        if self.textures.keys().filter(|k| alike(k)).count() <= MOST[usize::from(key.1)] { return }
        let Some(oldest) = self.textures.iter().filter(|(k, _)| alike(k)).min_by_key(|(_, v)| v.1).map(|(k, _)| *k) else { return };
        self.textures.remove(&oldest);
        // It can be asked for again.
        if oldest.1 { self.items[oldest.0].asked = false }
    }

    fn had(&mut self, key: (usize, bool)) -> Option<TextureHandle> {
        self.clock += 1;
        let now = self.clock;
        self.textures.get_mut(&key).and_then(|t| { t.1 = now; t.0.clone() })
    }

    /// The friend's picture: the small one until the large one is here.
    fn friends_picture(&mut self, ctx: &egui::Context, item: usize, large: bool) -> Option<TextureHandle> {
        if large {
            if !std::mem::replace(&mut self.items[item].asked, true) { let _ = self.orders.send(super::Order::Closer(item)); }
            if let Some(t) = self.had((item, true)) { return Some(t) }
        }
        if !self.textures.contains_key(&(item, false)) {
            let p = super::worker::decode(self.items[item].small.as_ref()?, false);
            self.keep(ctx, (item, false), p);
        }
        self.had((item, false))
    }
}

impl Bridge {
    pub fn room_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let bar = || block(Margin::symmetric(10, 6));
        Panel::top("room_top").frame(bar()).show_separator_line(false).show(ui, |ui| self.room_top(ui, acts));
        Panel::bottom("room_bottom").frame(bar()).show_separator_line(false).show(ui, |ui| self.room_bottom(ui));
        Panel::right("room_chat").frame(block(Margin::same(8))).show_separator_line(false).resizable(true).default_size(270.0).size_range(200.0..=420.0).show(ui, |ui| if let Some(r) = &mut self.together.room { r.chat_panel(ui) });
        egui::CentralPanel::default().frame(block(Margin::same(8))).show(ui, |ui| self.room_photos(ui));
    }

    fn room_top(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(r) = &mut self.together.room else { return };
        ui.horizontal(|ui| {
            let title = match (&r.over, &r.friend) {
                (Some(_), _) => t("The room is closed").into(),
                (_, Some(_)) => tr!("Reviewing with {name}", name = r.friend_name()),
                _ if r.hosting => t("Waiting for your friend").into(),
                _ => t("Joining…").to_owned(),
            };
            ui.label(RichText::new(middle(ui, &title, 14.0, 240.0)).strong()).on_hover_text(&title);
            if r.hosting && r.over.is_none() && r.friend.is_none() {
                ui.add(Label::new(RichText::new(spaced(&r.code)).monospace().color(color::GOLD)).selectable(true)).on_hover_text(t("The room code. Give it to your friend"));
                if ui.button(t("Copy code")).clicked() { ui.ctx().copy_text(spaced(&r.code)) }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(t("Leave")).clicked() { acts.push(Act::LeaveRoom(false)) }
                let n = r.unsaved();
                if r.hosting && ui.add_enabled(n > 0, Button::new(if n > 0 { tr!("Save my stars ({n})", n) } else { t("Save my stars").into() })).on_hover_text(t("Puts your own stars in the files. Your friend's stay here")).clicked() { acts.push(Act::SaveRoomStars) }
                ui.add_space(8.0);
                // From the right, so the last of these comes first.
                if let Some(least) = r.both {
                    for n in (1..=5u8).rev() { if star_button(ui, n as i8, n <= least, color::GOLD).clicked() { r.both = Some(n) } }
                }
                if ui.selectable_label(r.both.is_some(), t("Both picked")).on_hover_text(t("Only photos that you both gave enough stars")).clicked() && r.both.is_none() { r.both = Some(3) }
                if ui.selectable_label(r.both.is_none(), t("All")).clicked() { r.both = None }
            });
        });
        if let Some(why) = &r.over { ui.colored_label(color::REJECTED, why); } else if !r.note.is_empty() { ui.weak(&r.note); }
        let all = r.visible();
        if !all.contains(&r.at) { r.at = all.first().copied().unwrap_or(r.at) }
    }

    fn room_bottom(&mut self, ui: &mut Ui) {
        let Some(r) = &mut self.together.room else { return };
        ui.horizontal(|ui| {
            let shown = r.visible().len();
            if let Some(i) = r.items.get(r.at).filter(|_| shown > 0) {
                let (name, mine) = (i.name.clone(), i.mine);
                ui.label(middle(ui, &name, 14.0, 260.0)).on_hover_text(&name);
                ui.spacing_mut().item_spacing.x = 2.0;
                if mine > 0 && no_star_button(ui, mine as i8).clicked() { r.give(r.at, 0) }
                for n in 1..=5u8 { if star_button(ui, n as i8, n <= mine, color::GOLD).clicked() { r.give(r.at, if n == mine { 0 } else { n }) } }
                ui.add_space(8.0);
            }
            ui.weak(tn("{n} photo", "{n} photos", shown));
            if !self.message.is_empty() { ui.weak(format!("  {}", self.message)); }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Label::new(RichText::new(t("Arrow keys move   1–5 stars   0 clears   Space full size")).weak()).truncate()));
        });
    }

    fn room_photos(&mut self, ui: &mut Ui) {
        let Some(r) = &mut self.together.room else { return };
        let all = r.visible();
        if all.is_empty() {
            let text = match (r.both, r.items.is_empty()) {
                (Some(n), false) if n < 5 => tn("Nothing yet that you both gave {n} star or more", "Nothing yet that you both gave {n} stars or more", n.into()),
                (Some(n), false) => tn("Nothing yet that you both gave {n} star", "Nothing yet that you both gave {n} stars", n.into()),
                _ if r.over.is_some() => String::new(),
                _ => t("The photos appear here when your friend lets you in").into(),
            };
            ui.centered_and_justified(|ui| ui.weak(text));
            return;
        }
        if r.large {
            let (at, area) = (r.at, ui.available_rect_before_wrap());
            let resp = ui.allocate_rect(area, Sense::click());
            let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - 26.0), area.max);
            self.room_picture(ui, at, true, Rect::from_min_max(area.min, pos2(area.max.x, foot.min.y - 6.0)));
            if let Some(r) = &mut self.together.room {
                r.both_stars(ui, at, foot.min + vec2(foot.width() / 2.0 - 150.0, 13.0), 170.0);
                if resp.double_clicked() { r.large = false; r.reveal = true }
            }
            return;
        }
        let columns = (((ui.available_width() + GAP) / (CELL + GAP)) as usize).max(1);
        r.columns = columns;
        let wide = (ui.available_width() - GAP * (columns - 1) as f32) / columns as f32;
        let mut area = egui::ScrollArea::vertical().auto_shrink(false);
        if std::mem::take(&mut r.reveal) {
            let row = all.iter().position(|&i| i == r.at).unwrap_or(0) / columns;
            let (top, room, id) = (row as f32 * (HIGH + GAP), ui.available_height(), ui.make_persistent_id("room_scroll"));
            let now = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
            if top < now { area = area.vertical_scroll_offset(top) } else if top + HIGH > now + room { area = area.vertical_scroll_offset(top + HIGH - room) }
        }
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let out = area.show_rows(ui, HIGH, all.len().div_ceil(columns), |ui, rows| for row in rows {
            ui.horizontal(|ui| for &i in all.iter().skip(row * columns).take(columns) { self.room_cell(ui, i, wide) });
        });
        let id = ui.make_persistent_id("room_scroll");
        ui.data_mut(|d| d.insert_temp(id, out.state.clamped_offset().y));
    }

    fn room_cell(&mut self, ui: &mut Ui, i: usize, wide: f32) {
        let (r, resp) = ui.allocate_exact_size(vec2(wide, HIGH), Sense::click());
        let Some(room) = &mut self.together.room else { return };
        let here = room.at == i;
        let name = room.items[i].name.clone();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, &name));
        if resp.clicked() { room.at = i }
        if resp.double_clicked() { room.large = true }
        ui.painter().rect(r, 5.0, color::SURFACE, Stroke::new(if here { 2.0 } else { 1.0 }, if here { color::GOLD } else { color::BORDER }), StrokeKind::Inside);
        let inside = r.shrink(6.0);
        self.room_picture(ui, i, false, Rect::from_min_size(inside.min, vec2(inside.width(), PICTURE)));
        let line = |n: f32| inside.min + vec2(2.0, PICTURE + 12.0 + n * 18.0);
        ui.painter().text(line(0.0), Align2::LEFT_CENTER, middle(ui, &name, 13.0, inside.width() - 4.0), FontId::proportional(13.0), color::TEXT);
        if let Some(room) = &self.together.room { room.both_stars(ui, i, line(1.0), 0.0) }
        resp.on_hover_text(name);
    }

    fn room_picture(&mut self, ui: &mut Ui, i: usize, large: bool, area: Rect) {
        let Some(r) = &mut self.together.room else { return };
        let ctx = ui.ctx().clone();
        let mut coming = !r.items[i].no_picture;
        if let Some(path) = r.items[i].path.clone() {
            for size in if large { vec![PREVIEW, THUMB] } else { vec![THUMB] } {
                match self.thumbs.get(&path, size) { Pic::Ready(t) => return paint(ui, &t.clone(), area), Pic::Failed | Pic::Pieces(..) => coming = false, Pic::Loading => {} }
            }
        } else if let Some(t) = r.friends_picture(&ctx, i, large) { return paint(ui, &t, area) }
        ui.painter().text(area.center(), Align2::CENTER_CENTER, if coming { "…" } else { t("No preview") }, FontId::proportional(13.0), color::MUTED);
    }
}

impl Room {
    /// Whose stars are whose: one under the other, or beside each other if `apart` is given.
    fn both_stars(&self, ui: &Ui, i: usize, at: egui::Pos2, apart: f32) {
        let p = ui.painter();
        let friend = middle(ui, self.friend_name(), 12.0, AFTER_NAME - 8.0);
        let next = if apart > 0.0 { vec2(apart, 0.0) } else { vec2(0.0, 18.0) };
        for (who, n, tint, at) in [(t("You"), self.items[i].mine, color::GOLD, at), (&friend, self.items[i].theirs, color::FRIEND, at + next)] {
            p.text(at, Align2::LEFT_CENTER, who, FontId::proportional(12.0), color::MUTED);
            let left = at + vec2(AFTER_NAME, 0.0);
            if n == 0 { p.text(left, Align2::LEFT_CENTER, "–", FontId::proportional(12.0), color::MUTED); }
            stars(p, left, n as i8, tint);
        }
    }

    fn chat_panel(&mut self, ui: &mut Ui) {
        ui.strong(t("Chat"));
        let can = self.friend.is_some() && self.over.is_none();
        Panel::bottom("room_say").frame(egui::Frame::NONE).show_separator_line(false).show(ui, |ui| {
            ui.add_space(6.0);
            ui.add_enabled_ui(can, |ui| ui.horizontal(|ui| {
                let wide = ui.available_width() - 58.0;
                let line = ui.add(egui::TextEdit::singleline(&mut self.typing).hint_text(t("Say something")).char_limit(300).desired_width(wide));
                let enter = line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(t("Send")).clicked() || enter { self.say(); if enter { line.request_focus() } }
            }));
        });
        egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            if self.chat.is_empty() { ui.weak(if can { t("Only the two of you can read this.") } else { t("You can chat once your friend is here.") }); }
            for (mine, text) in &self.chat {
                ui.label(RichText::new(if *mine { t("You") } else { self.friend_name() }).size(12.0).color(if *mine { color::GOLD } else { color::FRIEND }));
                ui.add(Label::new(text).wrap());
                ui.add_space(4.0);
            }
        });
    }
}

fn fit(size: egui::Vec2, into: Rect) -> Rect {
    let s = (into.width() / size.x).min(into.height() / size.y);
    Rect::from_center_size(into.center(), size * s)
}

fn paint(ui: &Ui, t: &TextureHandle, area: Rect) { ui.painter_at(area).image(t.id(), fit(t.resolution_vec2(), area), WHOLE, Color32::WHITE); }
