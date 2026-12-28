//! Looking for updates and installing them, with a made-up GitHub. The signed files are
//! those of the core's tests: 0.2.0 is good, and the app of 0.3.0 stops at once.
use super::*;
use crate::updates::{Source, Stage};
use bridgecraft_core::update::place::{started, turn, Place};
use bridgecraft_core::update::{Keys, Version};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

fn file(name: &str) -> Vec<u8> { fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/updates").join(name)).unwrap() }
fn v(s: &str) -> Version { s.to_owned().try_into().unwrap() }

/// For tests about other things.
pub fn none() -> Source {
    Source {
        fetch: Arc::new(|url, _| panic!("asked for {url}")), keys: None, now: v("0.1.0"), place: Err("Get it by hand".into()), platform: Some("windows-x64"),
        clock: Arc::new(|| 0), first: Duration::from_secs(3600), patience: WAIT, at_once: false, updated: false,
    }
}

struct Desk { b: Bridge, s: Screen, _d: Scratch, home: Scratch, folder: PathBuf, hub: Arc<Hub>, now: Arc<AtomicU64>, source: Source }
/// The newest release, or none while the network is off, and what was asked for.
#[derive(Default)]
struct Hub { files: Mutex<HashMap<String, Vec<u8>>>, asked: Mutex<Vec<String>> }
impl Hub {
    /// `name` is the manifest, and `package` whose files it is about.
    fn publish(&self, name: &str, package: &str, version: &str) {
        *self.files.lock().unwrap() = [("latest/download/update.json".into(), format!("{name}.json")), ("latest/download/update.json.minisig".into(), format!("{name}.json.minisig")),
            (format!("download/v{version}/BridgeCraft-{version}-windows-x64.update.tar.gz"), format!("{package}-windows.tar.gz"))].map(|(at, f)| (at, file(&f))).into();
    }
    fn times(&self) -> usize { self.asked.lock().unwrap().len() }
}

/// A copy of 0.1.0 with a window. It is laid out as on Windows, and works on every system.
fn desk() -> Desk { desk_with(|_| ()) }
fn desk_with(change: impl FnOnce(&mut Source)) -> Desk {
    let (d, home) = (scratch(), scratch());
    let folder = d.join("app");
    fs::create_dir(&folder).unwrap();
    for n in ["BridgeCraft.exe", "bridgecraft-mcp.exe", "THIRD-PARTY.txt"] { fs::write(folder.join(n), "old").unwrap() }
    let (hub, now) = (Arc::new(Hub::default()), Arc::new(AtomicU64::new(1_800_000_000)));
    let (h, n) = (hub.clone(), now.clone());
    let text = |n| String::from_utf8(file(n)).unwrap();
    let mut source = Source {
        fetch: Arc::new(move |url, most| {
            let at = url.strip_prefix("https://github.com/jasonsutter87/bridgecraft/releases/").expect("only our own releases").to_owned();
            h.asked.lock().unwrap().push(at.clone());
            let bytes = h.files.lock().unwrap().get(&at).cloned().ok_or("GitHub can't be reached now")?;
            if bytes.len() as u64 > most { Err("too large".into()) } else { Ok(bytes) }
        }),
        keys: Keys::read(&text("main.pub"), &text("spare.pub")), place: Ok(Place::Folder(folder.clone())), clock: Arc::new(move || n.load(SeqCst)), ..none()
    };
    change(&mut source);
    let s = Screen::new(vec2(1360.0, 860.0));
    let b = window(&s, &d, &home, &source);
    Desk { b, s, _d: d, home, folder, hub, now, source }
}
fn window(s: &Screen, d: &Path, home: &Path, source: &Source) -> Bridge {
    Bridge::new(&s.ctx, Setup { start: Some(d.into()), home: home.into(), config: home.join("config"), thumbnails: None, web: no_web(), drives: Arc::new(NoDrives), updates: source.clone(), sight: crate::sight::Source::real() })
}
impl Desk {
    fn wait(&mut self, what: &str, ok: impl Fn(&Bridge) -> bool) { until(&mut self.b, what, |b| { b.collect_updates(); ok(b) }) }
    fn look(&mut self) -> String {
        self.b.message.clear();
        self.b.act(Act::LookForUpdates);
        self.wait("an answer", |b| !b.message.is_empty() && !matches!(b.updates.stage(), Stage::Looking | Stage::Fetching(_)));
        self.b.message.clone()
    }
    fn is_old(&self) -> bool { fs::read(self.folder.join("BridgeCraft.exe")).unwrap() == b"old" }
    fn sees(&mut self, what: &str) -> bool { self.s.rest(&mut self.b).iter().any(|t| t.text.contains(what)) }
    /// Another window of the same copy, or the same one the next day.
    fn again(&mut self) { self.b = window(&self.s, &self._d, &self.home, &self.source); }
}

#[test]
fn without_real_keys_nothing_is_ever_asked() {
    let mut k = desk_with(|s| s.keys = None);
    k.hub.publish("good", "good", "0.2.0");
    k.source.first = Duration::ZERO;
    k.again();
    k.b.act(Act::LookForUpdates);
    assert!(k.b.message.contains("wasn't built to update itself"));
    std::thread::sleep(Duration::from_millis(100));
    assert!(k.hub.times() == 0 && !k.sees("Restart to update"));
}

#[test]
fn it_asks_once_a_day_and_not_at_all_when_turned_off() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.source.first = Duration::ZERO;
    k.again();
    k.wait("the first look", |b| b.updates.stage() == Stage::Ready(v("0.2.0")));
    assert!(k.b.message.is_empty() && k.sees("Restart to update") && k.is_old(), "it waits for a click");
    let n = k.hub.times();
    assert_eq!(n, 3, "{:?}", k.hub.asked);
    let quiet = |k: &mut Desk| { k.again(); let n = k.hub.times(); std::thread::sleep(Duration::from_millis(200)); k.hub.times() == n };
    assert!(quiet(&mut k), "the same day");
    assert!(k.b.updates.stage() == Stage::Ready(v("0.2.0")), "what was fetched is still there");
    k.now.fetch_add(24 * 60 * 60, SeqCst);
    k.again();
    // It has its turn for a moment longer than it asks, and the next window would only hear that.
    let (hub, config) = (k.hub.clone(), k.home.join("config"));
    k.wait("the next day", |_| hub.times() == n + 2 && turn(&config).is_some());
    k.now.fetch_add(24 * 60 * 60, SeqCst);
    k.b.act(Act::AutoUpdates(false));
    assert!(quiet(&mut k), "turned off, also for the next window");
    k.look();
    assert_eq!(k.hub.times(), n + 4, "unless someone asks");
    k.b.act(Act::AutoUpdates(true));
    assert!(k.b.updates.by_itself());
}

#[test]
fn what_isnt_right_is_never_kept_or_offered() {
    let mut k = desk();
    assert!(k.look().contains("can't be reached"));
    k.hub.publish("stranger", "good", "0.2.0");
    assert!(k.look().contains("isn't signed"));
    k.hub.publish("good", "broken", "0.2.0");
    assert!(k.look().contains("Couldn't"));
    let cut = |k: &Desk, by: usize, flip: bool| for (at, b) in k.hub.files.lock().unwrap().iter_mut() { if at.starts_with("download/") { b.truncate(b.len() - by); if flip { b[100] ^= 1 } } };
    for (by, flip) in [(1, false), (0, true)] {
        k.hub.publish("good", "good", "0.2.0");
        cut(&k, by, flip);
        assert!(k.look().contains("Couldn't"));
    }
    assert!(k.b.updates.stage() == Stage::Quiet && !k.home.join("config/updates/package").exists() && k.is_old());
    // An older one, after a newer one was here.
    k.hub.publish("broken", "broken", "0.3.0");
    assert!(k.look().contains("0.3.0 is ready"));
    k.hub.publish("good", "good", "0.2.0");
    assert!(k.look().contains("older"));
    let gone = |k: &Desk| k.b.updates.stage() == Stage::Quiet && !k.home.join("config/updates/package").exists();
    assert!(gone(&k), "0.3.0 was withdrawn, and 0.2.0 is no way back");
    k.again();
    std::thread::sleep(Duration::from_millis(200));
    assert!(gone(&k) && k.is_old(), "also after a restart");
    k.hub.publish("broken", "broken", "0.3.0");
    assert!(k.look().contains("0.3.0 is ready"), "if it comes back it counts again");
}

#[test]
fn what_is_ready_stays_while_github_cant_be_reached() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    k.hub.files.lock().unwrap().clear();
    assert!(k.look().contains("can't be reached"));
    assert_eq!(k.b.updates.stage(), Stage::Ready(v("0.2.0")));
}

#[test]
fn what_is_kept_isnt_taken_up_once_something_newer_was_seen() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    k.again();
    k.wait("what was kept", |b| b.updates.stage() == Stage::Ready(v("0.2.0")));
    k.hub.publish("broken", "broken", "0.3.0");
    k.hub.files.lock().unwrap().retain(|at, _| at.starts_with("latest"));
    k.look();
    let package = k.home.join("config/updates/package");
    assert!(package.exists());
    k.again();
    k.wait("a clean folder", |_| !package.exists());
    assert_eq!(k.b.updates.stage(), Stage::Quiet);
}

#[test]
fn a_package_that_didnt_come_is_tried_again_soon() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.hub.files.lock().unwrap().retain(|at, _| at.starts_with("latest"));
    k.look();
    k.hub.publish("good", "good", "0.2.0");
    k.source.first = Duration::ZERO;
    k.now.fetch_add(3600, SeqCst);
    k.again();
    k.wait("the package", |b| b.updates.stage() == Stage::Ready(v("0.2.0")));
}

#[test]
fn a_package_that_stays_wrong_isnt_fetched_every_hour() {
    let mut k = desk();
    k.hub.publish("good", "broken", "0.2.0");
    k.look();
    k.source.first = Duration::ZERO;
    let packages = |hub: &Hub| hub.asked.lock().unwrap().iter().filter(|a| a.starts_with("download/")).count();
    let (hub, config) = (k.hub.clone(), k.home.join("config"));
    for (hours, so_far) in [(1, 2), (1, 2), (5, 2), (20, 3)] {
        k.now.fetch_add(hours * 3600, SeqCst);
        k.again();
        // The window before, or this one, may still be at it.
        k.wait("the fetch", |_| packages(&hub) >= so_far && turn(&config).is_some());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(packages(&hub), so_far, "after an hour, and then once a day");
    }
}

/// It is turned off while each of the three answers is on its way.
#[test]
fn turning_it_off_stops_a_look_under_way() {
    for n in 1..=3 {
        let mut k = desk();
        k.hub.publish("good", "good", "0.2.0");
        let (real, off, asked) = (k.source.fetch.clone(), k.home.join("config/updates-off"), Arc::new(AtomicU64::new(0)));
        let (o, a) = (off.clone(), asked.clone());
        k.source.fetch = Arc::new(move |url, most| { if a.fetch_add(1, SeqCst) + 1 == n { fs::write(&o, "").unwrap() } real(url, most) });
        k.source.first = Duration::ZERO;
        k.again();
        k.wait("the end", |_| off.exists());
        std::thread::sleep(Duration::from_millis(200));
        k.wait("no more fetching", |b| !matches!(b.updates.stage(), Stage::Fetching(_)));
        assert_eq!(asked.load(SeqCst), n);
        assert!(n == 3 || k.b.updates.stage() == Stage::Quiet && k.b.message.is_empty());
        assert!(!k.home.join("config/updates/failed").exists(), "that isn't a download that failed");
        if n < 3 { assert!(k.look().contains("is ready"), "unless someone asks") }
    }
}

#[test]
fn the_spare_key_works_and_an_equal_version_is_no_news() {
    let mut k = desk();
    k.hub.publish("spare", "good", "0.2.0");
    // The manifest was signed with the spare, and so was the package it names.
    assert!(k.look().contains("0.2.0 is ready"));
    let mut k = desk_with(|s| s.now = v("0.2.0"));
    k.hub.publish("good", "good", "0.2.0");
    assert!(k.look().contains("0.2.0 is the newest"));
    assert_eq!(k.hub.times(), 2, "no package is fetched");
}

#[test]
fn a_copy_that_cant_replace_itself_says_how_to_update() {
    let mut k = desk_with(|s| s.place = Err("Get the new .deb".into()));
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    assert_eq!(k.b.updates.stage(), Stage::ByHand(v("0.2.0"), "Get the new .deb".into()));
    assert!(k.hub.times() == 2 && k.sees("BridgeCraft 0.2.0 is out"));
}

#[test]
fn a_package_changed_after_it_was_fetched_isnt_installed() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    fs::write(k.home.join("config/updates/package"), file("broken-windows.tar.gz")).unwrap();
    k.b.act(Act::UpdateNow);
    k.wait("a refusal", |b| b.message.contains("Couldn't update"));
    assert!(k.is_old() && !k.folder.join(".BridgeCraft-update").exists());
}

#[test]
fn only_one_window_installs_and_nothing_is_interrupted() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    k.b.tagger.pending = 1;
    k.b.act(Act::UpdateNow);
    assert!(k.b.message.contains("still being saved") && k.is_old());
    k.b.tagger.pending = 0;
    // Names on their way back are waited for as well.
    k.b.message.clear();
    k.b.taking_back.putting_back = Some(std::sync::mpsc::channel().1);
    k.b.act(Act::UpdateNow);
    assert!(k.b.message.contains("still being saved") && k.is_old());
    k.b.taking_back.putting_back = None;
    let other = turn(&k.home.join("config")).unwrap();
    assert!(k.look().contains("another window"));
    k.b.act(Act::UpdateNow);
    k.wait("a refusal", |b| b.message.contains("Couldn't update: another window"));
    assert!(k.is_old());
    drop(other);
}

#[test]
fn the_way_back_stays_until_the_window_was_there() {
    let mut k = desk();
    let beside = k.folder.join(".BridgeCraft-update");
    fs::create_dir_all(beside.join("old")).unwrap();
    k.look();
    assert!(beside.exists(), "nobody has seen this version yet");
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) { k.b.report_start(); std::thread::sleep(Duration::from_millis(20)) }
    k.look();
    assert!(!beside.exists());
}

/// The app of an update is a script here, so this needs a system that runs one.
#[cfg(unix)]
#[test]
fn a_new_version_replaces_this_one_only_if_it_starts() {
    let mut k = desk();
    k.hub.publish("broken", "broken", "0.3.0");
    k.look();
    k.b.act(Act::UpdateNow);
    k.wait("the old one back", |b| b.message.contains("didn't start"));
    assert!(k.is_old() && matches!(k.b.updates.stage(), Stage::ByHand(..)));
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    k.s.click_text(&mut k.b, "Restart to update");
    k.wait("the new one", |b| b.updates.stage() == Stage::Replaced);
    assert!(!k.is_old());
    assert!(!k.home.join("config/updates/package").exists(), "it isn't needed any more");
}

#[test]
fn a_version_that_was_just_put_in_says_that_it_runs() {
    let k = desk();
    let mark = started(&k.home.join("config"));
    let _ = turn(&k.home.join("config"));
    for updated in [false, true] {
        let mut b = Bridge::new(&k.s.ctx, Setup { start: None, home: k.home.to_path_buf(), config: k.home.join("config"), thumbnails: None, web: no_web(), drives: Arc::new(NoDrives), updates: Source { updated, ..none() }, sight: crate::sight::Source::real() });
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(if updated { 1500 } else { 200 }) { b.report_start(); std::thread::sleep(Duration::from_millis(20)) }
        assert_eq!(fs::read_to_string(&mark).ok(), updated.then(|| env!("CARGO_PKG_VERSION").to_owned()));
    }
}

#[test]
fn an_update_waits_for_files_that_are_moving() {
    let mut k = desk();
    k.hub.publish("good", "good", "0.2.0");
    k.look();
    let to = k.home.join("elsewhere");
    k.b.copy_until_stopped(to);
    k.s.click_text(&mut k.b, "Restart to update");
    assert!(k.b.message.contains("Try again in a moment") && matches!(k.b.updates.stage(), Stage::Ready(_)), "{}", k.b.message);
    k.b.leave_moving();
}
