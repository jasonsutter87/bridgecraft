//! The pages of a PDF, in the preview, the filmstrip and full-size review. Only the one that is looked at is drawn.
use crate::act::Act;
use crate::app::Bridge;
use crate::commands::Command;
use crate::draw::{icon_button, Icon};
use crate::lang::t;
use crate::opening::away;
use crate::theme::color;
use crate::thumbs::PREVIEW;
use crate::tr;
use crate::views::fit;
use crate::widgets::WHOLE;
use bridgecraft_core::entry::{ext_of, Entry, Stamp};
use eframe::egui::{self, vec2, Align2, Color32, FontId, Rect, TextureHandle, TextureOptions, Ui};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// A page as a picture, and how many there are.
type Drawn = Option<(egui::ColorImage, usize)>;

#[derive(Default)]
pub struct Pages {
    /// Which PDF this is about, as it was then.
    of: Option<(PathBuf, Stamp)>,
    /// From 0.
    page: usize,
    /// How many it has, once that is known.
    all: usize,
    /// The longest side to draw. The same PDF can be in the preview and large at once, so it only grows.
    side: u32,
    shown: Option<(usize, u32, TextureHandle)>,
    /// One at a time. Someone who goes on quickly doesn't wait for the pages in between.
    asked: Option<(usize, u32, Receiver<Drawn>)>,
    failed: Option<usize>,
}

impl Pages {
    fn is_about(&self, e: &Entry) -> bool { self.of.as_ref().is_some_and(|(p, s)| *p == e.path && *s == e.stamp()) }
    /// The page this leads to, if there is one.
    fn beside(&self, later: bool) -> Option<usize> { if later { Some(self.page + 1).filter(|n| *n < self.all) } else { self.page.checked_sub(1) } }

    fn take(&mut self, ctx: &egui::Context) {
        let Some((n, side, answer)) = &self.asked else { return };
        let (n, side) = (*n, *side);
        match answer.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Some((img, all))) => {
                let how = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                self.all = all;
                self.shown = Some((n, side, ctx.load_texture("page", img, how)));
            }
            _ => self.failed = Some(n),
        }
        self.asked = None;
    }

    fn ask(&mut self, ctx: &egui::Context) {
        let Some((path, _)) = &self.of else { return };
        let known = self.failed == Some(self.page) || self.shown.as_ref().is_some_and(|s| (s.0, s.1) == (self.page, self.side));
        if known || self.asked.is_some() { return }
        let (path, n, side) = (path.clone(), self.page, self.side);
        self.asked = Some((n, side, away(ctx, move || draw(&path, n, side))));
    }
}

#[cfg(target_arch = "wasm32")]
fn draw(_: &Path, _: usize, _: u32) -> Drawn { None }
#[cfg(not(target_arch = "wasm32"))]
fn draw(path: &Path, n: usize, side: u32) -> Drawn {
    use bridgecraft_core::pdf;
    // A test can't start itself as the app.
    let p = if cfg!(test) { pdf::draw(path, n, side) } else { pdf::page(path, n, side) }?;
    Some((egui::ColorImage::from_rgba_unmultiplied([p.img.width() as usize, p.img.height() as usize], &p.img), p.of))
}

pub fn has_pages(e: &Entry) -> bool { !crate::WEB && ext_of(&e.path) == "pdf" && !e.online_only && !e.offline }

/// How high the strip with the buttons is.
const BAR: f32 = 32.0;

/// How large to draw a page for this many pixels. In steps, so that a window that grows bit by bit doesn't ask each time.
fn side_for(pixels: f32) -> u32 { const STEP: f32 = 512.0; ((pixels / STEP).ceil().clamp(1.0, 8.0) * STEP) as u32 }

impl Bridge {
    /// Whether the current file is a PDF with a page before or after the one that is shown.
    pub fn can_turn_page(&self, later: bool) -> bool { self.files.current().is_some_and(|e| self.pages.is_about(e)) && self.pages.beside(later).is_some() }
    pub fn turn_page(&mut self, later: bool) { if let Some(n) = self.pages.beside(later) { self.pages.page = n } }

    /// Draws a file large: a PDF with its pages, a video that can be played, and everything else as it is.
    pub fn large_picture(&mut self, ui: &mut Ui, e: &Entry, area: Rect, acts: &mut Vec<Act>) {
        if crate::playing::can_play(e) { return self.video(ui, e, area, acts) }
        if !has_pages(e) { return self.picture(ui, e, PREVIEW, area) }
        if !self.pages.is_about(e) { self.pages = Pages { of: Some((e.path.clone(), e.stamp())), ..Pages::default() } }
        // The buttons have a strip of their own, so that they hide nothing of the page.
        let (area, bar) = area.split_top_bottom_at_y(if self.pages.all > 1 { area.max.y - BAR } else { area.max.y });
        let ctx = ui.ctx().clone();
        self.pages.side = self.pages.side.max(side_for(area.width().max(area.height()) * ctx.pixels_per_point()));
        self.pages.take(&ctx);
        self.pages.ask(&ctx);
        let p = &self.pages;
        // The page before it stays until the new one is there.
        match &p.shown {
            _ if p.failed == Some(p.page) && p.all > 0 => { ui.painter_at(area).text(area.center(), Align2::CENTER_CENTER, t("This page can't be shown"), FontId::proportional(13.0), color::MUTED); }
            Some((.., texture)) => { ui.painter_at(area).image(texture.id(), fit(texture.resolution_vec2(), area), WHOLE, Color32::WHITE); }
            // Locked or damaged, or not there yet. The system may have a picture of its first page.
            None => self.picture(ui, e, PREVIEW, area),
        }
        if self.pages.all > 1 { self.page_bar(ui, bar, acts) }
    }

    fn page_bar(&self, ui: &mut Ui, bar: Rect, acts: &mut Vec<Act>) {
        let at = Rect::from_center_size(bar.center(), vec2(bar.width().min(190.0), bar.height()));
        let words = tr!("Page {n} of {all}", n = self.pages.page + 1, all = self.pages.all);
        ui.painter().text(at.center(), Align2::CENTER_CENTER, words, FontId::proportional(13.0), color::TEXT);
        for (c, icon, x) in [(Command::PageBefore, Icon::Back, at.min.x + 16.0), (Command::PageAfter, Icon::Forward, at.max.x - 16.0)] {
            let spot = Rect::from_center_size(egui::pos2(x, at.center().y), vec2(26.0, 24.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(spot), |ui| {
                if !c.enabled(self) { ui.disable() }
                if icon_button(ui, icon, false, &c.name()).clicked() { acts.push(c.act(self)) }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_is_drawn_as_large_as_it_is_seen_but_in_steps() {
        assert_eq!([1.0, 512.0, 513.0, 1900.0, 1e6].map(side_for), [512, 512, 1024, 2048, 4096]);
    }
}
