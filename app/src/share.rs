//! Tools > Check before sharing: what the selected photos tell besides the picture, and copies
//! that don't. The originals are only read.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::opening::away;
use crate::text::file_name;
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
        if self.sharing.work.as_ref().is_some_and(|w| w.saving) { self.message = tr!("Stopped saving clean copies. Those already made are in “{folder}”", folder = FOLDER); }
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

    /// Saves until it is stopped, for a test that has to be there while it does.
    #[cfg(test)]
    pub fn save_without_end(&mut self) {
        self.share_work(1, true, |_, stop| { while !stop.load(SeqCst) { std::thread::sleep(Duration::from_millis(5)) } Answer::Saved(Saved::default()) });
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
            Err(_) => self.sharing.problem = t("BridgeCraft stopped halfway. Don't rely on copies it made just now").into(),
        }
    }

    pub fn sharing_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let close = |ui: &mut Ui, acts: &mut Vec<Act>| if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) };
        let s = &self.sharing;
        if let Some(w) = &s.work {
            let n = w.count.load(SeqCst);
            let words = if w.saving { tn("Saving clean copies: {done} of {n} file", "Saving clean copies: {done} of {n} files", w.total) } else { tn("Looking into {done} of {n} file", "Looking into {done} of {n} files", w.total) };
            ui.label(fill(&words, &[("done", &n.to_string())]));
            ui.add(egui::ProgressBar::new(n as f32 / w.total.max(1) as f32));
            if ui.button(t("Stop")).clicked() { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if !s.problem.is_empty() { ui.colored_label(color::REJECTED, &s.problem); return close(ui, acts) }
        if let Some(d) = &s.saved {
            if !d.files.is_empty() { ui.label(saved_words(d)); }
            if !d.left.is_empty() { ui.colored_label(color::REJECTED, t("These still tell something. Look before you share them:")); first_few(ui, d.left.iter().map(RichText::new)); }
            if !d.problems.is_empty() { ui.colored_label(color::REJECTED, tn("No copy of {n} file:", "No copy of {n} files:", d.problems.len())); first_few(ui, d.problems.iter().map(RichText::new)); }
            ui.weak(t("Your own photos are as they were. File names stay the same, so check that they tell nothing either."));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !d.files.is_empty() && ui.button(t("Show the copies")).clicked() { acts.push(Act::Ask(Dialog::None)); acts.push(Act::Go(bridgecraft_core::library::Place::Folder(d.folder.clone()))) }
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
            if n > 0 && ui.button(if n == 1 { t("Save a clean copy").into() } else { tn("Save {n} clean copies", "Save {n} clean copies", n) }).on_hover_text(tr!("In a folder “{folder}” beside them", folder = FOLDER)).clicked() { acts.push(Act::SaveClean) }
            close(ui, acts);
        });
    }

    fn report(&self, ui: &mut Ui) {
        const SAID: usize = 3;
        let all = &self.sharing.checked;
        let read: Vec<&Report> = all.iter().filter_map(|c| c.1.as_ref().ok()).collect();
        let carry = |c: Carries| read.iter().filter(|r| r.found.contains_key(&c)).count();
        if read.iter().any(|r| !r.found.is_empty()) {
            ui.label(if all.len() == 1 { t("Besides the picture, this file tells:").into() } else { tn("Besides the pictures, these {n} files tell:", "Besides the pictures, these {n} files tell:", all.len()) });
            for c in sharing::ALL {
                let n = carry(c);
                if n == 0 { continue }
                ui.horizontal(|ui| {
                    ui.colored_label(if c <= Carries::Names { color::GOLD } else { color::TEXT }, carries_name(c));
                    if all.len() > 1 { ui.weak(tr!("in {n} of {all}", n, all = all.len())); }
                });
                let mut said: Vec<&str> = vec![];
                for t in read.iter().filter_map(|r| r.found.get(&c)).flatten() { if !said.contains(&t.as_str()) { said.push(t) } }
                // Where it was isn't written out: an assistant that may see the window needn't be allowed to know.
                let first = said.iter().take(SAID).copied().collect::<Vec<_>>().join(", ");
                let line = if c == Carries::Place { String::new() } else if said.len() <= SAID { first }
                    else { fill(&tn("{list}, and {n} more", "{list}, and {n} more", said.len() - SAID), &[("list", &first)]) };
                for text in [line.as_str(), carries_why(c)] { if !text.is_empty() { ui.add(egui::Label::new(RichText::new(text).weak()).wrap()); } }
            }
        } else if !read.is_empty() { ui.label(t("BridgeCraft found nothing besides the picture.")); }
        let named = |f: &dyn Fn(&Result<Report, String>) -> Option<String>| all.iter().filter_map(|(p, r)| f(r).map(|t| format!("{}{t}", file_name(p)))).collect::<Vec<_>>();
        let cant = named(&|r| r.as_ref().ok().filter(|r| !r.can_clean).map(|_| String::new()));
        if !cant.is_empty() {
            ui.colored_label(color::REJECTED, if cant.len() == 1 { t("BridgeCraft can clean only JPEG and PNG so far. This one can carry more than it found, and gets no copy:") }
                else { t("BridgeCraft can clean only JPEG and PNG so far. Each of these can carry more than it found, and gets no copy:") });
            first_few(ui, cant.iter().map(RichText::new));
        }
        let bad = named(&|r| r.as_ref().err().map(|e| format!(": {e}")));
        if !bad.is_empty() { ui.colored_label(color::REJECTED, t("Couldn't look into:")); first_few(ui, bad.iter().map(RichText::new)); }
        ui.weak(t("BridgeCraft can't tell what the picture itself shows, such as a street sign or a face, or whether a message is hidden in its pixels."));
    }
}

fn saved_words(d: &Saved) -> String {
    let n = d.files.len();
    let words = match (d.left.is_empty(), n == 1) {
        (true, true) => t("Saved {n} clean copy in “{folder}”. Each was read again after saving, and nothing was left in it.").into(),
        (true, false) => tn("Saved {n} clean copies in “{folder}”. Each was read again after saving, and nothing was left in it.", "Saved {n} clean copies in “{folder}”. Each was read again after saving, and nothing was left in it.", n),
        (false, true) => t("Saved {n} clean copy in “{folder}”. Each was read again after saving.").into(),
        (false, false) => tn("Saved {n} clean copies in “{folder}”. Each was read again after saving.", "Saved {n} clean copies in “{folder}”. Each was read again after saving.", n),
    };
    fill(&words, &[("n", &n.to_string()), ("folder", &file_name(&d.folder))])
}

fn carries_name(c: Carries) -> &'static str {
    match c {
        Carries::Place => t("Where it was taken"), Carries::Serial => t("Serial numbers"), Carries::Names => t("Names"), Carries::Preview => t("A small preview"),
        Carries::Behind => t("Something behind the picture"), Carries::Date => t("Dates"), Carries::Camera => t("Camera and software"), Carries::Words => t("Title, keywords and rating"), Carries::Other => t("Other details"),
    }
}
/// Why it matters, where the name alone doesn't say.
fn carries_why(c: Carries) -> &'static str {
    match c {
        Carries::Serial => t("They tell that photos came from the same camera"),
        Carries::Preview => t("It can show the picture as it was before it was cropped or changed"),
        Carries::Behind => t("Such as the short film that some phones add"),
        Carries::Other => t("BridgeCraft can't tell what all of it says"),
        Carries::Place | Carries::Names | Carries::Date | Carries::Camera | Carries::Words => "",
    }
}

fn save_all(files: &[PathBuf], folder: PathBuf, n: &AtomicUsize, stop: &AtomicBool) -> Saved {
    let mut done = Saved { folder, ..Default::default() };
    if let Err(e) = disk::create_dir_all(&done.folder) { done.problems = files.iter().map(|p| format!("{}: {e}", file_name(p))).collect(); return done }
    for p in files {
        if stop.load(SeqCst) { break }
        match sharing::save_clean(p, &done.folder) {
            Ok((to, left)) => {
                if !left.is_empty() { done.left.push(format!("{}: {}", file_name(&to), left.keys().map(|c| carries_name(*c)).collect::<Vec<_>>().join(", "))) }
                done.files.push(to);
            }
            Err(e) => done.problems.push(format!("{}: {e}", file_name(p))),
        }
        n.fetch_add(1, SeqCst);
    }
    done
}
