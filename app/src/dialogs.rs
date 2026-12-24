//! The small windows: batch rename, new folder, the bin, and the shortcut list.
use crate::about::about_box;
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::commands::{Command, DIGITS};
use crate::text::{count, file_name, keys_text};
use crate::theme::color;
use crate::widgets::{first_few, typed};
use bridgecraft_core::discard;
use eframe::egui::{self, Align2, Ui};

impl Bridge {
    pub fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let title = match self.forms.dialog {
            Dialog::None => return,
            Dialog::Rename => "Rename files".into(),
            Dialog::NewFolder => "New folder".into(),
            Dialog::Bin => format!("Move to {}", discard::NAME),
            Dialog::Run => "Could run a program".into(),
            Dialog::Keys => "Keyboard shortcuts".into(),
            Dialog::About => "About BridgeCraft".into(),
        };
        let mut open = true;
        egui::Window::new(title).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_width(430.0);
            match self.forms.dialog {
                Dialog::Rename => self.rename_box(ui, acts),
                Dialog::NewFolder => self.new_folder_box(ui, acts),
                Dialog::Bin => self.bin_box(ui, acts),
                Dialog::Run => self.run_box(ui, acts),
                Dialog::About => about_box(ui, acts),
                _ => keys_box(ui),
            }
        });
        if !open { acts.push(Act::Ask(Dialog::None)) }
    }

    fn rename_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| { ui.label("New name"); ui.text_edit_singleline(&mut self.forms.rename.pattern); });
        ui.horizontal(|ui| { ui.label("Start at"); ui.add(egui::DragValue::new(&mut self.forms.rename.start).range(0..=999_999)); });
        ui.weak("{name} is the current name, {n} counts up, {n:3} counts 001, 002…");
        ui.separator();
        match self.rename_plan() {
            Err(e) => { ui.colored_label(color::REJECTED, e); }
            Ok(s) if s.is_empty() => { ui.weak("Select some files first."); }
            Ok(s) => {
                first_few(ui, s.iter().map(|x| format!("{}  to  {}", file_name(&x.from), file_name(&x.to)).into()));
                ui.add_space(6.0);
                if ui.button(format!("Rename {}", count(s.len(), "file"))).clicked() { acts.push(Act::Rename) }
            }
        }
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
        ui.weak("Tags stay with their files. You can restore them from there.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Move to {}", discard::NAME)).clicked() { acts.push(Act::Bin) }
            if ui.button("Cancel").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }

    fn run_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let with = self.forms.to_app.as_ref().map(|a| format!(" in {}", a.name)).unwrap_or_default();
        ui.label(format!("Open {}{with}? It could run a program instead of showing a document.", count(self.forms.to_open.len(), "file")));
        first_few(ui, self.forms.to_open.iter().map(|p| egui::RichText::new(file_name(p)).weak()));
        ui.weak("Only open it if you know where it came from.");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Open anyway").clicked() { acts.push(Act::OpenAnyway) }
            if ui.button("Cancel").clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }
}

fn keys_box(ui: &mut Ui) {
    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
        let f = |k| keys_text(ui.ctx(), k);
        let mut rows = vec![
            ("Arrow keys".into(), "Move the selection".into()),
            (format!("{} to {}", f(DIGITS[1]), f(DIGITS[5])), "Rate 1 to 5 stars".into()), (f(DIGITS[0]), "Clear the rating".into()),
            (format!("{} to {}", f(DIGITS[6]), f(DIGITS[9])), "Red, yellow, green, blue label".into()),
        ];
        rows.extend(Command::ALL.iter().filter_map(|c| Some((f(c.shortcut()?), c.name().trim_end_matches('…').to_owned()))));
        for (k, what) in rows { ui.strong(k); ui.label(what); ui.end_row(); }
    });
    ui.add_space(6.0);
    ui.weak("In review, the number keys work on their own.");
}
