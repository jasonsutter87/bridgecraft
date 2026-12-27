//! Looking closer at the photo in full-size review: by click, keys, wheel or pinch.
use crate::app::Bridge;
use crate::draw;
use crate::tr;
use crate::thumbs::{Pic, OWN_SIZE, PREVIEW};
use crate::widgets::WHOLE;
use bridgecraft_core::entry::Entry;
use bridgecraft_core::pictures::can_show;
use eframe::egui::{pos2, vec2, Color32, CursorIcon, Pos2, Rect, Sense, Ui, Vec2};
use std::path::PathBuf;

/// How many of the screen's pixels one of the photo's takes, for the keys to step through.
const STEPS: [f32; 13] = [0.05, 0.1, 0.17, 0.25, 0.33, 0.5, 0.67, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0];
const MOST: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom { In, Out, /** 100%, or back to all of it. */ Swap }

/// How the photo in review is shown. Another photo starts as a whole again.
#[derive(Default)]
pub struct Closeup {
    path: PathBuf,
    /// None fits all of it in the window. 1 is 100%.
    scale: Option<f32>,
    /// The spot in the middle of the window, from 0 to 1 across the photo.
    middle: Vec2,
    pub asked: Option<Zoom>,
    /// What it comes to now, for the bar below.
    pub says: String,
}

/// Where a photo of this size goes: with this spot in the middle, but with no empty
/// space on a side while there is more to see. Whole pixels, so that 100% is exact.
fn placed(area: Rect, size: Vec2, middle: Vec2, pixel: f32) -> Rect {
    let along = |from: f32, room: f32, long: f32, at: f32| {
        let start = if long <= room { from + (room - long) / 2.0 } else { (from + room / 2.0 - at * long).clamp(from + room - long, from) };
        (start / pixel).round() * pixel
    };
    Rect::from_min_size(pos2(along(area.min.x, area.width(), size.x, middle.x), along(area.min.y, area.height(), size.y, middle.y)), size)
}
/// The spot that has to be in the middle so that what is under the pointer stays there.
fn kept(area: Rect, now: Rect, pointer: Pos2, size: Vec2) -> Vec2 {
    let under = ((pointer - now.min) / now.size()).clamp(Vec2::ZERO, Vec2::splat(1.0));
    under + (area.center() - pointer) / size
}
/// The next step in or out. None when all of it fits.
fn step(now: f32, fits: f32, into: bool) -> Option<f32> {
    if into { return Some(STEPS.into_iter().find(|s| *s > now * 1.01).unwrap_or(MOST)) }
    STEPS.into_iter().rev().find(|s| *s < now * 0.99).filter(|s| *s > fits)
}

impl Bridge {
    pub fn can_zoom(&self) -> bool { self.review && self.files.current().is_some_and(|e| can_show(e.kind) && !e.online_only) }

    /// Forgets the large picture, which takes a lot of memory.
    pub fn leave_closeup(&mut self) { self.closeup = Closeup::default(); self.thumbs.drop_whole() }

    pub fn reviewed(&mut self, ui: &mut Ui, e: &Entry, area: Rect) {
        if self.closeup.path != e.path { self.closeup = Closeup { path: e.path.clone(), asked: None, ..Closeup::default() } }
        self.closeup.says.clear();
        if !self.can_zoom() { return self.picture(ui, e, PREVIEW, area) }
        // Without the keyboard's focus, which would keep the arrow keys from moving on.
        let resp = ui.interact(area, ui.scope_id().with("photo"), Sense::CLICK | Sense::DRAG);
        let (pinch, wheel) = if resp.hovered() { ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta())) } else { (1.0, Vec2::ZERO) };
        let asked = self.closeup.asked.take().or(resp.clicked().then_some(Zoom::Swap));

        let mut whole = None;
        if self.closeup.scale.is_some() || asked.is_some() || pinch != 1.0 { whole = Some(self.thumbs.get(&e.path, OWN_SIZE).clone()) }
        let known = match &whole { Some(Pic::Pieces(size, _)) => Some(*size), _ => self.files.facts.get(&e.path).and_then(|f| f.size).map(|s| vec2(s[0] as f32, s[1] as f32)) };
        // RAW photos often don't say. Then it is shown as a whole until it has been read.
        let Some(own) = known.filter(|s| s.x >= 1.0 && s.y >= 1.0) else {
            if asked.is_some() { self.closeup.scale = if self.closeup.scale.is_some() { None } else { Some(1.0) }; self.closeup.middle = Vec2::splat(0.5) }
            if self.closeup.scale.is_some() { self.closeup.says = says(&whole, None) }
            return self.picture(ui, e, PREVIEW, area);
        };
        let pixel = 1.0 / ui.ctx().pixels_per_point();
        let fits = (area.width() / own.x).min(area.height() / own.y) / pixel;
        let place = |c: &Closeup| { let s = c.scale.unwrap_or(fits); placed(area, own * s * pixel, if c.scale.is_some() { c.middle } else { Vec2::splat(0.5) }, pixel) };
        let now = place(&self.closeup);
        let scale = self.closeup.scale.unwrap_or(fits);
        let to = match asked {
            Some(Zoom::Swap) => if self.closeup.scale.is_some() { None } else { Some(1.0) },
            Some(way) => step(scale, fits, way == Zoom::In),
            None if pinch != 1.0 => Some((scale * pinch).min(MOST.max(fits))).filter(|s| *s > fits),
            None => self.closeup.scale,
        };
        if to != self.closeup.scale {
            let pointer = resp.interact_pointer_pos().or(resp.hover_pos()).unwrap_or(area.center());
            if let Some(s) = to { self.closeup.middle = kept(area, now, pointer, own * s * pixel) }
            self.closeup.scale = to;
        }
        if to.is_some() { self.closeup.middle -= (resp.drag_delta() + wheel) / (own * to.unwrap_or(fits) * pixel) }
        let at = place(&self.closeup);
        // What can't be seen doesn't count, or a drag back would first do nothing for a while.
        self.closeup.middle = (area.center() - at.min) / at.size();
        let more = at.width() > area.width() + pixel || at.height() > area.height() + pixel;
        ui.ctx().set_cursor_icon(match () {
            _ if !resp.hovered() => CursorIcon::Default,
            _ if resp.dragged() && more => CursorIcon::Grabbing,
            _ if self.closeup.scale.is_some() => CursorIcon::ZoomOut,
            _ => CursorIcon::ZoomIn,
        });
        if self.closeup.scale.is_none() { return self.picture(ui, e, PREVIEW, area) }
        let painter = ui.painter_at(area);
        match &whole {
            Some(Pic::Pieces(size, all)) => for (part, t) in all.iter() {
                let k = at.size() / *size;
                let r = Rect::from_min_max(at.min + part.min.to_vec2() * k, at.min + part.max.to_vec2() * k);
                if r.intersects(area) { painter.image(t.id(), r, WHOLE, Color32::WHITE); }
            },
            _ => match self.thumbs.get(&e.path, PREVIEW) {
                Pic::Ready(t) => { painter.image(t.id(), at, WHOLE, Color32::WHITE); }
                _ => draw::card(&painter, area, e.kind, ""),
            },
        }
        self.closeup.says = says(&whole, self.closeup.scale);
    }
}

fn says(whole: &Option<Pic>, scale: Option<f32>) -> String {
    let percent = scale.map_or(String::new(), |s| format!("{:.0}%", s * 100.0));
    match whole {
        Some(Pic::Pieces(..)) => percent,
        Some(Pic::Failed) => tr!("{percent} of a smaller copy. The full picture can't be read", percent).trim_start().into(),
        _ => tr!("{percent} Reading the full picture…", percent).trim_start().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(800.0, 600.0) };

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let fits = placed(AREA, vec2(800.0, 400.0), Vec2::splat(0.5), 1.0);
        let pointer = pos2(600.0, 250.0);
        let size = vec2(4000.0, 2000.0);
        let close = placed(AREA, size, kept(AREA, fits, pointer, size), 1.0);
        let spot = |r: Rect| (pointer - r.min) / r.size();
        assert!((spot(fits) - spot(close)).length() < 0.001, "{:?} {:?}", spot(fits), spot(close));
        // At a corner, the photo's edge stops at the window's.
        let corner = placed(AREA, size, kept(AREA, fits, pos2(0.0, 100.0), size), 1.0);
        assert_eq!(corner.min, pos2(0.0, 0.0));
        // One smaller than the window is in the middle, on whole pixels.
        assert_eq!(placed(AREA, vec2(101.0, 50.0), vec2(0.9, 0.1), 0.5).min, pos2(349.5, 275.0));
    }

    #[test]
    fn steps_pass_100_percent_and_end_with_all_of_it() {
        let mut all = vec![];
        let mut now = 0.28;
        while let Some(s) = step(now, 0.28, true).filter(|s| *s > now) { all.push(s); now = s }
        assert_eq!(all, [0.33, 0.5, 0.67, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0]);
        assert_eq!((step(0.5, 0.28, false), step(0.33, 0.28, false)), (Some(0.33), None));
    }
}
