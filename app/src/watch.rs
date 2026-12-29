//! Notices what other apps do to the open folder or collection: one background
//! thread lists it again and again, and speaks up only when something differs.
use crate::tagger::Reports;
use bridgecraft_core::background::{self, Next};
use bridgecraft_core::clock::Instant;
use bridgecraft_core::entry::{Entry, Kind, Stamp};
use bridgecraft_core::library::Source;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Some news needs two checks in a row, so this keeps it all under two seconds.
const BETWEEN: Duration = Duration::from_millis(800);
/// After a slow check, rest this many times as long as it took.
const REST: u32 = 10;
const LONGEST_REST: Duration = Duration::from_secs(30);
/// Going through a whole tree is more work for the disk.
const LONGEST_REST_DEEP: Duration = Duration::from_secs(600);
/// A check that takes longer than this may never end, so the next place doesn't wait for it.
const STUCK: Duration = Duration::from_secs(1);
/// How often to retry a file that stays unreadable and doesn't change.
const TRIES: u8 = 20;
/// A remote folder is not polled: the watcher sleeps this long (a day) between looks at its
/// inbox, so only an order wakes it.
const QUIET: Duration = Duration::from_secs(24 * 60 * 60);

/// When the watcher looks at a place again after a check that took `took`: local folders keep
/// the brief check (`BETWEEN`..=longest); remote folders get `None` — no periodic check at all.
/// A remote folder is listed again when someone refreshes it, and looked at when they come back
/// to the window (`look`).
pub fn rest_after(remote: bool, took: Duration, deep: bool) -> Option<Duration> {
    if remote { return None }
    let longest = if deep { LONGEST_REST_DEEP } else { LONGEST_REST };
    Some((took * REST).clamp(BETWEEN, longest))
}

pub enum News {
    /// Everything in the place now. Only sent when it differs from before.
    Listing(u64, Vec<Entry>),
    /// This file's picture is out of date.
    Picture(PathBuf),
}

enum Order {
    /// Which it is, what to list, whether hidden files count, whether it is on another computer, and how it was.
    Watch(u64, Source, bool, bool, Vec<Entry>),
    /// Look at the place now.
    Look,
    /// We tagged this file ourselves: how it was before and after.
    Tagged(PathBuf, Stamp, Stamp),
}

pub struct Watcher {
    orders: mpsc::Sender<Order>,
    pub news: mpsc::Receiver<News>,
    /// For starting over when the thread is stuck.
    ours: (mpsc::Sender<News>, Reports),
    /// Since when the thread has been listing.
    busy: Busy,
    /// Counts the places watched, so news about an earlier one can be told apart.
    latest: Arc<AtomicU64>,
}

impl Watcher {
    pub fn new(reports: Reports) -> Self {
        let (tx, news) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let (orders, busy) = start(&tx, &reports, &latest);
        Watcher { orders, news, ours: (tx, reports), busy, latest }
    }

    /// Watches a place, given how it was when the window listed it.
    pub fn watch(&mut self, source: Source, with_hidden: bool, remote: bool, entries: Vec<Entry>) {
        let id = self.latest.fetch_add(1, Ordering::SeqCst) + 1;
        // A drive that stopped answering may never let go of the thread. A new one
        // takes over, and the old one ends when it can.
        if self.busy.lock().unwrap().is_some_and(|t| t.elapsed() > STUCK) { (self.orders, self.busy) = start(&self.ours.0, &self.ours.1, &self.latest) }
        let _ = self.orders.send(Order::Watch(id, source, with_hidden, remote, entries));
    }
    /// Looks once at a place that isn't watched all the time, and reads only what changed there.
    pub fn look(&self) { let _ = self.orders.send(Order::Look); }
    /// Watches nothing.
    pub fn rest(&mut self) { self.watch(Source::Files(vec![]), false, false, vec![]) }
    pub fn is_current(&self, id: u64) -> bool { self.latest.load(Ordering::SeqCst) == id }
    /// Changing tags leaves the picture as it was, so it needn't be decoded again.
    pub fn tagged(&self, path: PathBuf, before: Stamp, after: Stamp) { let _ = self.orders.send(Order::Tagged(path, before, after)); }
}

type Busy = Arc<Mutex<Option<Instant>>>;
fn start(news: &mpsc::Sender<News>, reports: &Reports, latest: &Arc<AtomicU64>) -> (mpsc::Sender<Order>, Busy) {
    let (orders, inbox) = mpsc::channel();
    let busy = Busy::default();
    let (news, reports, latest, ours) = (news.clone(), reports.clone(), latest.clone(), busy.clone());
    background::keep(watching(inbox, news, reports, latest, ours));
    (orders, busy)
}

/// How a file and its sidecar are, and whether each can be read without a download.
type Seen = (Stamp, Option<Stamp>, bool, bool);
fn seen(e: &Entry) -> Seen { (e.stamp(), e.sidecar, e.online_only, e.sidecar_online_only) }

/// A file or folder, and what the window has been told about it.
struct Known {
    entry: Entry,
    /// How the file and its sidecar were when each part was last read.
    tags: Option<Seen>,
    facts: Option<Seen>,
    picture: Stamp,
    /// It was online only since its picture was last made.
    was_away: bool,
    tries: u8,
    /// Missing in the last check. Some apps save by deleting and writing anew,
    /// so a file or sidecar is only gone when two checks in a row say so.
    gone: bool,
    sidecar_gone: bool,
}

/// What the thread does again and again.
fn watching(inbox: mpsc::Receiver<Order>, news: mpsc::Sender<News>, reports: Reports, latest: Arc<AtomicU64>, busy: Busy) -> impl FnMut() -> Next {
    let mut watched: Option<Watched> = None;
    // `None` means no periodic check is due: wait for the next order instead.
    let mut next: Option<Instant> = Some(Instant::now() + BETWEEN);
    let mut looks = 0;
    move || {
        let wait_for = next.map_or(QUIET, |at| at.saturating_duration_since(Instant::now()));
        match background::wait(&inbox, wait_for) {
            Ok(Order::Watch(id, source, with_hidden, remote, entries)) => {
                let w = Watched::new(id, source, with_hidden, remote, entries);
                looks = 0;
                next = if w.remote { None } else { Some(Instant::now() + BETWEEN) };
                watched = Some(w);
            }
            // Two checks: a file is only new, gone or saved to the end when both say so.
            Ok(Order::Look) => if watched.as_ref().is_some_and(|w| w.remote) { (looks, next) = (2, Some(Instant::now())) }
            Ok(Order::Tagged(path, before, after)) => {
                if let Some(k) = watched.as_mut().and_then(|w| w.known.get_mut(&path)) { if k.picture == before { k.picture = after } }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return Next::Stop,
            // Where nothing waits, it may not be time yet; a remote folder is never polled.
            Err(mpsc::RecvTimeoutError::Timeout) if next.is_none_or(|at| Instant::now() < at) => return Next::Rest,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let start = Instant::now();
                *busy.lock().unwrap() = Some(start);
                if let Some(w) = &mut watched { w.check(&news, &reports, &latest) }
                *busy.lock().unwrap() = None;
                let took = start.elapsed();
                next = watched.as_ref().and_then(|w| rest_after(w.remote, took, matches!(w.source, Source::Deep(_)))).map(|rest| Instant::now() + rest);
                looks = usize::saturating_sub(looks, 1);
                if looks > 0 { next = Some(Instant::now() + BETWEEN) }
            }
        }
        Next::Again
    }
}

struct Watched { id: u64, source: Source, with_hidden: bool, known: HashMap<PathBuf, Known>, new: HashSet<PathBuf>, /** On a network share, which isn't asked again and again. */ remote: bool }

impl Watched {
    fn new(id: u64, source: Source, with_hidden: bool, remote: bool, entries: Vec<Entry>) -> Self {
        let known = entries.into_iter().map(|e| {
            let now = Some(seen(&e));
            (e.path.clone(), Known { tags: now, facts: now, picture: e.stamp(), was_away: e.online_only, entry: e, tries: 0, gone: false, sidecar_gone: false })
        }).collect();
        Watched { id, source, with_hidden, known, new: HashSet::new(), remote }
    }

    fn check(&mut self, news: &mpsc::Sender<News>, reports: &Reports, latest: &AtomicU64) {
        // A folder that can't be read just now, such as on a sleeping network
        // drive, says nothing about its files.
        let Ok(list) = self.source.list(self.with_hidden) else { return };
        let (differs, look) = self.compare(list);
        if differs {
            let _ = news.send(News::Listing(self.id, self.known.values().map(|k| k.entry.clone()).collect()));
            reports.repaint();
        }
        for (path, settled) in look {
            if latest.load(Ordering::SeqCst) != self.id { return }
            self.read_changes(path, settled, news, reports);
        }
    }

    /// Takes in a new listing. Says whether it differs from the last, and which
    /// files may need reading, each with whether it has stopped changing.
    fn compare(&mut self, list: Vec<Entry>) -> (bool, Vec<(PathBuf, bool)>) {
        let here: HashSet<&PathBuf> = list.iter().map(|e| &e.path).collect();
        let before = self.known.len();
        self.known.retain(|p, k| { let twice = k.gone; k.gone = !here.contains(p); !(k.gone && twice) });
        let mut differs = self.known.len() != before;
        let mut new = HashSet::new();
        let mut look = Vec::new();
        for mut e in list {
            let path = e.path.clone();
            if let Some(k) = self.known.get_mut(&path) {
                let twice = k.sidecar_gone;
                k.sidecar_gone = k.entry.sidecar.is_some() && e.sidecar.is_none();
                if k.sidecar_gone && !twice { e.sidecar = k.entry.sidecar }
                else { look.push((path, k.entry.stamp() == e.stamp() && k.entry.sidecar == e.sidecar)) }
                if k.entry != e { k.entry = e; differs = true }
            } else if self.new.contains(&path) {
                // Only new files that last: programs make brief ones while saving.
                differs = true;
                look.push((path.clone(), false));
                self.known.insert(path, Known { tags: None, facts: None, picture: e.stamp(), was_away: e.online_only, entry: e, tries: 0, gone: false, sidecar_gone: false });
            } else { new.insert(path); }
        }
        self.new = new;
        (differs, look)
    }

    /// Reads again whatever is out of date about one file.
    fn read_changes(&mut self, path: PathBuf, settled: bool, news: &mpsc::Sender<News>, reports: &Reports) {
        let Some(k) = self.known.get_mut(&path).filter(|k| k.entry.kind != Kind::Folder) else { return };
        // Reading it would download it. Once something else has, it is read here.
        if k.entry.online_only { k.was_away = true; return }
        let now = Some(seen(&k.entry));
        if k.tags != now {
            // A file caught halfway through a save keeps its old tags for now.
            let tries = if settled { k.tries + 1 } else { 0 };
            let last_try = tries >= TRIES;
            if reports.read_tags(&path, last_try) || last_try { (k.tags, k.tries) = (now, 0) }
            else { k.tries = tries; return }
        }
        if k.facts != now && (settled || k.facts.is_none()) { reports.read_facts(&path); k.facts = now }
        if settled && (k.picture != k.entry.stamp() || k.was_away) {
            k.was_away = false;
            k.picture = k.entry.stamp();
            let _ = news.send(News::Picture(path));
            reports.repaint();
        }
    }
}
