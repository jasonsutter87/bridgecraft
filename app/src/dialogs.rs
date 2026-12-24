//! The small windows: batch rename, new folder, the bin, and the shortcut list.
use crate::act::Act;
use crate::app::{Bridge, Dialog, shortcut};
use crate::text::{count, file_name, keys_text};
use crate::theme::color;
use bridgecraft_core::bin;
use eframe::egui::{self, Align2, Label, Ui};

impl Bridge {
    pub fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let title = match self.forms.dialog {
            Dialog::None => return,
            Dialog::Rename => "Rename files".into(),
            Dialog::NewFolder => "New folder".into(),
            Dialog::Bin => format!("Move to {}", bin::NAME),
            Dialog::Keys => "Keyboard shortcuts".into(),
        };
        let mut open = true;
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(430.0);
            match self.forms.dialog {
                Dialog::Rename => self.rename_box(ui, acts),
                Dialog::NewFolder => self.new_folder_box(ui, acts),
                Dialog::Bin => self.bin_box(ui, acts),
                _ => keys_box(ui),
            }
        });
        if !open { acts.push(Act::Ask(Dialog::None)) }
    }

    fn rename_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const LISTED: usize = 8;
        ui.horizontal(|ui| { ui.label("New name"); ui.text_edit_singleline(&mut self.forms.rename.pattern); });
        ui.horizontal(|ui| { ui.label("Start at"); ui.add(egui::DragValue::new(&mut self.forms.rename.start).range(0..=999_999)); });
        ui.weak("{name} is the current name, {n} counts up, {n:3} counts 001, 002…");
        ui.separator();
        match self.rename_plan() {
            Err(e) => { ui.colored_label(color::REJECTED, e); }
            Ok(s) if s.is_empty() => { ui.weak("Select some files first."); }
            Ok(s) => {
                for x in s.iter().take(LISTED) { ui.add(Label::new(format!("{}  to  {}", file_name(&x.from), file_name(&x.to))).truncate()); }
                if s.len() > LISTED { ui.weak(format!("and {} more", s.len() - LISTED)); }
                ui.add_space(6.0);
                if ui.button(format!("Rename {}", count(s.len(), "file"))).clicked() { acts.push(Act::Rename) }
            }
        }
    }

    fn new_folder_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.forms.new_folder).hint_text("Folder name").desired_width(330.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.memory(|m| m.focused().is_none()) { r.request_focus() }
            let ready = !self.forms.new_folder.trim().is_empty();
            if (ui.add_enabled(ready, egui::Button::new("Create")).clicked() || enter) && ready { acts.push(Act::NewFolder(self.forms.new_folder.clone())) }
        });
        if !self.message.is_empty() { ui.colored_label(color::REJECTED, &self.message); }
    }

    fn bin_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const LISTED: usize = 8;
        let names: Vec<_> = self.files.selection().map(|e| &e.name).collect();
        ui.label(format!("Move {} to the {}?", count(names.len(), "item"), bin::NAME));
        for n in names.iter().take(LISTED) { ui.add(Label::new(egui::RichText::new(*n).weak()).truncate()); }
        if names.len() > LISTED { ui.weak(format!("and {} more", names.len() - LISTED)); }
        ui.weak("Tags stay with their files. You can restore them from there.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Move to {}", bin::NAME)).clicked() { acts.push(Act::Bin) }
            if ui.button("Cancel").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }
}

fn keys_box(ui: &mut Ui) {
    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
        let f = |k| keys_text(ui.ctx(), k);
        let d = shortcut::DIGITS;
        let rows = [
            ("Arrow keys".into(), "Move the selection"), (f(shortcut::OPEN), "Open"), (f(shortcut::REVIEW), "Review full size"),
            (format!("{} to {}", f(d[1]), f(d[5])), "Rate 1 to 5 stars"), (f(d[0]), "Clear the rating"),
            (format!("{} to {}", f(d[6]), f(d[9])), "Red, yellow, green, blue label"),
            (f(shortcut::RENAME), "Rename"), (f(shortcut::BIN), "Move to the bin"), (f(shortcut::NEW_FOLDER), "New folder"), (f(shortcut::UNDO), "Undo rename"),
            (f(shortcut::SELECT_ALL), "Select all"), (f(shortcut::FIND), "Find in this view"),
            (f(shortcut::UP), "Up one folder"), (format!("{} and {}", f(shortcut::BACK), f(shortcut::FORWARD)), "Back and forward"), (f(shortcut::REFRESH), "Refresh"),
        ];
        for (k, what) in rows { ui.strong(k); ui.label(what); ui.end_row(); }
    });
    ui.add_space(6.0);
    ui.weak("In review, the number keys work on their own.");
}
