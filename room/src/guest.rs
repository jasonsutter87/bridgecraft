//! The side that was invited. Nothing it is told is trusted: numbers are checked before use.
use crate::{clean, keys::Keys, messages::{ToGuest, ToHost}, wire::{self, Pen}, MOST_CHAT, MOST_ITEMS, MOST_NAME, MOST_PERSON, MOST_PICTURE, MOST_STARS};
use std::collections::VecDeque;

/// Say so after this many messages with pictures.
const TELL_AFTER: u32 = 3;

#[derive(Default)]
pub struct Picture { bytes: Vec<u8>, total: usize }
impl Picture {
    /// The JPEG, once all of it is here.
    pub fn whole(&self) -> Option<&[u8]> { (self.total > 0 && self.bytes.len() == self.total).then_some(&self.bytes[..]) }
    /// The same, once: it isn't kept here after that.
    pub fn collect(&mut self) -> Option<Vec<u8>> { self.whole()?; Some(std::mem::take(&mut self.bytes)) }
}

#[derive(Default)]
pub struct Seen { pub name: String, pub mine: u8, pub theirs: u8, pub no_picture: bool, pub small: Picture, pub large: Picture }

pub struct Guest {
    keys: Keys, pen: Pen, name: String, host: Option<String>, pub host_name: String, heard: u64,
    pub items: Vec<Seen>, say: VecDeque<ToHost>, got: u32, told: u32, pub chat: Vec<(bool, String)>, pub full: bool, pub over: bool,
}

impl Guest {
    pub fn new(keys: Keys, name: &str) -> Guest {
        Guest { pen: Pen::new(&keys.room), keys, name: name.into(), host: None, host_name: String::new(), heard: 0, items: vec![],
            say: VecDeque::new(), got: 0, told: 0, chat: vec![], full: false, over: false }
    }
    pub fn room(&self) -> &str { &self.keys.room }
    pub fn hello(&mut self) -> String { self.pen.hello() }
    pub fn joined(&self) -> bool { self.host.is_some() }
    /// Again every few seconds until `joined`: the host may come later.
    pub fn join(&mut self) { if !self.joined() { self.say.push_back(ToHost::Join { name: self.name.clone() }) } }

    pub fn take(&mut self, frame: &str) {
        if self.host.is_some() && wire::gone(&self.keys.room, frame) == self.host { self.over = true }
        let Some(m) = wire::open::<ToGuest>(&self.keys.room, &self.keys.host, frame) else { return };
        if m.count <= self.heard || self.host.as_ref().is_some_and(|h| *h != m.from) { return }
        self.heard = m.count;
        match m.message {
            ToGuest::Full => self.full = !self.joined(),
            ToGuest::End => self.over |= self.joined(),
            ToGuest::NoPicture { item } => if let Some(i) = self.items.get_mut(item) { i.no_picture = true },
            ToGuest::Welcome { host, items } => if !self.joined() && items <= MOST_ITEMS {
                self.host = Some(m.from);
                self.host_name = clean(&host, MOST_PERSON);
                self.items.resize_with(items, Seen::default);
            },
            ToGuest::Items { from, items } => for (seen, (name, theirs, mine)) in self.items.iter_mut().skip(from).zip(items) {
                seen.name = clean(&name, MOST_NAME);
                (seen.theirs, seen.mine) = (theirs.min(MOST_STARS), mine.min(MOST_STARS));
            },
            ToGuest::Pictures(parts) => {
                self.got += 1;
                let mut rest = &m.blob[..];
                for p in parts {
                    let Some((bytes, after)) = rest.split_at_checked(p.len) else { return };
                    rest = after;
                    let Some(seen) = self.items.get_mut(p.item) else { continue };
                    let pic = if p.large { &mut seen.large } else { &mut seen.small };
                    if p.at == 0 { *pic = Picture { bytes: vec![], total: p.total } }
                    if p.total <= MOST_PICTURE && p.total == pic.total && p.at == pic.bytes.len() && p.at + p.len <= p.total { pic.bytes.extend(bytes) }
                }
            }
            ToGuest::Stars { by_host: true, item, stars } => if let Some(i) = self.items.get_mut(item) { i.theirs = stars.min(MOST_STARS) },
            ToGuest::Stars { .. } => {}
            ToGuest::Chat { by_host, text } => self.chat.push((by_host, clean(&text, MOST_CHAT))),
        }
    }

    pub fn give_stars(&mut self, item: usize, stars: u8) {
        let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) else { return };
        i.mine = stars;
        self.say.push_back(ToHost::Stars { item, stars });
    }
    pub fn look_closer(&mut self, item: usize) { if item < self.items.len() { self.say.push_back(ToHost::Large { item }) } }
    pub fn write(&mut self, text: &str) {
        let text = clean(text, MOST_CHAT);
        self.chat.push((false, text.clone()));
        self.say.push_back(ToHost::Chat(text));
    }

    pub fn leave(&mut self) { if self.joined() { self.say.push_back(ToHost::Leave) } }

    pub fn next_frame(&mut self) -> Option<String> {
        if self.got >= self.told + TELL_AFTER {
            self.told = self.got;
            return Some(self.pen.seal(&self.keys.guest, &ToHost::Got(self.got), &[]));
        }
        self.say.pop_front().map(|m| self.pen.seal(&self.keys.guest, &m, &[]))
    }
}
