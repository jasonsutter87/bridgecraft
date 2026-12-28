//! Moving things to the trash, and what of ours has to forget them.
use crate::app::{Bridge, Dialog};
use crate::lang::{fill, tn};
use crate::tr;
use crate::opening::away;
use crate::text::trash_name;
use bridgecraft_core::{arranged, disk as fs};
use bridgecraft_core::entry::Kind;
use bridgecraft_core::library::Place;
use bridgecraft_core::{background, deep, fsutil};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

impl Bridge {
    pub fn discard(&mut self) {
        self.forms.dialog = Dialog::None;
        if self.at_computer() || self.still_saving() { return }
        let going: Vec<PathBuf> = self.files.selection().map(|e| e.path.clone()).collect();
        if going.is_empty() { return }
        // A link to such a folder may go: only the link does.
        if let Some(p) = self.files.selection().filter(|e| e.kind == Kind::Folder && !fs::is_symlink(&e.path)).map(|e| &e.path).find(|p| !self.can_bin_folder(p)) {
            self.message = tr!("{name} stays: your computer, your cloud or BridgeCraft needs this folder", name = fsutil::name_of(p));
            return
        }
        let done = (self.to_bin)(&going);
        // Some of them can have gone even if others couldn't.
        let gone: Vec<PathBuf> = going.iter().filter(|p| !fsutil::is_taken(p)).cloned().collect();
        let order = self.forget(&gone).err();
        self.catalog.gone(&gone);
        self.message = done.map_or_else(|e| tr!("Couldn't move {why}", why = e), |_| fill(&tn("Moved {n} item to the {trash}", "Moved {n} items to the {trash}", going.len()), &[("trash", trash_name())]));
        self.say_order(order);
        self.load();
        // While reviewing, carry on with the next picture.
        self.keep_reviewing();
    }

    /// Adds to the message that the order of a folder isn't right any more.
    pub fn say_order(&mut self, failed: Option<std::io::Error>) {
        if let Some(e) = failed { self.message += &format!(". {}", tr!("Your own order couldn't be saved: {why}", why = e)) }
    }

    /// Photos that left their place: nothing of ours still names or shows them there.
    pub fn forget(&self, gone: &[PathBuf]) -> std::io::Result<Vec<arranged::Left>> {
        if let Some(k) = &self.thumbs.kept { k.forget(gone) }
        arranged::forget(gone)
    }

    /// What is in a folder that is about to go, as far as that can be said in a moment.
    fn inside(&self, folder: &Path) -> Vec<PathBuf> {
        const MOMENT: std::time::Duration = std::time::Duration::from_secs(1);
        if self.thumbs.kept.is_none() { return vec![] }
        let (stop, so_far) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(vec![])));
        let (halt, found, folder) = (stop.clone(), so_far.clone(), folder.to_path_buf());
        let answer = away(&self.ctx, move || { let _ = deep::list(&folder, true, &halt, |new| found.lock().unwrap().extend(new.iter().map(|e| e.path.clone()))); });
        let _ = background::wait(&answer, MOMENT);
        stop.store(true, SeqCst);
        let all = std::mem::take(&mut *so_far.lock().unwrap());
        all
    }

    /// Not a drive, nor a folder that the person's own things or BridgeCraft's are in.
    /// A link can lead to one of those under another name, so it is about where the folder really is.
    pub fn can_bin_folder(&self, p: &Path) -> bool {
        let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.into());
        let Ok(place) = fs::canonicalize(p) else { return false };
        let home = real(&self.home);
        let needed = [&self.home, &self.config].into_iter().chain(self.sidebar.standard.iter().map(|s| &s.1));
        // What the system itself is made of is at the top of its disk, and on a Mac in the Library.
        let up = place.parent();
        let library = home.join("Library");
        let of_the_system = cfg!(unix) && up.is_some_and(|up| up.parent().is_none()) || cfg!(target_os = "macos") && (place == library || up == Some(&library));
        // Everything in a cloud's own folder would go from the cloud and from other computers too.
        const CLOUDS: [&str; 7] = ["Dropbox", "OneDrive", "Google Drive", "iCloudDrive", "Box", "Nextcloud", "ownCloud"];
        let named = |n: &str| CLOUDS.iter().any(|c| n.strip_prefix(c).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-', '('])));
        let is_cloud = up == Some(&home) && named(&fsutil::name_of(&place)) || cfg!(target_os = "macos") && ["CloudStorage", "Mobile Documents"].iter().any(|n| up == Some(&library.join(n)));
        !self.sidebar.drives.is_root(p) && !self.sidebar.drives.is_root(&place) && !of_the_system && !is_cloud && !needed.into_iter().any(|n| real(n).starts_with(&place))
    }

    pub fn ask_bin_folder(&mut self, p: PathBuf) {
        if self.can_bin_folder(&p) { self.forms.going = p; self.forms.dialog = Dialog::BinFolder }
    }

    pub fn discard_folder(&mut self) {
        // Not one that was asked about earlier, when the answer was no.
        let asked = self.forms.dialog == Dialog::BinFolder;
        self.forms.dialog = Dialog::None;
        let going = std::mem::take(&mut self.forms.going);
        if !asked || !self.can_bin_folder(&going) || self.still_saving() { return }
        // Some systems keep a folder that is being looked at.
        self.watcher.rest();
        let photos = self.inside(&going);
        let done = (self.to_bin)(std::slice::from_ref(&going));
        let name = fsutil::name_of(&going);
        if done.is_ok() {
            if let Some(k) = &self.thumbs.kept { k.forget(&photos) }
            self.catalog.gone(&photos);
            self.sidebar.tree.retain(|p, _| !p.starts_with(&going));
            let is_gone = |p: &Place| matches!(p, Place::Folder(f) if f.starts_with(&going));
            self.history.forget(is_gone);
            if is_gone(&self.history.place) {
                self.history.place = going.parent().map_or(Place::Computer, |up| Place::Folder(up.into()));
                self.enter();
            } else { self.load() }
        } else { self.load() }
        self.message = done.map_or_else(|e| tr!("Couldn't move {why}", why = e), |_| tr!("Moved {name} to the {trash}", name, trash = trash_name()));
    }
}
