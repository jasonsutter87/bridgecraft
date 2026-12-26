//! Everything a click, a key or a menu can do.
use crate::app::{Bridge, Dialog, View};
use crate::fetch::Plan;
use crate::map::Strip;
use crate::opening::away;
use crate::text::count;
use bridgecraft_core::{arranged, disk as fs};
use bridgecraft_core::entry::{size_text, Kind, SortBy};
use bridgecraft_core::library::Place;
use bridgecraft_core::locations::Locations;
use bridgecraft_core::map::Flat;
use bridgecraft_core::meta::{turn::can_turn, Edit};
use bridgecraft_core::{background, deep, discard, fsutil, handoff, rename};
use bridgecraft_core::pictures::can_show;
use eframe::egui::Modifiers;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

pub enum Act {
    Go(Place), /** Dragged in from another app. */ Dropped(Vec<PathBuf>), Back, Forward, Up, Refresh,
    Click(usize, Modifiers), Pick(usize), PickAll(Vec<usize>, usize), Step(isize), SelectAll, SelectNone,
    Open, OpenAnyway, OpenIn(usize), Tag(Edit), Review(bool),
    Sort(SortBy, bool), /** Right, or else left. */ Turn(bool), ClearKept, Droplet, /** The selected files, in front of the one at this place. */ MoveTo(usize), /** One place later, or else earlier. */ Shift(bool), /** The photo in review. */ Zoom(crate::closeup::Zoom), /** On the timeline. */ OldestFirst(bool), Favorite(PathBuf),
    NewCollection(String), AddTo(String), TakeOut, DeleteCollection(String),
    /// Look for them, and move those that aren't kept to the trash.
    FindDuplicates, ClearDuplicates,
    Rename, UndoRename, PutBack, KeepNames, NewFolder(String), Bin, /** A folder of the tree: ask first, then do it. */ AskBinFolder(PathBuf), BinFolder,
    /// The selected files to this folder, as copies if asked for.
    MoveFiles(PathBuf, bool),
    /// Some names are taken there: whether to leave those files, or else give them a number.
    MoveOn(bool), StopMoving,
    /// Copies of the photos that were checked, without what they tell.
    SaveClean,
    /// Adds an app to "Open in", or takes it out.
    SwitchApp(PathBuf),
    Ask(Dialog), Download, StopDownload, Find, View(View), Hidden(bool), /** Files of the folders inside too. */ Inside(bool), StopReading, Assistants(bool), Locations(Locations), Streets(bool),
    StartRoom, JoinRoom,
    /// Whether stars that aren't saved may be lost.
    LeaveRoom(bool), SaveRoomStars,
    /// Look for a new version now, install it, or look by itself from now on.
    LookForUpdates, UpdateNow, AutoUpdates(bool),
    /// The photos of a hotspot and where it is, and whether they come on top of those picked before.
    PickPlace(Vec<usize>, Flat, bool),
    MapZoom(f64), MapPan([f64; 2]), MapFit, MapTo(Flat),
    /// Which photos the strip under the map shows, other than those of a hotspot.
    MapStrip(Strip),
}

/// A click on a rating or label sets it. A click on the one a file has clears it.
pub fn rate(now: i8, to: i8) -> Act { Act::Tag(Edit::Rating(if now == to { 0 } else { to })) }
pub fn label(now: &str, to: &str) -> Act { Act::Tag(Edit::Label(if now == to { String::new() } else { to.into() })) }

impl Bridge {
    pub fn act(&mut self, a: Act) {
        self.note_origin(&a);
        match a {
            Act::Go(p) => if self.history.go(p) { self.enter() },
            Act::Dropped(all) => self.take_dropped(all),
            Act::Back => if self.history.back() { self.enter() },
            Act::Forward => if self.history.forward() { self.enter() },
            Act::Up => self.up(),
            Act::Refresh => { self.thumbs.clear_all(); self.load() }
            Act::Pick(i) => self.files.pick(i),
            Act::PickAll(all, current) => self.files.pick_all(&all, current),
            Act::PickPlace(photos, at, more) => {
                let all = self.map.pick(&self.files, &photos, Some(at), more);
                self.files.pick_all(&all, photos.iter().copied().min().filter(|p| all.contains(p)).or(all.first().copied()).unwrap_or(0));
            }
            Act::MapZoom(by) => self.map.zoom(by),
            Act::MapPan(by) => self.map.pan(by),
            Act::MapFit => self.map.fit_all(),
            Act::MapTo(at) => self.map.zoom_to(at),
            Act::MapStrip(which) => self.map.show_strip(&self.files, which),
            Act::Click(i, m) if m.shift => self.files.extend_to(i),
            Act::Click(i, m) if m.command => self.files.toggle(i),
            Act::Click(i, _) => self.files.pick(i),
            Act::Step(by) => { self.files.step(by); self.look.reveal = true }
            Act::SelectAll => self.files.select_all(),
            Act::SelectNone => self.files.selected.clear(),
            Act::Ask(Dialog::Download) => self.ask_download(),
            Act::Download => self.download(),
            Act::StopDownload => self.stop_download(),
            Act::Ask(Dialog::AddApp) => self.ask_app(),
            Act::SwitchApp(p) => if let Some(app) = self.library.droplets.contains(&p).then(|| crate::adding::named(&p)).or_else(|| handoff::droplet(&p)) { self.forms.dialog = Dialog::None; self.switch_app(app) },
            Act::Ask(Dialog::Sharing) => self.ask_sharing(),
            Act::SaveClean => self.save_clean(),
            Act::Ask(Dialog::Duplicates) => self.ask_duplicates(),
            Act::FindDuplicates => self.find_duplicates(),
            Act::ClearDuplicates => self.clear_duplicates(),
            Act::Ask(Dialog::MoveFiles) => { self.forms.move_to.clear(); self.forms.dialog = Dialog::MoveFiles }
            Act::Ask(d) => { self.leave_duplicates(); self.leave_sharing(); self.forms.dialog = d; if d == Dialog::NewFolder { self.forms.new_folder.clear() } }
            Act::Find => self.forms.find = true,
            Act::View(View::Map | View::Timeline) if self.at_computer() => {}
            Act::OldestFirst(on) => { self.files.oldest_first = on; self.files.refilter(); self.look.reveal = !self.files.selected.is_empty(); if !self.look.reveal { self.timeline.leave() } }
            Act::View(v) => { self.set_view(v); self.look.reveal = v != View::Timeline || !self.files.selected.is_empty(); self.remote.moved_on() }
            Act::Hidden(on) => self.show_hidden(on),
            Act::Inside(on) => self.show_inside(on),
            Act::StopReading => self.stop_walk(),
            Act::Assistants(on) => if let Err(e) = self.remote.turn(on) { self.message = format!("Assistants can't use this window: {e}") },
            Act::StartRoom => self.start_room(),
            Act::JoinRoom => self.join_room(),
            Act::LeaveRoom(sure) => self.leave_room(sure),
            Act::SaveRoomStars => self.save_room_stars(),
            Act::LookForUpdates => self.look_for_updates(),
            Act::UpdateNow => self.update_now(),
            Act::AutoUpdates(on) => self.update_by_itself(on),
            Act::Locations(l) => if let Err(e) = self.remote.share_locations(l) { self.message = format!("Couldn't change what assistants see: {e}") },
            Act::Streets(on) => {
                self.forms.dialog = Dialog::None;
                if let Err(e) = self.streets.turn(&self.ctx, on) { self.message = e }
            }
            Act::NewFolder(name) => self.new_folder(&name),
            Act::Bin => self.discard(),
            Act::AskBinFolder(p) => if self.can_bin_folder(&p) { self.forms.going = p; self.forms.dialog = Dialog::BinFolder },
            Act::BinFolder => self.discard_folder(),
            Act::MoveFiles(to, copy) => self.move_files(to, copy),
            Act::MoveOn(skip) => self.move_on(skip),
            Act::StopMoving => self.moving.stop(),
            Act::Open => self.open(),
            Act::OpenAnyway => if self.forms.download.fits() { self.forms.dialog = Dialog::None; let files = std::mem::take(&mut self.forms.to_open); let app = self.forms.to_app.take(); self.hand_over(&files, app.as_ref()) }
            Act::OpenIn(i) => self.open_in(i),
            Act::Tag(edit) => self.tag(edit),
            Act::Turn(right) => self.turn(right),
            Act::Droplet => self.droplet(),
            Act::MoveTo(to) => if self.can_arrange() && self.files.move_to(to) { self.arranged() },
            Act::Shift(later) => if self.can_arrange() && self.files.shift(later) { self.look.reveal = true; self.arranged() },
            Act::ClearKept => if let Some(k) = &self.thumbs.kept { self.message = format!("{} of saved thumbnails cleared. Photos you look at are saved again", size_text(k.clear())) },
            Act::Zoom(z) => self.closeup.asked = Some(z),
            Act::Review(on) => { self.review = on && self.can_review(); self.look.reveal = true }
            Act::Sort(by, down) => self.files.sort_by(by, down),
            Act::Favorite(p) => self.toggle_favorite(p),
            Act::NewCollection(n) => if !n.trim().is_empty() { self.add_to(n.trim()) },
            Act::AddTo(n) => self.add_to(&n),
            Act::TakeOut => self.take_out(),
            Act::DeleteCollection(n) => self.delete_collection(n),
            Act::Rename => self.rename_selected(),
            Act::PutBack => self.put_names_back(),
            Act::KeepNames => self.keep_names(),
            Act::UndoRename => if self.undo.iter().any(|s| s.from.parent() != s.to.parent()) { self.move_back() } else if !self.undo.is_empty() { self.run_rename(self.undo.clone(), true) },
        }
    }

    /// Remembers whether the selection comes from the map. Adding to one that does,
    /// stepping on from it, selecting all or nothing doesn't make it a new choice: the
    /// current file, or where the next Shift-click starts, would still be from there.
    fn note_origin(&mut self, a: &Act) {
        let anew = match a { Act::Click(_, m) => !m.shift && !m.command, Act::Pick(_) | Act::PickAll(..) | Act::PickPlace(..) => true, _ => false };
        if self.look.view == View::Map && matches!(a, Act::Click(..) | Act::SelectAll) || anew {
            let was = std::mem::replace(&mut self.files.from_map, self.look.view == View::Map);
            // What was said about the photos from the map would now be free to see, and
            // where the files are scrolled to is seen to before the next picture.
            if was && !self.files.from_map { self.message.clear(); self.files.map_trace = true }
        }
    }

    pub fn can_review(&self) -> bool { self.files.current().is_some_and(|e| can_show(e.kind)) }
    pub fn in_folder(&self) -> bool { matches!(self.history.place, Place::Folder(_)) }
    /// Not in one that doesn't answer.
    pub fn can_add_folder(&self) -> bool { self.in_folder() && self.opening.is_none() && self.trouble.is_none() }

    /// Files that are online only stay as they are: they may have tags we can't see.
    fn tag(&mut self, edit: Edit) { for p in self.writable("tagged", |_| true) { self.tagger.edit(p, edit.clone()) } }

    /// Where the files can be put in one's own order. That belongs to one folder or collection.
    pub fn can_arrange(&self) -> bool { self.can_drag() && !self.inside }
    /// Not on the map or the timeline, which have an order of their own.
    pub fn can_drag(&self) -> bool { !self.review && !self.at_computer() && self.opening.is_none() && !matches!(self.look.view, View::Map | View::Timeline) }

    /// Saves the order that was just made.
    fn arranged(&mut self) {
        let order = self.files.order.clone();
        match self.history.place.clone() {
            Place::Folder(p) => self.tagger.arrange(p, order),
            // A collection is a list already. What it has that isn't there now goes last.
            Place::Collection(n) => self.change_library(move |l| if let Some(all) = l.collections.get_mut(&n) {
                let place: HashMap<&PathBuf, usize> = order.iter().enumerate().map(|(i, p)| (p, i)).collect();
                all.sort_by_key(|p| place.get(p).copied().unwrap_or(usize::MAX));
            }),
            Place::Computer => {}
        }
        self.message.clear();
    }

    fn turn(&mut self, right: bool) {
        let all = self.files.selection().filter(|e| e.kind != Kind::Folder).count();
        let can = self.files.selection().filter(|e| can_turn(&e.path)).count();
        self.message.clear();
        for p in self.writable("rotated", can_turn) { self.tagger.turn(p, right) }
        if can < all && self.message.is_empty() { self.message = format!("{} left as they were. Only JPEG, PNG, TIFF and RAW photos can be rotated", crate::text::count(all - can, "file")) }
    }

    /// The selected files that can be written to now. Says so if some can't.
    fn writable(&mut self, what: &str, wanted: impl Fn(&std::path::Path) -> bool) -> Vec<PathBuf> {
        if (self.putting_back.is_some() || self.moving.is_busy()) && self.still_saving() { return vec![] }
        let files: Vec<(PathBuf, bool)> = self.files.selection().filter(|e| e.kind != Kind::Folder && wanted(&e.path)).map(|e| (e.path.clone(), e.online_only || e.sidecar_online_only)).collect();
        let away = files.iter().filter(|f| f.1).count();
        if away > 0 { self.message = format!("{} online only and can't be {what}. Download {} first", if away == 1 { "1 file is".into() } else { format!("{away} files are") }, if away == 1 { "it" } else { "them" }) }
        files.into_iter().filter(|f| !f.1).map(|f| f.0).collect()
    }

    /// Files mustn't move while their tags are being saved, nor while they move already.
    pub fn still_saving(&mut self) -> bool {
        if self.putting_back.is_some() { self.message = "The old names are still being put back. Try again in a moment.".into(); return true }
        if self.moving.is_busy() { self.message = "Files are still being moved. Try again in a moment.".into(); return true }
        let saving = self.tagger.pending > 0;
        if saving { self.message = "Still saving tags. Try again in a moment.".into() }
        saving
    }

    fn up(&mut self) {
        let Place::Folder(p) = &self.history.place else { return };
        // Above a drive is the computer, wherever the system keeps the drive.
        let up = p.parent().filter(|_| !self.drives.is_root(p)).map_or(Place::Computer, |up| Place::Folder(up.into()));
        self.act(Act::Go(up))
    }

    fn open(&mut self) {
        let Some(e) = self.files.current() else { return };
        if e.kind == Kind::Folder { return self.act(Act::Go(Place::Folder(e.path.clone()))) }
        // A page has no other apps to open it in.
        if crate::WEB && self.can_review() { return self.act(Act::Review(true)) }
        let files = self.files.selected_files();
        let ask = files.iter().any(|p| handoff::may_run(p));
        self.open_or_ask(files, None, ask);
    }

    /// Those that were found, and then the person's own droplets.
    pub fn app_at(&self, i: usize) -> Option<handoff::App> {
        self.apps.get(i).cloned().or_else(|| handoff::droplet(self.library.droplets.get(i.checked_sub(self.apps.len())?)?))
    }

    /// Adds the file at hand to "Open in", or takes it out.
    fn droplet(&mut self) {
        if let Some(app) = self.files.current().and_then(|e| handoff::droplet(&e.path)) { self.switch_app(app) }
    }

    fn switch_app(&mut self, app: handoff::App) {
        let had = self.library.droplets.contains(&app.path);
        self.message = if had { format!("{} is no longer in \"Open in\"", app.name) } else { format!("Added {0}. Select photos, then \"Open in\" and {0} gives them to it", app.name) };
        self.change_library(move |l| { l.droplets.retain(|d| *d != app.path); if !had { l.droplets.push(app.path.clone()) } });
    }

    fn open_in(&mut self, app: usize) {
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
        let n = count(files.len(), "file");
        self.message = match app {
            None => handoff::open_default(files).map_or_else(|e| e, |_| format!("Opened {n}")),
            Some(a) => handoff::open(a, files).map_or_else(|e| e, |_| format!("Sent {n} to {}", a.name)),
        };
    }

    fn new_folder(&mut self, name: &str) {
        let (Place::Folder(p), true) = (&self.history.place, self.can_add_folder()) else { return };
        match rename::new_folder(p, name.trim()) {
            Ok(made) => {
                self.forms.dialog = Dialog::None;
                self.message.clear();
                self.load();
                let at = self.files.shown.iter().position(|&i| self.files.entries[i].path == made);
                if let Some(i) = at { self.files.pick(i); self.look.reveal = true }
            }
            Err(e) => self.message = e,
        }
    }

    fn discard(&mut self) {
        self.forms.dialog = Dialog::None;
        if self.at_computer() || self.still_saving() { return }
        let going: Vec<PathBuf> = self.files.selection().map(|e| e.path.clone()).collect();
        if going.is_empty() { return }
        let done = (self.to_bin)(&going);
        // Some of them can have gone even if others couldn't.
        let gone: Vec<PathBuf> = going.iter().filter(|p| !fsutil::is_taken(p)).cloned().collect();
        let order = self.forget(&gone).err();
        self.message = done.map_or_else(|e| format!("Couldn't move {e}"), |_| format!("Moved {} to the {}", count(going.len(), "item"), discard::NAME));
        if let Some(e) = order { self.message += &format!(". Your own order couldn't be saved: {e}") }
        self.load();
        // While reviewing, carry on with the next picture.
        self.keep_reviewing();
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
        let needed = [&self.home, &self.config].into_iter().chain(self.standard.iter().map(|s| &s.1));
        // What the system itself is made of is at the top of its disk, and on a Mac in the Library.
        let up = place.parent();
        let library = home.join("Library");
        let of_the_system = cfg!(unix) && up.is_some_and(|up| up.parent().is_none()) || cfg!(target_os = "macos") && (place == library || up == Some(&library));
        // Everything in a cloud's own folder would go from the cloud and from other computers too.
        const CLOUDS: [&str; 7] = ["Dropbox", "OneDrive", "Google Drive", "iCloudDrive", "Box", "Nextcloud", "ownCloud"];
        let named = |n: &str| CLOUDS.iter().any(|c| n.strip_prefix(c).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-', '('])));
        let is_cloud = up == Some(&home) && named(&fsutil::name_of(&place)) || cfg!(target_os = "macos") && ["CloudStorage", "Mobile Documents"].iter().any(|n| up == Some(&library.join(n)));
        !self.drives.is_root(p) && !self.drives.is_root(&place) && !of_the_system && !is_cloud && !needed.into_iter().any(|n| real(n).starts_with(&place))
    }

    fn discard_folder(&mut self) {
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
            self.tree.retain(|p, _| !p.starts_with(&going));
            let is_gone = |p: &Place| matches!(p, Place::Folder(f) if f.starts_with(&going));
            self.history.forget(is_gone);
            if is_gone(&self.history.place) {
                self.history.place = going.parent().map_or(Place::Computer, |up| Place::Folder(up.into()));
                self.enter();
            } else { self.load() }
        } else { self.load() }
        self.message = done.map_or_else(|e| format!("Couldn't move {e}"), |_| format!("Moved {name} to the {}", discard::NAME));
    }

    pub fn run_rename(&mut self, steps: Vec<rename::Step>, undoing: bool) {
        if self.still_saving() { return }
        if let Err(e) = rename::apply(&steps, &self.config) { self.load(); self.message = e; return }
        self.files.follow(&steps);
        if let Some(k) = &self.thumbs.kept { k.forget(&steps.iter().map(|s| s.from.clone()).collect::<Vec<_>>()) }
        let lost = arranged::follow(&steps).err();
        self.files.selected = steps.iter().map(|s| s.to.clone()).collect();
        self.message = format!("{} {}", if undoing { "Restored" } else { "Renamed" }, count(steps.len(), "file"));
        self.undo = if undoing { vec![] } else { rename::undo(&steps) };
        self.change_library(move |l| l.follow(&steps));
        self.forms.dialog = Dialog::None;
        self.load();
        if let Some(e) = lost { self.message += &format!(". Your own order couldn't be saved: {e}") }
    }

    fn toggle_favorite(&mut self, p: PathBuf) {
        let had = self.library.favorites.contains(&p);
        self.change_library(move |l| { l.favorites.retain(|f| *f != p); if !had { l.favorites.push(p.clone()) } });
    }

    /// Makes the collection if there is none by that name.
    fn add_to(&mut self, name: &str) {
        let files = self.files.selected_files();
        let name = name.to_owned();
        self.change_library(move |l| { l.add(&name, &files); });
    }

    fn take_out(&mut self) {
        let Place::Collection(n) = self.history.place.clone() else { return };
        let going = self.files.selected.clone();
        self.change_library(move |l| if let Some(c) = l.collections.get_mut(&n) { c.retain(|p| !going.contains(p)) });
        self.load();
    }

    fn delete_collection(&mut self, name: String) {
        let gone = Place::Collection(name.clone());
        self.change_library(move |l| { l.collections.remove(&name); });
        self.history.forget(|p| *p == gone);
        if self.history.place == gone { self.history.place = Place::Folder(self.home.clone()); self.enter() }
    }
}
