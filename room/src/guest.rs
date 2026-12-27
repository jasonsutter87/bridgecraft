//! The side that was invited. Nothing it is told is trusted: numbers are checked before use.
use crate::{clean, keys::{random, Keys}, messages::{Part, ToGuest, ToHost}, wire::{self, Pen}, MOST_CHAT, MOST_ITEMS, MOST_NAME, MOST_PERSON, MOST_PICTURE, MOST_SMALL, MOST_STARS};
use std::collections::VecDeque;

/// Say so after this many messages with pictures.
const TELL_AFTER: u32 = 3;

#[derive(Default)]
pub struct Picture { bytes: Vec<u8>, total: usize, had: bool }
impl Picture {
    /// The JPEG, once all of it is here.
    pub fn whole(&self) -> Option<&[u8]> { (self.total > 0 && self.bytes.len() == self.total).then_some(&self.bytes[..]) }
    /// The same, once: it isn't kept here after that.
    pub fn collect(&mut self) -> Option<Vec<u8>> { self.whole()?; self.had = true; Some(std::mem::take(&mut self.bytes)) }
    fn is_here(&self) -> bool { self.had || self.whole().is_some() }
    /// Adds the part that begins at `at`, of a picture of `total` bytes. It is left out if the
    /// picture is larger than `most`, the part is out of turn, or it says another size than the first.
    fn add(&mut self, at: usize, total: usize, most: usize, part: &[u8]) {
        if at == 0 { *self = Picture { bytes: vec![], total, had: false } }
        if total <= most && total == self.total && at == self.bytes.len() && at.checked_add(part.len()).is_some_and(|end| end <= total) { self.bytes.extend(part) }
    }
}

#[derive(Default)]
pub struct Seen { pub name: String, pub mine: u8, pub theirs: u8, pub no_picture: bool, pub small: Picture, pub large: Picture, wanted: bool }
impl Seen {
    fn add(&mut self, p: Part, bytes: &[u8]) {
        // Only what was asked for, and once. Else a host could fill this computer's memory.
        if if p.large { !self.wanted } else { self.small.is_here() } { return }
        let (pic, most) = if p.large { (&mut self.large, MOST_PICTURE) } else { (&mut self.small, MOST_SMALL) };
        pic.add(p.at, p.total, most, bytes);
        if p.large && self.large.is_here() { self.wanted = false }
    }
}

pub struct Guest {
    keys: Keys, pen: Pen, name: String,
    /// Who the host is, and where the relay knows them now.
    host: Option<String>, host_at: String, pub host_name: String, heard: u64,
    /// Goes up each time we ask to come in. Only the answer to the last one counts. It begins at
    /// random, or whoever kept the answers to an earlier guest could give them to this one.
    tries: u64, open: bool, away: bool,
    pub items: Vec<Seen>, say: VecDeque<ToHost>, got: u32, told: u32,
    /// Whether the host said it, and what. Ours are also kept to be sent again.
    pub chat: Vec<(bool, String)>, said: Vec<String>, heard_chat: usize,
    /// Someone else is in the room for now. It can be ourselves: the host doesn't know at once
    /// that a connection broke. So we keep asking.
    pub full: bool, pub over: bool,
    /// How often we could have asked since the last picture came, and when that is too often.
    quiet: u32, patience: u32,
}

/// Times to ask, which is every two seconds. A large RAW photo can take the host half a minute, and
/// asking again makes it start over. So it is twice as long each time.
const PATIENCE: u32 = 5;
const MOST_PATIENCE: u32 = 80;

/// An empty name would mean that it is still to come.
pub(crate) fn named(name: &str) -> String { let n = clean(name, MOST_NAME); if n.is_empty() { "photo".into() } else { n } }

impl Guest {
    pub fn new(keys: Keys, name: &str) -> Guest {
        Guest { pen: Pen::new(&keys.room), keys, name: name.into(), host: None, host_at: String::new(), host_name: String::new(), heard: 0, tries: u64::from_be_bytes(random()) >> 1, open: false, away: false, items: vec![],
            say: VecDeque::new(), got: 0, told: 0, chat: vec![], said: vec![], heard_chat: 0, full: false, over: false, quiet: 0, patience: PATIENCE }
    }
    pub fn room(&self) -> &str { &self.keys.room }
    pub fn joined(&self) -> bool { self.host.is_some() }
    /// Whether the host's connection broke.
    pub fn is_away(&self) -> bool { self.away }

    /// For each connection, also when an earlier one broke.
    pub fn hello(&mut self) -> String { self.again(); self.pen.hello() }

    /// What was on its way is lost, so we ask to be let in again.
    fn again(&mut self) {
        self.tries += 1;
        (self.open, self.got, self.told, self.quiet) = (false, 0, 0, 0);
        self.say.clear();
        for i in &mut self.items { for p in [&mut i.small, &mut i.large] { if !p.is_here() { *p = Picture::default() } } }
    }

    /// Whether pictures are still to come.
    fn is_waiting(&self) -> bool { self.items.iter().any(|i| i.wanted || !i.no_picture && !i.small.is_here()) }

    /// Every few seconds: the host may come later.
    pub fn ask(&mut self) {
        if self.over { return }
        if self.open {
            self.quiet = if self.is_waiting() { self.quiet + 1 } else { 0 };
            if self.quiet < self.patience { return }
            // The last thing that was sent can get lost without a gap to tell.
            self.patience = (self.patience * 2).min(MOST_PATIENCE);
            self.again();
        }
        let have = self.items.chunks(8).map(|c| c.iter().enumerate().fold(0, |b, (n, i)| b | u8::from(i.no_picture || i.small.is_here()) << n)).collect();
        self.say.push_back(ToHost::Join { name: self.name.clone(), tries: self.tries, have, chat: self.heard_chat });
    }

    pub fn take(&mut self, frame: &str) {
        if self.host.is_some() && wire::gone(&self.keys.room, frame).is_some_and(|g| g == self.host_at) { self.away = true }
        let Some(m) = wire::open::<ToGuest>(&self.keys.room, &self.keys.host, frame) else { return };
        if m.count <= self.heard || self.host.as_ref().is_some_and(|h| *h != m.who) { return }
        // Something was lost on the way, and it may have been part of a picture.
        let lost = self.open && m.count != self.heard + 1;
        self.heard = m.count;
        if lost { self.again(); self.ask() }
        if self.joined() { (self.host_at, self.away) = (m.from.clone(), false) }
        match m.message {
            // Also when someone else came in while our connection was broken.
            ToGuest::Full { tries } => if tries == self.tries { self.full = !self.open },
            ToGuest::End => self.over |= self.joined(),
            // Unless we are asking already.
            ToGuest::Back => if self.open { self.again(); self.ask() },
            ToGuest::Welcome { host, items, tries, chat } => self.welcomed((m.who, m.from), &host, items, tries, chat),
            // The rest was meant for before the connection broke.
            _ if !self.open => {}
            ToGuest::Items { from, items } => self.listed(from, items),
            ToGuest::Pictures(parts) => self.pictures(parts, &m.blob),
            ToGuest::NoPicture { item, large } => if let Some(i) = self.items.get_mut(item) { if large { i.wanted = false } else { i.no_picture = true } },
            ToGuest::Stars { item, stars } => if let Some(i) = self.items.get_mut(item) { i.theirs = stars.min(MOST_STARS) },
            ToGuest::Chat { n, text } => if n == self.heard_chat { self.heard_chat += 1; self.chat.push((true, clean(&text, MOST_CHAT))) },
        }
    }

    /// We are let in. What the host may have missed is said again.
    fn welcomed(&mut self, (who, from): (String, String), host: &str, items: usize, tries: u64, chat: usize) {
        if !(tries == self.tries && !self.open && items <= MOST_ITEMS && (!self.joined() || items == self.items.len())) { return }
        (self.host, self.host_at, self.host_name) = (Some(who), from, clean(host, MOST_PERSON));
        // The host's photos stay the same ones, so another number was refused.
        self.items.resize_with(items, Seen::default);
        (self.open, self.full) = (true, false);
        self.say.clear();
        for (n, text) in self.said.iter().enumerate().skip(chat) { self.say.push_back(ToHost::Chat { n, text: text.clone() }) }
        for (item, _) in self.items.iter().enumerate().filter(|(_, i)| i.wanted) { self.say.push_back(ToHost::Large { item }) }
    }

    /// The names and stars of some of the photos, from the `from`th on.
    fn listed(&mut self, from: usize, items: Vec<(String, u8, u8)>) {
        for (n, (seen, (name, theirs, mine))) in self.items.iter_mut().skip(from).zip(items).enumerate() {
            seen.theirs = theirs.min(MOST_STARS);
            if seen.name.is_empty() { seen.mine = mine.min(MOST_STARS) }
            // Given while there was no connection.
            else if seen.mine != mine { self.say.push_back(ToHost::Stars { item: from + n, stars: seen.mine }) }
            seen.name = named(&name);
        }
    }

    /// Parts of pictures, one after another in `blob`.
    fn pictures(&mut self, parts: Vec<Part>, blob: &[u8]) {
        self.got += 1;
        (self.quiet, self.patience) = (0, PATIENCE);
        let mut rest = blob;
        for p in parts {
            let Some((bytes, after)) = rest.split_at_checked(p.len) else { return };
            rest = after;
            if let Some(seen) = self.items.get_mut(p.item) { seen.add(p, bytes) }
        }
    }

    pub fn give_stars(&mut self, item: usize, stars: u8) {
        let Some(i) = self.items.get_mut(item).filter(|_| stars <= MOST_STARS) else { return };
        i.mine = stars;
        if self.open { self.say.push_back(ToHost::Stars { item, stars }) }
    }
    pub fn look_closer(&mut self, item: usize) {
        let Some(i) = self.items.get_mut(item) else { return };
        i.wanted = true;
        if self.open { self.say.push_back(ToHost::Large { item }) }
    }
    pub fn write(&mut self, text: &str) {
        let text = clean(text, MOST_CHAT);
        self.chat.push((false, text.clone()));
        self.said.push(text.clone());
        if self.open { self.say.push_back(ToHost::Chat { n: self.said.len() - 1, text }) }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_takes_only_the_parts_that_fit() {
        let mut p = Picture::default();
        p.add(0, 4, 9, b"ab");
        // Out of turn, of another size, and too long for what is left.
        for (at, total, part) in [(3, 4, &b"d"[..]), (2, 5, b"cd"), (2, 4, b"cde")] { p.add(at, total, 9, part) }
        assert_eq!((p.whole(), p.bytes.len()), (None, 2));
        p.add(2, 4, 9, b"cd");
        assert_eq!(p.whole(), Some(&b"abcd"[..]));
        // Larger than a picture may be.
        p.add(0, 10, 9, b"abcdefghij");
        assert_eq!((p.whole(), p.bytes.len()), (None, 0));
    }
}
