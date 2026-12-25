//! What is known about the current file: Preview, Metadata and Keywords.
use crate::act::{Act, label, rate};
use crate::app::Bridge;
use crate::commands::Command;
use crate::filters::MOST_ROWS;
use crate::text::{keyword_line, short};
use crate::theme::{color, LABELS};
use crate::thumbs::PREVIEW;
use crate::views::rating_buttons;
use crate::widgets::{applies_to_all, bordered, middle, tabs, typed};
use bridgecraft_core::entry::{moment, size_text, Entry, Kind};
use bridgecraft_core::facts::{named, Facts, CM_PER_INCH};
use bridgecraft_core::{meta::Edit, xmp::Tags};
use eframe::egui::{self, vec2, Align, Align2, Button, Color32, FontId, Label, Layout, RichText, Sense, Stroke, StrokeKind, Ui};

impl Bridge {
    pub fn preview(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const CAPTION: f32 = 22.0;
        tabs(ui, &["Preview"], &mut 0);
        let (area, r) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        let Some(e) = self.files.current().cloned() else {
            ui.painter().text(area.center(), Align2::CENTER_CENTER, "Select a file to preview it", FontId::proportional(13.0), color::MUTED);
            return;
        };
        let (top, bottom) = area.split_top_bottom_at_y(area.max.y - CAPTION);
        self.picture(ui, &e, PREVIEW, top);
        ui.painter().text(bottom.center(), Align2::CENTER_CENTER, middle(ui, &e.name, 13.0, bottom.width()), FontId::proportional(13.0), color::TEXT);
        let tip = if self.can_review() { format!("{}\nClick to view full size", e.name) } else { e.name };
        if r.on_hover_text(tip).clicked() { acts.push(Act::Review(true)) }
    }

    pub fn metadata(&mut self, ui: &mut Ui, acts: &mut Vec<Act>, roomy: bool) {
        let Some(e) = self.files.current().cloned() else { ui.weak("Nothing selected"); return };
        let t = self.files.tags_of(&e.path);
        if e.online_only || e.sidecar_online_only { self.online_box(ui, e.online_only, acts) }
        else if e.kind != Kind::Folder { self.tag_controls(ui, t, acts) }
        if let Some(why) = self.files.problems.get(&e.path) { ui.colored_label(color::REJECTED, format!("Its tags can't be read: {why}")); }
        let unread = Facts::default();
        let f = self.files.facts.get(&e.path).unwrap_or(&unread);
        if e.kind != Kind::Folder { summary(ui, &e, f) }
        if !roomy { return groups(ui, &e, f, &t.keywords) }
        bordered().show(ui, |ui| egui::ScrollArea::vertical().id_salt("properties").auto_shrink(false).show(ui, |ui| groups(ui, &e, f, &t.keywords)));
    }

    /// Why there is so little to see, and what to do about it.
    fn online_box(&self, ui: &mut Ui, picture: bool, acts: &mut Vec<Act>) {
        ui.strong("Online only");
        ui.label(RichText::new(if picture { "This file isn't on this computer. Its picture, tags and details appear once it is downloaded." }
            else { "The .xmp file with its tags isn't on this computer. The tags appear once it is downloaded." }).size(12.5).weak());
        if ui.add_enabled(Command::Download.enabled(self), Button::new("Download…")).clicked() { acts.push(Command::Download.act(self)) }
        ui.add_space(4.0);
    }

    /// Stars, Reject and the colour labels. Clicking what is on turns it off.
    fn tag_controls(&self, ui: &mut Ui, t: &Tags, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            rating_buttons(ui, t.rating, acts);
            ui.add_space(6.0);
            if ui.selectable_label(t.rating == -1, "Reject").clicked() { acts.push(rate(t.rating, -1)) }
        });
        ui.horizontal(|ui| for (name, color) in LABELS {
            let (r, resp) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, t.label == name, name));
            ui.painter().rect_filled(r, 4.0, color);
            if t.label == name { ui.painter().rect_stroke(r, 4.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside); }
            if resp.on_hover_text(name).clicked() { acts.push(label(&t.label, name)) }
        });
        applies_to_all(ui, self.files.selected.len());
        ui.add_space(4.0);
    }

    pub fn keywords(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some(e) = self.files.current().cloned() else { ui.weak("Select files to add keywords"); return };
        ui.horizontal(|ui| {
            let wide = (ui.available_width() - 60.0).clamp(60.0, 240.0);
            if typed(ui, &mut self.forms.new_keyword, "Add a keyword", "Add", wide).1 {
                acts.push(Act::Tag(Edit::AddKeyword(std::mem::take(&mut self.forms.new_keyword).trim().into())));
            }
        });
        let all = &self.files.tags_of(&e.path).keywords;
        ui.horizontal_wrapped(|ui| for k in all.iter().take(MOST_ROWS) {
            if ui.add(Button::new(format!("{}  ×", short(k))).truncate()).on_hover_text(format!("Remove {k}")).clicked() { acts.push(Act::Tag(Edit::RemoveKeyword(k.clone()))) }
        });
        if all.len() > MOST_ROWS { ui.weak(format!("and {} more", all.len() - MOST_ROWS)); }
        applies_to_all(ui, self.files.selected.len());
    }
}

/// One line of metadata: a grey name on the right of its column, then the value.
/// A long value is shortened, never allowed to widen the panel; pointing at it
/// shows all of it.
fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal(|ui| {
        let names = (ui.available_width() * 0.36).clamp(74.0, 110.0);
        ui.allocate_ui_with_layout(vec2(names, 16.0), Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_width(names);
            ui.add(Label::new(RichText::new(name).size(12.5).weak()).truncate());
        });
        ui.add(Label::new(RichText::new(value).size(12.5)).truncate());
    });
}

fn dpi_text(d: [f64; 2]) -> String {
    let (x, y) = (d[0].round(), d[1].round());
    if x == y { format!("{x} ppi") } else { format!("{x} × {y} ppi") }
}

/// Two small boxes: how the picture was taken, and what it is. A dash means the
/// file doesn't say.
fn summary(ui: &mut Ui, e: &Entry, f: &Facts) {
    let cell = |ui: &mut Ui, value: Option<String>, tip: &str| {
        ui.add(Label::new(RichText::new(value.as_deref().unwrap_or("–")).size(12.5)).truncate()).on_hover_text(tip);
    };
    let shot = |name| named(&f.camera, name).map(str::to_owned);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
        ui.columns(2, |c| {
            bordered().show(&mut c[0], |ui| {
                ui.set_min_width(ui.available_width());
                for (a, b) in [("Aperture", "Shutter"), ("Exposure bias", "ISO"), ("Focal length", "White balance")] {
                    ui.columns(2, |c| {
                        let iso = |n| if n == "ISO" { shot(n).map(|v| format!("ISO {v}")) } else { shot(n) };
                        cell(&mut c[0], shot(a), a);
                        cell(&mut c[1], iso(b), b);
                    });
                }
            });
            bordered().show(&mut c[1], |ui| {
                ui.set_min_width(ui.available_width());
                cell(ui, f.size.map(|[w, h]| format!("{w} × {h}")), "Width and height in pixels");
                ui.columns(2, |c| {
                    cell(&mut c[0], Some(size_text(e.size)), "File size");
                    cell(&mut c[1], f.dpi.map(dpi_text), "Resolution");
                });
                let color: Vec<&str> = f.mode.into_iter().chain(f.profile.as_deref()).collect();
                cell(ui, (!color.is_empty()).then(|| color.join(", ")), "Color mode and profile");
            });
        });
    });
    ui.add_space(4.0);
}

/// Everything known about a file, in groups that fold.
fn groups(ui: &mut Ui, e: &Entry, f: &Facts, keywords: &[String]) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let group = |ui: &mut Ui, title: &str, rows: &[(&str, Option<String>)]| {
        if rows.iter().all(|r| r.1.is_none()) { return }
        egui::CollapsingHeader::new(RichText::new(title).strong()).default_open(true).show_unindented(ui, |ui| {
            for (name, value) in rows { if let Some(v) = value { fact(ui, name, v) } }
        });
    };
    let printed = f.size.zip(f.dpi).map(|(s, d)| [s[0] as f64 / d[0], s[1] as f64 / d[1]]);
    group(ui, "File properties", &[
        ("Name", Some(e.name.clone())),
        ("Type", Some(e.type_name.clone())),
        ("Date taken", f.taken.clone()),
        ("File created", e.created.and_then(moment)),
        ("File modified", e.modified.and_then(moment)),
        ("File size", (e.kind != Kind::Folder).then(|| size_text(e.size))),
        ("Dimensions", f.size.map(|[w, h]| format!("{w} × {h} pixels"))),
        ("In inches", printed.map(|[w, h]| format!("{w:.1} × {h:.1} in"))),
        ("In centimeters", printed.map(|[w, h]| format!("{:.1} × {:.1} cm", w * CM_PER_INCH, h * CM_PER_INCH))),
        ("Resolution", f.dpi.map(dpi_text)),
        ("Bit depth", f.bits.map(|b| format!("{b} bits per channel"))),
        ("Color mode", f.mode.map(str::to_owned)),
        ("Color profile", f.profile.clone()),
        ("Folder", e.path.parent().filter(|_| e.drive.is_none()).map(|d| d.display().to_string())),
    ]);
    let copy = |list: &[(&'static str, String)]| list.iter().map(|(n, v)| (*n, Some(v.clone()))).collect::<Vec<_>>();
    let mut credits = copy(&f.credits);
    credits.push(("Keywords", (!keywords.is_empty()).then(|| keyword_line(keywords))));
    group(ui, "Title and credits", &credits);
    group(ui, "Camera", &copy(&f.camera));
}
