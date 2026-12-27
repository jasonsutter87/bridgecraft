//! Several selected photos beside each other, in the large part of the filmstrip.
use crate::act::Act;
use crate::app::{Bridge, View};
use crate::lang::t;
use crate::theme::color;
use crate::thumbs::{PREVIEW, SHARP};
use crate::tr;
use crate::views::{cut, rating_row, GAP, NAME, RATING_ROW};
use bridgecraft_core::entry::Entry;
use bridgecraft_core::pictures::can_show;
use eframe::egui::{pos2, vec2, Pos2, Rect, Sense, Ui, Vec2};

/// More would be too small to compare, and take a lot of memory.
pub const MOST: usize = 16;
/// Photos that don't say their shape are taken to be 3 by 2.
const USUAL_SHAPE: f32 = 1.5;
const NAME_ROW: f32 = 18.0;

/// How many go in a row so that these photos, wide by high, become largest in the area.
fn columns(area: Vec2, shapes: &[f32]) -> usize {
    let covered = |columns: usize| {
        let cell = cell(area, columns, shapes.len());
        shapes.iter().map(|s| cell.x.min(cell.y * s).powi(2) / s).sum::<f32>()
    };
    // The first of equals, so that it doesn't jump between them.
    (1..=shapes.len().max(1)).reduce(|best, c| if covered(c) > covered(best) * 1.001 { c } else { best }).unwrap_or(1)
}

fn cell(area: Vec2, columns: usize, all: usize) -> Vec2 {
    let rows = all.div_ceil(columns).max(1);
    let one = |room: f32, n: usize| ((room - GAP * (n - 1) as f32) / n as f32).max(1.0);
    vec2(one(area.x, columns), one(area.y, rows))
}

/// Where each goes. The last row is in the middle if it isn't full.
fn places(area: Rect, columns: usize, all: usize) -> Vec<Rect> {
    let size = cell(area.size(), columns, all);
    (0..all).map(|i| {
        let row = i / columns;
        let here = columns.min(all - row * columns);
        let left = area.center().x - (here as f32 * (size.x + GAP) - GAP) / 2.0;
        let corner: Pos2 = pos2(left + (i % columns) as f32 * (size.x + GAP), area.min.y + row as f32 * (size.y + GAP));
        Rect::from_min_size(corner, size)
    }).collect()
}

impl Bridge {
    /// Where the selected photos are among those shown, `most` of them.
    fn chosen_photos(&self, most: usize) -> Vec<usize> {
        // Without going through a large folder for nothing.
        if self.files.selected.len() < 2 { return vec![] }
        (0..self.files.shown.len()).filter(|&i| self.files.at(i).is_some_and(|e| can_show(e.kind) && self.files.selected.contains(&e.path))).take(most).collect()
    }

    /// Whether the filmstrip shows several photos instead of a large one.
    pub fn is_side_by_side(&self) -> bool { self.look.view == View::Filmstrip && !self.review && self.chosen_photos(2).len() == 2 }

    pub fn side_by_side(&mut self, ui: &mut Ui, area: Rect, acts: &mut Vec<Act>) {
        let mut photos = self.chosen_photos(MOST + 1);
        let more = photos.len() > MOST;
        photos.truncate(MOST);
        let area = if more { self.say_there_are_more(ui, area) } else { area };
        let words = if self.look.captions { NAME_ROW + RATING_ROW } else { 0.0 };
        let shapes: Vec<f32> = photos.iter().filter_map(|&i| self.files.at(i)).map(|e| self.known_shape(e).unwrap_or(USUAL_SHAPE)).collect();
        // The words take the same from each row, so only the photos' part counts.
        let rows = |c: usize| photos.len().div_ceil(c) as f32;
        let first = columns(area.size(), &shapes);
        let columns = columns(area.size() - vec2(0.0, words * rows(first)), &shapes);
        for (&at, r) in photos.iter().zip(places(area, columns, photos.len())) { self.beside_others(ui, at, r, words, acts) }
    }

    fn say_there_are_more(&self, ui: &Ui, area: Rect) -> Rect {
        let (top, row) = area.split_top_bottom_at_y(area.max.y - NAME_ROW);
        let words = cut(ui, &tr!("Only the first {n} are shown", n = MOST), NAME, color::MUTED, row.width(), 1);
        ui.painter().galley(row.center() - words.size() / 2.0, words, color::MUTED);
        top.with_max_y(top.max.y - GAP)
    }

    /// Wide by high, once it is known.
    fn known_shape(&self, e: &Entry) -> Option<f32> {
        self.files.facts.get(&e.path).and_then(|f| f.size).filter(|s| s[0] > 0 && s[1] > 0).map(|[w, h]| (w as f32 / h as f32).clamp(0.1, 10.0))
    }

    /// One of them, with its name and stars. A click shows it alone.
    fn beside_others(&mut self, ui: &mut Ui, at: usize, r: Rect, words: f32, acts: &mut Vec<Act>) {
        let Some(e) = self.files.at(at).cloned() else { return };
        let photo = r.with_max_y(r.max.y - words);
        let sharp = photo.size().max_elem() * ui.ctx().pixels_per_point() > SHARP as f32;
        self.picture(ui, &e, if sharp { PREVIEW } else { SHARP }, photo);
        if words > 0.0 {
            // Right under the photo, or at the bottom while nobody knows how high that is.
            let seen = self.known_shape(&e).map_or(photo.size(), |s| vec2(photo.width().min(photo.height() * s), photo.height().min(photo.width() / s)));
            let below = Rect::from_min_size(photo.center() + vec2(-seen.x, seen.y) / 2.0, vec2(photo.max.x - photo.center().x + seen.x / 2.0, words));
            let name = cut(ui, &e.name, NAME, color::TEXT, below.width(), 1);
            ui.painter().galley(below.min, name, color::TEXT);
            let tags = self.files.tags_to_show(&e.path);
            // Without buttons: those would give their stars to all that are selected.
            rating_row(ui, &e, &tags, false, below.with_min_y(below.min.y + NAME_ROW), acts);
        }
        let resp = ui.interact(r, ui.scope_id().with(("beside", at)), Sense::click());
        resp.widget_info(|| eframe::egui::WidgetInfo::selected(eframe::egui::Role::Button, true, true, &e.name));
        self.item_events(ui, at, true, resp.on_hover_text(t("Click to see only this one")), acts);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_become_as_large_as_they_can() {
        let (wide, tall) = (vec2(1200.0, 600.0), vec2(500.0, 1200.0));
        for (area, shapes, best) in [
            (wide, vec![1.5; 2], 2), (tall, vec![1.5; 2], 1), (wide, vec![0.67; 4], 4), (wide, vec![1.5; 4], 2),
            (wide, vec![1.5; 6], 3), (tall, vec![0.67; 4], 2), (wide, vec![1.5], 1), (wide, vec![], 1),
        ] { assert_eq!(columns(area, &shapes), best, "{area:?} {shapes:?}") }
    }

    #[test]
    fn all_have_their_place_and_none_covers_another() {
        for size in [vec2(1200.0, 600.0), vec2(300.0, 200.0), vec2(20.0, 10.0)] {
            let area = Rect::from_min_size(pos2(200.0, 80.0), size);
            for all in 2..=MOST {
                for columns in 1..=all {
                    let places = places(area, columns, all);
                    assert_eq!(places.len(), all);
                    for (i, a) in places.iter().enumerate() {
                        assert!(size.x < 100.0 || area.expand(0.1).contains_rect(*a), "{all} in rows of {columns}: {a:?}");
                        assert!(places[..i].iter().all(|b| !a.shrink(0.1).intersects(b.shrink(0.1))), "{all} in rows of {columns}");
                    }
                }
            }
        }
        // Three in rows of two: the last is in the middle.
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        assert_eq!(places(area, 2, 3)[2].center().x, 400.0);
    }
}
