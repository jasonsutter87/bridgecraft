//! The side with the photos.
use crate::{clean, keys::Keys, messages::{Part, ToGuest, ToHost}, wire::{self, Pen, MOST_PLAIN}, MOST_CHAT, MOST_ITEMS, MOST_NAME, MOST_PICTURE, MOST_STARS};
use bridgecraft_core::{meta::{self, Edit}, pictures::{self, Ours}};
use std::{collections::VecDeque, path::{Path, PathBuf}};

const SMALL: (u32, usize) = (320, 40_000);
const LARGE: (u32, usize) = (1600, MOST_PICTURE);
/// Messages with pictures on their way at once. The relay hangs up on a guest who falls 1 MB behind.
const WINDOW: u32 = 8;
/// Room for the message itself, beside the pictures' bytes.
const HEAD: usize = 2_000;
const MOST_PARTS: usize = 16;
const NAMES_AT_ONCE: usize = 60;

pub struct Item { path: PathBuf, pub name: String, pub mine: u8, pub theirs: u8 }

struct Sending { item: usize, large: bool, at: usize, bytes: Vec<u8> }

pub struct Host {
    keys: Keys, pen: Pen, name: String, items: Vec<Item>,
    guest: Option<String>, pub guest_name: String, heard: u64,
    say: VecDeque<ToGuest>, large: VecDeque<usize>, next_small: usize, sending: Option<Sending>,
    sent: u32, got: u32, pub chat: Vec<(bool, String)>, refuse: bool,
}

impl Host {
    pub fn new(keys: Keys, name: &str, photos: &[PathBuf]) -> Host {
        let items = photos.iter().take(MOST_ITEMS).map(|p| Item {
            name: clean(&p.file_name().unwrap_or_default().to_string_lossy(), MOST_NAME), path: p.clone(), mine: 0, theirs: 0 }).collect::<Vec<_>>();
        let pen = Pen::new(&keys.room);
        Host { pen, keys, name: clean(name, 24), next_small: items.len(), items, guest: None, guest_name: String::new(), heard: 0,
            say: VecDeque::new(), large: VecDeque::new(), sending: None, sent: 0, got: 0, chat: vec![], refuse: false }
    }

    pub fn room(&self) -> &str { &self.keys.room }
    pub fn hello(&mut self) -> String { self.pen.hello() }
    pub fn items(&self) -> &[Item] { &self.items }

    pub fn take(&mut self, frame: &str) {
        let Some(m) = wire::open::<ToHost>(&self.keys.room, &self.keys.guest, frame) else { return };
        if m.count <= self.heard { return }
        if self.guest.as_ref().is_some_and(|g| *g != m.from) { self.refuse = matches!(m.message, ToHost::Join { .. }); return }
        if self.guest.is_none() && !matches!(m.message, ToHost::Join { .. }) { return }
        self.heard = m.count;
        match m.message {
            ToHost::Join { name } => {
                // Asked again while the answer was on its way.
                if self.guest.is_some() { return }
                self.guest = Some(m.from);
                self.guest_name = clean(&name, 24);
                self.next_small = 0;
                self.say.push_back(ToGuest::Welcome { host: self.name.clone(), items: self.items.len() });
                for (i, some) in self.items.chunks(NAMES_AT_ONCE).enumerate() {
                    self.say.push_back(ToGuest::Items { from: i * NAMES_AT_ONCE, items: some.iter().map(|i| (i.name.clone(), i.mine, i.theirs)).collect() });
                }
            }
            ToHost::Got(n) => if n <= self.sent { self.got = self.got.max(n) },
            ToHost::Stars { item, stars } => if let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) { i.theirs = stars },
            ToHost::Large { item } => if item < self.items.len() && !self.large.contains(&item) { self.large.push_back(item) },
            ToHost::Chat(text) => self.chat.push((false, clean(&text, MOST_CHAT))),
        }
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

    /// The photos that both gave at least this many stars.
    pub fn both(&self, stars: u8) -> Vec<usize> { (0..self.items.len()).filter(|&i| self.items[i].mine >= stars && self.items[i].theirs >= stars).collect() }

    /// Writes the host's own stars into the file. Only the host's side can call this.
    pub fn save(&self, item: usize) -> Result<(), String> {
        let i = self.items.get(item).ok_or("there is no such photo")?;
        meta::edit(&i.path, &[Edit::Rating(i.mine as i8)]).map(|_| ())
    }

    /// The next thing to send, if there is one.
    pub fn next_frame(&mut self) -> Option<String> {
        if std::mem::take(&mut self.refuse) { return Some(self.pen.seal(&self.keys.host, &ToGuest::Full, &[])) }
        self.guest.as_ref()?;
        if let Some(m) = self.say.pop_front() { return Some(self.pen.seal(&self.keys.host, &m, &[])) }
        if self.sent - self.got >= WINDOW { return None }
        let (mut parts, mut blob) = (vec![], vec![]);
        while parts.len() < MOST_PARTS {
            let free = MOST_PLAIN - HEAD - blob.len();
            if free == 0 { break }
            let Some(mut s) = self.sending.take().or_else(|| self.prepare()) else { break };
            let len = free.min(s.bytes.len() - s.at);
            blob.extend(&s.bytes[s.at..s.at + len]);
            parts.push(Part { item: s.item, large: s.large, at: s.at, len, total: s.bytes.len() });
            s.at += len;
            if s.at < s.bytes.len() { self.sending = Some(s) }
        }
        if parts.is_empty() { return None }
        self.sent += 1;
        Some(self.pen.seal(&self.keys.host, &ToGuest::Pictures(parts), &blob))
    }

    /// What was asked for goes before the small ones.
    fn prepare(&mut self) -> Option<Sending> {
        loop {
            let (item, large) = match self.large.pop_front() {
                Some(i) => (i, true),
                None if self.next_small < self.items.len() => { self.next_small += 1; (self.next_small - 1, false) }
                None => return None,
            };
            if let Some(bytes) = copy_of(&self.items[item].path, if large { LARGE } else { SMALL }) { return Some(Sending { item, large, at: 0, bytes }) }
        }
    }
}

/// Made from the pixels alone, so what the file says about the place, the camera or the person stays here.
fn copy_of(path: &Path, (side, most): (u32, usize)) -> Option<Vec<u8>> {
    // Decoding would make a smaller photo larger, which only costs time on the way.
    let side = imagesize::size(path).map_or(side, |s| side.min(u32::try_from(s.width.max(s.height)).unwrap_or(side)));
    let Ours::Done(Some(img)) = pictures::decode_ourselves(path, side) else { return None };
    pictures::jpeg(img, most).ok()
}
