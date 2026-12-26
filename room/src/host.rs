//! The side with the photos. It never writes to a file: saving stars is up to the app.
use crate::{clean, copies::Copies, keys::Keys, messages::{Part, ToGuest, ToHost}, wire::{self, Pen, MOST_PLAIN}, MOST_CHAT, MOST_ITEMS, MOST_NAME, MOST_PERSON, MOST_STARS};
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
    guest: Option<String>, pub guest_name: String, heard: u64,
    /// Those who left, so that an old message can't bring them back.
    left: Vec<String>,
    /// Counts the guests. Copies made for an earlier one are dropped.
    round: u32,
    say: VecDeque<ToGuest>, large: VecDeque<usize>, next_small: usize, ready: VecDeque<Sending>,
    sent: u32, got: u32, pub chat: Vec<(bool, String)>, refuse: bool,
}

impl Host {
    /// The photos, with the stars they have now.
    pub fn new(keys: Keys, name: &str, photos: &[(PathBuf, u8)]) -> Host {
        let items = photos.iter().take(MOST_ITEMS).map(|(p, stars)| Item {
            name: clean(&p.file_name().unwrap_or_default().to_string_lossy(), MOST_NAME), path: p.clone(), mine: (*stars).min(MOST_STARS), theirs: 0 }).collect::<Vec<_>>();
        Host { pen: Pen::new(&keys.room), keys, name: clean(name, MOST_PERSON), next_small: items.len(), items, copies: Copies::new(), guest: None, guest_name: String::new(), heard: 0,
            left: vec![], round: 0, say: VecDeque::new(), large: VecDeque::new(), ready: VecDeque::new(), sent: 0, got: 0, chat: vec![], refuse: false }
    }

    pub fn room(&self) -> &str { &self.keys.room }
    pub fn hello(&mut self) -> String { self.pen.hello() }
    pub fn items(&self) -> &[Item] { &self.items }
    pub fn has_guest(&self) -> bool { self.guest.is_some() }
    /// Whether copies are still being made, so that there may soon be more to send.
    pub fn is_busy(&self) -> bool { self.copies.waiting > 0 }

    pub fn take(&mut self, frame: &str) {
        if self.guest.is_some() && wire::gone(&self.keys.room, frame) == self.guest { return self.see_off() }
        let Some(m) = wire::open::<ToHost>(&self.keys.room, &self.keys.guest, frame) else { return };
        if self.left.contains(&m.from) { return }
        if self.guest.as_ref().is_some_and(|g| *g != m.from) { self.refuse |= matches!(m.message, ToHost::Join { .. }); return }
        if m.count <= self.heard || self.guest.is_none() && !matches!(m.message, ToHost::Join { .. }) { return }
        self.heard = m.count;
        match m.message {
            // Asked again while the answer was on its way.
            ToHost::Join { .. } if self.guest.is_some() => {}
            ToHost::Join { name } => self.welcome(m.from, clean(&name, MOST_PERSON)),
            ToHost::Got(n) => if n <= self.sent { self.got = self.got.max(n) },
            ToHost::Stars { item, stars } => if let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) { i.theirs = stars },
            ToHost::Large { item } => if item < self.items.len() && !self.large.contains(&item) { self.large.push_back(item) },
            ToHost::Chat(text) => self.chat.push((false, clean(&text, MOST_CHAT))),
            ToHost::Leave => self.see_off(),
        }
    }

    fn welcome(&mut self, who: String, name: String) {
        // Someone else doesn't begin with the last one's stars.
        if name != self.guest_name { for i in &mut self.items { i.theirs = 0 } }
        (self.guest, self.guest_name, self.next_small) = (Some(who), name, 0);
        self.say.push_back(ToGuest::Welcome { host: self.name.clone(), items: self.items.len() });
        for (n, some) in self.items.chunks(NAMES_AT_ONCE).enumerate() {
            self.say.push_back(ToGuest::Items { from: n * NAMES_AT_ONCE, items: some.iter().map(|i| (i.name.clone(), i.mine, i.theirs)).collect() });
        }
    }

    /// The room is free for the next one.
    fn see_off(&mut self) {
        self.left.extend(self.guest.take());
        self.round += 1;
        (self.heard, self.sent, self.got, self.next_small) = (0, 0, 0, self.items.len());
        self.say.clear(); self.large.clear(); self.ready.clear();
    }

    pub fn give_stars(&mut self, item: usize, stars: u8) {
        let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) else { return };
        i.mine = stars;
        if self.guest.is_some() { self.say.push_back(ToGuest::Stars { by_host: true, item, stars }) }
    }

    pub fn write(&mut self, text: &str) {
        let text = clean(text, MOST_CHAT);
        self.chat.push((true, text.clone()));
        if self.guest.is_some() { self.say.push_back(ToGuest::Chat { by_host: true, text }) }
    }

    pub fn end(&mut self) { if self.guest.is_some() { self.say.push_back(ToGuest::End) } }

    /// The photos that both gave at least this many stars.
    pub fn both(&self, stars: u8) -> Vec<usize> { (0..self.items.len()).filter(|&i| self.items[i].mine >= stars && self.items[i].theirs >= stars).collect() }

    /// The next thing to send, if there is one.
    pub fn next_frame(&mut self) -> Option<String> {
        if std::mem::take(&mut self.refuse) { return Some(self.pen.seal(&self.keys.host, &ToGuest::Full, &[])) }
        self.prepare();
        self.guest.as_ref()?;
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
                None => if !m.large { self.say.push_back(ToGuest::NoPicture { item: m.item }) },
            }
        }
        while self.copies.waiting + self.ready.len() < AHEAD {
            let (item, large) = match self.large.pop_front() {
                Some(i) => (i, true),
                None if self.next_small < self.items.len() => { self.next_small += 1; (self.next_small - 1, false) }
                None => return,
            };
            self.copies.ask(self.round, item, large, self.items[item].path.clone());
        }
    }
}
