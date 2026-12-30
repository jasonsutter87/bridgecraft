//! Everything a click, a key or a menu can do.
use crate::app::{Bridge, Dialog, View};
use crate::map::Strip;
use crate::text::size_words;
use bridgecraft_core::entry::SortBy;
use bridgecraft_core::library::Place;
use bridgecraft_core::locations::Locations;
use bridgecraft_core::map::Flat;
use bridgecraft_core::meta::Edit;
use bridgecraft_core::rename;
use bridgecraft_core::pictures::can_show;
use eframe::egui::Modifiers;
use std::path::PathBuf;
use crate::lang::{self, Language};
use crate::tr;

pub enum Act {
    Go(Place), /** Dragged in from another app. */ Dropped(Vec<PathBuf>), Back, Forward, Up, Refresh,
    Click(usize, Modifiers), Pick(usize), PickAll(Vec<usize>, usize), Step(isize), SelectAll, SelectNone,
    Open, OpenAnyway, OpenIn(usize), Tag(Edit), Review(bool),
    Sort(SortBy, bool), /** Right, or else left. */ Turn(bool), ClearKept, Droplet, /** The selected files, in front of the one at this place. */ MoveTo(usize), /** One place later, or else earlier. */ Shift(bool), /** The photo in review. */ Zoom(crate::closeup::Zoom), /** Of a PDF, to the next page or the one before. */ TurnPage(bool), /** The current video. */ PlayOrPause, /** On the timeline. */ OldestFirst(bool), Favorite(PathBuf),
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
    /// Reads the catalog of another app, and takes over what it has.
    LookAtCatalog, ImportTags,
    /// The open folder is where color settings are shared, or no folder is.
    ColorFolder(bool), /** This page of the Mac's settings, where a folder can be allowed. */ AllowFolder(&'static str), BringColors, PutColorsBack,
    /// Adds an app to "Open in", or takes it out.
    SwitchApp(PathBuf),
    Ask(Dialog), Download, StopDownload, Find, View(View), Hidden(bool), /** Files of the folders inside too. */ Inside(bool), StopReading, Assistants(bool), /** Hide in the tray of Windows instead of closing. */ StayInTray(bool), StartAtLogin(bool), /** `None` for the computer's own. */ Language(Option<&'static Language>), Quit, Locations(Locations), Streets(bool), /** Searching by what's in photos: on, which fetches the model, or off, which deletes it. */ Sight(bool), PauseSight, Similar, Catalog(crate::catalog::Do),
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
            Act::Refresh => self.refresh(),
            Act::Pick(i) => self.files.pick(i),
            Act::PickAll(all, current) => self.files.pick_all(&all, current),
            Act::PickPlace(photos, at, more) => self.pick_place(&photos, at, more),
            Act::MapZoom(by) => self.map.zoom(by),
            Act::MapPan(by) => self.map.pan(by),
            Act::MapFit => self.map.fit_all(),
            Act::MapTo(at) => self.map.zoom_to(at),
            Act::MapStrip(which) => self.map.show_strip(&self.files, which),
            Act::Click(i, m) if m.shift => self.files.extend_to(i),
            Act::Click(i, m) if m.command => self.files.toggle(i),
            Act::Click(i, _) => self.files.pick(i),
            Act::Step(by) => self.step(by),
            Act::SelectAll => self.files.select_all(),
            Act::SelectNone => self.files.selected.clear(),
            Act::Ask(Dialog::Download) => self.ask_download(),
            Act::Download => self.download(),
            Act::StopDownload => self.stop_download(),
            Act::Ask(Dialog::AddApp) => self.ask_app(),
            Act::SwitchApp(p) => self.switch_app_at(p),
            Act::Ask(Dialog::Sharing) => self.ask_sharing(),
            Act::Ask(Dialog::Colors) => self.ask_colors(),
            Act::ColorFolder(on) => self.use_color_folder(on),
            Act::AllowFolder(page) => if let Err(e) = bridgecraft_core::access::show(page) { self.message = e.to_string() },
            Act::BringColors => self.bring_colors(),
            Act::PutColorsBack => self.put_colors_back(),
            Act::SaveClean => self.save_clean(),
            Act::Ask(Dialog::Import) => self.ask_import(),
            Act::LookAtCatalog => self.look_at_catalog(),
            Act::ImportTags => self.import_tags(),
            Act::Ask(Dialog::Duplicates) => self.ask_duplicates(),
            Act::FindDuplicates => self.find_duplicates(),
            Act::ClearDuplicates => self.clear_duplicates(),
            Act::Ask(Dialog::MoveFiles) => self.ask_where(),
            Act::Ask(Dialog::Catalog) => self.ask_catalog(),
            Act::Ask(d) => self.open_dialog(d),
            Act::Find => self.forms.find = true,
            Act::OldestFirst(on) => self.set_oldest_first(on),
            Act::View(v) => { self.show_view(v); self.start_filmstrip() }
            Act::Hidden(on) => self.show_hidden(on),
            Act::Inside(on) => self.show_inside(on),
            Act::StopReading => self.open.stop_walk(),
            Act::Assistants(on) => self.let_assistants(on),
            Act::StayInTray(on) => self.stay_in_tray(on),
            Act::StartAtLogin(on) => self.start_at_login(on),
            Act::Quit => self.quit(),
            Act::Language(l) => self.speak(l),
            Act::StartRoom => self.start_room(),
            Act::JoinRoom => self.join_room(),
            Act::LeaveRoom(sure) => self.leave_room(sure),
            Act::SaveRoomStars => self.save_room_stars(),
            Act::LookForUpdates => self.look_for_updates(),
            Act::UpdateNow => self.update_now(),
            Act::AutoUpdates(on) => self.update_by_itself(on),
            Act::Locations(l) => self.share_locations(l),
            Act::Streets(on) => self.turn_streets(on),
            Act::Sight(on) => self.turn_sight(on),
            Act::PauseSight => self.pause_sight(),
            Act::Similar => self.find_similar(),
            Act::Catalog(what) => self.change_catalog(what),
            Act::NewFolder(name) => self.new_folder(&name),
            Act::Bin => self.discard(),
            Act::AskBinFolder(p) => self.ask_bin_folder(p),
            Act::BinFolder => self.discard_folder(),
            Act::MoveFiles(to, copy) => self.move_files(to, copy),
            Act::MoveOn(skip) => self.move_on(skip),
            Act::StopMoving => self.moving.stop(),
            Act::Open => self.open(),
            Act::OpenAnyway => self.open_anyway(),
            Act::OpenIn(i) => self.open_in(i),
            Act::Tag(edit) => self.tag(edit),
            Act::Turn(right) => self.turn(right),
            Act::Droplet => self.droplet(),
            Act::MoveTo(to) => self.move_in_order(to),
            Act::Shift(later) => self.shift_in_order(later),
            Act::ClearKept => self.clear_kept(),
            Act::TurnPage(later) => self.turn_page(later),
            Act::PlayOrPause => self.play_or_pause(),
            Act::Zoom(z) => self.closeup.asked = Some(z),
            Act::Review(on) => self.set_review(on),
            Act::Sort(by, down) => self.files.sort_by(by, down),
            Act::Favorite(p) => self.toggle_favorite(p),
            Act::NewCollection(n) => self.new_collection(&n),
            Act::AddTo(n) => self.add_to(&n),
            Act::TakeOut => self.take_out(),
            Act::DeleteCollection(n) => self.delete_collection(n),
            Act::Rename => self.rename_selected(),
            Act::PutBack => self.put_names_back(),
            Act::KeepNames => self.keep_names(),
            Act::UndoRename => self.undo_last(),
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

    /// Lists the place again on request. Unchanged pictures stay on screen; what failed is
    /// tried again.
    fn refresh(&mut self) {
        self.thumbs.retry_failed();
        bridgecraft_core::pictures::try_all_again();
        self.catalog.look_now();
        if self.at_catalog() { self.catalog.check_all() }
        self.load()
    }

    /// From the keyboard, so the view follows.
    fn step(&mut self, by: isize) {
        self.files.step(by);
        self.look.reveal = true
    }

    /// Where the selected files should go. The box starts empty.
    fn ask_where(&mut self) {
        self.forms.move_to.clear();
        #[cfg(not(target_arch = "wasm32"))]
        self.moving.forget_picker();
        self.forms.dialog = Dialog::MoveFiles
    }

    /// Opens a dialog that needs nothing done first, or closes the open one.
    fn open_dialog(&mut self, d: Dialog) {
        self.leave_duplicates();
        self.leave_sharing();
        self.leave_import();
        self.forms.dialog = d;
        if d == Dialog::NewFolder { self.forms.new_folder.clear() }
    }

    fn set_review(&mut self, on: bool) {
        self.review = on && self.can_review();
        self.look.reveal = true
    }

    fn speak(&mut self, l: Option<&'static Language>) {
        if let Err(e) = lang::choose(&self.config, l) { self.message = tr!("Couldn't save that: {why}", why = e); return }
        if !crate::fonts::use_for(&self.ctx, lang::now().code) {
            // Otherwise all of it would be empty boxes, the way back too.
            let name = lang::now().english;
            lang::set(&lang::ALL[0]);
            self.message = tr!("This computer has no font for {name}", name);
        }
        // Its menu has words too.
        self.tray.show_icon(&self.ctx);
        // The names of the drives were listed in the language before.
        if self.at_computer() { self.show_drives() }
    }

    fn let_assistants(&mut self, on: bool) {
        if let Err(e) = self.remote.turn(on) { self.message = tr!("Assistants can't use this window: {why}", why = e) }
    }

    fn share_locations(&mut self, l: Locations) {
        if let Err(e) = self.remote.share_locations(l) { self.message = tr!("Couldn't change what assistants see: {why}", why = e) }
    }

    /// The answer to the question about the street map, which closes it.
    fn turn_streets(&mut self, on: bool) {
        self.forms.dialog = Dialog::None;
        if let Err(e) = self.streets.turn(&self.ctx, on) { self.message = e }
    }

    fn clear_kept(&mut self) {
        let Some(k) = &self.thumbs.kept else { return };
        self.message = tr!("{size} of saved thumbnails cleared. Photos you look at are saved again", size = size_words(k.clear()))
    }

    pub fn can_review(&self) -> bool { self.files.current().is_some_and(|e| can_show(e.kind) || crate::pages::has_pages(e) || crate::playing::can_play(e)) }
    pub fn in_folder(&self) -> bool { matches!(self.history.place, Place::Folder(_)) }
    /// Not in one that doesn't answer.
    pub fn can_add_folder(&self) -> bool { self.in_folder() && self.open.opening.is_none() && self.open.trouble.is_none() && !self.open.from_catalog }

    fn up(&mut self) {
        let Place::Folder(p) = &self.history.place else { return };
        // Above a drive is the computer, wherever the system keeps the drive.
        let up = p.parent().filter(|_| !self.sidebar.drives.is_root(p)).map_or(Place::Computer, |up| Place::Folder(up.into()));
        self.act(Act::Go(up))
    }

    fn new_folder(&mut self, name: &str) {
        let (Place::Folder(p), true) = (&self.history.place, self.can_add_folder()) else { return };
        match rename::new_folder(p, name.trim()) {
            Ok(made) => {
                self.forms.dialog = Dialog::None;
                self.message.clear();
                self.load();
                self.pick_file(&made);
            }
            Err(e) => self.message = e,
        }
    }
}
