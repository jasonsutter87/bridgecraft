//! The one list of commands: what each is called, its keys, when it can be used
//! and what it does. Menus, buttons, keys and the shortcut window all use it.
use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::text::keys_text;
use crate::theme::LABELS;
use bridgecraft_core::{discard, meta::Edit};
use eframe::egui::{self, Button, Key, KeyboardShortcut, Modifiers, Ui};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Open, Review, Rename, Bin, NewFolder, Undo, SelectAll, SelectNone, Find, Up, Back, Forward, Refresh, TakeOut, Keys, About,
}
use Command::*;

const fn plain(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
/// `COMMAND` is Ctrl outside the Mac.
const fn cmd(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::COMMAND, k) }
/// 0 to 5 are ratings, 6 to 9 the first four labels.
pub const DIGITS: [KeyboardShortcut; 10] = [cmd(Key::Num0), cmd(Key::Num1), cmd(Key::Num2), cmd(Key::Num3), cmd(Key::Num4),
    cmd(Key::Num5), cmd(Key::Num6), cmd(Key::Num7), cmd(Key::Num8), cmd(Key::Num9)];

impl Command {
    /// In the order the shortcut window lists them.
    pub const ALL: [Command; 16] = [Open, Review, Rename, Bin, NewFolder, Undo, SelectAll, SelectNone, Find, Up, Back, Forward, Refresh, TakeOut, Keys, About];

    /// "…" means that it asks something first.
    pub fn name(self) -> String {
        match self {
            Open => "Open", Review => "Review full size", Rename => "Rename…", Bin => return format!("Move to {}…", discard::NAME),
            NewFolder => "New folder…", Undo => "Undo rename", SelectAll => "Select all", SelectNone => "Select none", Find => "Find in this view",
            Up => "Up one folder", Back => "Back", Forward => "Forward", Refresh => "Refresh", TakeOut => "Remove from collection", Keys => "Keyboard shortcuts", About => "About BridgeCraft",
        }.into()
    }

    pub fn shortcut(self) -> Option<KeyboardShortcut> {
        Some(match self {
            Open => plain(Key::Enter), Review => plain(Key::Space), Rename => plain(Key::F2),
            Bin => if cfg!(target_os = "macos") { cmd(Key::Backspace) } else { plain(Key::Delete) },
            NewFolder => KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N),
            Undo => cmd(Key::Z), SelectAll => cmd(Key::A), Find => cmd(Key::F),
            Up => cmd(Key::ArrowUp), Back => cmd(Key::OpenBracket), Forward => cmd(Key::CloseBracket), Refresh => cmd(Key::R),
            SelectNone | TakeOut | Keys | About => return None,
        })
    }

    pub fn enabled(self, b: &Bridge) -> bool {
        match self {
            Open => b.files.current().is_some(),
            Review => b.review || b.can_review(),
            Rename => b.files.has_files(),
            Bin | SelectNone => !b.files.selected.is_empty(),
            NewFolder | Up => b.can_add_folder(),
            Undo => !b.undo.is_empty(),
            SelectAll => !b.files.shown.is_empty(),
            Back => b.history.can_go(false),
            Forward => b.history.can_go(true),
            TakeOut => !b.files.selected.is_empty() && !b.can_add_folder(),
            Find | Refresh | Keys | About => true,
        }
    }

    pub fn act(self, b: &Bridge) -> Act {
        match self {
            Open => Act::Open, Review => Act::Review(!b.review), Rename => Act::Ask(Dialog::Rename), Bin => Act::Ask(Dialog::Bin),
            NewFolder => Act::Ask(Dialog::NewFolder), Undo => Act::UndoRename, SelectAll => Act::SelectAll, SelectNone => Act::SelectNone,
            Find => Act::Find, Up => Act::Up, Back => Act::Back, Forward => Act::Forward, Refresh => Act::Refresh,
            TakeOut => Act::TakeOut, Keys => Act::Ask(Dialog::Keys), About => Act::Ask(Dialog::About),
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
    pub fn row_named(&self, ui: &mut Ui, acts: &mut Vec<Act>, c: Command, name: &str) { item(ui, acts, c.enabled(self), name, c.shortcut(), c.act(self)) }

    /// Turns the keys pressed into acts.
    pub fn keys(&self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.forms.dialog != Dialog::None {
            if ctx.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Ask(Dialog::None)) }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(ctx) { return }
        let row = if self.review { 1 } else { self.look.columns as isize };
        ctx.input_mut(|i| {
            for (n, s) in DIGITS.iter().enumerate() {
                // In review the numbers work on their own.
                if i.consume_shortcut(s) || (self.review && i.consume_key(Modifiers::NONE, s.logical_key)) { acts.push(digit_act(n)) }
            }
            for c in Command::ALL {
                if c.shortcut().is_some_and(|s| i.consume_shortcut(&s)) && c.enabled(self) { acts.push(c.act(self)) }
            }
            for (k, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -row), (Key::ArrowDown, row)] {
                if i.consume_key(Modifiers::NONE, k) { acts.push(Act::Step(by)) }
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) { acts.push(Act::Review(false)) }
        });
    }
}
