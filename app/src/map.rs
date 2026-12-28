//! The Map view: photos where they were taken, those close together in one hotspot,
//! and below the map a strip with the photos of the hotspot that was clicked.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::bars::street_act;
use crate::commands::Command;
use crate::draw::{self, Icon, icon_button};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::listing::Listing;
use crate::squares::Squares;
use crate::streets::{self, Trouble};
use crate::text::keys_text;
use crate::theme::color;
use crate::views::told;
use crate::thumbs::{Pic, THUMB};
use bridgecraft_core::background;
use bridgecraft_core::clock::Instant;
use bridgecraft_core::map::{flat, round, Flat, Hotspot, Hotspots, Sight, APART};
use bridgecraft_core::world::{self, World};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

/// The side of a hotspot's picture.
const COVER: f32 = 50.0;
const STRIP: f32 = 122.0;
/// Closer than this, fitting a single place shows nothing but land.
const FIT_ZOOM: f64 = 9.0;

/// Which photos the strip shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Strip { #[default] Empty, Picked(HashSet<PathBuf>), NoPlace, Away }

pub struct MapView {
    pub sight: Sight,
    /// The person moved the map, so it no longer follows the photos by itself.
    moved: bool,
    hotspots: Hotspots,
    /// The photos that have a location, by number, and where that is.
    places: Vec<(u32, Flat)>,
    /// Photos without a location, and how many haven't been read yet.
    pub nowhere: Vec<usize>,
    pub unread: usize,
    /// Photos that may have a location, but are online only.
    pub away: Vec<usize>,
    pub strip: Strip,
    strip_photos: Vec<usize>,
    /// Where the photos in the strip were taken, if it is one hotspot.
    strip_at: Option<Flat>,
    /// Which state of the listing all this is from.
    from: Option<(u64, u64)>,
    /// Many photos are grouped beside the window.
    pub grouping: Grouping,
    refreshed: Instant,
    squares: Option<Squares>,
    /// The level of the street map in view, and since when.
    level: (u8, Instant),
    /// Where the hotspot is that has the keyboard, for zooming.
    pub focus: Option<[f64; 2]>,
}

/// This many photos are grouped in a moment, so nobody has to wait for that.
const AT_ONCE: usize = 3000;

/// Groups many photos on a thread of its own, so that the window goes on. One at a
/// time: of what is asked for meanwhile, only the last still matters.
#[derive(Default)]
pub struct Grouping { busy: Option<(u64, mpsc::Receiver<Hotspots>)>, waiting: Option<(u64, Vec<(u32, Flat)>)> }

impl Grouping {
    pub fn is_busy(&self) -> bool { self.busy.is_some() || self.waiting.is_some() }

    fn ask(&mut self, version: u64, photos: Vec<(u32, Flat)>, ctx: &egui::Context) {
        self.waiting = Some((version, photos));
        self.next(ctx);
    }

    fn next(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() { return }
        let Some((version, photos)) = self.waiting.take() else { return };
        let ((send, done), ctx) = (mpsc::channel(), ctx.clone());
        background::once("map", move || {
            let _ = send.send(Hotspots::new(&photos));
            ctx.request_repaint();
        });
        self.busy = Some((version, done));
    }

    /// The hotspots once they are there, if they are still about this listing.
    fn done(&mut self, version: u64, ctx: &egui::Context) -> Option<Hotspots> {
        let (of, done) = self.busy.as_ref()?;
        let (of, h) = match done.try_recv() { Ok(h) => (*of, Some(h)), Err(mpsc::TryRecvError::Empty) => return None, Err(_) => (*of, None) };
        self.busy = None;
        self.next(ctx);
        h.filter(|_| of == version)
    }
}

impl Default for MapView {
    fn default() -> MapView {
        MapView {
            sight: Sight::new([800.0, 500.0]), moved: false, hotspots: Hotspots::default(), places: vec![], nowhere: vec![], unread: 0, away: vec![],
            strip: Strip::Empty, strip_photos: vec![], strip_at: None, from: None, grouping: Grouping::default(), refreshed: Instant::now(), squares: None, level: (0, Instant::now()), focus: None,
        }
    }
}


impl MapView {
    /// For another folder: start again, but keep the squares.
    pub fn leave(&mut self) { *self = MapView { squares: self.squares.take(), sight: Sight::new(self.sight.size), ..Default::default() } }

    pub fn photos(&self) -> usize { self.places.len() + self.nowhere.len() + self.away.len() + self.unread }

    /// Takes in changes to the files. While many locations are being read, only now and then.
    fn refresh(&mut self, files: &Listing, ctx: &egui::Context) {
        const BETWEEN: Duration = Duration::from_millis(300);
        let now = (files.version, files.facts_version);
        // The numbers of the photos only mean something in the listing they are from.
        if let Some(h) = self.grouping.done(files.version, ctx) { self.hotspots = h }
        if self.from == Some(now) { return }
        let same_files = self.from.is_some_and(|f| f.0 == now.0);
        if same_files && self.grouping.is_busy() { return }
        if same_files && self.refreshed.elapsed() < BETWEEN { return ctx.request_repaint_after(BETWEEN) }
        let mut found = vec![];
        self.nowhere.clear();
        self.away.clear();
        self.unread = 0;
        for (i, &e) in files.shown.iter().enumerate() {
            let e = &files.entries[e];
            if !e.kind.is_photo() { continue }
            match files.facts.get(&e.path).map(|f| f.spot) {
                None | Some(None) if !e.offline && (e.online_only || e.sidecar_online_only) => self.away.push(i),
                None => self.unread += 1,
                Some(None) => self.nowhere.push(i),
                Some(Some(s)) => found.push((i as u32, flat(s))),
            }
        }
        if found.len() <= AT_ONCE { self.hotspots = Hotspots::new(&found); self.grouping.waiting = None }
        else {
            if !same_files { self.hotspots = Hotspots::default() }
            self.grouping.ask(files.version, found.clone(), ctx);
        }
        self.places = found;
        self.fill_strip(files);
        (self.from, self.refreshed) = (Some(now), Instant::now());
        if !self.moved { self.fit() }
    }

    fn fill_strip(&mut self, files: &Listing) {
        self.strip_photos = match &self.strip {
            Strip::Empty => vec![],
            Strip::NoPlace => self.nowhere.clone(),
            Strip::Away => self.away.clone(),
            Strip::Picked(p) => (0..files.shown.len()).filter(|&i| files.at(i).is_some_and(|e| p.contains(&e.path))).collect(),
        };
        if self.strip_photos.is_empty() { self.strip = Strip::Empty }
    }

    fn fit(&mut self) {
        let all: Vec<Flat> = self.places.iter().map(|p| p.1).collect();
        self.sight = self.sight.fitted(&all, APART * 0.7, FIT_ZOOM);
    }
    pub fn fit_all(&mut self) { self.moved = false; self.fit() }

    fn go(&mut self, to: Sight) { (self.sight, self.moved) = (to, true) }
    /// Around the hotspot that has the keyboard, or else the middle.
    pub fn zoom(&mut self, by: f64) { self.go(self.sight.zoomed(by, self.focus.unwrap_or(self.sight.size.map(|s| s / 2.0)))) }
    /// Closer to a hotspot, which is then in the middle.
    pub fn zoom_to(&mut self, at: Flat) { self.go(Sight { center: at, ..self.sight }.zoomed(2.0, self.sight.size.map(|s| s / 2.0))) }
    pub fn pan(&mut self, by: [f64; 2]) { self.go(self.sight.dragged(by)) }

    /// Puts photos in the strip, by number, or takes these out if they are all there.
    /// Says which photos it holds now.
    pub fn pick(&mut self, files: &Listing, photos: &[usize], at: Option<Flat>, more: bool) -> Vec<usize> {
        self.moved = true;
        let paths = || photos.iter().filter_map(|&i| files.at(i)).map(|e| e.path.clone());
        let kept = match std::mem::take(&mut self.strip) { Strip::Picked(p) if more => p, _ => HashSet::new() };
        self.strip_at = at.filter(|_| kept.is_empty());
        let had = paths().all(|p| kept.contains(&p));
        let now: HashSet<PathBuf> = if had { let gone: HashSet<_> = paths().collect(); &kept - &gone } else { kept.into_iter().chain(paths()).collect() };
        self.strip = if now.is_empty() { Strip::Empty } else { Strip::Picked(now) };
        self.fill_strip(files);
        self.strip_photos.clone()
    }
    /// "3 photos, near Oslo". Leaves the city out when they are too far apart for one.
    fn describe(&self, photos: &[usize], at: Option<Flat>) -> String {
        const TOGETHER: f64 = 60.0;
        let place = |i: &usize| self.places.binary_search_by_key(&(*i as u32), |p| p.0).ok().map(|n| self.places[n].1);
        let together = |at: &Flat| photos.iter().filter_map(place).all(|p| round(p).km_to(round(*at)) < TOGETHER);
        let whereabouts = world::ready().zip(at.filter(together)).and_then(|(w, a)| whereabouts(w, a));
        format!("{}{}", tn("{n} photo", "{n} photos", photos.len()), whereabouts.map_or(String::new(), |w| format!(", {w}")))
    }
    /// What the photos of the strip are.
    fn strip_title(&self, photos: &[usize]) -> String {
        match &self.strip {
            Strip::NoPlace => tn("{n} photo with no location", "{n} photos with no location", photos.len()),
            Strip::Away => tn("{n} photo not downloaded", "{n} photos not downloaded", photos.len()),
            Strip::Picked(_) => self.describe(photos, self.strip_at),
            Strip::Empty if self.places.is_empty() => String::new(),
            Strip::Empty => t("Click a hotspot to see its photos here").into(),
        }
    }
    pub fn show_strip(&mut self, files: &Listing, which: Strip) { self.strip = which; self.fill_strip(files) }
}

/// "near Oslo", or how far from it.
fn whereabouts(world: &World, at: Flat) -> Option<String> {
    const NEAR: f64 = 25.0;
    let (city, km) = world.nearest(round(at))?;
    Some(if km < NEAR { tr!("near {city}", city = city.name) } else { tr!("{km} km from {city}", km = format!("{km:.0}"), city = city.name) })
}

fn nearest_city(at: Flat) -> Option<String> { world::ready()?.nearest(round(at)).map(|(c, km)| tr!("Nearest city: {city}, {km} km", city = c.name, km = format!("{km:.0}"))) }

fn on(area: Rect, p: [f64; 2]) -> Pos2 { area.min + vec2(p[0] as f32, p[1] as f32) }

/// A label with a dark edge, readable on land and water.
fn label(painter: &egui::Painter, at: Pos2, g: std::sync::Arc<egui::Galley>) {
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] { painter.galley_with_override_text_color(at + d, g.clone(), color::BG); }
    painter.galley(at, g, color::TEXT);
}

impl Bridge {
    /// Selects the photos of a hotspot. The first of them that stays selected is the current one.
    pub fn pick_place(&mut self, photos: &[usize], at: Flat, more: bool) {
        let all = self.map.pick(&self.files, photos, Some(at), more);
        self.files.pick_all(&all, photos.iter().copied().min().filter(|p| all.contains(p)).or(all.first().copied()).unwrap_or(0));
    }

    pub fn map_view(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        self.map.refresh(&self.files, ui.ctx());
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let all = ui.available_rect_before_wrap();
        let (area, below) = all.split_top_bottom_at_y(all.max.y - STRIP);
        self.map_area(ui, area, acts);
        ui.scope_builder(egui::UiBuilder::new().max_rect(below.with_min_y(below.min.y + 6.0)), |ui| self.strip(ui, acts));
        ui.advance_cursor_after_rect(all);
    }

    fn map_area(&mut self, ui: &mut Ui, area: Rect, acts: &mut Vec<Act>) {
        /// From here on there may be nothing in view but land, and no telling where.
        const ALONE: f64 = 6.0;
        let size = [area.width() as f64, area.height() as f64];
        if self.map.sight.size != size {
            self.map.sight = self.map.sight.resized(size);
            if !self.map.moved { self.map.fit() }
        }
        // Not something to stop at with Tab: the arrow keys work without it.
        let back = ui.interact(area, ui.scope_id().with("map"), Sense::CLICK | Sense::DRAG);
        back.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Group, true, t("Map. The arrow keys move it, plus and minus zoom, and Tab goes from hotspot to hotspot")));
        self.move_map(ui, area, &back);

        let painter = ui.painter_at(area);
        painter.rect_filled(area, 4.0, color::WATER);
        let sight = self.map.sight;
        let squares = self.map.squares.get_or_insert_with(|| Squares::built_in(ui.ctx()));
        squares.draw(&painter, area, &sight, Squares::level(sight.zoom, ui.ctx().pixels_per_point()), true);
        let streets = self.draw_streets(ui, &painter, area, &sight);
        if self.look.grid_lines { parallels(&painter, area, &sight) }

        // Hotspots that are partly in view count too.
        let room = COVER as f64;
        let spots: Vec<(Hotspot, Pos2)> = self.map.hotspots.at_zoom(sight.zoom).iter().map(|h| (*h, sight.on_screen(h.at)))
            .filter(|(_, [x, y])| *x > -room && *y > -room && *x < size[0] + room && *y < size[1] + room).map(|(h, p)| (h, on(area, p))).collect();
        let covers: Vec<Rect> = spots.iter().map(|s| Rect::from_center_size(s.1, vec2(COVER, COVER))).collect();
        // The street map has names of its own.
        let named = world::ready().filter(|_| !streets).map(|w| cities(&painter, area, &sight, w, &covers));
        self.map.focus = None;
        let selected = self.selected_flags();
        for (h, r) in spots.iter().zip(covers) { self.hotspot(ui, &h.0, r, area, &selected, acts) }
        scale_bar(&painter, area, &sight, if named == Some(0) && sight.zoom > ALONE { nearest_city(sight.center) } else { None }, streets);
        self.map_buttons(ui, area, acts);
        if streets { self.street_credit(ui, area) }
        self.map_message(ui, area);
        painter.rect_stroke(area, 4.0, Stroke::new(1.0, color::BORDER), StrokeKind::Inside);
    }

    /// Over the built-in map, which shows until each picture is there.
    fn draw_streets(&mut self, ui: &Ui, painter: &egui::Painter, area: Rect, sight: &Sight) -> bool {
        /// Levels that are only passed on the way to another aren't asked for.
        const PASSING: Duration = Duration::from_millis(250);
        let Some(squares) = self.streets.squares() else { return false };
        let level = streets::level(sight.zoom);
        if self.map.level.0 != level { self.map.level = (level, Instant::now()) }
        let rests = self.map.level.1.elapsed() >= PASSING;
        squares.draw(painter, area, sight, level, rests);
        if !rests { ui.ctx().request_repaint_after(PASSING) }
        true
    }

    /// Who made the street map. Their licence asks for this to be in plain sight.
    fn street_credit(&self, ui: &mut Ui, area: Rect) {
        const ROOMY: f32 = 560.0;
        const HIGH: f32 = 22.0;
        let row = Rect::from_min_max(area.right_bottom() - vec2(area.width(), HIGH + 2.0), area.right_bottom() - vec2(2.0, 2.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Max)), |ui| {
            Frame::new().fill(color::PANEL).corner_radius(3).inner_margin(Margin::symmetric(6, 2)).show(ui, |ui| {
                let link = |ui: &mut Ui, (text, to): (&str, &str)| { ui.hyperlink_to(RichText::new(text).size(11.5), to); };
                link(ui, streets::credit());
                if area.width() > ROOMY { link(ui, streets::report()) }
            });
        });
        let Some(trouble) = self.streets.trouble() else { return };
        let text = if trouble == Trouble::Refused { t("OpenStreetMap asked us to wait. This is the built-in map") } else { t("The street map can't be reached. This is the built-in map") };
        let g = ui.painter().layout(text.into(), FontId::proportional(12.5), color::TEXT, (area.width() - 80.0).max(80.0));
        label(&ui.painter_at(area), area.min + vec2(12.0, 10.0), g);
    }

    fn move_map(&mut self, ui: &Ui, area: Rect, back: &Response) {
        const POINTS_PER_ZOOM: f64 = 160.0;
        if back.dragged() {
            let d = back.drag_delta();
            self.map.pan([d.x as f64, d.y as f64]);
        }
        if back.dragged() || back.is_pointer_button_down_on() { ui.set_cursor_icon(egui::CursorIcon::Grabbing) } else if back.hovered() { ui.set_cursor_icon(egui::CursorIcon::Grab) }
        let Some(p) = ui.ctx().pointer_hover_pos().filter(|_| ui.rect_contains_pointer(area)) else { return };
        let at = [(p.x - area.min.x) as f64, (p.y - area.min.y) as f64];
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y as f64, i.zoom_delta() as f64));
        let by = scroll / POINTS_PER_ZOOM + pinch.log2() + if back.double_clicked() { 1.0 } else { 0.0 };
        if by != 0.0 && by.is_finite() { self.map.go(self.map.sight.zoomed(by, at)) }
    }

    /// For each shown file, whether it is selected.
    fn selected_flags(&self) -> Vec<bool> {
        if self.files.selected.is_empty() { return vec![] }
        self.files.shown.iter().map(|&i| self.files.selected.contains(&self.files.entries[i].path)).collect()
    }

    fn hotspot(&mut self, ui: &mut Ui, h: &Hotspot, r: Rect, area: Rect, selected: &[bool], acts: &mut Vec<Act>) {
        let Some(cover) = self.files.at(h.cover as usize).map(|e| e.path.clone()) else { return };
        let photos: Vec<usize> = self.map.hotspots.photos(h).iter().map(|i| *i as usize).collect();
        let picked = photos.iter().any(|i| selected.get(*i) == Some(&true));
        let resp = ui.interact(r.intersect(area), ui.scope_id().with(("hotspot", &cover)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, self.map.describe(&photos, Some(h.at))));
        if resp.has_focus() { self.map.focus = Some([(r.center().x - area.min.x) as f64, (r.center().y - area.min.y) as f64]) }

        let painter = ui.painter_at(area);
        let edge = Stroke::new(1.5, color::BG);
        if photos.len() > 1 { for d in [6.0, 3.0] { painter.rect(r.translate(vec2(d, d)), 6.0, color::PILE, edge, StrokeKind::Outside); } }
        painter.rect_filled(r, 6.0, color::SURFACE);
        match self.thumbs.get(&cover, THUMB) {
            Pic::Ready(t) => {
                // The middle of the picture, cut to a square.
                let s = t.resolution_vec2();
                let part = Rect::from_center_size(pos2(0.5, 0.5), vec2(s.y / s.x, s.x / s.y).min(vec2(1.0, 1.0)));
                painter.add(egui::epaint::RectShape::filled(r, 6.0, Color32::WHITE).with_texture(t.id(), part));
            }
            _ => draw::icon(&painter, Icon::Picture, r.center(), 20.0, color::MUTED),
        }
        painter.rect_stroke(r, 6.0, edge, StrokeKind::Outside);
        // An outline marks it, never a fill, as in the other views.
        if picked { painter.rect_stroke(r, 6.0, Stroke::new(3.0, color::GOLD), StrokeKind::Outside); }
        else if resp.hovered() { painter.rect_stroke(r, 6.0, Stroke::new(1.5, color::TEXT), StrokeKind::Outside); }
        if resp.has_focus() { painter.rect_stroke(r.expand(if picked { 4.0 } else { 0.0 }), 8.0, Stroke::new(2.0, color::TEXT), StrokeKind::Outside); }
        if photos.len() > 1 {
            let g = painter.layout_no_wrap(photos.len().to_string(), FontId::proportional(12.5), color::TEXT);
            let pill = Rect::from_center_size(r.right_top() + vec2(-2.0, 0.0), g.size().max(vec2(10.0, 0.0)) + vec2(10.0, 3.0));
            painter.rect(pill, CornerRadius::same(9), color::BG, Stroke::new(1.0, color::CONTROL), StrokeKind::Inside);
            painter.galley(pill.center() - g.size() / 2.0, g, color::TEXT);
        }

        let more = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        if resp.double_clicked() { acts.push(Act::MapTo(h.at)) } else if resp.clicked() { acts.push(Act::PickPlace(photos.clone(), h.at, more)) }
        resp.on_hover_ui(|ui| {
            ui.label(self.map.describe(&photos, Some(h.at)));
            ui.weak(if photos.len() > 1 { t("Click to see them below. Double-click to zoom in") } else { t("Click to select it") });
        });
    }

    fn map_buttons(&mut self, ui: &mut Ui, area: Rect, acts: &mut Vec<Act>) {
        let all = [(Icon::Plus, Command::MapIn, t("Zoom in")), (Icon::Minus, Command::MapOut, t("Zoom out")), (Icon::Fit, Command::MapFit, t("Fit all photos"))];
        let r = Rect::from_min_size(area.right_top() + vec2(-44.0, 10.0), vec2(34.0, 114.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            Frame::new().fill(color::PANEL).stroke(Stroke::new(1.0, color::BORDER)).corner_radius(6).inner_margin(Margin::same(3)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (what, c, name) in all {
                    let tip = c.shortcut().map_or(name.to_owned(), |k| format!("{name}. {}", keys_text(ui.ctx(), k)));
                    if icon_button(ui, what, false, &tip).clicked() { acts.push(c.act(self)) }
                }
                if crate::WEB { return }
                let on = self.streets.is_on();
                if icon_button(ui, Icon::Streets, on, if on { t("Street map from the internet. Click to turn it off") } else { t("Street map from the internet. It is off") }).clicked() { acts.push(street_act(!on)) }
            });
        });
    }

    /// Why no photo is on the map, in the middle of it.
    fn map_message(&self, ui: &mut Ui, area: Rect) {
        const WIDE: f32 = 330.0;
        const BUTTONS: f32 = 52.0;
        let m = &self.map;
        if !m.places.is_empty() { return }
        let (title, text) = if m.photos() == 0 { (t("No photos here"), t("The map shows photos where they were taken. Open a folder that has some.").to_owned()) }
            else if m.unread > 0 { (t("Looking for locations"), tn("{n} photo left to read.", "{n} photos left to read.", m.unread)) }
            else if m.nowhere.is_empty() {
                let button = tn("{n} not downloaded", "{n} not downloaded", m.away.len());
                (t("Not on this computer"), if m.photos() == 1 { tr!("This photo is online only, so BridgeCraft can't tell where it was taken. It never downloads files by itself: click \"{button}\" below to choose some.", button) }
                    else { fill(&tn("These {n} photos are online only, so BridgeCraft can't tell where they were taken. It never downloads files by itself: click \"{button}\" below to choose some.", "These {n} photos are online only, so BridgeCraft can't tell where they were taken. It never downloads files by itself: click \"{button}\" below to choose some.", m.photos()), &[("button", &button)]) })
            }
            else {
                let n = m.nowhere.len();
                (t("Nothing to put on the map"), if n == 1 { t("This photo doesn't say where it was taken. Phones and some cameras add that when location is switched on for the camera. Many websites and messaging apps remove it.").into() }
                    else { tn("These {n} photos don't say where they were taken. Phones and some cameras add that when location is switched on for the camera. Many websites and messaging apps remove it.", "These {n} photos don't say where they were taken. Phones and some cameras add that when location is switched on for the camera. Many websites and messaging apps remove it.", n) })
            };
        // Never over the buttons, which still work.
        let wide = WIDE.min(area.width() - 2.0 * BUTTONS);
        let title = ui.painter().layout(title.into(), FontId::proportional(16.0), color::TEXT, wide - 32.0);
        let text = ui.painter().layout(text, FontId::proportional(13.0), color::MUTED, wide - 32.0);
        let r = Rect::from_center_size(area.center(), vec2(wide, title.size().y + text.size().y + 34.0));
        let painter = ui.painter_at(area);
        painter.rect(r, 8.0, color::PANEL, Stroke::new(1.0, color::BORDER), StrokeKind::Inside);
        let at = r.min + vec2(16.0, 14.0);
        let below = at + vec2(0.0, title.size().y + 6.0);
        painter.galley(at, title, color::TEXT);
        painter.galley(below, text, color::MUTED);
    }

    /// The photos of the hotspot that was clicked, side by side.
    fn strip(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let photos = self.map.strip_photos.clone();
        self.strip_head(ui, &photos, acts);
        if !photos.is_empty() { self.strip_row(ui, &photos, acts) }
    }

    /// The line above them: what they are, and what else can be shown.
    fn strip_head(&self, ui: &mut Ui, photos: &[usize], acts: &mut Vec<Act>) {
        let m = &self.map;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 22.0), Layout::right_to_left(Align::Center), |ui| {
            if m.strip != Strip::Empty && icon_button(ui, Icon::Clear, false, t("Close these photos")).clicked() { acts.push(Act::MapStrip(Strip::Empty)) }
            if m.strip == Strip::Away && ui.button(RichText::new(t("Download all…")).size(13.0)).clicked() { acts.push(Act::PickAll(photos.to_vec(), photos[0])); acts.push(Act::Ask(Dialog::Download)) }
            if m.strip != Strip::NoPlace && !m.nowhere.is_empty() {
                let n = m.nowhere.len();
                let text = tn("{n} photo has no location", "{n} photos have no location", n);
                if ui.button(RichText::new(text).size(13.0)).on_hover_text(t("Show them here")).clicked() { acts.push(Act::MapStrip(Strip::NoPlace)) }
            }
            if m.strip != Strip::Away && !m.away.is_empty() {
                let tip = t("These are online only, so BridgeCraft can't tell where they were taken. Click to show them here");
                if ui.button(RichText::new(tn("{n} not downloaded", "{n} not downloaded", m.away.len())).size(13.0)).on_hover_text(tip).clicked() { acts.push(Act::MapStrip(Strip::Away)) }
            }
            if m.unread > 0 { ui.label(RichText::new(tn("Reading {n} photo…", "Reading {n} photos…", m.unread)).size(13.0).weak()); }
            let title = m.strip_title(photos);
            let quiet = m.strip == Strip::Empty;
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(title).size(13.0).color(if quiet { color::MUTED } else { color::TEXT })).truncate());
            });
        });
    }

    /// Only those in view are drawn: there can be thousands.
    fn strip_row(&mut self, ui: &mut Ui, photos: &[usize], acts: &mut Vec<Act>) {
        const CELL: f32 = 74.0;
        const GAP: f32 = 6.0;
        ui.style_mut().scroll_animation = egui::style::ScrollAnimation::none();
        ui.style_mut().always_scroll_the_only_direction = true;
        let area = egui::ScrollArea::horizontal().id_salt(("strip", photos[0], photos.len())).auto_shrink(false);
        area.show_viewport(ui, |ui, view| {
            ui.set_width(photos.len() as f32 * (CELL + GAP) - GAP);
            ui.set_height(CELL);
            let origin = ui.min_rect().min;
            let first = (view.min.x / (CELL + GAP)).max(0.0) as usize;
            let last = ((view.max.x / (CELL + GAP)).max(0.0) as usize + 1).min(photos.len());
            for n in first..last {
                let r = Rect::from_min_size(origin + vec2(n as f32 * (CELL + GAP), 0.0), vec2(CELL, CELL));
                self.strip_item(ui, r, photos, n, acts);
            }
        });
    }

    fn strip_item(&mut self, ui: &mut Ui, r: Rect, photos: &[usize], n: usize, acts: &mut Vec<Act>) {
        let at = photos[n];
        let Some(e) = self.files.at(at).cloned() else { return };
        let on = self.files.selected.contains(&e.path);
        let resp = ui.interact(r, ui.scope_id().with(&e.path), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, told(&e)));
        if resp.gained_focus() { resp.scroll_to_me(None) }
        ui.painter().rect_filled(r, 6.0, color::SURFACE);
        self.picture(ui, &e, THUMB, r.shrink(4.0));
        self.outline(ui, r, on, &resp);
        // Shift takes in the photos between, which are those in the strip and not all in the folder.
        let shift = resp.clicked() && ui.input(|i| i.modifiers.shift);
        self.item_events(ui, at, on, resp.on_hover_text(told(&e)), acts);
        if shift {
            let from = photos.iter().position(|p| *p == self.files.cursor).unwrap_or(n);
            acts.push(Act::PickAll(photos[from.min(n)..=from.max(n)].to_vec(), at));
        }
    }
}

/// The names of cities, the most important first, where they have room. Says how many.
fn cities(painter: &egui::Painter, area: Rect, sight: &Sight, world: &World, covers: &[Rect]) -> usize {
    const MOST: usize = 70;
    /// Names just outside the view still claim their room, so that they don't change as they come in.
    const AROUND: f32 = 160.0;
    /// There is room for a few more than on a map that is full of other things.
    const EARLIER: f64 = 0.7;
    const APART: egui::Vec2 = vec2(14.0, 7.0);
    let mut taken: Vec<Rect> = covers.to_vec();
    let mut named = 0;
    for c in world.cities.iter().take_while(|c| c.from_zoom <= sight.zoom + EARLIER) {
        let dot = on(area, sight.on_screen(c.at));
        if !area.expand(AROUND).contains(dot) { continue }
        if taken.len() > MOST + covers.len() { break }
        let main = c.from_zoom < 4.0;
        let g = painter.layout_no_wrap(c.name.clone(), FontId::proportional(if main { 13.5 } else { 12.0 }), if main { color::TEXT } else { color::MUTED });
        // Beside the dot, or beside the hotspot that stands on it.
        let around = covers.iter().find(|r| r.contains(dot)).map_or(Rect::from_center_size(dot, vec2(6.0, 6.0)), |r| r.expand(8.0));
        let s = g.size();
        let places = [pos2(around.max.x + 3.0, dot.y - s.y / 2.0), pos2(around.min.x - 3.0 - s.x, dot.y - s.y / 2.0), pos2(dot.x - s.x / 2.0, around.max.y + 1.0)];
        let free = |r: &Rect| !taken.iter().any(|t| t.intersects(r.expand2(APART)));
        let Some(r) = places.into_iter().map(|p| Rect::from_min_size(p, s)).find(free) else { continue };
        taken.push(r);
        if !area.intersects(r) { continue }
        named += 1;
        painter.circle(dot, 2.5, color::TEXT, Stroke::new(1.0, color::BG));
        label(painter, r.min, g);
    }
    named
}

/// The distance on the ground of a stretch of the map, in the corner.
fn scale_bar(painter: &egui::Painter, area: Rect, sight: &Sight, whereabouts: Option<String>, plate: bool) {
    const LONGEST: f64 = 110.0;
    const MILE: f64 = 1.609344;
    const AROUND_EARTH: f64 = 40_030.0;
    let km_per_point = AROUND_EARTH * round(sight.center).lat.to_radians().cos() / sight.scale();
    let most = LONGEST * km_per_point;
    let step = 10f64.powf(most.log10().floor());
    let km = [5.0, 2.0, 1.0].into_iter().map(|n| n * step).find(|k| *k <= most).unwrap_or(step);
    let name = |n: f64, large: &str, small: &str, per: f64| if n >= 1.0 { format!("{} {large}", crate::text::decimal(&(if n < 10.0 { (n * 10.0).round() / 10.0 } else { n.round() }).to_string())) } else { format!("{:.0} {small}", n * per) };
    let mut text = format!("{} · {}", name(km, "km", "m", 1000.0), name(km / MILE, "mi", "ft", 5280.0));
    if let Some(w) = whereabouts { text += &format!("     {w}") }
    let left = area.left_bottom() + vec2(12.0, -12.0);
    let right = left + vec2((km / km_per_point) as f32, 0.0);
    let g = painter.layout_no_wrap(text, FontId::proportional(12.0), color::TEXT);
    // The street map is light, and would shine through the words.
    let size = vec2(g.size().x.max(right.x - left.x), 8.0 + g.size().y);
    if plate { painter.rect_filled(Rect::from_min_size(left - vec2(0.0, size.y), size).expand(6.0), 3.0, color::PANEL); }
    for (wide, tint) in [(4.0, color::BG), (1.5, color::TEXT)] {
        painter.add(Shape::line(vec![left - vec2(0.0, 5.0), left, right, right - vec2(0.0, 5.0)], Stroke::new(wide, tint)));
    }
    label(painter, left - vec2(0.0, 8.0 + g.size().y), g);
}

/// Lines of latitude and longitude, as many as are useful at this zoom.
fn parallels(painter: &egui::Painter, area: Rect, sight: &Sight) {
    const STEPS: [f64; 13] = [30.0, 15.0, 10.0, 5.0, 2.0, 1.0, 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005];
    const LEAST: f64 = 90.0;
    let per_degree = sight.scale() / 360.0;
    let step = STEPS.into_iter().rev().find(|s| s * per_degree >= LEAST).unwrap_or(STEPS[0]);
    let line = Stroke::new(1.0, color::FRONTIER.gamma_multiply(0.35));
    let [x0, x1] = [0.0, sight.size[0]].map(|x| ((sight.center[0] - 0.5) * 360.0 + (x - sight.size[0] / 2.0) / per_degree) / step);
    for n in x0.ceil() as i64..=x1.floor() as i64 { painter.vline(area.min.x + ((n as f64 - x0) * step * per_degree) as f32, area.y_range(), line); }
    let [top, bottom] = [0.0, sight.size[1]].map(|y| round(sight.under([0.0, y])).lat / step);
    for n in bottom.ceil() as i64..=top.floor() as i64 {
        let y = sight.on_screen(flat(bridgecraft_core::geo::Spot { lat: n as f64 * step, lon: 0.0 }))[1];
        painter.hline(area.x_range(), area.min.y + y as f32, line);
    }
}

/// For our own screenshots.
#[cfg(any(debug_assertions, test))]
impl MapView {
    #[cfg(debug_assertions)]
    pub fn look_at(&mut self, place: &str) {
        let n: Vec<f64> = place.split(',').filter_map(|n| n.parse().ok()).collect();
        if let [lat, lon, zoom] = n[..] { self.go(Sight { center: flat(bridgecraft_core::geo::Spot { lat, lon }), zoom, ..self.sight }.resized(self.sight.size)) }
    }
    /// A click on the largest hotspot.
    pub fn largest(&self) -> Option<Act> {
        let h = self.hotspots.at_zoom(self.sight.zoom).iter().max_by_key(|h| h.count())?;
        Some(Act::PickPlace(self.hotspots.photos(h).iter().map(|i| *i as usize).collect(), h.at, false))
    }
}
