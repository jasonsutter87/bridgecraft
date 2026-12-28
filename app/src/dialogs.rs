//! The small windows: batch rename, new folder, the bin, and the shortcut list.
use crate::about::about_box;
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::commands::{Command, DIGITS};
use crate::cut_off;
use crate::fetch::{plan_text, KEEP_FREE};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::text::{file_name, keys_text, trash_name};
use crate::theme::color;
use crate::widgets::{first_few, typed};
use crate::text::size_words;
use eframe::egui::{self, Align2, Ui};

impl Bridge {
    pub fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        let title = match self.forms.dialog {
            Dialog::None => return,
            Dialog::Rename => t("Rename files").into(),
            Dialog::PutBack => cut_off::title(self.cut_off_here()).into(),
            Dialog::NewFolder => t("New folder").into(),
            Dialog::Bin => tr!("Move to {trash}", trash = trash_name()),
            Dialog::BinFolder => tr!("Move folder to {trash}", trash = trash_name()),
            Dialog::MoveFiles => t("Move or copy to folder").into(),
            Dialog::Taken => t("Names already taken").into(),
            Dialog::Run => if self.forms.risky { t("Could run a program") } else { t("Online only") }.into(),
            Dialog::Download => t("Download").into(),
            Dialog::Streets => t("Street map").into(),
            Dialog::Together => t("Review with a friend").into(),
            Dialog::LeaveRoom => t("Leave the room").into(),
            Dialog::Keys => t("Keyboard shortcuts").into(),
            Dialog::About => t("About BridgeCraft").into(),
            Dialog::Duplicates => t("Find duplicates").into(),
            Dialog::Sharing => t("Check before sharing").into(),
            Dialog::Colors => t("Shared color settings").into(),
            Dialog::Sight => t("Search by what's in photos").into(),
            Dialog::Import => t("Import from another app").into(),
            Dialog::Catalog => t("Catalog").into(),
            Dialog::AddApp => t("Add an app to \"Open in\"").into(),
        };
        let mut open = true;
        egui::Window::new(title).id(egui::Id::unique(("dialog", std::mem::discriminant(&self.forms.dialog)))).open(&mut open).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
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
                Dialog::Colors => self.colors_box(ui, acts),
                Dialog::Sight => self.sight_box(ui, acts),
                Dialog::Import => self.import_box(ui, acts),
                Dialog::Catalog => self.catalog_box(ui, acts),
                Dialog::AddApp => self.app_box(ui, acts),
                _ => keys_box(ui),
            }
        });
        if !open { acts.push(Act::Ask(Dialog::None)) }
    }

    fn new_folder_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            let (line, ready) = typed(ui, &mut self.forms.new_folder, t("Folder name"), t("Create"), 330.0);
            if ui.memory(|m| m.focused().is_none()) { line.request_focus() }
            if ready { acts.push(Act::NewFolder(self.forms.new_folder.clone())) }
        });
        if !self.message.is_empty() { ui.colored_label(color::REJECTED, &self.message); }
    }

    fn bin_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let names: Vec<_> = self.files.selection().map(|e| &e.name).collect();
        ui.label(fill(&tn("Move {n} item to the {trash}?", "Move {n} items to the {trash}?", names.len()), &[("trash", trash_name())]));
        first_few(ui, names.iter().map(|n| egui::RichText::new(*n).weak()));
        ui.weak(if crate::WEB { t("Here that is a folder of this page, next to the samples.") } else { t("Tags stay with their files. You can restore them from there.") });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr!("Move to {trash}", trash = trash_name())).clicked() { acts.push(Act::Bin) }
            cancel(ui, acts);
        });
    }

    fn bin_folder_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = &self.forms.going;
        ui.label(tr!("Move the folder {name} and everything in it to the {trash}?", name = bridgecraft_core::fsutil::name_of(p), trash = trash_name()));
        ui.add(egui::Label::new(egui::RichText::new(p.display().to_string()).weak()).truncate());
        ui.weak(if crate::WEB { t("Here that is a folder of this page, next to the samples.") } else { t("You can restore it from there.") });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(tr!("Move folder to {trash}", trash = trash_name())).clicked() { acts.push(Act::BinFolder) }
            cancel(ui, acts);
        });
    }

    fn download_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = &self.forms.download;
        ui.label(tn("Download {n} file?", "Download {n} files?", p.files.len()));
        first_few(ui, p.files.iter().map(|f| egui::RichText::new(file_name(f)).weak()));
        ui.label(plan_text(p));
        if !p.fits() { too_large(ui) }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(p.fits(), egui::Button::new(t("Download"))).clicked() { acts.push(Act::Download) }
            cancel(ui, acts);
        });
    }

    fn run_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.label(self.run_question());
        first_few(ui, self.forms.to_open.iter().map(|p| egui::RichText::new(file_name(p)).weak()));
        if !self.forms.download.files.is_empty() { ui.weak(plan_text(&self.forms.download)); ui.weak(t("BridgeCraft can't check what is in a file before it is here.")); }
        let fits = self.forms.download.fits();
        if !fits { too_large(ui) }
        ui.weak(t("Only open it if you know where it came from."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(fits, egui::Button::new(if self.forms.risky { t("Open anyway") } else { t("Download and open") })).clicked() { acts.push(Act::OpenAnyway) }
            cancel(ui, acts);
        });
    }

    fn run_question(&self) -> String {
        let (n, risky) = (self.forms.to_open.len(), self.forms.risky);
        let Some(app) = &self.forms.to_app else {
            return if risky { tn("Open {n} file? It could run a program instead of showing a document.", "Open {n} files? It could run a program instead of showing a document.", n) }
                else { tn("Open {n} file? That downloads what isn't on this computer yet.", "Open {n} files? That downloads what isn't on this computer yet.", n) };
        };
        let words = if risky { tn("Open {n} file in {app}? It could run a program instead of showing a document.", "Open {n} files in {app}? It could run a program instead of showing a document.", n) }
            else { tn("Open {n} file in {app}? That downloads what isn't on this computer yet.", "Open {n} files in {app}? That downloads what isn't on this computer yet.", n) };
        fill(&words, &[("app", &app.name)])
    }
}

pub fn cancel(ui: &mut Ui, acts: &mut Vec<Act>) { if ui.button(t("Cancel")).clicked() { acts.push(Act::Ask(Dialog::None)) } }
fn too_large(ui: &mut Ui) { ui.colored_label(color::REJECTED, tr!("That doesn't fit. BridgeCraft leaves at least {size} free. Select fewer files.", size = size_words(KEEP_FREE))); }

fn streets_box(ui: &mut Ui, acts: &mut Vec<Act>) {
    ui.label(t("The map provider, OpenStreetMap, can see which area you look at, and never your photos."));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button(t("Turn on")).clicked() { acts.push(Act::Streets(true)) }
        cancel(ui, acts);
    });
}

fn keys_box(ui: &mut Ui) {
    egui::Grid::new("keys").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
        let f = |k| keys_text(ui.ctx(), k);
        let mut rows = vec![
            (t("Arrow keys").into(), t("Move the selection, or the map").into()),
            (tr!("{first} to {last}", first = f(DIGITS[1]), last = f(DIGITS[5])), t("Rate 1 to 5 stars").into()), (f(DIGITS[0]), t("Clear the rating").into()),
            (tr!("{first} to {last}", first = f(DIGITS[6]), last = f(DIGITS[9])), t("Red, yellow, green, blue label").into()),
        ];
        rows.extend(Command::ALL.iter().filter_map(|c| Some((f(c.shortcut()?), c.name().trim_end_matches('…').to_owned()))));
        for (k, what) in rows { ui.strong(k); ui.label(what); ui.end_row(); }
    });
    if crate::WEB { return }
    ui.add_space(6.0);
    ui.weak(t("In review and in the filmstrip, the number keys work on their own."));
}
