//! Opening files: a folder here, and files in their usual app or one from "Open in".
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::collections::set_listed;
use crate::fetch::Plan;
use crate::lang::{fill, tn};
use crate::tr;
use bridgecraft_core::entry::Kind;
use bridgecraft_core::handoff;
use bridgecraft_core::library::Place;
use std::path::PathBuf;

impl Bridge {
    pub fn open(&mut self) {
        let Some(e) = self.files.current() else { return };
        if e.kind == Kind::Folder { return self.act(Act::Go(Place::Folder(e.path.clone()))) }
        if self.refuse_offline() { return }
        // A page has no other apps to open it in.
        if crate::WEB && self.can_review() { return self.act(Act::Review(true)) }
        let files = self.files.selected_files();
        let ask = files.iter().any(|p| handoff::may_run(p));
        self.open_or_ask(files, None, ask);
    }

    /// The person said yes. Without room for what would be downloaded, the question stays.
    pub fn open_anyway(&mut self) {
        if !self.forms.download.fits() { return }
        self.forms.dialog = Dialog::None;
        let files = std::mem::take(&mut self.forms.to_open);
        let app = self.forms.to_app.take();
        self.hand_over(&files, app.as_ref())
    }

    pub fn open_in(&mut self, app: usize) {
        if self.refuse_offline() { return }
        let files = self.files.selected_files();
        let (Some(app), false) = (self.app_at(app), files.is_empty()) else { return };
        let ask = files.iter().any(|p| handoff::may_run_in_app(p));
        self.open_or_ask(files, Some(app), ask);
    }

    fn open_or_ask(&mut self, files: Vec<PathBuf>, app: Option<handoff::App>, ask: bool) {
        // The other app would download these, so the person sees how much that is first.
        let absent = self.absent();
        if !ask && absent.is_empty() { return self.hand_over(&files, app.as_ref()) }
        (self.forms.risky, self.forms.download) = (ask, Plan::new(absent));
        (self.forms.dialog, self.forms.to_open, self.forms.to_app) = (Dialog::Run, files, app);
    }

    fn hand_over(&mut self, files: &[PathBuf], app: Option<&handoff::App>) {
        let n = files.len();
        self.message = match app {
            None => handoff::open_default(files).map_or_else(|e| e, |_| tn("Opened {n} file", "Opened {n} files", n)),
            Some(a) => handoff::open(a, files).map_or_else(|e| e, |_| fill(&tn("Sent {n} file to {app}", "Sent {n} files to {app}", n), &[("app", &a.name)])),
        };
    }

    /// Those that were found, and then the person's own droplets.
    pub fn app_at(&self, i: usize) -> Option<handoff::App> {
        self.apps.get(i).cloned().or_else(|| handoff::droplet(self.library.droplets.get(i.checked_sub(self.apps.len())?)?))
    }

    /// Adds this app to "Open in", or takes it out. One that was added needn't be there any more.
    pub fn switch_app_at(&mut self, p: PathBuf) {
        let added = self.library.droplets.contains(&p).then(|| crate::adding::named(&p));
        let Some(app) = added.or_else(|| handoff::droplet(&p)) else { return };
        self.forms.dialog = Dialog::None;
        self.switch_app(app)
    }

    /// Adds the file at hand to "Open in", or takes it out.
    pub fn droplet(&mut self) {
        if let Some(app) = self.files.current().and_then(|e| handoff::droplet(&e.path)) { self.switch_app(app) }
    }

    fn switch_app(&mut self, app: handoff::App) {
        let had = self.library.droplets.contains(&app.path);
        self.message = if had { tr!("{name} is no longer in \"Open in\"", name = app.name) } else { tr!("Added {name}. Select photos, then \"Open in\" and {name} gives them to it", name = app.name) };
        self.change_library(move |l| set_listed(&mut l.droplets, &app.path, !had));
    }
}
