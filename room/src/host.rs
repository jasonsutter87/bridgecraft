//! The side with the photos. It never writes to a file: saving stars is up to the app.
use crate::{clean, copies::Copies, guest::named, keys::Keys, messages::{Part, ToGuest, ToHost}, wire::{self, Pen, MOST_PLAIN}, MOST_CHAT, MOST_ITEMS, MOST_PERSON, MOST_STARS};
use std::{collections::VecDeque, path::PathBuf};

/// Messages with pictures on their way at once. The relay hangs up on a guest who falls 1 MB behind.
const WINDOW: u32 = 8;
/// Room for the message itself, beside the pictures' bytes.
const HEAD: usize = 2_000;
const MOST_PARTS: usize = 16;
const NAMES_AT_ONCE: usize = 60;
/// Copies being made or ready to go, so that memory stays small.
const AHEAD: usize = 24;

pub struct Item { path: PathBuf, pub name: String, pub mine: u8, pub theirs: u8 }
struct Sending { item: usize, large: bool, at: usize, bytes: Vec<u8> }

pub struct Host {
    keys: Keys, pen: Pen, name: String, items: Vec<Item>, copies: Copies,
    /// Who the guest is, and where the relay knows them now.
    guest: Option<String>, guest_at: String, pub guest_name: String, heard: u64,
    /// The guest's last way in, and whether it still works. If not, nothing is sent: all that
    /// matters goes out again when they are back.
    tries: u64, open: bool, call: bool,
    /// The small pictures the guest has already.
    have: Vec<u8>,
    /// Those who left, so that an old message can't bring them back.
    left: Vec<String>,
    /// Counts the guests. Copies made for an earlier one are dropped.
    round: u32,
    say: VecDeque<ToGuest>, large: VecDeque<usize>, next_small: usize, ready: VecDeque<Sending>,
    sent: u32, got: u32, 
    /// Whether we said it, and what. Ours are also kept to be sent again.
    pub chat: Vec<(bool, String)>, said: Vec<String>, heard_chat: usize,
    /// Someone who asked to come in, and can't.
    refuse: Option<u64>,
}

impl Host {
    /// The photos, with the stars they have now.
    pub fn new(keys: Keys, name: &str, photos: &[(PathBuf, u8)]) -> Host {
        let items = photos.iter().take(MOST_ITEMS).map(|(p, stars)| Item {
            name: named(&p.file_name().unwrap_or_default().to_string_lossy()), path: p.clone(), mine: (*stars).min(MOST_STARS), theirs: 0 }).collect::<Vec<_>>();
        Host { pen: Pen::new(&keys.room), keys, name: clean(name, MOST_PERSON), next_small: items.len(), items, copies: Copies::new(), guest: None, guest_at: String::new(), guest_name: String::new(), heard: 0, tries: 0, open: false, call: false, have: vec![],
            left: vec![], round: 0, say: VecDeque::new(), large: VecDeque::new(), ready: VecDeque::new(), sent: 0, got: 0, chat: vec![], said: vec![], heard_chat: 0, refuse: None }
    }

    pub fn room(&self) -> &str { &self.keys.room }
    /// For each connection, also when an earlier one broke.
    pub fn hello(&mut self) -> String { self.open = false; self.ask(); self.pen.hello() }
    /// Every few seconds: a guest who can hear us should join again.
    pub fn ask(&mut self) { self.call = self.is_away() }
    /// Whether there is a guest whose connection broke, or ours did.
    pub fn is_away(&self) -> bool { self.guest.is_some() && !self.open }
    pub fn items(&self) -> &[Item] { &self.items }
    pub fn has_guest(&self) -> bool { self.guest.is_some() }
    /// Whether copies are still being made, so that there may soon be more to send.
    pub fn is_busy(&self) -> bool { self.copies.waiting > 0 }

    pub fn take(&mut self, frame: &str) {
        if self.guest.is_some() && wire::gone(&self.keys.room, frame).is_some_and(|g| g == self.guest_at) { self.open = false; return }
        let Some(m) = wire::open::<ToHost>(&self.keys.room, &self.keys.guest, frame) else { return };
        let joins = if let ToHost::Join { tries, .. } = &m.message { Some(*tries) } else { None };
        if self.left.contains(&m.who) { self.refuse = joins.or(self.refuse); return }
        if self.guest.as_ref().is_some_and(|g| *g != m.who) {
            if joins.is_none() { return }
            if self.open { self.refuse = joins; return }
            // The one before isn't here any more.
            self.see_off();
        }
        if m.count <= self.heard || self.guest.is_none() && joins.is_none() { return }
        // Something of theirs was lost on the way. When they join again they send what we don't have.
        if self.open && joins.is_none() && m.count != self.heard + 1 { (self.open, self.call) = (false, true) }
        self.heard = m.count;
        self.guest_at = m.from;
        match m.message {
            // Asked again while the answer was on its way.
            ToHost::Join { tries, .. } if self.guest.is_some() && tries <= self.tries => {}
            ToHost::Join { name, tries, have, chat } => {
                (self.guest, self.tries, self.have) = (Some(m.who), tries, have);
                self.welcome(clean(&name, MOST_PERSON), chat);
            }
            ToHost::Got(n) => if n <= self.sent { self.got = self.got.max(n) },
            ToHost::Stars { item, stars } => if let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) { i.theirs = stars },
            ToHost::Large { item } => if item < self.items.len() && !self.large.contains(&item) { self.large.push_back(item) },
            ToHost::Chat { n, text } => if n == self.heard_chat { self.heard_chat += 1; self.chat.push((false, clean(&text, MOST_CHAT))) },
            ToHost::Leave => self.see_off(),
        }
    }

    fn welcome(&mut self, name: String, heard: usize) {
        // Someone else doesn't begin with the last one's stars.
        if name != self.guest_name { for i in &mut self.items { i.theirs = 0 } }
        self.guest_name = name;
        self.forget_sent();
        (self.open, self.next_small) = (true, 0);
        self.say.push_back(ToGuest::Welcome { host: self.name.clone(), items: self.items.len(), tries: self.tries, chat: self.heard_chat });
        for (n, some) in self.items.chunks(NAMES_AT_ONCE).enumerate() {
            self.say.push_back(ToGuest::Items { from: n * NAMES_AT_ONCE, items: some.iter().map(|i| (i.name.clone(), i.mine, i.theirs)).collect() });
        }
        for (n, text) in self.said.iter().enumerate().skip(heard) { self.say.push_back(ToGuest::Chat { n, text: text.clone() }) }
    }

    fn forget_sent(&mut self) {
        self.round += 1;
        (self.sent, self.got, self.next_small) = (0, 0, self.items.len());
        self.say.clear(); self.large.clear(); self.ready.clear();
    }

    /// The room is free for the next one.
    fn see_off(&mut self) {
        self.left.extend(self.guest.take());
        self.forget_sent();
        (self.open, self.call, self.heard, self.tries, self.heard_chat) = (false, false, 0, 0, 0);
        self.said.clear();
    }

    pub fn give_stars(&mut self, item: usize, stars: u8) {
        let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) else { return };
        i.mine = stars;
        if self.open { self.say.push_back(ToGuest::Stars { item, stars }) }
    }

    pub fn write(&mut self, text: &str) {
        let text = clean(text, MOST_CHAT);
        self.chat.push((true, text.clone()));
        if self.guest.is_none() { return }
        self.said.push(text.clone());
        if self.open { self.say.push_back(ToGuest::Chat { n: self.said.len() - 1, text }) }
    }

    pub fn end(&mut self) { if self.open { self.say.push_back(ToGuest::End) } }

    /// The photos that both gave at least this many stars.
    pub fn both(&self, stars: u8) -> Vec<usize> { (0..self.items.len()).filter(|&i| self.items[i].mine >= stars && self.items[i].theirs >= stars).collect() }

    /// The next thing to send, if there is one.
    pub fn next_frame(&mut self) -> Option<String> {
        if let Some(tries) = self.refuse.take() { return Some(self.pen.seal(&self.keys.host, &ToGuest::Full { tries }, &[])) }
        self.prepare();
        if std::mem::take(&mut self.call) && self.is_away() { return Some(self.pen.seal(&self.keys.host, &ToGuest::Back, &[])) }
        if !self.open { return None }
        if let Some(m) = self.say.pop_front() { return Some(self.pen.seal(&self.keys.host, &m, &[])) }
        if self.sent - self.got >= WINDOW { return None }
        let (mut parts, mut blob) = (vec![], vec![]);
        while parts.len() < MOST_PARTS {
            let free = MOST_PLAIN - HEAD - blob.len();
            if free == 0 { break }
            let Some(s) = self.ready.front_mut() else { break };
            let len = free.min(s.bytes.len() - s.at);
            blob.extend(&s.bytes[s.at..s.at + len]);
            parts.push(Part { item: s.item, large: s.large, at: s.at, len, total: s.bytes.len() });
            s.at += len;
            if s.at == s.bytes.len() { self.ready.pop_front(); }
        }
        if parts.is_empty() { return None }
        self.sent += 1;
        Some(self.pen.seal(&self.keys.host, &ToGuest::Pictures(parts), &blob))
    }

    fn prepare(&mut self) {
        while let Some(m) = self.copies.take() {
            if m.round != self.round { continue }
            match m.bytes {
                // What was asked for goes before the small ones, but never into the middle of one.
                Some(bytes) => {
                    let s = Sending { item: m.item, large: m.large, at: 0, bytes };
                    let begun = self.ready.front().is_some_and(|f| f.at > 0 || f.large);
                    if m.large { self.ready.insert(usize::from(begun), s) } else { self.ready.push_back(s) }
                }
                None => self.say.push_back(ToGuest::NoPicture { item: m.item, large: m.large }),
            }
        }
        while self.copies.waiting + self.ready.len() < AHEAD {
            let (item, large) = match self.large.pop_front() {
                Some(i) => (i, true),
                None if self.next_small < self.items.len() => {
                    let n = self.next_small;
                    self.next_small += 1;
                    if self.have.get(n / 8).is_some_and(|b| b >> (n % 8) & 1 == 1) { continue }
                    (n, false)
                }
                None => return,
            };
            self.copies.ask(self.round, item, large, self.items[item].path.clone());
        }
    }
}
