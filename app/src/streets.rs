//! The street map from the internet. Off until the person turns it on, and nothing
//! here asks for anything before that. This is the only part of BridgeCraft that
//! uses the network.
//!
//! It follows OpenStreetMap's rules for its map pictures, at
//! operations.osmfoundation.org/policies/tiles: we say who we are, keep pictures as
//! long as we are told to, and only ask for what is in view. Whatever comes back
//! could be from anyone, so its size, kind and dimensions are checked first.
use crate::squares::Squares;
use bridgecraft_core::map::Tile;
use bridgecraft_core::{files, fsutil};
use eframe::egui::{self, ColorImage};
use image::ImageDecoder;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

const SERVER: &str = "https://tile.openstreetmap.org";
const WHO_WE_ARE: &str = concat!("BridgeCraft/", env!("CARGO_PKG_VERSION"), " (+https://github.com/jasonsutter87/bridgecraft)");
pub const CREDIT: (&str, &str) = ("© OpenStreetMap contributors", "https://www.openstreetmap.org/copyright");
pub const REPORT: (&str, &str) = ("Report a map issue", "https://www.openstreetmap.org/fixthemap");

/// As many requests at once.
const WORKERS: usize = 2;
/// The side of a picture, in pixels, and the most bytes it may have. Real ones are far smaller.
const SIDE: u32 = 256;
const MOST_BYTES: u64 = 1024 * 1024;
const LONGEST: Duration = Duration::from_secs(20);
const DAY: u64 = 24 * 60 * 60;
/// How much is kept on the disk, and how much is left after tidying up.
const MOST_KEPT: u64 = 100 * 1024 * 1024;
const TIDY_TO: u64 = 80 * 1024 * 1024;

/// One question to the server. The last two come from its last answer, if we have that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asked { pub url: String, pub etag: String, pub modified: String }
/// What came back. Without a body, the picture we have is still right.
#[derive(Clone, Debug, Default)]
pub struct Answer { pub body: Option<Vec<u8>>, pub etag: String, pub modified: String, pub cache_control: String, pub age: String }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble { Failed, Refused }
/// Asks the internet. Tests bring their own.
pub type Web = Arc<dyn Fn(&Asked) -> Result<Answer, Trouble> + Send + Sync>;

/// Nothing happens until the first question.
pub fn internet() -> Web {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    Arc::new(|a| {
        let mut q = AGENT.get_or_init(agent).get(&a.url);
        for (name, value) in [("If-None-Match", &a.etag), ("If-Modified-Since", &a.modified)] { if !value.is_empty() { q = q.header(name, value) } }
        let mut r = q.call().map_err(|_| Trouble::Failed)?;
        let body = match r.status().as_u16() {
            200 => Some(r.body_mut().with_config().limit(MOST_BYTES).read_to_vec().map_err(|_| Trouble::Failed)?),
            304 => None,
            403 | 418 | 429 => return Err(Trouble::Refused),
            _ => return Err(Trouble::Failed),
        };
        let said = |name: &str| r.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
        Ok(Answer { body, etag: said("etag"), modified: said("last-modified"), cache_control: said("cache-control"), age: said("age") })
    })
}

fn agent() -> ureq::Agent {
    let trusted: Vec<_> = rustls_native_certs::load_native_certs().certs.iter().map(|c| ureq::tls::Certificate::from_der(c).to_owned()).collect();
    // Set aside by its makers for having no post-quantum keys. That guards secrets for
    // decades; these are public maps, and the other choice is a large library in C.
    #[allow(deprecated)]
    let locks = rustls::crypto::ring::default_provider();
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(&trusted))
        .unversioned_rustls_crypto_provider(Arc::new(locks)).build();
    ureq::Agent::config_builder().tls_config(tls).https_only(true).max_redirects(0).http_status_as_error(false)
        .timeout_global(Some(LONGEST)).timeout_connect(Some(LONGEST / 2)).user_agent(WHO_WE_ARE).accept("image/png")
        .max_idle_connections_per_host(WORKERS).build().new_agent()
}

/// How long an answer may be used without asking again. None if it mustn't be kept.
fn keep_for(a: &Answer) -> Option<u64> {
    // At least an hour whatever it says, so that an odd answer can't make us ask all the time.
    const LEAST: u64 = 60 * 60;
    if a.cache_control.split(',').any(|p| p.trim().eq_ignore_ascii_case("no-store")) { return None }
    let most_age = a.cache_control.split(',').find_map(|p| p.trim().strip_prefix("max-age=")?.parse::<u64>().ok());
    let age = a.age.trim().parse::<u64>().unwrap_or(0);
    Some(most_age.map_or(7 * DAY, |m| m.saturating_sub(age).clamp(LEAST, 30 * DAY)))
}

fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }

/// A picture on the disk: until when it is fresh, what the server called it, and its bytes.
struct Kept { until: u64, etag: String, modified: String, png: Vec<u8> }

/// Pictures that were fetched, in a folder of our own. They tell where someone
/// looked, so only this user can read them, and turning the map off deletes them.
/// A folder that is a link to somewhere else isn't ours, so then nothing is kept.
struct Shelf { folder: PathBuf, consent: PathBuf, open: Mutex<bool>, writes: AtomicU32 }

impl Shelf {
    fn new(config: &Path) -> Shelf { Shelf { folder: config.join("street-map"), consent: consent(config), open: Mutex::new(true), writes: AtomicU32::new(0) } }

    /// Makes the folder if need be. One that is there already gets the right access again.
    fn prepare(&self) {
        let _ = fs::create_dir(&self.folder);
        if is_real_folder(&self.folder) { fsutil::close_to_others(&self.folder) }
    }

    /// Whether the person's yes still stands. Another window can have taken it back.
    fn is_allowed(&self) -> bool { *self.open.lock().unwrap() && self.consent.is_file() }

    fn file(&self, t: Tile) -> PathBuf { self.folder.join(format!("{}-{}-{}", t.level, t.x, t.y)) }

    fn get(&self, t: Tile) -> Option<Kept> {
        const HEAD: u64 = 1024;
        let file = self.file(t);
        if !is_real_folder(&self.folder) || !is_real_file(&file) { return None }
        let b = files::read(&file, MOST_BYTES + HEAD).ok()?;
        let end = b.iter().position(|c| *c == b'\n')?;
        let head = std::str::from_utf8(&b[..end]).ok()?;
        let [until, etag, modified] = head.split('\t').collect::<Vec<_>>().try_into().ok()?;
        // No clock is a month ahead: this one was changed, or the file was.
        let until = until.parse().ok().filter(|u| *u <= now() + 30 * DAY)?;
        Some(Kept { until, etag: plain(etag), modified: plain(modified), png: b[end + 1..].to_vec() })
    }

    fn put(&self, t: Tile, k: &Kept) {
        const OFTEN: u32 = 200;
        let open = self.open.lock().unwrap();
        if !*open || !self.consent.is_file() || !is_real_folder(&self.folder) { return }
        let file = self.file(t);
        if fsutil::is_taken(&file) && !is_real_file(&file) { return }
        let head = format!("{}\t{}\t{}\n", k.until, plain(&k.etag), plain(&k.modified));
        let _ = fsutil::replace_private(&file, &[head.as_bytes(), &k.png].concat());
        if self.writes.fetch_add(1, Ordering::SeqCst).is_multiple_of(OFTEN) { self.tidy(MOST_KEPT, TIDY_TO) }
    }

    /// Forgets one that mustn't be kept any longer.
    fn forget(&self, t: Tile) {
        let file = self.file(t);
        if is_real_folder(&self.folder) && is_real_file(&file) { let _ = fs::remove_file(file); }
    }

    /// The pictures we made, and nothing else that may be there: when they are from, how large, and where.
    fn ours(&self, also: fn(&str) -> bool) -> Vec<(SystemTime, u64, PathBuf)> {
        if !is_real_folder(&self.folder) { return vec![] }
        // These say what is in the folder, never what a link in it leads to.
        fs::read_dir(&self.folder).into_iter().flatten().flatten().filter(|f| f.file_name().to_str().is_some_and(|n| is_square(n) || also(n)))
            .filter_map(|f| { let m = f.metadata().ok().filter(fs::Metadata::is_file)?; Some((m.modified().unwrap_or(UNIX_EPOCH), m.len(), f.path())) }).collect()
    }

    /// Deletes the oldest pictures once there are too many.
    fn tidy(&self, most: u64, to: u64) {
        let mut all = self.ours(|_| false);
        let mut total: u64 = all.iter().map(|f| f.1).sum();
        if total <= most { return }
        all.sort();
        for (_, size, path) in all { if total > to && fs::remove_file(path).is_ok() { total -= size } }
    }

    /// Keeps nothing from now on, and deletes what there is.
    fn close(&self) -> io::Result<()> {
        *self.open.lock().unwrap() = false;
        // A save that was cut short leaves a file as well.
        let unfinished = |n: &str| n.starts_with(".bridgecraft-") && n.ends_with(".tmp");
        // Another window may still add one, until the folder is gone.
        for _ in 0..3 {
            // One that can't even be listed may still hold some.
            if is_real_folder(&self.folder) { fs::read_dir(&self.folder).map(drop).or_else(missing_is_fine)? }
            for (_, _, file) in self.ours(unfinished) { fs::remove_file(file).or_else(missing_is_fine)? }
            if !is_real_folder(&self.folder) || fs::remove_dir(&self.folder).is_ok() { break }
        }
        Ok(())
    }
}

/// Not a link to one. On Windows, a junction counts as a link too.
fn is_real_folder(p: &Path) -> bool { p.symlink_metadata().is_ok_and(|m| m.is_dir()) }
fn is_real_file(p: &Path) -> bool { p.symlink_metadata().is_ok_and(|m| m.is_file()) }

/// Whether this is a name that `Shelf::file` gives.
fn is_square(name: &str) -> bool {
    let n: Vec<u32> = name.split('-').filter_map(|n| n.parse().ok()).collect();
    let [level, x, y] = n[..] else { return false };
    level <= bridgecraft_core::map::MOST_ZOOM as u32 && x < 1 << level && y < 1 << level && name == format!("{level}-{x}-{y}")
}

/// What a server calls its picture is sent back to it, so it must fit in one line.
fn plain(s: &str) -> String { if s.len() <= 200 && s.bytes().all(|b| (0x20..0x7F).contains(&b)) { s.into() } else { String::new() } }

fn missing_is_fine(e: io::Error) -> io::Result<()> { if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) } }

/// Only a PNG of exactly the right size.
fn decode(png: &[u8]) -> Option<ColorImage> {
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(SIDE), Some(SIDE), Some(4 * MOST_BYTES));
    let d = image::codecs::png::PngDecoder::with_limits(io::Cursor::new(png), limits).ok()?;
    if d.dimensions() != (SIDE, SIDE) { return None }
    let rgb = image::DynamicImage::from_decoder(d).ok()?.to_rgb8();
    Some(ColorImage::from_rgb([SIDE as usize; 2], rgb.as_raw()))
}

/// Gets one picture: from the disk while it is fresh, and else from the server.
struct Source { shelf: Arc<Shelf>, web: Web, rest_until: Mutex<Option<Instant>>, trouble: Arc<Mutex<Option<Trouble>>> }

impl Source {
    fn picture(&self, t: Tile) -> Option<ColorImage> {
        let had = self.shelf.get(t);
        if let Some(k) = had.as_ref().filter(|k| k.until > now()) { if let Some(p) = decode(&k.png) { return Some(p) } }
        // An old picture is better than none, should the server not answer.
        self.fetch(t, had.as_ref()).or_else(|| decode(&had?.png))
    }

    fn fetch(&self, t: Tile, had: Option<&Kept>) -> Option<ColorImage> {
        if self.rest_until.lock().unwrap().is_some_and(|r| Instant::now() < r) { return None }
        // Ask whether ours is still right, but only if it can be used.
        let had = had.filter(|k| decode(&k.png).is_some());
        let asked = Asked { url: format!("{SERVER}/{}/{}/{}.png", t.level, t.x, t.y), etag: had.map_or(String::new(), |k| k.etag.clone()), modified: had.map_or(String::new(), |k| k.modified.clone()) };
        // The last thing before asking. Once a question is on its way, it can't be taken back.
        if !self.shelf.is_allowed() { return None }
        let answer = (self.web)(&asked);
        let good = answer.and_then(|a| {
            let png = a.body.clone().or(had.map(|k| k.png.clone())).ok_or(Trouble::Failed)?;
            let picture = decode(&png).ok_or(Trouble::Failed)?;
            Ok((picture, keep_for(&a).map(|k| Kept { until: now() + k, etag: a.etag, modified: a.modified, png })))
        });
        match good {
            Ok((picture, k)) => { *self.trouble.lock().unwrap() = None; match k { Some(k) => self.shelf.put(t, &k), None => self.shelf.forget(t) } Some(picture) }
            Err(e) => {
                // Leave it alone for a while, and for longer if it asked us to.
                let rest = Duration::from_secs(if e == Trouble::Refused { 15 * 60 } else { 30 });
                *self.rest_until.lock().unwrap() = Some(Instant::now() + rest);
                *self.trouble.lock().unwrap() = Some(e);
                None
            }
        }
    }
}

struct On { squares: Squares, shelf: Arc<Shelf>, trouble: Arc<Mutex<Option<Trouble>>> }

pub struct Streets { web: Web, config: PathBuf, on: Option<On> }

/// There when the person said yes. It holds nothing.
fn consent(config: &Path) -> PathBuf { config.join("street-map-allowed") }

impl Streets {
    pub fn new(ctx: &egui::Context, config: PathBuf, web: Web) -> Streets {
        let mut s = Streets { web, config, on: None };
        if consent(&s.config).is_file() { s.on = Some(s.start(ctx)) }
        // Left behind when turning it off didn't quite work, or by an older copy of the settings.
        else { let _ = Shelf::new(&s.config).close(); }
        s
    }

    fn start(&self, ctx: &egui::Context) -> On {
        let shelf = Arc::new(Shelf::new(&self.config));
        shelf.prepare();
        let trouble = Arc::new(Mutex::new(None));
        let source = Source { shelf: shelf.clone(), web: self.web.clone(), rest_until: Mutex::new(None), trouble: trouble.clone() };
        On { squares: Squares::new(ctx, WORKERS, move |t| source.picture(t)), shelf, trouble }
    }

    /// On in this window, unless another one took back the yes. One that is off
    /// stays off until it is turned on here, or until the next start.
    pub fn is_on(&self) -> bool { self.on.as_ref().is_some_and(|o| o.shelf.is_allowed()) }

    /// Remembers the choice. Off also deletes the pictures that were kept. If that
    /// doesn't work, this says what is true now.
    pub fn turn(&mut self, ctx: &egui::Context, on: bool) -> Result<(), String> {
        let file = consent(&self.config);
        if on {
            if !self.is_on() { self.on = None }
            fs::create_dir_all(&self.config).and_then(|_| fsutil::replace(&file, b"")).map_err(|e| format!("Couldn't turn the street map on: {e}"))?;
            if self.on.is_none() { self.on = Some(self.start(ctx)) }
            return Ok(());
        }
        // The pictures first: they should go even if the choice can't be saved.
        let shelf = self.on.take().map_or_else(|| Arc::new(Shelf::new(&self.config)), |o| o.shelf);
        let emptied = shelf.close();
        fs::remove_file(file).or_else(missing_is_fine).map_err(|e| format!("The street map is off in this window only. That couldn't be saved, so it is still on in others and after the next start: {e}"))?;
        // Until now, another window could still keep some.
        emptied.and_then(|_| shelf.close()).map_err(|e| format!("The street map is off, but some of its pictures couldn't be deleted: {e}"))
    }

    pub fn squares(&mut self) -> Option<&mut Squares> {
        if !self.is_on() { self.on = None }
        self.on.as_mut().map(|o| &mut o.squares)
    }
    /// Nothing is in view now, so nothing more is asked for.
    pub fn rest(&self) { if let Some(o) = &self.on { o.squares.rest() } }
    pub fn trouble(&self) -> Option<Trouble> { self.on.as_ref().and_then(|o| *o.trouble.lock().unwrap()) }
}

/// The one level whose pictures are neither enlarged nor shrunk much.
pub fn level(zoom: f64) -> u8 { zoom.round().clamp(0.0, bridgecraft_core::map::MOST_ZOOM) as u8 }

#[cfg(test)]
mod tests {
    use super::*;
    const T: Tile = Tile { level: 3, x: 1, y: 2 };

    fn png(w: u32, h: u32, red: u8) -> Vec<u8> {
        let mut b = io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(w, h, image::Rgb([red, 0, 0])).write_to(&mut b, image::ImageFormat::Png).unwrap();
        b.into_inner()
    }
    type Log = Arc<Mutex<Vec<Asked>>>;
    /// A server that gives these answers in turn.
    fn source(config: &Path, answers: Vec<Result<Answer, Trouble>>) -> (Source, Log) {
        let (log, answers) = (Log::default(), Mutex::new(answers.into_iter()));
        let seen = log.clone();
        let web: Web = Arc::new(move |a| { seen.lock().unwrap().push(a.clone()); answers.lock().unwrap().next().expect("one question too many") });
        fs::write(consent(config), "").unwrap();
        let shelf = Arc::new(Shelf::new(config));
        shelf.prepare();
        (Source { shelf, web, rest_until: Mutex::new(None), trouble: Default::default() }, log)
    }
    fn answer(body: Option<Vec<u8>>, cache_control: &str) -> Result<Answer, Trouble> {
        Ok(Answer { body, etag: "\"abc\"".into(), modified: "Mon, 01 Jan 2024 00:00:00 GMT".into(), cache_control: cache_control.into(), age: String::new() })
    }
    fn red(p: Option<ColorImage>) -> Option<u8> { p.map(|p| p.pixels()[0].r()) }

    #[test]
    fn a_picture_is_kept_and_asked_about_once_it_is_old() {
        let d = tempfile::tempdir().unwrap();
        let (s, log) = source(d.path(), vec![answer(Some(png(256, 256, 10)), "max-age=600000"), answer(None, "max-age=600000"), answer(Some(png(256, 256, 20)), "")]);
        assert_eq!([red(s.picture(T)), red(s.picture(T))], [Some(10); 2]);
        assert_eq!(*log.lock().unwrap(), [Asked { url: "https://tile.openstreetmap.org/3/1/2.png".into(), ..Default::default() }]);
        let age = || { let k = s.shelf.get(T).unwrap(); s.shelf.put(T, &Kept { until: 1, ..k }) };
        age();
        assert_eq!([red(s.picture(T)), red(s.picture(T))], [Some(10); 2], "still right, so the same picture");
        let asked = log.lock().unwrap().clone();
        assert_eq!((asked.len(), asked[1].etag.as_str(), asked[1].modified.as_str()), (2, "\"abc\"", "Mon, 01 Jan 2024 00:00:00 GMT"));
        age();
        assert_eq!([red(s.picture(T)), red(s.picture(T))], [Some(20); 2]);
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; assert_eq!(fs::metadata(s.shelf.file(T)).unwrap().permissions().mode() & 0o077, 0, "only for this user"); }
    }

    #[test]
    fn trouble_gives_the_server_a_rest() {
        let d = tempfile::tempdir().unwrap();
        for (e, least) in [(Trouble::Failed, 20), (Trouble::Refused, 600)] {
            let (s, log) = source(d.path(), vec![Err(e)]);
            for _ in 0..3 { assert!(s.picture(T).is_none()) }
            assert_eq!((log.lock().unwrap().len(), *s.trouble.lock().unwrap()), (1, Some(e)));
            assert!(s.rest_until.lock().unwrap().unwrap() > Instant::now() + Duration::from_secs(least));
        }
        // What we have is shown meanwhile, though it is old.
        let (s, _) = source(d.path(), vec![Err(Trouble::Failed)]);
        s.shelf.put(T, &Kept { until: 1, etag: String::new(), modified: String::new(), png: png(256, 256, 7) });
        assert_eq!(red(s.picture(T)), Some(7));
    }

    #[test]
    fn strange_answers_are_not_used_or_kept() {
        let d = tempfile::tempdir().unwrap();
        let mut cut = png(256, 256, 1);
        cut.truncate(60);
        // A header that promises far more than is there.
        let mut huge = png(256, 256, 1);
        huge[16..24].copy_from_slice(&[0, 1, 0, 0, 0, 1, 0, 0]);
        for b in [vec![], b"<html>".to_vec(), png(255, 256, 1), png(512, 512, 1), cut, huge] {
            let (s, _) = source(d.path(), vec![answer(Some(b), "")]);
            assert!(s.picture(T).is_none() && !s.shelf.file(T).exists());
        }
        let (s, _) = source(d.path(), vec![answer(None, "")]);
        assert!(s.picture(T).is_none(), "nothing changed, says the server, but we have nothing");
        // Neither are strange files.
        for b in [&b""[..], b"\n", b"x\ty\tz\nabc", b"99999999999999\t\t\nabc", b"1\ta\n", &[0xFF; 90]] {
            fs::write(s.shelf.file(T), b).unwrap();
            assert!(s.picture(T).is_none());
        }
        assert_eq!((plain("a\r\nX: y"), plain(&"a".repeat(300)), plain("W/\"é\"")), Default::default(), "can't add lines to a question");
    }

    #[test]
    fn what_must_not_be_kept_is_only_shown() {
        let d = tempfile::tempdir().unwrap();
        let (s, _) = source(d.path(), vec![answer(Some(png(256, 256, 1)), "max-age=9000, No-Store"), answer(Some(png(256, 256, 2)), "max-age=9000"), answer(None, "no-store")]);
        assert!(red(s.picture(T)) == Some(1) && !s.shelf.file(T).exists());
        assert!(red(s.picture(T)) == Some(2) && s.shelf.file(T).exists());
        s.shelf.put(T, &Kept { until: 1, ..s.shelf.get(T).unwrap() });
        assert!(red(s.picture(T)) == Some(2) && !s.shelf.file(T).exists(), "nor any longer");
    }

    #[test]
    fn it_is_kept_as_long_as_the_server_says() {
        let a = |c: &str, age: &str| keep_for(&Answer { cache_control: c.into(), age: age.into(), ..Default::default() });
        assert_eq!([a("max-age=90000, stale-while-revalidate=604800", ""), a("public, max-age=90000", "80000"), a("", ""), a("max-age=x", ""), a("no-store", ""), a("max-age=0", ""), a("max-age=99999999999", "")],
            [Some(90000), Some(10000), Some(7 * DAY), Some(7 * DAY), None, Some(3600), Some(30 * DAY)]);
    }

    #[test]
    fn the_oldest_pictures_go_first() {
        let d = tempfile::tempdir().unwrap();
        let (s, _) = source(d.path(), vec![]);
        let square = |n: u64| s.shelf.file(Tile { level: 9, x: n as u32, y: 0 });
        let old = |p: &Path, n: u64| {
            fs::write(p, [0; 100]).unwrap();
            fs::File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1000 + n)).unwrap();
        };
        for n in 0..10 { old(&square(n), n) }
        // Older still, but not ours.
        let others = ["notes.txt", "9-600-0", "9-1", "09-1-1", "9-1-1.png"].map(|n| s.shelf.folder.join(n));
        for p in &others { old(p, 0) }
        s.shelf.tidy(1000, 500);
        assert!((0..10).all(|n| square(n).exists()), "just enough");
        s.shelf.tidy(999, 500);
        assert!(!square(4).exists() && square(5).exists());
        fs::write(s.shelf.folder.join(".bridgecraft-1-1.tmp"), "").unwrap();
        s.shelf.close().unwrap();
        s.shelf.put(T, &Kept { until: 1, etag: String::new(), modified: String::new(), png: vec![] });
        assert_eq!(fs::read_dir(&s.shelf.folder).unwrap().count(), others.len(), "off is off, and only ours are gone");
        assert!(others.iter().all(|p| p.exists()) && s.picture(T).is_none());
    }

    /// Makes a link to a folder, as any user may.
    fn link_folder(to: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, link).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).args([link, to]).status().unwrap().success());
    }

    #[test]
    fn a_folder_that_is_a_link_is_left_alone() {
        let (d, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let theirs = elsewhere.path().join("3-1-2");
        fs::write(&theirs, "theirs").unwrap();
        link_folder(elsewhere.path(), &d.path().join("street-map"));
        #[cfg(unix)]
        let mode = || { use std::os::unix::fs::PermissionsExt; fs::metadata(elsewhere.path()).unwrap().permissions().mode() };
        #[cfg(unix)]
        fs::set_permissions(elsewhere.path(), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let (s, log) = source(d.path(), vec![answer(Some(png(256, 256, 1)), ""), answer(Some(png(256, 256, 1)), "no-store")]);
        for _ in 0..2 { assert_eq!(red(s.picture(T)), Some(1), "the map works, and nothing is kept") }
        s.shelf.tidy(0, 0);
        s.shelf.close().unwrap();
        assert_eq!((log.lock().unwrap().len(), fs::read_dir(elsewhere.path()).unwrap().count(), fs::read_to_string(&theirs).unwrap().as_str()), (2, 1, "theirs"));
        #[cfg(unix)]
        assert_eq!(mode() & 0o777, 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_that_is_a_link_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let (s, _) = source(d.path(), vec![answer(Some(png(256, 256, 1)), "")]);
        let theirs = d.path().join("theirs");
        fs::write(&theirs, "theirs").unwrap();
        std::os::unix::fs::symlink(&theirs, s.shelf.file(T)).unwrap();
        assert_eq!(red(s.picture(T)), Some(1));
        s.shelf.tidy(0, 0);
        s.shelf.close().unwrap();
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "theirs");
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_list_the_folder() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let folder = d.path().join("street-map");
        // Also one from before that was open to others.
        for before in [None, Some(0o755)] {
            if let Some(m) = before { fs::set_permissions(&folder, fs::Permissions::from_mode(m)).unwrap() }
            source(d.path(), vec![]);
            assert_eq!(fs::metadata(&folder).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn a_yes_taken_back_elsewhere_counts_at_once() {
        let d = tempfile::tempdir().unwrap();
        let (s, log) = source(d.path(), vec![answer(Some(png(256, 256, 1)), "")]);
        s.picture(T);
        fs::remove_file(consent(d.path())).unwrap();
        fs::remove_file(s.shelf.file(T)).unwrap();
        assert!(s.picture(T).is_none() && log.lock().unwrap().len() == 1);
        s.shelf.put(T, &Kept { until: 1, etag: String::new(), modified: String::new(), png: vec![] });
        assert!(!s.shelf.file(T).exists(), "and nothing more is kept");
    }

    /// The real question, except that nothing is sent: an address without HTTPS is refused before.
    #[test]
    fn only_https_is_used() {
        assert_eq!(internet()(&Asked { url: "http://127.0.0.1:1/".into(), ..Default::default() }).unwrap_err(), Trouble::Failed);
        assert!(matches!(agent().get("http://127.0.0.1:1/").call(), Err(ureq::Error::RequireHttpsOnly(_))));
        assert!(SERVER.starts_with("https://"));
    }

    #[test]
    fn nothing_else_in_the_app_uses_the_network() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for part in ["core/src", "core/src/meta", "app/src", "mcp/src"] {
            for f in fs::read_dir(root.join(part)).unwrap().flatten().map(|f| f.path()).filter(|f| f.is_file() && !f.ends_with("streets.rs")) {
                let text = fs::read_to_string(&f).unwrap();
                for way in ["ureq", "TcpStream", "UdpSocket", "to_socket_addrs", "rustls"] { assert!(!text.contains(way), "{way} in {}", f.display()) }
            }
        }
    }
}
