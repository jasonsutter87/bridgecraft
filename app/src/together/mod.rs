//! Review with friends: the window's side of a room. The photos stay with whoever started it.
mod screen;
mod worker;

use crate::act::Act;
use crate::app::{Bridge, Dialog};
use crate::lang::{t, tn};
use crate::tr;
use crate::theme::color;
use bridgecraft_core::{meta::Edit, pictures::can_show};
use bridgecraft_room::{keys, line::Relay, MOST_ITEMS, MOST_STARS};
use eframe::egui::{self, Key, Modifiers, TextureHandle, Ui};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use worker::{News, Order, Plan, Role};

pub struct Together { pub room: Option<Room>, pub name: String, pub code: String, pub relay: Relay,
    /// The window closes once the room is left.
    quitting: bool }

pub struct Shown {
    pub name: String,
    /// Only at the host's.
    path: Option<PathBuf>,
    pub mine: u8, pub theirs: u8,
    /// What the file itself has. Only at the host's.
    saved: u8,
    small: Option<Vec<u8>>, asked: bool, pub no_picture: bool,
}

pub struct Room {
    pub hosting: bool, pub code: String, pub friend: Option<String>,
    /// Kept when they leave, since their stars and words stay.
    last: String,
    pub items: Vec<Shown>,
    /// Whether I said it, and what.
    pub chat: Vec<(bool, String)>,
    /// The current photo, as a place in `items`, and whether it fills the window.
    pub at: usize, pub large: bool,
    /// Only what both gave at least this many stars.
    pub both: Option<u8>,
    pub typing: String, pub note: String,
    /// Why it ended.
    pub over: Option<String>,
    columns: usize, reveal: bool,
    textures: HashMap<(usize, bool), (Option<TextureHandle>, u64)>, clock: u64,
    orders: mpsc::Sender<Order>, news: mpsc::Receiver<News>,
}

impl Together {
    pub fn new() -> Together {
        // To try things out with a partyparrot on this computer.
        let relay = std::env::var("BRIDGECRAFT_RELAY_PORT").ok().and_then(|p| p.parse().ok()).map_or(Relay::Ours, Relay::Here);
        Together { room: None, name: String::new(), code: String::new(), relay, quitting: false }
    }
}

impl Room {
    fn open(ctx: &egui::Context, plan: Plan) -> Room {
        let items = match &plan.role {
            Role::Guest => vec![],
            Role::Host(p) => p.iter().map(|(p, stars)| Shown { name: crate::text::file_name(p), path: Some(p.clone()), mine: *stars, theirs: 0, saved: *stars, small: None, asked: false, no_picture: false }).collect(),
        };
        let (orders, inbox) = mpsc::channel();
        let (out, news) = mpsc::channel();
        let r = Room { hosting: matches!(plan.role, Role::Host(_)), code: plan.code.clone(), friend: None, last: String::new(), items, chat: vec![], at: 0, large: false, both: None, typing: String::new(), note: String::new(), over: None,
            columns: 1, reveal: false, textures: HashMap::new(), clock: 0, orders, news };
        worker::start(ctx.clone(), plan, inbox, out);
        r
    }

    pub fn visible(&self) -> Vec<usize> { (0..self.items.len()).filter(|&i| self.both.is_none_or(|n| self.items[i].mine >= n && self.items[i].theirs >= n)).collect() }
    /// The host's stars that aren't in the files yet.
    pub fn unsaved(&self) -> usize { if self.hosting { self.items.iter().filter(|i| i.mine != i.saved).count() } else { 0 } }
    pub fn friend_name(&self) -> &str { if self.last.is_empty() { t("Your friend") } else { &self.last } }

    pub fn give(&mut self, item: usize, stars: u8) {
        let Some(i) = self.items.get_mut(item) else { return };
        i.mine = stars.min(MOST_STARS);
        let _ = self.orders.send(Order::Stars(item, i.mine));
    }

    /// The newest lines. Someone could send them without end.
    pub fn said(&mut self, mine: bool, text: String) {
        const MOST: usize = 500;
        self.chat.push((mine, text));
        if self.chat.len() > MOST { self.chat.remove(0); }
    }

    pub fn say(&mut self) {
        let text = std::mem::take(&mut self.typing).trim().to_owned();
        if text.is_empty() || self.friend.is_none() || self.over.is_some() { return }
        self.said(true, text.clone());
        let _ = self.orders.send(Order::Say(text));
    }

    #[cfg(test)]
    pub fn has_picture(&self, i: usize, large: bool) -> bool { self.textures.get(&(i, large)).is_some_and(|t| t.0.is_some()) }

    fn step(&mut self, by: isize) {
        let all = self.visible();
        let Some(last) = all.len().checked_sub(1) else { return };
        let now = all.iter().position(|&i| i == self.at).unwrap_or(0);
        self.at = all[now.saturating_add_signed(by).min(last)];
        self.reveal = true;
    }

    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok(n) = self.news.try_recv() {
            match n {
                News::Friend(f) => {
                    self.note = match (&f, &self.friend) { (None, Some(_)) => tr!("{name} left. The room is still open", name = self.friend_name()), _ => String::new() };
                    // Someone else starts without stars, and the news of that comes too.
                    if let Some(n) = &f { self.last = n.clone() }
                    self.friend = f;
                }
                News::Items(all) => self.items = all.into_iter().map(|(name, theirs, mine)| Shown { name, path: None, mine, theirs, saved: mine, small: None, asked: false, no_picture: false }).collect(),
                News::Theirs(i, n) => if let Some(i) = self.items.get_mut(i) { i.theirs = n },
                News::Small(i, b) => if let Some(i) = self.items.get_mut(i) { i.small = Some(b) },
                News::Large(i, p) => self.keep(ctx, (i, true), p),
                News::NoPicture(i) => if let Some(i) = self.items.get_mut(i) { i.no_picture = true },
                News::Said(t) => self.said(false, t),
                News::Note(t) => self.note = t,
                News::Over(why) => self.over = Some(why),
            }
        }
    }
}

impl Bridge {
    pub fn in_room(&self) -> bool { self.together.room.is_some() }

    /// The selected photos if there are several, or all in view. Never hidden files, nor
    /// those that would have to be downloaded first.
    pub fn photos_to_share(&self) -> Vec<(PathBuf, u8)> {
        let fits = |e: &&bridgecraft_core::entry::Entry| can_show(e.kind) && !e.hidden && !e.online_only;
        let picked: Vec<_> = self.files.selection().filter(fits).collect();
        let all = if picked.len() > 1 { picked } else { self.files.shown.iter().map(|&i| &self.files.entries[i]).filter(fits).collect() };
        all.into_iter().take(MOST_ITEMS).map(|e| (e.path.clone(), self.files.tags_of(&e.path).rating.clamp(0, MOST_STARS as i8) as u8)).collect()
    }

    pub fn start_room(&mut self) {
        let photos = self.photos_to_share();
        if photos.is_empty() || self.in_room() { return }
        self.enter_room(Role::Host(photos), keys::new_code());
    }

    pub fn join_room(&mut self) {
        let Some(code) = keys::tidy(&self.together.code).filter(|_| !self.in_room()) else { return };
        self.enter_room(Role::Guest, code);
    }

    fn enter_room(&mut self, role: Role, code: String) {
        self.forms.dialog = Dialog::None;
        self.review = false;
        self.message.clear();
        // A picture for an assistant that is on its way must not become one of the room.
        self.remote.moved_on();
        let plan = Plan { role, code, name: self.together.name.trim().to_owned(), relay: self.together.relay };
        self.together.room = Some(Room::open(&self.ctx, plan));
    }

    /// Asks first if stars would be lost.
    pub fn leave_room(&mut self, sure: bool) {
        let unsaved = self.together.room.as_ref().map_or(0, Room::unsaved);
        self.together.quitting &= sure;
        self.forms.dialog = if unsaved > 0 && !sure { Dialog::LeaveRoom } else { Dialog::None };
        if self.forms.dialog == Dialog::None {
            self.together.room = None;
            self.remote.moved_on();
            if self.together.quitting { self.quit() }
        }
    }

    /// Closing the window would lose them.
    pub fn has_unsaved_stars(&self) -> bool { self.together.room.as_ref().is_some_and(|r| r.unsaved() > 0) }
    pub fn ask_about_stars(&mut self) {
        self.together.quitting = true;
        self.forms.dialog = Dialog::LeaveRoom;
    }

    /// Lets the friend know before the app is gone.
    pub fn say_goodbye(&mut self) {
        const SOON: std::time::Duration = std::time::Duration::from_millis(1200);
        let Some(Room { orders, news, .. }) = self.together.room.take() else { return };
        drop(orders);
        let start = std::time::Instant::now();
        while news.recv_timeout(SOON.saturating_sub(start.elapsed())).is_ok() {}
    }

    /// Puts the host's own stars in the files, the way any other stars get there.
    pub fn save_room_stars(&mut self) {
        let Some(r) = self.together.room.as_mut().filter(|r| r.hosting) else { return };
        let mut n = 0;
        for i in r.items.iter_mut().filter(|i| i.mine != i.saved) {
            let Some(p) = i.path.clone() else { continue };
            self.tagger.edit(p, Edit::Rating(i.mine as i8));
            i.saved = i.mine;
            n += 1;
        }
        self.message = tn("Saved your stars in {n} file", "Saved your stars in {n} files", n);
    }

    pub fn collect_room(&mut self) { if let Some(r) = &mut self.together.room { r.collect(&self.ctx) } }

    pub fn room_keys(&mut self, ctx: &egui::Context, acts: &mut Vec<Act>) {
        if self.forms.dialog != Dialog::None { if ctx.input(|i| i.key_pressed(Key::Escape)) { acts.push(Act::Ask(Dialog::None)) } return }
        let Some(r) = &mut self.together.room else { return };
        if egui::Popup::is_any_open(ctx) || ctx.memory(|m| m.focused().is_some()) { return }
        let row = if r.large { 1 } else { r.columns as isize };
        ctx.input_mut(|i| {
            let mut hit = |k| i.consume_key(Modifiers::NONE, k);
            for (k, by) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1), (Key::ArrowUp, -row), (Key::ArrowDown, row)] { if hit(k) { r.step(by) } }
            for (n, k) in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5].into_iter().enumerate() { if hit(k) { r.give(r.at, n as u8) } }
            if hit(Key::Space) || hit(Key::Enter) { r.large = !r.large; r.reveal = true }
            if hit(Key::Escape) { r.large = false; r.reveal = true }
        });
    }

    pub fn together_box(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        const WIDE: f32 = 260.0;
        let n = self.photos_to_share().len();
        ui.horizontal(|ui| {
            let l = ui.label(t("Your name"));
            ui.add(egui::TextEdit::singleline(&mut self.together.name).hint_text(t("What your friend sees")).char_limit(bridgecraft_room::MOST_PERSON).desired_width(WIDE)).labelled_by(l.id);
        });
        ui.separator();
        ui.strong(t("Share your photos"));
        ui.label(if n == 0 { t("There are no photos here to share.").into() } else { tn("Share {n} photo from this view, and pick the best together.", "Share {n} photos from this view, and pick the best together.", n) });
        ui.weak(t("Your friend gets small copies and the file names. The photos themselves, their folders and where they were taken stay here."));
        if ui.add_enabled(n > 0, egui::Button::new(t("Start a room"))).clicked() { acts.push(Act::StartRoom) }
        ui.add_space(6.0);
        ui.separator();
        ui.strong(t("Join a friend"));
        ui.horizontal(|ui| {
            let line = ui.add(egui::TextEdit::singleline(&mut self.together.code).hint_text(t("Room code")).char_limit(20).desired_width(WIDE));
            let ready = keys::tidy(&self.together.code).is_some();
            let enter = line.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if ui.add_enabled(ready, egui::Button::new(t("Join"))).clicked() || ready && enter { acts.push(Act::JoinRoom) }
        });
        ui.add_space(6.0);
        ui.weak(t("Pictures, names and chat are locked with the room code before they leave this computer. BridgeCraft's relay passes them on and can't open them, but it can see your internet address. Give the code only to your friend."));
    }

    pub fn leave_room_box(&self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let n = self.together.room.as_ref().map_or(0, Room::unsaved);
        ui.label(tn("Your stars for {n} photo aren't saved in the files yet.", "Your stars for {n} photos aren't saved in the files yet.", n));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(t("Save and leave")).clicked() { acts.push(Act::SaveRoomStars); acts.push(Act::LeaveRoom(true)) }
            if ui.button(egui::RichText::new(t("Leave without saving")).color(color::REJECTED)).clicked() { acts.push(Act::LeaveRoom(true)) }
            if ui.button(t("Cancel")).clicked() { acts.push(Act::Ask(Dialog::None)) }
        });
    }
}

/// "ABCD-EFGH-JKMN", to read aloud.
pub fn spaced(code: &str) -> String { code.as_bytes().chunks(4).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-") }
