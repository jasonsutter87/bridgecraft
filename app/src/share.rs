//! Tools > Check before sharing: what the selected photos tell besides the picture, and copies
//! that don't. The originals are only read.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::opening::away;
use crate::text::{count, file_name};
use crate::theme::color;
use crate::widgets::first_few;
use bridgecraft_core::sharing::{self, Carries, Report};
use bridgecraft_core::{background, disk};
use eframe::egui::{self, RichText, ScrollArea, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// The folder that clean copies go to, beside the photos.
pub const FOLDER: &str = "Clean copies";

type Checked = Vec<(PathBuf, Result<Report, String>)>;
#[derive(Default)]
pub struct Saved { folder: PathBuf, files: Vec<PathBuf>, /** What a copy still tells. */ left: Vec<String>, problems: Vec<String> }
enum Answer { Checked(Checked), Saved(Saved) }
/// It ends when this is dropped.
struct Work { stop: Arc<AtomicBool>, count: Arc<AtomicUsize>, total: usize, saving: bool, answer: Receiver<Answer> }
impl Drop for Work { fn drop(&mut self) { self.stop.store(true, SeqCst) } }

#[derive(Default)]
pub struct Sharing { work: Option<Work>, checked: Checked, saved: Option<Saved>, problem: String }

impl Sharing {
    pub fn is_busy(&self) -> bool { self.work.is_some() }
    fn cleanable(&self) -> Vec<PathBuf> { self.checked.iter().filter(|c| c.1.as_ref().is_ok_and(|r| r.can_clean)).map(|c| c.0.clone()).collect() }
}

impl Bridge {
    pub fn ask_sharing(&mut self) {
        let files = self.files.selected_files();
        if files.is_empty() { return }
        self.sharing = Sharing::default();
        self.forms.dialog = Dialog::Sharing;
        self.share_work(files.len(), false, move |n, stop| {
            let mut all = vec![];
            for p in files { if stop.load(SeqCst) { break } let r = sharing::check(&p); all.push((p, r)); n.fetch_add(1, SeqCst); }
            Answer::Checked(all)
        });
    }

    /// The window closed. What was being saved ends after the photo it is at.
    pub fn leave_sharing(&mut self) {
        if self.sharing.work.as_ref().is_some_and(|w| w.saving) { self.message = format!("Stopped saving clean copies. Those already made are in “{FOLDER}”"); }
        self.sharing = Sharing::default();
    }

    pub fn save_clean(&mut self) {
        let files = self.sharing.cleanable();
        let Some(beside) = files.first().and_then(|p| p.parent()).map(Path::to_path_buf) else { return };
        if self.sharing.is_busy() { return }
        self.share_work(files.len(), true, move |n, stop| Answer::Saved(save_all(&files, beside.join(FOLDER), n, stop)));
    }

    fn share_work(&mut self, total: usize, saving: bool, work: impl FnOnce(&AtomicUsize, &AtomicBool) -> Answer + Send + 'static) {
        let (stop, n) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (halt, tell) = (stop.clone(), n.clone());
        let answer = away(&self.ctx, move || work(&tell, &halt));
        self.sharing.work = Some(Work { stop, count: n, total, saving, answer });
        self.take_shared(self.patience.files);
    }

    pub fn take_shared(&mut self, wait: Duration) {
        const AGAIN: Duration = Duration::from_millis(100);
        let Some(w) = &self.sharing.work else { return };
        let answer = background::wait(&w.answer, wait);
        if matches!(answer, Err(RecvTimeoutError::Timeout)) { return self.ctx.request_repaint_after(AGAIN) }
        self.sharing.work = None;
        match answer {
            Ok(Answer::Checked(all)) => self.sharing.checked = all,
            Ok(Answer::Saved(s)) => { self.sharing.saved = Some(s); self.load() }
            Err(_) => self.sharing.problem = "BridgeCraft stopped halfway. Don't rely on copies it made just now".into(),
        }
    }

    pub fn sharing_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let close = |ui: &mut Ui, acts: &mut Vec<Act>| if ui.button("Close").clicked() { acts.push(Act::Ask(Dialog::None)) };
        let s = &self.sharing;
        if let Some(w) = &s.work {
            let n = w.count.load(SeqCst);
            ui.label(format!("{} {} of {}", if w.saving { "Saving clean copies:" } else { "Looking into" }, n, count(w.total, "file")));
            ui.add(egui::ProgressBar::new(n as f32 / w.total.max(1) as f32));
            if ui.button("Stop").clicked() { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if !s.problem.is_empty() { ui.colored_label(color::REJECTED, &s.problem); return close(ui, acts) }
        if let Some(d) = &s.saved {
            if !d.files.is_empty() { ui.label(format!("Saved {} in “{}”. Each was read again after saving{}.", if d.files.len() == 1 { "1 clean copy".into() } else { format!("{} clean copies", d.files.len()) }, file_name(&d.folder), if d.left.is_empty() { ", and nothing was left in it" } else { "" })); }
            if !d.left.is_empty() { ui.colored_label(color::REJECTED, "These still tell something. Look before you share them:"); first_few(ui, d.left.iter().map(RichText::new)); }
            if !d.problems.is_empty() { ui.colored_label(color::REJECTED, format!("No copy of {}:", count(d.problems.len(), "file"))); first_few(ui, d.problems.iter().map(RichText::new)); }
            ui.weak("Your own photos are as they were. File names stay the same, so check that they tell nothing either.");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !d.files.is_empty() && ui.button("Show the copies").clicked() { acts.push(Act::Ask(Dialog::None)); acts.push(Act::Go(bridgecraft_core::library::Place::Folder(d.folder.clone()))) }
                close(ui, acts);
            });
            return;
        }
        // For the window's title, its edges and the buttons.
        const AROUND: f32 = 150.0;
        ScrollArea::vertical().max_height(ui.ctx().content_rect().height() - AROUND).auto_shrink([false, true]).show(ui, |ui| self.report(ui));
        ui.add_space(6.0);
        let n = self.sharing.cleanable().len();
        ui.horizontal(|ui| {
            if n > 0 && ui.button(if n == 1 { "Save a clean copy".into() } else { format!("Save {n} clean copies") }).on_hover_text(format!("In a folder “{FOLDER}” beside them")).clicked() { acts.push(Act::SaveClean) }
            close(ui, acts);
        });
    }

    fn report(&self, ui: &mut Ui) {
        const SAID: usize = 3;
        let all = &self.sharing.checked;
        let read: Vec<&Report> = all.iter().filter_map(|c| c.1.as_ref().ok()).collect();
        let carry = |c: Carries| read.iter().filter(|r| r.found.contains_key(&c)).count();
        if read.iter().any(|r| !r.found.is_empty()) {
            ui.label(if all.len() == 1 { "Besides the picture, this file tells:".into() } else { format!("Besides the pictures, these {} files tell:", all.len()) });
            for c in sharing::ALL {
                let n = carry(c);
                if n == 0 { continue }
                ui.horizontal(|ui| {
                    ui.colored_label(if c <= Carries::Names { color::GOLD } else { color::TEXT }, c.name());
                    if all.len() > 1 { ui.weak(format!("in {n} of {}", all.len())); }
                });
                let mut said: Vec<&str> = vec![];
                for t in read.iter().filter_map(|r| r.found.get(&c)).flatten() { if !said.contains(&t.as_str()) { said.push(t) } }
                // Where it was isn't written out: an assistant that may see the window needn't be allowed to know.
                let line = if c == Carries::Place { String::new() } else { format!("{}{}", said.iter().take(SAID).copied().collect::<Vec<_>>().join(", "), if said.len() > SAID { format!(", and {} more", said.len() - SAID) } else { String::new() }) };
                for t in [line.as_str(), c.why()] { if !t.is_empty() { ui.add(egui::Label::new(RichText::new(t).weak()).wrap()); } }
            }
        } else if !read.is_empty() { ui.label("BridgeCraft found nothing besides the picture."); }
        let named = |f: &dyn Fn(&Result<Report, String>) -> Option<String>| all.iter().filter_map(|(p, r)| f(r).map(|t| format!("{}{t}", file_name(p)))).collect::<Vec<_>>();
        let cant = named(&|r| r.as_ref().ok().filter(|r| !r.can_clean).map(|_| String::new()));
        if !cant.is_empty() {
            ui.colored_label(color::REJECTED, format!("BridgeCraft can clean only JPEG and PNG so far. {} can carry more than it found, and gets no copy:", if cant.len() == 1 { "This one" } else { "Each of these" }));
            first_few(ui, cant.iter().map(RichText::new));
        }
        let bad = named(&|r| r.as_ref().err().map(|e| format!(": {e}")));
        if !bad.is_empty() { ui.colored_label(color::REJECTED, "Couldn't look into:"); first_few(ui, bad.iter().map(RichText::new)); }
        ui.weak("BridgeCraft can't tell what the picture itself shows, such as a street sign or a face, or whether a message is hidden in its pixels.");
    }
}

fn save_all(files: &[PathBuf], folder: PathBuf, n: &AtomicUsize, stop: &AtomicBool) -> Saved {
    let mut done = Saved { folder, ..Default::default() };
    if let Err(e) = disk::create_dir_all(&done.folder) { done.problems = files.iter().map(|p| format!("{}: {e}", file_name(p))).collect(); return done }
    for p in files {
        if stop.load(SeqCst) { break }
        match sharing::save_clean(p, &done.folder) {
            Ok((to, left)) => {
                if !left.is_empty() { done.left.push(format!("{}: {}", file_name(&to), left.keys().map(|c| c.name()).collect::<Vec<_>>().join(", "))) }
                done.files.push(to);
            }
            Err(e) => done.problems.push(format!("{}: {e}", file_name(p))),
        }
        n.fetch_add(1, SeqCst);
    }
    done
}
