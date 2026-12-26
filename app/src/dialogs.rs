//! The small windows: batch rename, new folder, the bin, and the shortcut list.
use crate::about::about_box;
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::commands::{Command, DIGITS};
use crate::cut_off;
use crate::fetch::{plan_text, KEEP_FREE};
use crate::text::{count, file_name, keys_text};
use crate::theme::color;
use crate::widgets::{first_few, typed};
use bridgecraft_core::{discard, entry::size_text};
use eframe::egui::{self, Align2, Ui};

impl Bridge {
    pub fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let title = match self.forms.dialog {
            Dialog::None => return,
            Dialog::Rename => "Rename files".into(),
            Dialog::PutBack => cut_off::title(self.cut_off_here()).into(),
            Dialog::NewFolder => "New folder".into(),
            Dialog::Bin => format!("Move to {}", discard::NAME),
            Dialog::BinFolder => format!("Move folder to {}", discard::NAME),
            Dialog::MoveFiles => "Move or copy to folder".into(),
            Dialog::Taken => "Names already taken".into(),
            Dialog::Run => if self.forms.risky { "Could run a program" } else { "Online only" }.into(),
            Dialog::Download => "Download".into(),
            Dialog::Streets => "Street map".into(),
            Dialog::Together => "Review with a friend".into(),
            Dialog::LeaveRoom => "Leave the room".into(),
            Dialog::Keys => "Keyboard shortcuts".into(),
            Dialog::About => "About BridgeCraft".into(),
            Dialog::Duplicates => "Find duplicates".into(),
            Dialog::Sharing => "Check before sharing".into(),
            Dialog::AddApp => "Add an app to \"Open in\"".into(),
        };
        let mut open = true;
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(if self.forms.dialog == Dialog::Duplicates && self.duplicates.is_wide() { crate::duplicates::WIDE } else { 430.0 });
            match self.forms.dialog {
                Dialog::Rename => self.rename_box(ui, acts),
                Dialog::PutBack => self.put_back_box(ui, acts),
                Dialog::NewFolder => self.new_folder_box(ui, acts),
                Dialog::Bin => self.bin_box(ui, acts),
                Dialog::BinFolder => self.bin_folder_box(ui, acts),
                Dialog::MoveFiles => self.move_box(ui, acts),
                Dialog::Taken => self.taken_box(ui, acts),
                Dialog::Run => self.run_box(ui, acts),
                Dialog::Download => self.download_box(ui, acts),
                Dialog::Streets => streets_box(ui, acts),
                Dialog::Together => self.together_box(ui, acts),
                Dialog::LeaveRoom => self.leave_room_box(ui, acts),
                Dialog::About => about_box(ui, acts, self.graphics.as_deref()),
                Dialog::Duplicates => self.duplicates_box(ui, acts),
                Dialog::Sharing => self.sharing_box(ui, acts),
                Dialog::AddApp => self.app_box(ui, acts),
                _ => keys_box(ui),
            }
        });
        if !open { acts.push(Act::Ask(Dialog::None)) }
    }

    fn new_folder_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let (line, ready) = typed(ui, &mut self.forms.new_folder, "Folder name", "Create", 330.0);
            if ui.memory(|m| m.focused().is_none()) { line.request_focus() }
            if ready { acts.push(Act::NewFolder(self.forms.new_folder.clone())) }
        });
        if !self.message.is_empty() { ui.colored_label(color::REJECTED, &self.message); }
    }

    fn bin_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let names: Vec<_> = self.files.selection().map(|e| &e.name).collect();
        ui.label(format!("Move {} to the {}?", count(names.len(), "item"), discard::NAME));
        first_few(ui, names.iter().map(|n| egui::RichText::new(*n).weak()));
        ui.weak(if crate::WEB { "Here that is a folder of this page, next to the samples." } else { "Tags stay with their files. You can restore them from there." });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Move to {}", discard::NAME)).clicked() { acts.push(Act::Bin) }
            cancel(ui, acts);
        });
    }

    fn bin_folder_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = &self.forms.going;
        ui.label(format!("Move the folder {} and everything in it to the {}?", bridgecraft_core::fsutil::name_of(p), discard::NAME));
        ui.add(egui::Label::new(egui::RichText::new(p.display().to_string()).weak()).truncate());
        ui.weak(if crate::WEB { "Here that is a folder of this page, next to the samples." } else { "You can restore it from there." });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Move folder to {}", discard::NAME)).clicked() { acts.push(Act::BinFolder) }
            cancel(ui, acts);
        });
    }

    fn download_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = &self.forms.download;
        ui.label(format!("Download {}?", count(p.files.len(), "file")));
        first_few(ui, p.files.iter().map(|f| egui::RichText::new(file_name(f)).weak()));
        ui.label(plan_text(p));
        if !p.fits() { too_large(ui) }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(p.fits(), egui::Button::new("Download")).clicked() { acts.push(Act::Download) }
            cancel(ui, acts);
        });
    }

    fn run_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let with = self.forms.to_app.as_ref().map(|a| format!(" in {}", a.name)).unwrap_or_default();
        let what = count(self.forms.to_open.len(), "file");
        ui.label(if self.forms.risky { format!("Open {what}{with}? It could run a program instead of showing a document.") } else { format!("Open {what}{with}? That downloads what isn't on this computer yet.") });
        first_few(ui, self.forms.to_open.iter().map(|p| egui::RichText::new(file_name(p)).weak()));
        if !self.forms.download.files.is_empty() { ui.weak(plan_text(&self.forms.download)); ui.weak("BridgeCraft can't check what is in a file before it is here."); }
        let fits = self.forms.download.fits();
        if !fits { too_large(ui) }
        ui.weak("Only open it if you know where it came from.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(fits, egui::Button::new(if self.forms.risky { "Open anyway" } else { "Download and open" })).clicked() { acts.push(Act::OpenAnyway) }
            cancel(ui, acts);
        });
    }
}

pub fn cancel(ui: &mut Ui, acts: &mut Vec<Act>) { if ui.button("Cancel").clicked() { acts.push(Act::Ask(Dialog::None)) } }
fn too_large(ui: &mut Ui) { ui.colored_label(color::REJECTED, format!("That doesn't fit. BridgeCraft leaves at least {} free. Select fewer files.", size_text(KEEP_FREE))); }

fn streets_box(ui: &mut Ui, acts: &mut Vec<Act>) {
    ui.label("The map provider, OpenStreetMap, can see which area you look at, and never your photos.");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("Turn on").clicked() { acts.push(Act::Streets(true)) }
        cancel(ui, acts);
    });
}

fn keys_box(ui: &mut Ui) {
    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
        let f = |k| keys_text(ui.ctx(), k);
        let mut rows = vec![
            ("Arrow keys".into(), "Move the selection, or the map".into()),
            (format!("{} to {}", f(DIGITS[1]), f(DIGITS[5])), "Rate 1 to 5 stars".into()), (f(DIGITS[0]), "Clear the rating".into()),
            (format!("{} to {}", f(DIGITS[6]), f(DIGITS[9])), "Red, yellow, green, blue label".into()),
        ];
        rows.extend(Command::ALL.iter().filter_map(|c| Some((f(c.shortcut()?), c.name().trim_end_matches('…').to_owned()))));
        for (k, what) in rows { ui.strong(k); ui.label(what); ui.end_row(); }
    });
    if crate::WEB { return }
    ui.add_space(6.0);
    ui.weak("In review, the number keys work on their own.");
}
