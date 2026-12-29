//! Looks at the photos of the open place, one after the other, and compares them with what
//! someone types. All of it on one thread of its own. What it saw is saved as numbers, so each
//! photo is only looked at once. What someone typed is never saved.
use super::{Board, Source, Stage};
use crate::catalog::small_picture;
use bridgecraft_core::embeddings::{cosine, photo_key, quantize, Entry, Store, DIMS};
use bridgecraft_core::catalog::Move;
use bridgecraft_core::entry::Stamp;
use bridgecraft_core::icons::Session;
use bridgecraft_core::kept::Kept;
use eframe::egui;
use image::RgbaImage;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type Vector = [i8; DIMS];
type Key = [u8; 32];

/// Measured with 198 photos and 37 searches in several languages: those that fit are at 0.09 or more, and
/// a search for what isn't there stays below 0.075, most of the time.
const LEAST: f32 = 0.07;
const LEAST_FOR_THE_BEST: f32 = 0.075;
/// Of the same photos, 95 of 100 pairs about different things are below 0.66, and half of those about the same thing above 0.70.
const ALIKE: f32 = 0.70;
/// How close to the best one the others must be.
const SHARE: f32 = 0.6;
/// The two halves of the model take a lot of memory, so they go when nobody needed them for this long.
const IDLE: Duration = Duration::from_secs(45);
/// What was seen is saved after so many photos, or after this long.
const SAVE_AFTER: usize = 64;
const SAVE_EVERY: Duration = Duration::from_secs(10);
/// With nothing left to look at, such as after a star, this soon.
const SAVE_SOON: Duration = Duration::from_secs(2);
/// While photos are still looked at, the answer is brought up to date this often.
const AGAIN: Duration = Duration::from_millis(800);

#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// Photos that show this.
    Words(String),
    /// Photos like this one, which comes first.
    Like(PathBuf),
}

pub enum Order {
    /// The photos that are here now. The folder, if they are all of its photos.
    /// Each may have a small picture in the catalog, which is there even when its drive isn't.
    Photos(Vec<Photo>, Option<PathBuf>),
    /// What someone looks for, and which question it is. `None` when they stop looking.
    Ask(u64, Option<Question>),
    /// Our own change of a file's tags leaves its picture as it was.
    Tagged(PathBuf, Stamp, Stamp),
    Moved(Vec<Move>),
}
pub type Photo = (PathBuf, Stamp, Option<PathBuf>);

/// The sidecar is left out of the key: a star for a RAW photo changes nothing in the picture.
fn key(path: &Path, (len, when): Stamp) -> Key { photo_key(path, len, when, None) }

/// Those that fit, the best first.
pub fn fitting(mut all: Vec<(usize, f32)>) -> Vec<usize> {
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let best = all.first().map_or(0.0, |a| a.1);
    if best < LEAST_FOR_THE_BEST { return vec![] }
    all.into_iter().take_while(|a| a.1 >= LEAST.max(best * SHARE)).map(|a| a.0).collect()
}

/// Those that are like a photo, the most alike first. The photo itself is among them.
pub fn alike(mut all: Vec<(usize, f32)>) -> Vec<usize> {
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    all.into_iter().take_while(|a| a.1 >= ALIKE).map(|a| a.0).collect()
}

/// Nothing is like this, so nothing is found.
const NOTHING: Vector = [0; DIMS];

/// What is looked for, as numbers, and how to choose those that fit.
struct Asked { id: u64, vector: Vector, choose: fn(Vec<(usize, f32)>) -> Vec<usize> }

pub struct Worker {
    pub source: Source,
    pub model: PathBuf,
    pub store: Store,
    pub kept: Option<Arc<Kept>>,
    pub board: Arc<Mutex<Board>>,
    /// Another window may have turned this off, which deletes this file.
    pub consent: PathBuf,
    pub may_save: Arc<Mutex<bool>>,
    pub ctx: egui::Context,
    pub state: State,
}

#[derive(Default)]
pub struct State {
    photos: Vec<(PathBuf, Key)>,
    /// Their pictures in the catalog, if they have one.
    small: HashMap<PathBuf, PathBuf>,
    to_do: VecDeque<usize>,
    seen: HashMap<Key, Vector>,
    /// Those that can't be shown, so there is nothing to look at.
    failed: HashSet<Key>,
    /// The folders whose saved numbers were read.
    read: HashSet<PathBuf>,
    unsaved: HashMap<PathBuf, Vec<Entry>>,
    saved: Option<Instant>,
    asked: Option<Asked>,
    answered: Option<Instant>,
    eyes: Option<Box<dyn super::Eyes>>,
    reader: Option<Box<dyn super::Reader>>,
    session: Option<Session>,
}

impl Worker {
    /// Until BridgeCraft closes or this is turned off.
    pub fn run(mut self, orders: &Receiver<Order>) {
        loop {
            let saved = self.state.unsaved.is_empty();
            let first = if self.state.to_do.is_empty() { orders.recv_timeout(if saved { IDLE } else { SAVE_SOON }) } else { orders.try_recv().map_err(|e| if e == std::sync::mpsc::TryRecvError::Empty { RecvTimeoutError::Timeout } else { RecvTimeoutError::Disconnected }) };
            let went = match first {
                Err(RecvTimeoutError::Disconnected) => return self.save(),
                Err(RecvTimeoutError::Timeout) if self.state.to_do.is_empty() && !saved => { self.save(); Ok(()) }
                Err(RecvTimeoutError::Timeout) if self.state.to_do.is_empty() => { (self.state.eyes, self.state.reader) = (None, None); Ok(()) }
                Err(RecvTimeoutError::Timeout) => self.look_at_next(),
                Ok(first) => self.heed(std::iter::once(first).chain(orders.try_iter())),
            };
            if let Err(e) = went {
                self.save();
                // If the files aren't the right ones any more, they are fetched again when the person says so.
                // Anything else is no reason to download them once more.
                let wrong = e.kind() == std::io::ErrorKind::NotFound || super::model::remove_wrong(&self.model, &self.source.files);
                return self.tell(|b| b.stage = Stage::Stopped(if wrong { super::model::damaged() } else { e.to_string() }));
            }
        }
    }

    fn tell(&self, change: impl FnOnce(&mut Board)) { change(&mut self.board.lock().unwrap()); self.ctx.request_repaint(); }

    /// Of several questions only the last counts, as when someone is typing.
    fn heed(&mut self, orders: impl Iterator<Item = Order>) -> std::io::Result<()> {
        let mut question = None;
        for o in orders {
            match o {
                Order::Photos(all, whole) => self.take(all, whole),
                Order::Moved(moves) => self.carry(moves),
                Order::Ask(id, what) => question = Some((id, what)),
                Order::Tagged(path, before, after) => if let Some(v) = self.state.seen.get(&key(&path, before)).copied() { self.note(&path, key(&path, after), v) },
            }
        }
        if let Some((id, what)) = question {
            self.state.asked = match what {
                None => None,
                Some(Question::Words(words)) => Some(Asked { id, vector: self.read(&words)?.unwrap_or(NOTHING), choose: fitting }),
                Some(Question::Like(path)) => Some(Asked { id, vector: self.vector_of(&path)?.unwrap_or(NOTHING), choose: alike }),
            };
        }
        self.answer();
        Ok(())
    }

    fn read(&mut self, words: &str) -> std::io::Result<Option<Vector>> {
        if self.state.reader.is_none() { self.state.reader = Some((self.source.reader)(&self.model)?) }
        // Strange words cost only their own answer.
        Ok(self.state.reader.as_ref().and_then(|r| r.read(words).ok()).and_then(|n| quantize(&n)))
    }

    /// Of a photo that is here. If its turn hasn't come yet, it has it now.
    fn vector_of(&mut self, path: &Path) -> std::io::Result<Option<Vector>> {
        let Some(i) = self.state.photos.iter().position(|p| p.0 == path) else { return Ok(None) };
        if self.state.to_do.contains(&i) {
            self.state.to_do.retain(|n| *n != i);
            self.look_at(i)?;
        }
        Ok(self.state.seen.get(&self.state.photos[i].1).copied())
    }

    fn take(&mut self, all: Vec<Photo>, whole: Option<PathBuf>) {
        self.state.small = all.iter().filter_map(|(p, _, small)| Some((p.clone(), small.clone()?))).collect();
        let photos: Vec<(PathBuf, Key)> = all.into_iter().map(|(p, s, _)| { let k = key(&p, s); (p, k) }).collect();
        let mut folders: HashMap<PathBuf, Vec<Key>> = HashMap::new();
        for (p, k) in &photos { folders.entry(p.parent().unwrap_or(Path::new("")).into()).or_default().push(*k) }
        let st = &mut self.state;
        st.read.retain(|f| folders.contains_key(f));
        // Listed once, since there may be thousands of folders.
        let shards = if folders.keys().all(|f| st.read.contains(f)) { Default::default() } else { self.store.shards().unwrap_or_default() };
        for (folder, keys) in folders {
            if !st.read.insert(folder.clone()) { continue }
            let found = self.store.read_among(&shards, &folder);
            let wanted: HashSet<&Key> = keys.iter().collect();
            let (now, old): (Vec<Entry>, Vec<Entry>) = found.entries.into_iter().partition(|e| wanted.contains(&e.key));
            // Those of photos that changed or left would pile up.
            if whole.as_ref() == Some(&folder) && old.len() > now.len() + SAVE_AFTER {
                let may = self.may_save.lock().unwrap();
                if *may && self.consent.is_file() { let _ = self.store.rewrite(&folder, &now); }
            }
            st.seen.extend(now.into_iter().map(|e| (e.key, e.vector)));
        }
        let here: HashSet<&Key> = photos.iter().map(|p| &p.1).collect();
        st.seen.retain(|k, _| here.contains(k));
        st.to_do = (0..photos.len()).filter(|&i| !st.seen.contains_key(&photos[i].1) && !st.failed.contains(&photos[i].1)).collect();
        st.photos = photos;
    }

    /// What was seen in photos goes along when they move.
    fn carry(&mut self, moves: Vec<Move>) {
        let mut folders: HashMap<PathBuf, Vec<Move>> = HashMap::new();
        for m in moves { folders.entry(m.from.parent().unwrap_or(Path::new("")).into()).or_default().push(m) }
        let shards = self.store.shards().unwrap_or_default();
        for (folder, moves) in folders {
            let found: HashMap<Key, Vector> = self.store.read_among(&shards, &folder).entries.into_iter().map(|e| (e.key, e.vector)).collect();
            for m in moves { if let Some(v) = found.get(&key(&m.from, m.stamp)) { self.note(&m.to, key(&m.to, m.stamp), *v) } }
        }
        self.save();
    }

    fn note(&mut self, path: &Path, key: Key, vector: Vector) {
        self.state.seen.insert(key, vector);
        self.state.unsaved.entry(path.parent().unwrap_or(Path::new("")).into()).or_default().push(Entry { key, vector });
        self.state.saved.get_or_insert_with(Instant::now);
    }

    fn look_at_next(&mut self) -> std::io::Result<()> {
        let Some(i) = self.state.to_do.pop_front() else { return Ok(()) };
        self.look_at(i)?;
        let done = self.state.to_do.is_empty();
        let many = self.state.unsaved.values().map(Vec::len).sum::<usize>() >= SAVE_AFTER;
        if done || many || self.state.saved.is_some_and(|s| s.elapsed() > SAVE_EVERY) { self.save() }
        if done || self.state.answered.is_none_or(|a| a.elapsed() > AGAIN) { self.answer() }
        Ok(())
    }

    fn look_at(&mut self, i: usize) -> std::io::Result<()> {
        let (path, key) = self.state.photos[i].clone();
        if self.state.eyes.is_none() { self.state.eyes = Some((self.source.eyes)(&self.model)?) }
        let picture = self.picture(&path);
        // A strange photo costs only its own place among the answers.
        let vector = match (&self.state.eyes, picture) { (Some(e), Some(p)) => e.look(&p).ok().and_then(|v| quantize(&v)), _ => None };
        match vector { Some(v) => self.note(&path, key, v), None => { self.state.failed.insert(key); } }
        Ok(())
    }

    /// A small picture of a photo, which is there already if it was seen as a thumbnail.
    fn picture(&mut self, path: &Path) -> Option<RgbaImage> {
        // Those of the catalog are made in the same way, and needn't ask a slow drive.
        let known = self.state.small.get(path).and_then(|p| small_picture(None, &mut None, p));
        known.or_else(|| small_picture(self.kept.as_deref(), &mut self.state.session, path))
    }

    /// Without room on the disk, they are looked at again next time.
    fn save(&mut self) {
        let may = self.may_save.lock().unwrap();
        let all = std::mem::take(&mut self.state.unsaved);
        if !all.is_empty() && *may && self.consent.is_file() {
            if let Ok(mut shards) = self.store.shards() { for (folder, all) in all { let _ = self.store.append_among(&mut shards, &folder, &all); } }
        }
        self.state.saved = None;
    }

    fn answer(&mut self) {
        let st = &mut self.state;
        st.answered = Some(Instant::now());
        let found = st.asked.as_ref().map(|a| {
            let all = st.photos.iter().enumerate().filter_map(|(i, p)| Some((i, cosine(&a.vector, st.seen.get(&p.1)?)))).collect();
            (a.id, (a.choose)(all).into_iter().map(|i| st.photos[i].0.clone()).collect::<Vec<_>>())
        });
        let looked = (st.photos.len() - st.to_do.len(), st.photos.len());
        self.tell(|b| { b.looked = looked; if found.is_some() { b.found = found } });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_fits_is_an_answer() {
        let of = |s: &[f32]| fitting(s.iter().copied().enumerate().collect());
        assert_eq!(of(&[0.02, 0.130, 0.075, 0.090, 0.079]), [1, 3, 4], "close enough to the best");
        assert_eq!(of(&[0.112, 0.069, 0.071]), [0, 2]);
        assert!(of(&[0.074, 0.071, 0.01]).is_empty() && of(&[]).is_empty(), "nothing that fits");
        assert!(of(&[f32::NAN, 0.01]).len() <= 1);
        assert_eq!(alike(vec![(0, 0.69), (1, 0.8), (2, 1.0), (3, 0.71)]), [2, 1, 3]);
    }
}
