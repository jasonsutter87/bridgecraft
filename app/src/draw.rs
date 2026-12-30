//! BridgeCraft's own icons and stars, drawn from shapes rather than a font.
use crate::lang::{t, tn};
use crate::theme::color;
use bridgecraft_core::entry::Kind;
use eframe::egui::{self, vec2, Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Back, Forward, Up, Refresh, Down, Folder, NewFolder, Recent, Home, Screen, Page, Download, Film, Sound, Picture,
    Collection, Filter, Bin, Grid, Details, List, Lines, Plus, Minus, Pin, Clear, Quick, Map, Fit, Cloud, Streets, Computer, Drive, Timeline, Filmstrip, Eye, Play, Pause,
}

type Line = &'static [(f32, f32)];
const FOLDER: Line = &[(3.0, 6.5), (4.5, 5.0), (9.0, 5.0), (11.0, 8.0), (19.5, 8.0), (21.0, 9.5), (21.0, 17.5), (19.5, 19.0), (4.5, 19.0), (3.0, 17.5), (3.0, 6.5)];
const PAGE: Line = &[(14.0, 3.0), (6.0, 3.0), (6.0, 21.0), (18.0, 21.0), (18.0, 7.0), (14.0, 3.0), (14.0, 7.0), (18.0, 7.0)];
const FRAME: Line = &[(3.0, 5.5), (4.5, 4.0), (19.5, 4.0), (21.0, 5.5), (21.0, 18.5), (19.5, 20.0), (4.5, 20.0), (3.0, 18.5), (3.0, 5.5)];

/// On the same 24 grid as brand/icons.
fn lines(icon: Icon) -> &'static [Line] {
    match icon {
        Icon::Back => &[&[(20.0, 12.0), (4.0, 12.0)], &[(10.0, 6.0), (4.0, 12.0), (10.0, 18.0)]],
        Icon::Forward => &[&[(4.0, 12.0), (20.0, 12.0)], &[(14.0, 6.0), (20.0, 12.0), (14.0, 18.0)]],
        Icon::Up => &[&[(12.0, 20.0), (12.0, 4.0)], &[(6.0, 10.0), (12.0, 4.0), (18.0, 10.0)]],
        Icon::Refresh => &[&[(20.0, 5.0), (20.0, 10.0), (15.0, 10.0)], &[(20.0, 10.0), (18.9, 7.8), (17.1, 6.0), (14.9, 4.9), (12.4, 4.5), (9.9, 4.9), (7.7, 6.0), (5.9, 7.8), (4.8, 10.0), (4.4, 12.5),
            (4.8, 15.0), (5.9, 17.2), (7.7, 19.0), (9.9, 20.1), (12.4, 20.5), (14.9, 20.1), (17.1, 19.0), (18.9, 17.2), (20.0, 15.0)]],
        Icon::Down => &[&[(12.0, 4.0), (12.0, 20.0)], &[(6.0, 14.0), (12.0, 20.0), (18.0, 14.0)]],
        Icon::Folder => &[FOLDER],
        Icon::Play => &[&[(8.0, 5.0), (19.0, 12.0), (8.0, 19.0), (8.0, 5.0)]],
        Icon::Pause => &[&[(8.5, 5.0), (8.5, 19.0)], &[(15.5, 5.0), (15.5, 19.0)]],
        Icon::NewFolder => &[FOLDER, &[(12.0, 10.5), (12.0, 16.5)], &[(9.0, 13.5), (15.0, 13.5)]],
        Icon::Recent => &[FOLDER, &[(9.0, 12.0), (12.0, 15.0), (15.0, 12.0)]],
        Icon::Home => &[&[(3.0, 12.0), (12.0, 4.0), (21.0, 12.0)], &[(6.0, 9.5), (6.0, 20.0), (18.0, 20.0), (18.0, 9.5)]],
        Icon::Screen => &[&[(3.0, 5.0), (21.0, 5.0), (21.0, 16.0), (3.0, 16.0), (3.0, 5.0)], &[(12.0, 16.0), (12.0, 20.0)], &[(8.0, 20.0), (16.0, 20.0)]],
        Icon::Page => &[PAGE, &[(9.0, 12.0), (15.0, 12.0)], &[(9.0, 16.0), (15.0, 16.0)]],
        Icon::Download => &[&[(12.0, 4.0), (12.0, 15.0)], &[(7.0, 10.5), (12.0, 15.0), (17.0, 10.5)], &[(4.0, 20.0), (20.0, 20.0)]],
        Icon::Film => &[FRAME, &[(10.0, 8.5), (15.5, 12.0), (10.0, 15.5), (10.0, 8.5)]],
        Icon::Sound => &[&[(4.0, 10.0), (4.0, 14.0)], &[(9.3, 6.0), (9.3, 18.0)], &[(14.6, 9.0), (14.6, 15.0)], &[(20.0, 5.0), (20.0, 19.0)]],
        Icon::Picture => &[FRAME, &[(4.0, 18.0), (9.0, 12.0), (13.0, 16.0), (16.0, 13.0), (20.0, 18.0)], &[(15.5, 8.0), (16.5, 8.0)]],
        Icon::Eye => &[&[(2.5, 12.0), (5.5, 8.6), (8.6, 6.7), (12.0, 6.0), (15.4, 6.7), (18.5, 8.6), (21.5, 12.0), (18.5, 15.4), (15.4, 17.3), (12.0, 18.0), (8.6, 17.3), (5.5, 15.4), (2.5, 12.0)],
            &[(12.0, 9.3), (14.0, 10.1), (14.7, 12.0), (14.0, 13.9), (12.0, 14.7), (10.0, 13.9), (9.3, 12.0), (10.0, 10.1), (12.0, 9.3)]],
        Icon::Collection => &[&[(4.0, 9.0), (20.0, 9.0), (20.0, 20.0), (4.0, 20.0), (4.0, 9.0)], &[(6.0, 6.0), (18.0, 6.0)], &[(8.0, 3.0), (16.0, 3.0)]],
        Icon::Filter => &[&[(4.0, 6.0), (20.0, 6.0)], &[(7.0, 12.0), (17.0, 12.0)], &[(10.0, 18.0), (14.0, 18.0)]],
        Icon::Bin => &[&[(4.0, 7.0), (20.0, 7.0)], &[(9.0, 7.0), (9.0, 4.0), (15.0, 4.0), (15.0, 7.0)], &[(6.0, 7.0), (7.0, 20.0), (17.0, 20.0), (18.0, 7.0)], &[(12.0, 11.0), (12.0, 16.0)]],
        Icon::Grid => &[
            &[(4.0, 4.0), (10.0, 4.0), (10.0, 10.0), (4.0, 10.0), (4.0, 4.0)], &[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0), (14.0, 10.0), (14.0, 4.0)],
            &[(4.0, 14.0), (10.0, 14.0), (10.0, 20.0), (4.0, 20.0), (4.0, 14.0)], &[(14.0, 14.0), (20.0, 14.0), (20.0, 20.0), (14.0, 20.0), (14.0, 14.0)],
        ],
        Icon::Details => &[
            &[(4.0, 4.0), (10.0, 4.0), (10.0, 10.0), (4.0, 10.0), (4.0, 4.0)], &[(14.0, 5.0), (20.0, 5.0)], &[(14.0, 9.0), (18.0, 9.0)],
            &[(4.0, 14.0), (10.0, 14.0), (10.0, 20.0), (4.0, 20.0), (4.0, 14.0)], &[(14.0, 15.0), (20.0, 15.0)], &[(14.0, 19.0), (18.0, 19.0)],
        ],
        Icon::List => &[&[(4.0, 6.0), (20.0, 6.0)], &[(4.0, 12.0), (20.0, 12.0)], &[(4.0, 18.0), (20.0, 18.0)]],
        Icon::Lines => &[&[(9.0, 4.0), (9.0, 20.0)], &[(15.0, 4.0), (15.0, 20.0)], &[(4.0, 9.0), (20.0, 9.0)], &[(4.0, 15.0), (20.0, 15.0)]],
        Icon::Plus => &[&[(12.0, 5.0), (12.0, 19.0)], &[(5.0, 12.0), (19.0, 12.0)]],
        Icon::Minus => &[&[(5.0, 12.0), (19.0, 12.0)]],
        Icon::Pin => &[&[(8.0, 4.0), (16.0, 4.0)], &[(9.0, 4.0), (9.0, 11.0), (6.0, 14.0), (18.0, 14.0), (15.0, 11.0), (15.0, 4.0)], &[(12.0, 14.0), (12.0, 21.0)]],
        Icon::Clear => &[&[(6.0, 6.0), (18.0, 18.0)], &[(18.0, 6.0), (6.0, 18.0)]],
        Icon::Map => &[&[(12.0, 21.0), (6.6, 13.8), (5.2, 10.0), (6.2, 6.2), (8.9, 3.8), (12.0, 3.0), (15.1, 3.8), (17.8, 6.2), (18.8, 10.0), (17.4, 13.8), (12.0, 21.0)],
            &[(12.0, 7.8), (14.0, 9.8), (12.0, 11.8), (10.0, 9.8), (12.0, 7.8)]],
        Icon::Fit => &[&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)], &[(15.0, 4.0), (20.0, 4.0), (20.0, 9.0)], &[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)], &[(9.0, 20.0), (4.0, 20.0), (4.0, 15.0)],
            &[(10.0, 12.0), (14.0, 12.0)], &[(12.0, 10.0), (12.0, 14.0)]],
        Icon::Streets => &[&[(3.0, 6.0), (9.0, 4.0), (15.0, 6.0), (21.0, 4.0), (21.0, 18.0), (15.0, 20.0), (9.0, 18.0), (3.0, 20.0), (3.0, 6.0)], &[(9.0, 4.0), (9.0, 18.0)], &[(15.0, 6.0), (15.0, 20.0)]],
        Icon::Cloud => &[&[(7.0, 19.0), (4.2, 17.8), (3.0, 15.0), (4.2, 12.2), (6.6, 11.0), (7.6, 7.6), (10.4, 5.4), (13.8, 5.4), (16.6, 7.4), (17.6, 10.6), (20.0, 11.8), (21.0, 14.8), (19.8, 17.8), (17.0, 19.0), (7.0, 19.0)]],
        Icon::Computer => &[&[(2.5, 5.0), (14.5, 5.0), (14.5, 14.0), (2.5, 14.0), (2.5, 5.0)], &[(8.5, 14.0), (8.5, 19.0)], &[(5.0, 19.0), (12.0, 19.0)],
            &[(17.5, 4.0), (22.0, 4.0), (22.0, 19.0), (17.5, 19.0), (17.5, 4.0)], &[(19.0, 8.0), (20.5, 8.0)]],
        Icon::Drive => &[&[(6.0, 5.0), (18.0, 5.0), (21.0, 13.0), (21.0, 19.0), (3.0, 19.0), (3.0, 13.0), (6.0, 5.0)], &[(3.0, 13.0), (21.0, 13.0)], &[(16.0, 16.0), (17.5, 16.0)]],
        Icon::Filmstrip => &[&[(3.0, 4.0), (21.0, 4.0), (21.0, 14.0), (3.0, 14.0), (3.0, 4.0)], &[(3.0, 18.0), (6.5, 18.0), (6.5, 21.0), (3.0, 21.0), (3.0, 18.0)], &[(10.2, 18.0), (13.8, 18.0), (13.8, 21.0), (10.2, 21.0), (10.2, 18.0)], &[(17.5, 18.0), (21.0, 18.0), (21.0, 21.0), (17.5, 21.0), (17.5, 18.0)]],
        Icon::Timeline => &[&[(5.0, 3.0), (5.0, 21.0)], &[(3.5, 7.0), (6.5, 7.0)], &[(3.5, 16.0), (6.5, 16.0)], &[(10.0, 4.0), (21.0, 4.0), (21.0, 10.0), (10.0, 10.0), (10.0, 4.0)], &[(10.0, 13.0), (18.0, 13.0), (18.0, 19.0), (10.0, 19.0), (10.0, 13.0)]],
        Icon::Quick => &[&[(13.0, 3.0), (5.0, 14.0), (12.0, 14.0), (11.0, 21.0), (19.0, 10.0), (12.0, 10.0), (13.0, 3.0)]],
    }
}

/// Draws an icon as a square centred on `center`.
pub fn icon(p: &Painter, icon: Icon, center: Pos2, side: f32, color: Color32) {
    let k = side / 24.0;
    let s = Stroke::new((2.0 * k).max(1.2), color);
    for l in lines(icon) {
        let mut points: Vec<Pos2> = l.iter().map(|(x, y)| center + vec2(x - 12.0, y - 12.0) * k).collect();
        // One that ends where it began has no ends, which would leave a notch in that corner.
        let closed = l.len() > 2 && l.first() == l.last();
        if closed { points.pop(); }
        p.add(if closed { Shape::closed_line(points, s) } else { Shape::line(points, s) });
    }
}

/// A five-pointed star: filled, or outlined when `on` is false.
pub fn star(p: &Painter, center: Pos2, radius: f32, color: Color32, on: bool) {
    const INNER: f32 = 0.45;
    let points: Vec<Pos2> = (0..10).map(|i| {
        let r = if i % 2 == 0 { radius } else { radius * INNER };
        let a = i as f32 * PI / 5.0 - PI / 2.0;
        center + vec2(a.cos(), a.sin()) * r
    }).collect();
    if on {
        let mut m = Mesh::default();
        m.colored_vertex(center, color);
        for q in &points { m.colored_vertex(*q, color) }
        for i in 0..10u32 { m.add_triangle(0, i + 1, (i + 1) % 10 + 1) }
        p.add(Shape::mesh(m));
    }
    p.add(Shape::closed_line(points, Stroke::new(1.0, color)));
}

/// A row of `n` filled stars, starting at `left`.
pub fn stars(p: &Painter, left: Pos2, n: i8, color: Color32) {
    for i in 0..n.max(0) { star(p, left + vec2(6.0 + i as f32 * 14.0, 0.0), 5.5, color, true) }
}

/// `on` shows the button as the one in use.
pub fn icon_button(ui: &mut Ui, what: Icon, on: bool, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), on, name));
    let v = ui.style().interact_selectable(&resp, on);
    if on || resp.hovered() || resp.has_focus() { ui.painter().rect(r, 5.0, v.weak_bg_fill, v.bg_stroke, egui::StrokeKind::Inside); }
    icon(ui.painter(), what, r.center(), 16.0, v.fg_stroke.color);
    resp.on_hover_text(name).on_disabled_hover_text(name)
}

pub fn star_button(ui: &mut Ui, n: i8, on: bool, color: Color32) -> Response {
    let (r, resp): (Rect, Response) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let name = tn("{n} star", "{n} stars", n.max(0) as usize);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
    star(ui.painter(), r.center(), if resp.hovered() { 9.0 } else { 7.5 }, color, on);
    resp.on_hover_text(name)
}

/// Clears a rating, or rejects a file that has none.
pub fn no_star_button(ui: &mut Ui, rating: i8) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
    let name = match rating { 0 => t("Reject"), -1 => t("Rejected. Click to undo"), _ => t("Clear the rating") };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let color = if rating < 0 { color::REJECTED } else { ui.style().interact(&resp).fg_stroke.color };
    let s = Stroke::new(1.4, color);
    ui.painter().circle_stroke(r.center(), 6.0, s);
    ui.painter().line_segment([r.center() + vec2(-4.2, 4.2), r.center() + vec2(4.2, -4.2)], s);
    resp.on_hover_text(name)
}

/// Our own picture of a file, for when the system has none: a sheet of paper
/// with a folded corner, and its type on a coloured band.
pub fn card(p: &Painter, area: Rect, kind: Kind, ext: &str) {
    const PAPER: Color32 = Color32::from_rgb(232, 236, 236);
    const FOLD: Color32 = Color32::from_rgb(185, 194, 195);
    let band = match kind {
        Kind::Image | Kind::Raw | Kind::Layered => Color32::from_rgb(31, 107, 69),
        Kind::Video => Color32::from_rgb(112, 72, 160),
        Kind::Audio => Color32::from_rgb(133, 86, 0),
        Kind::Document => Color32::from_rgb(160, 52, 44),
        Kind::Project => Color32::from_rgb(38, 86, 158),
        _ => Color32::from_rgb(79, 95, 98),
    };
    let high = area.width().min(area.height()) * 0.72;
    let r = Rect::from_center_size(area.center(), vec2(high * 0.76, high));
    let fold = high * 0.2;
    let corner = r.right_top() + vec2(-fold, fold);
    p.add(Shape::convex_polygon(vec![r.left_top(), r.right_top() - vec2(fold, 0.0), r.right_top() + vec2(0.0, fold), r.right_bottom(), r.left_bottom()], PAPER, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![r.right_top() - vec2(fold, 0.0), r.right_top() + vec2(0.0, fold), corner], FOLD, Stroke::NONE));
    for (row, wide) in [(0.28, 0.42), (0.40, 0.72), (0.52, 0.62)] {
        let left = r.left_top() + vec2(r.width() * 0.14, high * row);
        p.line_segment([left, left + vec2(r.width() * wide, 0.0)], Stroke::new((high * 0.025).max(1.0), FOLD));
    }
    let strip = Rect::from_min_max(r.left_bottom() - vec2(0.0, high * 0.32), r.right_bottom() - vec2(0.0, high * 0.08));
    p.rect_filled(strip, 0.0, band);
    let size = (high * 0.15).min(strip.width() * 1.3 / ext.chars().count().max(1) as f32);
    if size > 5.0 { p.text(strip.center(), egui::Align2::CENTER_CENTER, ext, egui::FontId::proportional(size), Color32::WHITE); }
}
