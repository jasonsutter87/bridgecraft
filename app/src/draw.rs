//! BridgeCraft's own icons and stars, drawn from shapes rather than a font.
use eframe::egui::{self, pos2, vec2, Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub enum Icon { Back, Forward, Up, Down, Refresh }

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

/// A centered row of `n` filled stars.
pub fn stars(p: &Painter, center: Pos2, n: i8, color: Color32) {
    const STEP: f32 = 13.0;
    let left = center.x - (n as f32 - 1.0) * STEP / 2.0;
    for i in 0..n.max(0) { star(p, pos2(left + i as f32 * STEP, center.y), 5.5, color, true) }
}

pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(28.0, 22.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let v = ui.style().interact(&resp);
    let (p, s) = (ui.painter(), Stroke::new(1.8, v.fg_stroke.color));
    p.rect_filled(r, 5.0, v.weak_bg_fill);
    let c = r.center();
    let arrow = |d: egui::Vec2| {
        let side = vec2(-d.y, d.x);
        p.line_segment([c - d * 6.0, c + d * 6.0], s);
        for k in [1.0, -1.0] { p.line_segment([c + d * 6.0, c + d * 1.5 + side * 4.5 * k], s); }
    };
    match icon {
        Icon::Back => arrow(vec2(-1.0, 0.0)),
        Icon::Forward => arrow(vec2(1.0, 0.0)),
        Icon::Up => arrow(vec2(0.0, -1.0)),
        Icon::Down => arrow(vec2(0.0, 1.0)),
        Icon::Refresh => {
            let at = |t: f32| c + vec2(t.cos(), t.sin()) * 5.5;
            p.add(Shape::line((0..=20).map(|i| at(i as f32 / 20.0 * TAU * 0.78)).collect(), s));
            let end = at(TAU * 0.78);
            p.line_segment([end, end + vec2(-4.5, -1.5)], s);
            p.line_segment([end, end + vec2(-2.0, 4.0)], s);
        }
    }
    resp.on_hover_text(name)
}

pub fn star_button(ui: &mut Ui, n: i8, on: bool, color: Color32) -> Response {
    let (r, resp): (Rect, Response) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let name = if n == 1 { "1 star".to_owned() } else { format!("{n} stars") };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &name));
    star(ui.painter(), r.center(), if resp.hovered() { 9.5 } else { 8.5 }, color, on);
    resp.on_hover_text(name)
}
