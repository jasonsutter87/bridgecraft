//! Taking the selected files to another folder: dragged onto it in the sidebar, or picked in a
//! small window. It happens in the background, since they can be large and on another disk.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::dialogs::cancel;
use crate::lang::{fill, t, tn};
use crate::tr;
use crate::opening::away;
use crate::text::file_name;
use crate::theme::color;
use crate::widgets::{first_few, wide_row};
use bridgecraft_core::moving::{self, Done, Plan};
use bridgecraft_core::{background, disk, fsutil::name_of, rename};
use eframe::egui::{self, Align2, FontId, Id, LayerId, Order, Response, RichText, Stroke, StrokeKind, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// What the thread came back with.
enum Answer { /** Names are taken: what now? */ Asks(Plan), Did(Done) }
struct Going { to: PathBuf, total: usize, back: bool, copy: bool, count: Arc<AtomicUsize>, stop: Arc<AtomicBool>, answer: Receiver<Answer>, /** Someone tried to close the window since it began. */ was_closing: bool }

/// What the computer's own folder picker will come back with: nothing if it was cancelled.
#[cfg(not(target_arch = "wasm32"))]
pub type Picking = std::pin::Pin<Box<dyn std::future::Future<Output = Option<PathBuf>>>>;

#[derive(Default)]
pub struct Moving {
    going: Option<Going>,
    /// The folder picker, while it is open.
    #[cfg(not(target_arch = "wasm32"))]
    picking: Option<Picking>,
    /// Opens instead of the real one.
    #[cfg(test)]
    pub stand_in: Option<Picking>,
    /// Waits for an answer about names that are taken: where to, and whether to copy.
    asked: Option<(Plan, PathBuf, bool)>,
}

impl Moving {
    /// The window for it opens anew: a picker from the last time has no say in it.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn forget_picker(&mut self) { self.picking = None }
    pub fn is_busy(&self) -> bool { self.going.is_some() }
    /// Whether closing the window has to wait. Only once for each move: who closes it again means it.
    pub fn holds_closing(&mut self) -> bool { self.going.as_mut().is_some_and(|g| !std::mem::replace(&mut g.was_closing, true)) }
    pub fn stop(&self) { if let Some(g) = &self.going { g.stop.store(true, SeqCst) } }
    pub fn text(&self) -> Option<String> {
        let g = self.going.as_ref()?;
        if g.stop.load(SeqCst) { return Some(t("Stopping after this file…").into()) }
        let (done, all) = ((g.count.load(SeqCst) + 1).min(g.total), g.total);
        Some(if g.copy { tr!("Copying {done} of {all}…", done, all) } else { tr!("Moving {done} of {all}…", done, all) })
    }
}

impl Bridge {
    pub fn move_files(&mut self, to: PathBuf, copy: bool) {
        let files = self.files.selected_files();
        if files.is_empty() || self.at_computer() || self.refuse_offline() || self.still_saving() { return }
        self.forms.dialog = Dialog::None;
        self.set_off(to.clone(), files.len(), false, copy, move |count, stop| {
            if !disk::is_dir(&to) { return Answer::Did(Done { problems: vec![tr!("{name}: that folder isn't there", name = name_of(&to))], ..Default::default() }) }
            let plan = moving::plan(&files, &to);
            if plan.taken().is_empty() { Answer::Did(moving::carry_out(plan, copy, false, count, stop)) } else { Answer::Asks(plan) }
        });
    }

    pub fn move_on(&mut self, skip: bool) {
        let Some((plan, to, copy)) = self.moving.asked.take() else { return };
        self.forms.dialog = Dialog::None;
        if self.still_saving() { return }
        self.set_off(to, plan.files(), false, copy, move |count, stop| Answer::Did(moving::carry_out(plan, copy, skip, count, stop)));
    }

    pub fn move_back(&mut self) {
        if self.still_saving() { return }
        let steps = self.taking_back.undo.clone();
        let to = steps.first().and_then(|s| s.to.parent()).map(Path::to_path_buf).unwrap_or_default();
        self.set_off(to, steps.len(), true, false, move |count, stop| Answer::Did(moving::carry_out(moving::plan_back(&steps), false, false, count, stop)));
    }

    fn set_off(&mut self, to: PathBuf, total: usize, back: bool, copy: bool, work: impl FnOnce(&AtomicUsize, &AtomicBool) -> Answer + Send + 'static) {
        let (count, stop) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
        let (n, halt) = (count.clone(), stop.clone());
        self.message.clear();
        let answer = away(&self.ctx, move || work(&n, &halt));
        self.moving.going = Some(Going { to, total, back, copy, count, stop, answer, was_closing: false });
        self.take_moved(self.patience.files);
    }

    /// A copy that goes on until it is stopped. A real one of small files could be done before.
    #[cfg(test)]
    pub fn copy_until_stopped(&mut self, to: PathBuf) {
        self.set_off(to, 2, false, true, |_, stop| {
            while !stop.load(SeqCst) { std::thread::sleep(Duration::from_millis(1)) }
            Answer::Did(Done::default())
        });
    }

    /// Takes in how it went, if it is done within `wait`.
    pub fn take_moved(&mut self, wait: Duration) {
        /// So that the count on screen keeps up.
        const AGAIN: Duration = Duration::from_millis(200);
        let Some(g) = &self.moving.going else { return };
        let answer = match background::wait(&g.answer, wait) {
            Err(RecvTimeoutError::Timeout) => return self.ctx.request_repaint_after(AGAIN),
            Err(RecvTimeoutError::Disconnected) => Answer::Did(Done { problems: vec![t("BridgeCraft stopped halfway. Look in both folders to see what is where").into()], ..Default::default() }),
            Ok(a) => a,
        };
        let Some(g) = self.moving.going.take() else { return };
        match answer {
            Answer::Asks(plan) => { self.moving.asked = Some((plan, g.to, g.copy)); self.forms.dialog = Dialog::Taken }
            Answer::Did(done) => self.after_moving(&g, done),
        }
    }

    /// The app is about to go. The file that is on its way gets a moment to arrive.
    pub fn leave_moving(&mut self) {
        const MOMENT: Duration = Duration::from_secs(3);
        self.moving.stop();
        self.take_moved(MOMENT);
    }

    fn after_moving(&mut self, g: &Going, done: Done) {
        let mut order = None;
        if !done.moved.is_empty() {
            let steps = done.moved.clone();
            let left = self.forget(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>()).unwrap_or_else(|e| { order = Some(e); vec![] });
            if g.back { order = self.taking_back.came_back(&steps).err().or(order) } else { self.taking_back.remember(rename::undo(&steps), left) }
            self.catalog.follow(&steps);
            self.change_library(move |l| l.follow(&steps));
        }
        // Those that came back are what one wants to see.
        if g.back { self.files.selected = done.moved.iter().map(|s| s.to.clone()).collect() }
        self.load();
        self.sidebar.wilt();
        self.message = said(&name_of(&g.to), g.back, &done);
        self.say_order(order);
    }

    /// In the sidebar: marks the folder that files are held over.
    pub fn drop_here(&mut self, ui: &Ui, row: &Response, p: &Path) {
        if self.look.drag.is_none() || self.moving.is_busy() { return }
        let over = ui.input(|i| i.pointer.latest_pos()).is_some_and(|at| row.rect.contains(at) && ui.clip_rect().contains(at));
        // They are there already.
        if !over || self.files.selection().all(|e| e.path.parent() == Some(p)) { return }
        ui.painter().rect_stroke(row.rect, 4.0, Stroke::new(2.0, color::GOLD), StrokeKind::Inside);
        self.look.drag_to = Some(p.into());
    }

    /// Beside the pointer: what letting go would do.
    pub fn say_drag(&self, ui: &Ui, to: &Path) {
        let (at, copy) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers.alt));
        let Some(at) = at else { return };
        ui.ctx().set_cursor_icon(if copy { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
        let over = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("dragged files")));
        let n = self.files.selected_files().len();
        let words = if copy { tn("Copy {n} file to {folder}", "Copy {n} files to {folder}", n) } else { tn("Move {n} file to {folder}", "Move {n} files to {folder}", n) };
        let words = fill(&words, &[("folder", &name_of(to))]);
        let g = over.layout_no_wrap(words, FontId::proportional(13.0), color::TEXT);
        let r = Align2::LEFT_TOP.anchor_size(at + egui::vec2(16.0, 12.0), g.size()).expand2(egui::vec2(8.0, 5.0));
        over.rect(r, 4.0, color::SURFACE, Stroke::new(1.0, color::GOLD), StrokeKind::Inside);
        over.galley(r.min + egui::vec2(8.0, 5.0), g, color::TEXT);
    }

    pub fn move_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const LISTED: usize = 8;
        ui.label(tn("Where should {n} file go?", "Where should {n} files go?", self.files.selected_files().len()));
        let here = match &self.history.place { bridgecraft_core::library::Place::Folder(p) => p.clone(), _ => PathBuf::new() };
        let line = ui.add(egui::TextEdit::singleline(&mut self.forms.move_to).hint_text(t("A folder, such as ~/Pictures/Rome")).desired_width(f32::INFINITY));
        // Before it gets the keyboard back, which would hide that Enter was pressed.
        let enter = line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.memory(|m| m.focused().is_none()) { line.request_focus() }
        #[cfg(not(target_arch = "wasm32"))]
        self.browse(ui, &here);
        ui.add_space(4.0);
        let mut known: Vec<PathBuf> = vec![];
        for p in self.library.favorites.iter().chain(&self.library.recent).chain(self.sidebar.standard.iter().map(|s| &s.1)) { if *p != here && !known.contains(p) && known.len() < LISTED { known.push(p.clone()) } }
        for p in known {
            let path = p.display().to_string();
            // Two folders can have one name, so what is around it is said too.
            let around = p.parent().map(file_name).unwrap_or_default();
            if wide_row(ui, (crate::draw::Icon::Folder, None), &file_name(&p), &around, self.forms.move_to == path).on_hover_text(&path).clicked() { self.forms.move_to = path }
        }
        ui.add_space(4.0);
        let to = typed_path(&self.forms.move_to, &self.home);
        ui.weak(t("Tags go along. To another disk, files are copied and stay here too."));
        ui.horizontal(|ui| {
            let mut pick = |ui: &mut Ui, name: &str, copy: bool| if ui.add_enabled(to.is_some(), egui::Button::new(name)).clicked() || (enter && !copy) { if let Some(to) = &to { acts.push(Act::MoveFiles(to.clone(), copy)) } };
            pick(ui, t("Move"), false);
            pick(ui, t("Copy"), true);
            cancel(ui, acts);
        });
        if !self.message.is_empty() { ui.colored_label(color::REJECTED, &self.message); }
    }

    /// A destination can be clicked with the computer's own picker, not only typed. It is asked in each frame whether it
    /// is done, since waiting for it here would freeze the window.
    #[cfg(not(target_arch = "wasm32"))]
    fn browse(&mut self, ui: &mut Ui, here: &Path) {
        if ui.add_enabled(self.moving.picking.is_none(), egui::Button::new(t("Browse…"))).clicked() { self.moving.picking = Some(self.open_picker(here)) }
        let Some(picking) = &mut self.moving.picking else { return };
        let waker = std::task::Waker::from(Arc::new(Redraw(self.ctx.clone())));
        let std::task::Poll::Ready(picked) = picking.as_mut().poll(&mut std::task::Context::from_waker(&waker)) else { return };
        self.moving.picking = None;
        if let Some(folder) = picked { self.forms.move_to = folder.display().to_string() }
    }

    #[cfg(all(not(target_arch = "wasm32"), not(test)))]
    fn open_picker(&mut self, here: &Path) -> Picking { folder_picker(here) }
    #[cfg(test)]
    fn open_picker(&mut self, _: &Path) -> Picking { self.moving.stand_in.take().expect("a test opens no real picker") }

    pub fn taken_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let Some((plan, to, _)) = &self.moving.asked else { return };
        let taken = plan.taken();
        let others = plan.files() - taken.len();
        let one = taken.len() == 1;
        ui.label(fill(&tn("{n} name is already taken in {folder}:", "{n} names are already taken in {folder}:", taken.len()), &[("folder", &name_of(to))]));
        first_few(ui, taken.iter().map(|s| RichText::new(tr!("{from} would become {to}", from = file_name(&s.from), to = file_name(&s.to))).weak()));
        ui.weak(t("Nothing is replaced either way."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(t("Keep both")).clicked() { acts.push(Act::MoveOn(false)) }
            if others > 0 && ui.button(if one { t("Leave that one here") } else { t("Leave those here") }).clicked() { acts.push(Act::MoveOn(true)) }
            cancel(ui, acts);
        });
    }
}

/// A whole path, or one from the home folder.
pub fn typed_path(text: &str, home: &Path) -> Option<PathBuf> {
    let text = text.trim();
    if text == "~" { return Some(home.into()) }
    let p = match text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) { Some(rest) => home.join(rest), None => PathBuf::from(text) };
    p.is_absolute().then_some(p)
}

/// The computer's own folder picker, opened where the user already is. On a Mac it has to start on the main thread.
#[cfg(all(not(target_arch = "wasm32"), not(test)))]
fn folder_picker(here: &Path) -> Picking {
    let mut dialog = rfd::AsyncFileDialog::new();
    if !here.as_os_str().is_empty() { dialog = dialog.set_directory(here) }
    let picked = dialog.pick_folder();
    Box::pin(async { picked.await.map(|folder| folder.path().to_path_buf()) })
}

/// Draws the window again once the picker is done.
#[cfg(not(target_arch = "wasm32"))]
struct Redraw(egui::Context);
#[cfg(not(target_arch = "wasm32"))]
impl std::task::Wake for Redraw {
    fn wake(self: Arc<Self>) { self.0.request_repaint() }
}

fn said(to: &str, back: bool, d: &Done) -> String {
    let mut all = vec![];
    let into = |words: String| fill(&words, &[("folder", to)]);
    if !d.moved.is_empty() { all.push(if back { tn("Moved {n} file back", "Moved {n} files back", d.moved.len()) } else { into(tn("Moved {n} file to {folder}", "Moved {n} files to {folder}", d.moved.len())) }) }
    if d.copied > 0 { all.push(into(tn("Copied {n} file to {folder}", "Copied {n} files to {folder}", d.copied))) }
    if d.skipped > 0 { all.push(tn("Left {n} file here", "Left {n} files here", d.skipped)) }
    if d.stopped { all.push(t("Stopped before the rest").into()) }
    if let Some(p) = d.problems.first() {
        let more = d.problems.len() - 1;
        all.push(if more == 0 { tr!("Couldn't move {why}", why = p) } else { fill(&tn("Couldn't move {why}, and {n} more", "Couldn't move {why}, and {n} more", more), &[("why", p)]) });
    }
    if all.is_empty() { all.push(t("These files are in that folder already").into()) }
    all.join(". ")
}
