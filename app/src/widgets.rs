//! Small pieces that several parts of the window share.
use crate::draw::{self, Icon};
use crate::lang::tn;
use crate::theme::color;
use eframe::egui::{self, pos2, vec2, Align2, Button, Color32, FontId, Frame, Label, Margin, Rect, Response, RichText, Sense, Stroke, Ui};

/// All of a texture.
pub const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };

/// A panel a little lighter than the gaps around it, so it reads as its own block.
pub fn block(pad: Margin) -> Frame { Frame::new().fill(color::PANEL).corner_radius(6).inner_margin(pad).outer_margin(2) }

/// One tab. The one in use has a gold line under it.
pub fn tab(ui: &mut Ui, name: &str, on: bool) -> Response {
    let r = ui.add(Button::selectable(false, egui::RichText::new(name).color(if on { color::TEXT } else { color::MUTED })).truncate());
    if on { ui.painter().hline(r.rect.shrink2(vec2(4.0, 0.0)).x_range(), r.rect.max.y + 1.0, Stroke::new(2.0, color::GOLD)); }
    r
}

pub fn tabs(ui: &mut Ui, names: &[&str], at: &mut usize) {
    ui.horizontal(|ui| for (i, n) in names.iter().enumerate() { if tab(ui, n, *at == i).clicked() { *at = i } });
    ui.add_space(6.0);
}

/// A thin line around a group of things.
pub fn bordered() -> Frame { Frame::new().stroke(Stroke::new(1.0, color::BORDER)).corner_radius(4).inner_margin(Margin::symmetric(6, 4)) }

/// Gives an empty checkbox an edge that shows on a dark panel.
pub fn outlined<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0, color::CONTROL);
        add(ui)
    }).inner
}

/// A row across the whole panel, highlighted when it is the current one.
pub fn wide_row(ui: &mut Ui, icon: (Icon, Option<egui::TextureId>), name: &str, note: &str, here: bool) -> Response { tinted_row(ui, icon, name, note, here, color::TEXT) }
/// The same with a colour for the name.
pub fn tinted_row(ui: &mut Ui, (icon, system): (Icon, Option<egui::TextureId>), name: &str, note: &str, here: bool, tint: Color32) -> Response {
    const HIGH: f32 = 25.0;
    let wide = ui.available_width().max(80.0);
    let (r, resp) = ui.allocate_exact_size(vec2(wide, HIGH), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, here, name));
    if here || resp.hovered() || resp.has_focus() { ui.painter().rect_filled(r, 4.0, if here { color::TEAL } else { color::BORDER }); }
    let quiet = if here { Color32::WHITE } else { color::MUTED };
    small_icon(ui, system, icon, pos2(r.min.x + 13.0, r.center().y), quiet);
    let note = ui.painter().text(r.right_center() - vec2(6.0, 0.0), Align2::RIGHT_CENTER, note, FontId::proportional(12.0), quiet);
    let left = r.min.x + 26.0;
    let mut job = egui::text::LayoutJob::simple_singleline(name.into(), FontId::proportional(13.5), if here { Color32::WHITE } else { tint });
    job.wrap = egui::text::TextWrapping::truncate_at_width((note.min.x - left - 4.0).max(1.0));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(left, r.center().y - g.size().y / 2.0), g, color::TEXT);
    resp
}

/// The system's icon at text size, or ours while there is none.
pub fn small_icon(ui: &Ui, system: Option<egui::TextureId>, ours: Icon, center: egui::Pos2, tint: Color32) {
    const SIDE: f32 = 18.0;
    match system {
        Some(t) => { ui.painter().image(t, Rect::from_center_size(center, vec2(SIDE, SIDE)), WHOLE, Color32::WHITE); }
        None => draw::icon(ui.painter(), ours, center, 16.0, tint),
    }
}

/// Shortens the middle of a name, so its ending stays readable.
pub fn middle(ui: &Ui, text: &str, size: f32, wide: f32) -> String {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), FontId::proportional(size), color::TEXT).size().x <= wide;
    if fits(text) { return text.to_owned() }
    let all: Vec<char> = text.chars().collect();
    let short = |keep: usize| -> String { all[..keep.div_ceil(2)].iter().chain(['…'].iter()).chain(&all[all.len() - keep / 2..]).collect() };
    let (mut low, mut high) = (0, all.len());
    while low + 1 < high { let mid = (low + high) / 2; if fits(&short(mid)) { low = mid } else { high = mid } }
    short(low)
}

/// A line to type in and a button, which Enter also presses. True when it is time
/// to use what was typed.
pub fn typed(ui: &mut Ui, text: &mut String, hint: &str, button: &str, wide: f32) -> (Response, bool) {
    let r = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(wide));
    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ready = !text.trim().is_empty();
    let clicked = ui.add_enabled(ready, Button::new(button)).clicked();
    (r, ready && (enter || clicked))
}

/// The first few lines of a list, and how many more there are.
pub fn first_few(ui: &mut Ui, lines: impl ExactSizeIterator<Item = RichText>) {
    const LISTED: usize = 8;
    let more = lines.len().saturating_sub(LISTED);
    for l in lines.take(LISTED) { ui.add(Label::new(l).truncate()); }
    if more > 0 { ui.weak(tn("and {n} more", "and {n} more", more)); }
}

/// Said beside controls that change every selected file.
pub fn applies_to_all(ui: &mut Ui, selected: usize) { if selected > 1 { ui.weak(tn("Changes apply to all {n} selected.", "Changes apply to all {n} selected.", selected)); } }
