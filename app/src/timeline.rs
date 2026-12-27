//! The Timeline view: photos and videos by the day they were taken, with the years and months
//! beside them to jump to.
use crate::act::Act;
use crate::app::{Bridge, View};
use crate::draw::{self, Icon};
use crate::lang::{t, tn};
use crate::tr;
use crate::theme::{color, label_color};
use crate::views::told;
use bridgecraft_core::entry::Kind;
use bridgecraft_core::timeline::{self, rows, Measures, Rows};
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, ScrollArea, Sense, Stroke, Ui};
use jiff::civil::Date;
use std::path::PathBuf;

/// The strip with the years.
const STRIP: f32 = 58.0;
const HEADING: f32 = 44.0;
const GAP: f32 = 4.0;
/// Until a picture's size is known.
const USUAL_SHAPE: f32 = 1.5;

#[derive(Default)]
pub struct TimelineView {
    rows: Rows,
    /// The day of each file, and whether the picture itself said it.
    days: Vec<(Date, bool)>,
    /// The state of the listing, and the measures, that this was made from.
    from: Option<(u64, u64, Measures)>,
    /// How far it is scrolled, and the file at the top with how far it is above the edge.
    /// When more is learned about the files, that one stays where it is.
    offset: f32,
    top: Option<(PathBuf, f32)>,
}

impl TimelineView {
    /// How many files further the arrow keys go, up or down.
    pub fn steps(&self, file: usize, down: bool) -> isize { self.rows.beside(file, down).map_or(0, |to| to as isize - file as isize) }
    pub fn leave(&mut self) { *self = TimelineView::default() }
}

/// Where to scroll to so that the row at `top` shows, with its day's heading above it if both fit.
fn shown_at(offset: f32, top: f32, high: f32, room: f32) -> f32 {
    let (first, last) = (top + high + GAP - room, top - HEADING);
    // Only as far as needed, so that stepping along a row moves nothing.
    if first > last { top - (room - high) / 2.0 } else { offset.clamp(first, last) }
}

impl Bridge {
    /// The one way to another view: the timeline has an order of its own.
    pub fn set_view(&mut self, v: View) {
        self.look.view = v;
        if self.files.by_time != (v == View::Timeline) { self.files.by_time = v == View::Timeline; self.files.refilter() }
    }

    /// What the person asks for. There is nothing to put on a map or a timeline at the computer.
    pub fn show_view(&mut self, v: View) {
        if matches!(v, View::Map | View::Timeline) && self.at_computer() { return }
        self.set_view(v);
        self.look.reveal = v != View::Timeline || !self.files.selected.is_empty();
        self.remote.moved_on()
    }

    /// The other way round in time. With nothing selected, the timeline starts over.
    pub fn set_oldest_first(&mut self, on: bool) {
        self.files.oldest_first = on;
        self.files.refilter();
        self.look.reveal = !self.files.selected.is_empty();
        if !self.look.reveal { self.timeline.leave() }
    }

    fn arrange_timeline(&mut self, m: Measures) -> bool {
        let from = Some((self.files.version, self.files.facts_version, m));
        let t = &mut self.timeline;
        if t.from == from { return false }
        let files = &self.files;
        let about = |i: usize| files.at(i).map(|e| (e, files.facts.get(&e.path)));
        t.days = (0..files.shown.len()).map(|i| about(i).map_or((Date::ZERO, false), |(e, f)| { let (at, said) = timeline::when(e, f); (at.date(), said) })).collect();
        let shape = |i| about(i).and_then(|(_, f)| f?.size).filter(|s| s[1] > 0).map_or(USUAL_SHAPE, |[w, h]| w as f32 / h as f32);
        t.rows = rows(t.days.len(), m, |i| (t.days[i].0, shape(i)));
        t.from = from;
        true
    }

    pub fn timeline_view(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let area = ui.available_rect_before_wrap();
        let wide = area.width() - STRIP;
        // As in the other views, a larger window shows larger pictures.
        let high = self.look.cell * 0.8 * (ui.ctx().content_rect().width() / crate::views::USUAL_WINDOW).clamp(0.6, 1.5);
        let anew = self.arrange_timeline(Measures { wide, high, gap: GAP, heading: HEADING });
        let all = self.timeline.rows.high;
        let most = (all - area.height()).max(0.0);
        let mut to = None;
        if anew && self.timeline.offset > 0.0 { to = self.top_again() }
        if std::mem::take(&mut self.look.reveal) {
            if let Some(r) = self.timeline.rows.of(self.files.cursor).map(|r| &self.timeline.rows.all[r]) { to = Some(shown_at(self.timeline.offset, r.top, r.high, area.height())) }
        }
        if let Some(y) = self.scrubber(ui, Rect::from_min_max(pos2(area.max.x - STRIP, area.min.y), area.max), most) { to = Some(y) }

        let mut scroll = ScrollArea::vertical().id_salt("timeline").auto_shrink(false).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(y) = to { scroll = scroll.vertical_scroll_offset(y.clamp(0.0, most)) }
        let mut left = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(area.min, vec2(wide, area.height()))));
        let out = scroll.show_viewport(&mut left, |ui, sight| {
            ui.set_min_size(vec2(wide, all));
            self.timeline_rows(ui, wide, sight, acts)
        });
        ui.advance_cursor_after_rect(area);
        self.remember_top(out.state.clamped_offset().y);
    }

    /// Where to scroll so that the file that was at the top is there again.
    fn top_again(&self) -> Option<f32> {
        let (p, above) = self.timeline.top.as_ref()?;
        // Looking a file up takes a while in a large folder, but this is only after a change.
        let i = self.files.position(p)?;
        Some(self.timeline.rows.all[self.timeline.rows.of(i)?].top + above)
    }

    /// The headings and pictures that are in sight.
    fn timeline_rows(&mut self, ui: &mut Ui, wide: f32, sight: Rect, acts: &mut Vec<Act>) {
        let corner = ui.max_rect().min;
        for n in self.timeline.rows.between(sight.min.y, sight.max.y) {
            let row = self.timeline.rows.all[n].clone();
            let y = corner.y + row.top;
            if row.is_heading() { self.day_heading(ui, Rect::from_min_size(pos2(corner.x, y), vec2(wide, row.high)), row.files, acts); continue }
            for (i, (x, w)) in row.files.zip(row.spans) { self.timeline_item(ui, i, Rect::from_min_size(pos2(corner.x + x, y), vec2(w, row.high)), acts) }
        }
    }

    /// Where it is scrolled to now, and which file that puts at the top.
    fn remember_top(&mut self, y: f32) {
        self.timeline.offset = y;
        let first = self.timeline.rows.all[self.timeline.rows.between(y, f32::MAX)].iter().find(|r| !r.is_heading());
        self.timeline.top = first.and_then(|r| Some((self.files.at(r.files.start)?.path.clone(), y - r.top)));
    }

    /// The day and how many there are. A click selects them all.
    fn day_heading(&self, ui: &mut Ui, r: Rect, files: std::ops::Range<usize>, acts: &mut Vec<Act>) {
        let Some((day, _)) = self.timeline.days.get(files.start) else { return };
        let day = crate::text::day_words(*day, timeline::today());
        // The other days are dates, which stay as the core writes them for now.
        let resp = ui.interact(r, ui.scope_id().with(("day", files.start)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("Select {day}", day)));
        let base = r.max.y - 9.0;
        let title = ui.painter().text(pos2(r.min.x + 2.0, base), Align2::LEFT_BOTTOM, day, FontId::proportional(16.0), if resp.hovered() || resp.has_focus() { color::GOLD } else { color::TEXT });
        ui.painter().text(pos2(title.max.x + 10.0, base - 1.0), Align2::LEFT_BOTTOM, files.len().to_string(), FontId::proportional(12.0), color::MUTED);
        if resp.on_hover_text(t("Click to select this day. Hold Shift, or Ctrl (Cmd on a Mac), to add it")).clicked() {
            let add = ui.input(|i| i.modifiers.command || i.modifiers.shift);
            let mut all: Vec<usize> = files.clone().collect();
            if add { all.extend((0..self.files.shown.len()).filter(|i| !files.contains(i) && self.files.at(*i).is_some_and(|e| self.files.selected.contains(&e.path)))) }
            acts.push(Act::PickAll(all, files.start));
        }
    }

    fn timeline_item(&mut self, ui: &mut Ui, at: usize, r: Rect, acts: &mut Vec<Act>) {
        let Some(e) = self.files.at(at).cloned() else { return };
        let t = self.files.tags_to_show(&e.path);
        let on = self.files.selected.contains(&e.path);
        let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, told(&e)));
        ui.painter().rect_filled(r, 3.0, color::SURFACE);
        self.picture(ui, &e, self.look.thumb, r);
        // On a dark patch, because the picture can have any colour.
        if t.rating != 0 {
            const STAR: f32 = 15.0;
            let wide = if t.rating < 0 { 62.0 } else { t.rating as f32 * STAR + 6.0 };
            let patch = Rect::from_min_size(r.left_bottom() + vec2(4.0, -24.0), vec2(wide, 20.0));
            if patch.max.x < r.max.x {
                ui.painter().rect_filled(patch, 4.0, Color32::from_black_alpha(170));
                if t.rating < 0 { ui.painter().text(patch.center(), Align2::CENTER_CENTER, crate::lang::t("Rejected"), FontId::proportional(12.0), color::REJECTED); }
                else { draw::stars(ui.painter(), patch.left_center() + vec2(3.0, 0.0), t.rating, color::GOLD) }
            }
        }
        if let Some(c) = label_color(&t.label) { ui.painter().circle(r.right_bottom() - vec2(12.0, 12.0), 5.5, c, Stroke::new(1.0, Color32::from_black_alpha(170))); }
        if e.kind == Kind::Video {
            let c = r.right_top() + vec2(-15.0, 15.0);
            ui.painter().circle_filled(c, 11.0, Color32::from_black_alpha(170));
            draw::icon(ui.painter(), Icon::Film, c, 14.0, Color32::WHITE);
        }
        self.outline(ui, r, on, &resp);
        let (day, said) = self.timeline.days.get(at).copied().unwrap_or_default();
        let tip = if said { format!("{}\n{day}", told(&e)) } else { format!("{}\n{}", told(&e), tr!("{day}, the file's own date. It doesn't say when it was taken", day)) };
        self.item_events(ui, at, on, resp.on_hover_text(tip), acts);
    }

    /// Years and months, as far down as their photos are. Gives where to scroll to, if it is used.
    fn scrubber(&self, ui: &mut Ui, r: Rect, most: f32) -> Option<f32> {
        const APART: f32 = 17.0;
        const DOTS_APART: f32 = 6.0;
        if most <= 0.0 { return None }
        let track = r.shrink2(vec2(0.0, 12.0));
        let all = &self.timeline.rows.all;
        let place = |top: f32| track.min.y + (top / most).min(1.0) * track.height();
        let day = |row: &timeline::Row| self.timeline.days[row.files.start].0;
        let resp = ui.interact(r, ui.scope_id().with("scrubber"), Sense::click_and_drag());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, t("Jump to a date")));
        let (mut year, mut month, mut last_year, mut last_dot) = (None, None, f32::MIN, f32::MIN);
        for row in all.iter().filter(|r| r.is_heading()) {
            let (d, y) = (day(row), place(row.top));
            if year != Some(d.year()) {
                year = Some(d.year());
                if y - last_year >= APART {
                    ui.painter().text(pos2(r.max.x - 6.0, y), Align2::RIGHT_CENTER, d.year().to_string(), FontId::proportional(12.0), color::MUTED);
                    (last_year, last_dot) = (y, y + APART / 2.0 - DOTS_APART);
                }
            }
            if month != Some((d.year(), d.month())) {
                month = Some((d.year(), d.month()));
                if y - last_dot >= DOTS_APART { ui.painter().circle_filled(pos2(r.max.x - 11.0, y), 1.5, color::CONTROL); last_dot = y }
            }
        }
        // Beside the years, never through them.
        let line = |y: f32, tint| { ui.painter().hline(r.min.x + 6.0..=r.min.x + 18.0, y, Stroke::new(2.0, tint)); };
        line(place(self.timeline.offset), color::GOLD);
        let at = resp.interact_pointer_pos().or(resp.hover_pos())?;
        let to = ((at.y - track.min.y) / track.height()).clamp(0.0, 1.0) * most;
        let here = &all[all.partition_point(|r| r.top <= to).saturating_sub(1)];
        let y = place(to);
        line(y, color::TEXT);
        let g = ui.painter().layout_no_wrap(crate::text::month_words(day(here)), FontId::proportional(13.0), color::TEXT);
        let tip = Rect::from_min_size(pos2(r.min.x - g.size().x - 10.0, (y - 13.0).clamp(r.min.y, r.max.y - 26.0)), g.size() + vec2(14.0, 10.0));
        // Above the pictures, which are drawn after this.
        let over = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, resp.id));
        over.rect(tip, 5.0, color::PANEL, Stroke::new(1.0, color::BORDER), egui::StrokeKind::Inside);
        over.galley(tip.min + vec2(7.0, 5.0), g, color::TEXT);
        (resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on()).then_some(to)
    }

    /// Why the timeline is empty, if it is because nothing here belongs on it.
    pub fn nothing_for_timeline(&self) -> Option<String> {
        (self.files.by_time && self.files.left_out > 0).then(|| tn("No photos or videos here. {n} item in the other views", "No photos or videos here. {n} items in the other views", self.files.left_out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_brought_into_sight_and_no_further() {
        // In sight already, below, and above.
        assert_eq!(shown_at(200.0, 300.0, 100.0, 500.0), 200.0);
        assert_eq!(shown_at(0.0, 900.0, 100.0, 500.0), 504.0);
        assert_eq!(shown_at(800.0, 300.0, 100.0, 500.0), 256.0);
        // No room for the row and its heading: the row is in the middle.
        assert_eq!(shown_at(0.0, 300.0, 100.0, 120.0), 290.0);
    }
}
