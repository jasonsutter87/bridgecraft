//! The street map from the internet, with a server of our own: nothing here uses the network.
use super::map::photo_at;
use super::*;
use crate::streets::{Answer, Asked, Trouble, Web};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<Asked>>>;
const YES: &str = "The map provider, OpenStreetMap, can see which area you look at, and never your photos.";
const CREDIT: &str = "© OpenStreetMap contributors";

/// A server that is asked, and answers with the same picture or with trouble.
fn server(trouble: Option<Trouble>) -> (Log, Web) {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(256, 256, image::Rgb([90, 120, 90])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (log, png) = (Log::default(), png.into_inner());
    let seen = log.clone();
    (log, Arc::new(move |a| {
        seen.lock().unwrap().push(a.clone());
        trouble.map_or(Ok(Answer { body: Some(png.clone()), cache_control: "max-age=600000".into(), ..Default::default() }), Err)
    }))
}

struct Desk { d: Scratch, home: Scratch, s: Screen, b: Bridge, log: Log }
fn desk(size: egui::Vec2, trouble: Option<Trouble>) -> Desk {
    let (d, home, s) = (scratch(), scratch(), Screen::new(size));
    for (n, lat, lon) in [("a.jpg", 20.0, 30.0), ("b.jpg", -30.0, -60.0)] { photo_at(&d.join(n), lat, lon) }
    let (log, web) = server(trouble);
    let b = start(&s, &d, &home, web);
    Desk { d, home, s, b, log }
}
fn start(s: &Screen, d: &Path, home: &Path, web: Web) -> Bridge {
    let mut b = Bridge::new(&s.ctx, Setup { start: Some(d.into()), home: home.into(), config: home.join("config"), web });
    until(&mut b, "every header read", |b| b.files.facts.len() == b.files.entries.len());
    b.act(Act::View(View::Map));
    s.rest(&mut b);
    b
}

impl Desk {
    fn asked(&self) -> usize { self.log.lock().unwrap().len() }
    fn says(&mut self, what: &str) -> bool { self.s.rest(&mut self.b).iter().any(|t| t.text.contains(what)) }
    /// Frames until `ok`.
    fn wait(&mut self, what: &str, ok: impl Fn(&Desk) -> bool) {
        let start = Instant::now();
        while !ok(self) { assert!(start.elapsed() < WAIT, "never happened: {what}"); self.s.rest(&mut self.b); std::thread::sleep(Duration::from_millis(10)) }
    }
    /// Until it has stopped asking for a while.
    fn quiet(&mut self) -> usize {
        let (mut n, mut since) = (self.asked(), Instant::now());
        let start = Instant::now();
        while since.elapsed() < Duration::from_millis(1500) {
            assert!(start.elapsed() < WAIT, "asks without end");
            self.s.rest(&mut self.b);
            if self.asked() != n { (n, since) = (self.asked(), Instant::now()) }
            std::thread::sleep(Duration::from_millis(10));
        }
        n
    }
    fn turn_on(&mut self) {
        self.b.act(crate::bars::street_act(true));
        self.s.rest(&mut self.b);
        self.s.click_text(&mut self.b, "Turn on");
        self.wait("a first question", |k| k.asked() > 0);
    }
}

#[test]
fn off_means_no_request_of_any_kind() {
    let mut k = desk(vec2(1360.0, 860.0), None);
    for c in [Command::MapIn, Command::MapIn, Command::MapOut, Command::MapFit] { k.s.press(&mut k.b, keys_of(c)); k.s.rest(&mut k.b); }
    for v in [View::Thumbnails, View::List, View::Details, View::Map] { k.b.act(Act::View(v)); k.s.rest(&mut k.b); }
    // The question alone changes nothing, and neither does saying no.
    k.b.act(crate::bars::street_act(true));
    assert!(k.says(YES));
    k.quiet();
    k.s.click_text(&mut k.b, "Cancel");
    k.quiet();
    assert!(!k.says(YES) && !k.says(CREDIT));
    assert_eq!((k.asked(), k.b.streets.is_on(), k.home.join("config/street-map").exists()), (0, false, false));
}

#[test]
fn it_asks_only_for_what_is_in_view_and_only_once() {
    let mut k = desk(vec2(1360.0, 860.0), None);
    k.turn_on();
    let n = k.quiet();
    let log = k.log.lock().unwrap().clone();
    let mut urls: Vec<_> = log.iter().map(|a| a.url.clone()).collect();
    let level = crate::streets::level(k.b.map.sight.zoom);
    assert!(urls.iter().all(|u| u.starts_with(&format!("https://tile.openstreetmap.org/{level}/")) && u.ends_with(".png")), "{urls:?}");
    let [w, h] = k.b.map.sight.size;
    let side = 256.0 * (k.b.map.sight.zoom - f64::from(level)).exp2();
    assert!(n as f64 <= ((w / side).ceil() + 1.0) * ((h / side).ceil() + 1.0), "{n} squares");
    urls.sort();
    urls.dedup();
    assert_eq!(urls.len(), n, "never the same one twice");
    assert!(k.says(CREDIT) && k.says("Report a map issue"));

    // Zooming fast over many levels asks only for where it ends.
    for _ in 0..3 { k.b.act(Act::MapZoom(1.0)); k.s.frame(&mut k.b, vec![]); }
    k.quiet();
    let last = crate::streets::level(k.b.map.sight.zoom);
    let after = k.log.lock().unwrap()[n..].to_vec();
    assert!(!after.is_empty() && after.iter().all(|a| a.url.contains(&format!("org/{last}/"))), "{after:?}");
    // Back again: all of it is here.
    let n = k.asked();
    for _ in 0..3 { k.b.act(Act::MapZoom(-1.0)); }
    assert_eq!(k.quiet(), n);

    // Another start still has them.
    let (log, web) = server(None);
    let b = start(&k.s, &k.d, &k.home, web);
    (k.b, k.log) = (b, log);
    k.b.map.sight.zoom = f64::from(level);
    assert!(k.b.streets.is_on());
    k.quiet();
    let kept = k.log.lock().unwrap().iter().filter(|a| urls.contains(&a.url)).count();
    assert_eq!(kept, 0);
}

#[test]
fn turning_it_off_is_at_once_and_leaves_nothing() {
    let mut k = desk(vec2(1360.0, 860.0), None);
    k.turn_on();
    k.quiet();
    let folder = k.home.join("config/street-map");
    assert!(fs::read_dir(&folder).unwrap().count() > 0);
    k.b.act(crate::bars::street_act(false));
    let n = k.asked();
    for _ in 0..3 { k.b.act(Act::MapZoom(1.0)); k.s.rest(&mut k.b); }
    assert_eq!((k.quiet(), folder.exists(), k.says(CREDIT)), (n, false, false));
    // Also after the next start.
    k.b = start(&k.s, &k.d, &k.home, no_web());
    k.quiet();
    assert!(!k.b.streets.is_on());
}

#[test]
fn trouble_is_said_and_the_built_in_map_stays() {
    for (t, words) in [(Trouble::Failed, "The street map can't be reached"), (Trouble::Refused, "OpenStreetMap asked us to wait")] {
        let mut k = desk(vec2(1360.0, 860.0), Some(t));
        k.turn_on();
        let n = k.quiet();
        assert!(k.says(words) && k.says(CREDIT) && n <= 2, "{n} questions");
    }
}

#[test]
fn the_credit_shows_in_a_small_window_and_nothing_is_asked_in_other_views() {
    let mut k = desk(vec2(820.0, 560.0), None);
    k.turn_on();
    k.quiet();
    let t = k.s.rest(&mut k.b);
    let c = t.iter().find(|t| t.text == CREDIT).unwrap();
    assert!(c.clip.contains_rect(c.at) && t.iter().filter(|o| o.text != CREDIT && !o.text.is_empty() && o.clip.intersects(o.at)).all(|o| !o.at.intersects(c.at)), "in plain sight");
    k.b.act(Act::View(View::List));
    let n = k.quiet();
    k.b.act(Act::MapZoom(3.0));
    assert_eq!(k.quiet(), n);
}
