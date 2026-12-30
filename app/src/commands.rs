//! The one list of commands: what each is called, its keys, when it can be used
//! and what it does. Menus, buttons, keys and the shortcut window all use it.
use crate::act::Act;
use crate::app::{Bridge, Dialog, View};
use crate::closeup::Zoom;
use crate::lang::t;
use crate::tr;
use crate::text::{keys_text, trash_name};
use crate::theme::LABELS;
use bridgecraft_core::meta::Edit;
use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers, Ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Open, Review, Rename, Bin, NewFolder, Undo, SelectAll, SelectNone, Find, Up, Back, Forward, Refresh, TakeOut, Keys, Update, About,
    MapIn, MapOut, MapFit, Download, Duplicates, ZoomIn, ZoomOut, ZoomFull, PageBefore, PageAfter, TurnLeft, TurnRight, ClearKept, Earlier, Later, Droplet, Together, MoveFiles, Sharing, Colors, Sight, Similar, Catalog, Import,
}
use Command::*;

const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
/// `COMMAND` is Ctrl outside the Mac.
const fn cmd(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::COMMAND, k) }
/// Browsers use these with Ctrl or Command for their tabs, so there a digit alone will do.
const fn digit(k: Key) -> KeyboardShortcut { if crate::WEB { plain(k) } else { cmd(k) } }
/// 0 to 5 are ratings, 6 to 9 the first four labels.
pub const DIGITS: [KeyboardShortcut; 10] = [digit(Key::Num0), digit(Key::Num1), digit(Key::Num2), digit(Key::Num3), digit(Key::Num4),
    digit(Key::Num5), digit(Key::Num6), digit(Key::Num7), digit(Key::Num8), digit(Key::Num9)];

impl Command {
    /// In the order the shortcut window lists them.
    pub const ALL: [Command; 41] = [Open, Review, ZoomFull, ZoomIn, ZoomOut, PageBefore, PageAfter, TurnLeft, TurnRight, Earlier, Later, Download, Rename, MoveFiles, Bin, NewFolder, Undo, SelectAll, SelectNone, Find, Up, Back, Forward, Refresh, TakeOut, Duplicates, Sharing, Colors, Sight, Similar, Catalog, Import, Droplet, ClearKept, Together, MapIn, MapOut, MapFit, Keys, Update, About];
    /// Only for the map.
    pub const MAP: [Command; 3] = [MapIn, MapOut, MapFit];

    /// "…" means that it asks something first.
    pub fn name(self) -> String {
        match self {
            Open => t("Open"), Review => t("Review full size"), Rename => t("Rename…"), Bin => return tr!("Move to {trash}…", trash = trash_name()),
            NewFolder => t("New folder…"), Undo => t("Undo rename or move"), MoveFiles => t("Move or copy to folder…"), SelectAll => t("Select all"), SelectNone => t("Select none"), Find => t("Find in this view"),
            Up => t("Up one folder"), Back => t("Back"), Forward => t("Forward"), Refresh => t("Refresh"), TakeOut => t("Remove from collection"), Duplicates => t("Find duplicates…"), Sharing => t("Check before sharing…"), Colors => t("Shared color settings…"), Sight => t("Search by what's in photos…"), Similar => t("Find similar photos"), Catalog => t("Catalog…"), Import => t("Import from another app…"), Together => t("Review with a friend…"),
            Earlier => t("Move one place earlier"), Later => t("Move one place later"),
            Droplet => t("Add to or take out of \"Open in\""),
            ClearKept => t("Clear saved thumbnails"),
            TurnLeft => t("Rotate left"), TurnRight => t("Rotate right"),
            ZoomFull => t("Show the photo at 100%, or all of it"), ZoomIn => t("Zoom in on the photo"), ZoomOut => t("Zoom out of the photo"),
            PageBefore => t("Previous page of a PDF"), PageAfter => t("Next page of a PDF"),
            MapIn => t("Zoom in on the map"), MapOut => t("Zoom out of the map"), MapFit => t("Fit all photos on the map"), Keys => t("Keyboard shortcuts"), Download => t("Download…"), Update => t("Check for updates"), About => t("About BridgeCraft"),
        }.into()
    }

    pub fn shortcut(self) -> Option<KeyboardShortcut> {
        Some(match self {
            Open => plain(Key::Enter), Review => plain(Key::Space), Rename => plain(Key::F2),
            // A browser would open a private window, or load the page again.
            NewFolder | MoveFiles | Refresh | Earlier | Later if crate::WEB => return None,
            Earlier => KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft), Later => KeyboardShortcut::new(Modifiers::ALT, Key::ArrowRight),
            Bin => if cfg!(target_os = "macos") { cmd(Key::Backspace) } else { plain(Key::Delete) },
            NewFolder => KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N),
            MoveFiles => KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::M),
            Undo => cmd(Key::Z), SelectAll => cmd(Key::A), Find => cmd(Key::F),
            Up => cmd(Key::ArrowUp), Back => cmd(Key::OpenBracket), Forward => cmd(Key::CloseBracket), Refresh => cmd(Key::R),
            // Bridge uses these with Command, which here goes back and forward.
            TurnLeft => plain(Key::OpenBracket), TurnRight => plain(Key::CloseBracket),
            ZoomFull => plain(Key::Z), ZoomIn => digit(Key::Plus), ZoomOut => digit(Key::Minus),
            PageBefore => plain(Key::PageUp), PageAfter => plain(Key::PageDown),
            MapIn => plain(Key::Plus), MapOut => plain(Key::Minus), MapFit => plain(Key::Num0),
            SelectNone | TakeOut | Keys | Update | About | Download | Duplicates | Sharing | Colors | Sight | Similar | Catalog | Import | ClearKept | Droplet | Together => return None,
        })
    }

    pub fn enabled(self, b: &Bridge) -> bool {
        match self {
            Open => b.files.current().is_some(),
            Review => b.review || b.can_review(),
            Rename | Sharing => b.files.has_files() && !b.any_offline(),
            MoveFiles => b.files.has_files() && !b.any_offline() && !b.at_computer() && !b.moving.is_busy(),
            Download => b.fetching.is_none() && b.any_absent(),
            Bin => !b.files.selected.is_empty() && !b.any_offline() && !b.at_computer(),
            SelectNone => !b.files.selected.is_empty(),
            NewFolder => b.can_add_folder() && !b.open.inside,
            Duplicates => b.can_add_folder(),
            Up => b.in_folder(),
            Undo => !b.taking_back.undo.is_empty() && !b.moving.is_busy(),
            SelectAll => !b.files.shown.is_empty(),
            Back => b.history.can_go(false),
            Forward => b.history.can_go(true),
            TakeOut => !b.files.selected.is_empty() && matches!(b.history.place, bridgecraft_core::library::Place::Collection(_)),
            Earlier | Later => b.can_arrange() && b.files.has_files(),
            Droplet => b.files.current().is_some_and(|e| bridgecraft_core::handoff::droplet(&e.path).is_some()),
            Colors => b.colors.places.is_some(),
            ClearKept => b.thumbs.kept.is_some(),
            ZoomIn | ZoomOut | ZoomFull => b.can_zoom(),
            PageBefore => b.can_turn_page(false), PageAfter => b.can_turn_page(true),
            TurnLeft | TurnRight => b.files.selection().any(|e| bridgecraft_core::meta::turn::can_turn(&e.path)),
            MapIn | MapOut | MapFit => b.look.view == View::Map && !b.review && !b.at_computer() && !b.files.shown.is_empty(),
            Together => !b.in_room(),
            Sight | Catalog | Import => !crate::WEB,
            Similar => b.can_find_similar(),
            Find | Refresh | Keys | Update | About => true,
        }
    }

    pub fn act(self, b: &Bridge) -> Act {
        match self {
            Open => Act::Open, Review => Act::Review(!b.review), Rename => Act::Ask(Dialog::Rename), MoveFiles => Act::Ask(Dialog::MoveFiles), Bin => Act::Ask(Dialog::Bin),
            NewFolder => Act::Ask(Dialog::NewFolder), Undo => Act::UndoRename, SelectAll => Act::SelectAll, SelectNone => Act::SelectNone,
            Find => Act::Find, Up => Act::Up, Back => Act::Back, Forward => Act::Forward, Refresh => Act::Refresh,
            ClearKept => Act::ClearKept, Droplet => Act::Droplet, Earlier => Act::Shift(false), Later => Act::Shift(true),
            TurnLeft => Act::Turn(false), TurnRight => Act::Turn(true),
            ZoomFull => Act::Zoom(Zoom::Swap), ZoomIn => Act::Zoom(Zoom::In), ZoomOut => Act::Zoom(Zoom::Out),
            PageBefore => Act::TurnPage(false), PageAfter => Act::TurnPage(true),
            MapIn => Act::MapZoom(1.0), MapOut => Act::MapZoom(-1.0), MapFit => Act::MapFit,
            TakeOut => Act::TakeOut, Together => Act::Ask(Dialog::Together), Keys => Act::Ask(Dialog::Keys), Duplicates => Act::Ask(Dialog::Duplicates), Sharing => Act::Ask(Dialog::Sharing), Colors => Act::Ask(Dialog::Colors), Sight => Act::Ask(Dialog::Sight), Similar => Act::Similar, Catalog => Act::Ask(Dialog::Catalog), Import => Act::Ask(Dialog::Import), Download => Act::Ask(Dialog::Download), Update => Act::LookForUpdates, About => Act::Ask(Dialog::About),
        }
    }
}

pub fn digit_act(n: usize) -> Act {
    Act::Tag(if n <= 5 { Edit::Rating(n as i8) } else { Edit::Label(LABELS[n - 6].0.into()) })
}

/// A menu row that does `act`, with its keys beside it.
pub fn item(ui: &mut Ui, acts: &mut Vec<Act>, on: bool, name: &str, key: Option<KeyboardShortcut>, act: Act) {
    let mut b = Button::new(name);
    if let Some(k) = key { b = b.shortcut_text(keys_text(ui.ctx(), k)) }
    if ui.add_enabled(on, b).clicked() { acts.push(act); ui.close() }
}

impl Bridge {
    /// A menu row for a command.
    pub fn row(&self, ui: &mut Ui, acts: &mut Vec<Act>, c: Command) { self.row_named(ui, acts, c, &c.name()) }
    pub fn row_named(&self, ui: &mut Ui, acts: &mut Vec<Act>, c: Command, name: &str) {
        // Nothing in a page is online only.
        if crate::WEB && matches!(c, Download | Duplicates | Sharing | ClearKept | Droplet | Together) { return }
        // There are no Adobe apps on Linux.
        if c == Colors && self.colors.places.is_none() { return }
        item(ui, acts, c.enabled(self), name, c.shortcut(), c.act(self))
    }

    fn map_keys(&self, i: &mut egui::InputState, acts: &mut Vec<Act>) {
        // Plus is on the same key as equals, which saves pressing Shift.
        if i.consume_key(Modifiers::NONE, Key::Equals) && MapIn.enabled(self) { acts.push(MapIn.act(self)) }
        for c in Command::MAP { if c.shortcut().is_some_and(|s| i.consume_shortcut(&s)) && c.enabled(self) { acts.push(c.act(self)) } }
    }

    /// Turns the keys pressed into acts.
    pub fn keys(&self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.forms.dialog != Dialog::None {
            if ctx.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if egui::Popup::is_any_open(ctx) { return }
        let on_map = self.look.view == View::Map && !self.review;
        if ctx.memory(|m| m.focused().is_some()) {
            // A hotspot that has the keyboard still leaves the map its own keys.
            if on_map && self.map.focus.is_some() { ctx.input_mut(|i| self.map_keys(i, acts)) }
            return;
        }
        ctx.input_mut(|i| {
            self.digit_keys(i, on_map, acts);
            if on_map { self.map_keys(i, acts) }
            self.photo_keys(i, acts);
            for c in Command::ALL {
                // Without a large photo these belong to the window itself.
                if matches!(c, ZoomIn | ZoomOut | PageBefore | PageAfter) && !c.enabled(self) { continue }
                if c.shortcut().is_some_and(|s| i.consume_shortcut(&s)) && c.enabled(self) { acts.push(c.act(self)) }
            }
            if on_map { pan_keys(i, acts) }
            self.arrow_keys(i, acts);
            if i.consume_key(Modifiers::NONE, Key::Escape) { acts.push(Act::Review(false)) }
        });
    }

    /// Stars and labels.
    fn digit_keys(&self, i: &mut egui::InputState, on_map: bool, acts: &mut Vec<Act>) {
        for (n, s) in DIGITS.iter().enumerate() {
            // This one fits the map.
            if crate::WEB && on_map && n == 0 { continue }
            // With one photo large the numbers work on their own.
            if i.consume_shortcut(s) || (self.is_close_up() && i.consume_key(Modifiers::NONE, s.logical_key)) { acts.push(digit_act(n)) }
        }
    }

    /// Keys for one photo close up, besides those the menus show.
    fn photo_keys(&self, i: &mut egui::InputState, acts: &mut Vec<Act>) {
        // As on the map, plus needs no Shift. Taken here, these keys don't make the whole window larger.
        if self.can_zoom() && (i.consume_key(Modifiers::COMMAND, Key::Equals) || i.consume_key(Modifiers::NONE, Key::Equals) || i.consume_key(Modifiers::NONE, Key::Plus)) { acts.push(ZoomIn.act(self)) }
        if self.can_zoom() && i.consume_key(Modifiers::NONE, Key::Minus) { acts.push(ZoomOut.act(self)) }
        // One photo at a time has no folders to go back to, so there they rotate as in Bridge.
        for (c, k) in [(TurnLeft, Key::OpenBracket), (TurnRight, Key::CloseBracket)] {
            if self.review && i.consume_key(Modifiers::COMMAND, k) && c.enabled(self) { acts.push(c.act(self)) }
        }
    }

    /// From one file to another.
    fn arrow_keys(&self, i: &mut egui::InputState, acts: &mut Vec<Act>) {
        let row = if self.review { 1 } else { self.look.columns as isize };
        // The rows of the timeline differ, so it says how far up and down are.
        let (up, down) = if self.look.view == View::Timeline && !self.review && !self.files.selected.is_empty() { (self.timeline.steps(self.files.cursor, false), self.timeline.steps(self.files.cursor, true)) } else { (-row, row) };
        for (k, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, up), (Key::ArrowDown, down)] {
            if i.consume_key(Modifiers::NONE, k) { acts.push(Act::Step(by)) }
        }
    }
}

/// The arrows move the map.
fn pan_keys(i: &mut egui::InputState, acts: &mut Vec<Act>) {
    const STEP: f64 = 90.0;
    for (k, x, y) in [(Key::ArrowLeft, 1.0, 0.0), (Key::ArrowRight, -1.0, 0.0), (Key::ArrowUp, 0.0, 1.0), (Key::ArrowDown, 0.0, -1.0)] {
        if i.consume_key(Modifiers::NONE, k) { acts.push(Act::MapPan([x * STEP, y * STEP])) }
    }
}
