//! The Filmstrip view: one photo large, or those that are selected, and all of them in a row below.
use crate::act::Act;
use crate::app::{Bridge, View};
use crate::lang::t;
use crate::theme::color;
use crate::thumbs::PREVIEW;
use crate::views::{GAP, NAME_ROWS, RATING_ROW, SCROLL_BAR};
use bridgecraft_core::pictures::can_show;
use bridgecraft_core::entry::Kind;
use eframe::egui::{self, pos2, vec2, Align2, FontId, Pos2, Rect, ScrollArea, Ui, UiBuilder};
use eframe::egui::scroll_area::{DragScroll, ScrollSource};
use std::path::PathBuf;

/// How large the thumbnails are beside those of the grid, and how much of the view the row may take.
const BESIDE_GRID: f32 = 0.75;
const MOST: f32 = 0.4;
const LEAST: f32 = 90.0;

/// The files in sight when the row is scrolled by `from`, of `all` that take `step` each.
fn in_sight(from: f32, wide: f32, step: f32, all: usize) -> std::ops::Range<usize> {
    let last = (((from + wide) / step).ceil().max(0.0) as usize).min(all);
    ((from / step).max(0.0) as usize).min(last)..last
}

/// What the mouse does with the row.
#[derive(Default)]
pub struct Film {
    /// The file that was under it when the button went down.
    under: Option<PathBuf>,
    /// Where the row stays while a file is dragged out of it.
    still: Option<f32>,
}

/// Whether a drag from here to there means the file, and not the row, which slides sideways.
fn lifts(from: Pos2, to: Pos2, row: Rect) -> bool {
    const UP: f32 = 24.0;
    let up = from.y - to.y;
    !row.contains(to) || up > UP && up > (to.x - from.x).abs()
}

impl Bridge {
    /// Whether photos are shown large, with the keys for that: in review, and here.
    pub fn is_close_up(&self) -> bool { self.review || self.look.view == View::Filmstrip }

    /// Starts with a photo rather than an empty space. Only for the person: an assistant could tell
    /// from it whether a hidden file was selected.
    pub fn start_filmstrip(&mut self) {
        if self.look.view != View::Filmstrip || !self.files.selected.is_empty() { return }
        let first = (0..self.files.shown.len()).find(|&i| self.files.at(i).is_some_and(|e| can_show(e.kind) && !e.hidden));
        if let Some(i) = first { self.act(Act::Pick(i)) }
    }

    pub fn filmstrip_view(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let area = ui.available_rect_before_wrap();
        let side = (self.look.cell * BESIDE_GRID).min(area.height() * MOST).max(LEAST);
        let size = vec2(side, side + if self.look.captions { RATING_ROW + NAME_ROWS + 4.0 } else { 0.0 });
        let (top, row) = area.split_top_bottom_at_y(area.max.y - size.y - SCROLL_BAR);
        self.large_photo(ui, top.with_max_y(top.max.y - GAP), acts);
        self.film(&mut ui.new_child(UiBuilder::new().max_rect(row)), size, acts);
        ui.advance_cursor_after_rect(area);
    }

    fn large_photo(&mut self, ui: &mut Ui, area: Rect, acts: &mut Vec<Act>) {
        if self.is_side_by_side() { return self.side_by_side(ui, area, acts) }
        let Some(e) = self.files.current().cloned() else {
            ui.painter().text(area.center(), Align2::CENTER_CENTER, t("Select a file to preview it"), FontId::proportional(13.0), color::MUTED);
            return;
        };
        self.reviewed(ui, &e, area, acts);
        self.ready_neighbours();
        if self.closeup.says.is_empty() { return }
        // How close it is, as review says in its bar.
        let words = ui.painter().layout_no_wrap(self.closeup.says.clone(), FontId::proportional(13.0), color::TEXT);
        let r = Align2::RIGHT_BOTTOM.anchor_size(area.max - vec2(8.0, 8.0), words.size() + vec2(12.0, 6.0));
        ui.painter().rect_filled(r, 4.0, color::BG.gamma_multiply(0.8));
        ui.painter().galley(r.min + vec2(6.0, 3.0), words, color::TEXT);
    }

    /// Loads the photos before and after this one early, so that going to them feels instant.
    /// On a network share no full-resolution preview is fetched in advance: a neighbour already
    /// kept as a preview is shown from disk, otherwise only the grid's own size is asked for.
    pub fn ready_neighbours(&mut self) {
        for at in [self.files.cursor.wrapping_sub(1), self.files.cursor + 1] {
            let Some(e) = self.files.at(at).filter(|e| can_show(e.kind) && !e.online_only).cloned() else { continue };
            if bridgecraft_core::remote::is_remote(&e.path) {
                if self.thumbs.has_cached(&e, PREVIEW) { self.thumbs.get_entry(&e, PREVIEW); }
                else { self.thumbs.get_entry(&e, self.look.thumb); }
            } else {
                self.thumbs.get_entry(&e, PREVIEW);
            }
        }
    }

    /// The row of thumbnails. Only those in sight are made.
    fn film(&mut self, ui: &mut Ui, size: egui::Vec2, acts: &mut Vec<Act>) {
        // Up and down are one file as well.
        self.look.columns = 1;
        let (step, all) = (size.x + GAP, self.files.shown.len());
        // An ordinary wheel only turns up and down.
        ui.style_mut().always_scroll_the_only_direction = true;
        let row = ui.max_rect();
        let mut scroll = ScrollArea::horizontal().id_salt("strip").auto_shrink(false).scroll_source(ScrollSource { drag: DragScroll::Always, ..Default::default() });
        if std::mem::take(&mut self.look.reveal) {
            scroll = scroll.horizontal_scroll_offset((self.files.cursor as f32 * step - (ui.available_width() - size.x) / 2.0).max(0.0));
        }
        if self.look.drag.is_none() { self.film.still = None }
        if let Some(x) = self.film.still { scroll = scroll.horizontal_scroll_offset(x) }
        let out = scroll.show_viewport(ui, |ui, sight| {
            ui.set_min_size(vec2(all as f32 * step - GAP, size.y));
            let (left, top) = (ui.max_rect().min.x + sight.min.x, ui.max_rect().min.y);
            for at in in_sight(sight.min.x, sight.width(), step, all) {
                // From the edge that is in sight: far along a long row, such numbers aren't exact.
                let x = left + (at as f64 * step as f64 - sight.min.x as f64) as f32;
                let mut cell = ui.new_child(UiBuilder::new().id_salt(at).max_rect(Rect::from_min_size(pos2(x, top), size)));
                self.item(&mut cell, at, size, acts);
            }
            self.drag_on(ui, acts);
        });
        self.lift(ui, row.with_max_y(row.max.y - SCROLL_BAR), out.state.clamped_offset().x, step, acts);
    }

    /// Dragged out of the row, a file can go to a folder.
    fn lift(&mut self, ui: &Ui, row: Rect, offset: f32, step: f32, acts: &mut Vec<Act>) {
        let (pressed, held, from, to) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.press_origin(), i.pointer.latest_pos()));
        // Noted at once: the row may have reached its end, and no longer be under the mouse.
        if pressed { self.film.under = from.filter(|_| ui.rect_contains_pointer(row)).and_then(|p| self.files.at(((p.x - row.min.x + offset) / step) as usize)).map(|e| e.path.clone()) }
        if !held { self.film.under = None }
        let (Some(from), Some(to)) = (from, to) else { return };
        if !self.can_drag() || self.look.drag.is_some() || ui.ctx().dragged_id().is_none() || !lifts(from, to, row) { return }
        let Some(at) = self.film.under.take().and_then(|p| self.files.position(&p)) else { return };
        let Some(e) = self.files.at(at).filter(|e| e.kind != Kind::Folder) else { return };
        if !self.files.selected.contains(&e.path) { acts.push(Act::Pick(at)) }
        self.look.drag = Some(None);
        self.film.still = Some(offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sideways_slides_and_out_of_the_row_lifts() {
        let row = Rect::from_min_max(pos2(200.0, 600.0), pos2(1000.0, 780.0));
        let from = pos2(500.0, 700.0);
        for to in [pos2(300.0, 700.0), pos2(300.0, 640.0), pos2(505.0, 690.0), pos2(500.0, 770.0)] { assert!(!lifts(from, to, row), "{to:?}") }
        for to in [pos2(510.0, 660.0), pos2(150.0, 700.0), pos2(700.0, 590.0)] { assert!(lifts(from, to, row), "{to:?}") }
    }

    #[test]
    fn only_what_is_in_sight_is_made() {
        assert_eq!(in_sight(0.0, 400.0, 100.0, 1000), 0..4);
        assert_eq!(in_sight(150.0, 400.0, 100.0, 1000), 1..6);
        // At the end, past it, and pulled further than the start.
        assert_eq!((in_sight(99_800.0, 400.0, 100.0, 1000), in_sight(200_000.0, 400.0, 100.0, 1000), in_sight(-50.0, 400.0, 100.0, 2)), (998..1000, 1000..1000, 0..2));
        assert_eq!(in_sight(0.0, 400.0, 100.0, 0), 0..0);
    }
}
