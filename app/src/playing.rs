//! Plays a video in the preview, the filmstrip and full-size review. Always without sound, and only once someone asks for it.
use crate::act::Act;
use crate::app::Bridge;
use crate::draw::{icon_button, Icon};
use crate::lang::t;
use crate::theme::color;
use crate::thumbs::PREVIEW;
use crate::views::fit;
use crate::widgets::WHOLE;
use bridgecraft_core::clock::Instant;
use bridgecraft_core::entry::{Entry, Stamp};
use eframe::egui::{self, vec2, Align2, Color32, FontId, Rect, TextureHandle, TextureOptions, Ui};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use bridgecraft_core::play::{self, Film, Next, PER_SECOND};
/// A browser has its own way to play videos, which isn't used yet.
#[cfg(target_arch = "wasm32")]
use nothing::*;
#[cfg(target_arch = "wasm32")]
mod nothing {
    pub const PER_SECOND: u32 = 30;
    pub enum Next { Picture(image::RgbaImage), Wait, End }
    pub struct Film;
    impl Film { pub fn take(&mut self) -> Next { Next::End } }
}

/// After this long without a picture, it is given up.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Playing {
    of: Option<(PathBuf, Stamp)>,
    film: Option<Film>,
    paused: bool,
    failed: bool,
    /// Where it is, in seconds, and how many pictures it has shown until there.
    at: f64,
    shown: u32,
    /// When it was drawn last, and since when it waits for a picture.
    last: Option<Instant>,
    waits: Option<Instant>,
    picture: Option<TextureHandle>,
    /// Whether it was drawn since the last look. What nobody sees doesn't play.
    seen: bool,
}

impl Playing {
    fn is_about(&self, e: &Entry) -> bool { self.of.as_ref().is_some_and(|(p, s)| *p == e.path && *s == e.stamp()) }
    fn plays(&self) -> bool { self.film.is_some() && !self.paused }

    /// Shows the picture whose time has come. One that comes late holds up the clock, not the window.
    fn go_on(&mut self, ctx: &egui::Context) {
        const LONGEST_STEP: f64 = 0.25;
        let now = Instant::now();
        let step = self.last.replace(now).map_or(0.0, |l| (now - l).as_secs_f64().min(LONGEST_STEP));
        if self.paused { return }
        let Some(film) = &mut self.film else { return };
        self.at += step;
        let (mut new, mut ended) = (None, false);
        while self.shown as f64 <= self.at * PER_SECOND as f64 {
            match film.take() {
                Next::Picture(p) => { new = Some(p); self.shown += 1; self.waits = None }
                Next::Wait => {
                    self.at = self.shown as f64 / PER_SECOND as f64;
                    ended = now - *self.waits.get_or_insert(now) > PATIENCE;
                    break
                }
                Next::End => { ended = true; break }
            }
        }
        if let Some(p) = new {
            let img = egui::ColorImage::from_rgba_unmultiplied([p.width() as usize, p.height() as usize], &p);
            match &mut self.picture { Some(t) => t.set(img, TextureOptions::LINEAR), None => self.picture = Some(ctx.load_texture("video", img, TextureOptions::LINEAR)) }
        }
        if ended { self.film = None; self.failed = self.shown == 0 }
        ctx.request_repaint_after(Duration::from_secs_f64(1.0 / (2 * PER_SECOND) as f64));
    }
}

#[cfg(target_arch = "wasm32")]
fn start(_: &Path) -> Option<Film> { None }
/// A test can't start itself as the app.
#[cfg(not(target_arch = "wasm32"))]
fn start(path: &Path) -> Option<Film> { if cfg!(test) { play::play_here(path) } else { play::play(path) } }

#[cfg(target_arch = "wasm32")]
pub fn can_play(_: &Entry) -> bool { false }
#[cfg(not(target_arch = "wasm32"))]
pub fn can_play(e: &Entry) -> bool { play::can_play(&e.path) && !e.online_only && !e.offline }

fn time(seconds: f64) -> String { let s = seconds as u64; format!("{}:{:02}", s / 60, s % 60) }

impl Bridge {
    /// Plays the current video, pauses it, or goes on. One that has ended starts again.
    pub fn play_or_pause(&mut self) {
        let Some(e) = self.files.current().filter(|e| can_play(e)).cloned() else { return };
        if self.playing.is_about(&e) && self.playing.film.is_some() { self.playing.paused = !self.playing.paused; return }
        let film = start(&e.path);
        // Its last picture stays until the first one is there.
        let picture = self.playing.picture.take().filter(|_| self.playing.is_about(&e));
        self.playing = Playing { of: Some((e.path.clone(), e.stamp())), failed: film.is_none(), film, picture, seen: true, ..Playing::default() };
    }

    #[cfg(debug_assertions)]
    pub fn is_playing(&self) -> bool { self.playing.plays() }

    /// Once for each time the window is drawn, before that.
    pub fn stop_unseen_video(&mut self) { if !std::mem::take(&mut self.playing.seen) && self.playing.of.is_some() { self.playing = Playing::default() } }

    pub fn video(&mut self, ui: &mut Ui, e: &Entry, area: Rect, acts: &mut Vec<Act>) {
        const BAR: f32 = 32.0;
        let (area, bar) = area.split_top_bottom_at_y(area.max.y - BAR);
        let here = self.playing.is_about(e);
        if here { self.playing.seen = true; self.playing.go_on(ui.ctx()) }
        match &self.playing.picture {
            Some(p) if here => { ui.painter_at(area).image(p.id(), fit(p.resolution_vec2(), area), WHOLE, Color32::WHITE); }
            _ => self.picture(ui, e, PREVIEW, area),
        }
        let plays = here && self.playing.plays();
        let words = if here && self.playing.failed { t("This video can't be played here").to_owned() } else if here { time(self.playing.at) } else { String::new() };
        let button = Rect::from_center_size(bar.center() - vec2(if words.is_empty() { 0.0 } else { 26.0 }, 0.0), vec2(26.0, 24.0));
        if here && self.playing.failed {
            ui.painter().text(bar.center(), Align2::CENTER_CENTER, words, FontId::proportional(13.0), color::MUTED);
            return;
        }
        ui.painter().text(button.right_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, words, FontId::proportional(13.0), color::TEXT);
        ui.scope_builder(egui::UiBuilder::new().max_rect(button), |ui| {
            let (icon, name) = if plays { (Icon::Pause, t("Pause")) } else { (Icon::Play, t("Play without sound")) };
            if icon_button(ui, icon, false, name).clicked() { acts.push(Act::PlayOrPause) }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_time_is_minutes_and_seconds() { assert_eq!([0.0, 9.99, 61.0, 3725.0].map(super::time), ["0:00", "0:09", "1:01", "62:05"]) }
}
