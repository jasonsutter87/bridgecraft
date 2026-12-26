//! Turns a file into pixels: our own decoders first, then the system's.
use crate::entry::{ext_of, Kind};
use crate::files;
use crate::icons::Session;
use image::codecs::jpeg::JpegEncoder;
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::{self, BufReader};
use std::path::Path;
#[cfg(target_os = "macos")]
use {
    crate::icons::memory_of,
    std::collections::BTreeMap, std::io::Read, std::os::unix::process::ExitStatusExt, std::path::PathBuf, std::process::{Command, Stdio},
    std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex}, std::time::{Duration, Instant, SystemTime},
};

pub fn can_show(kind: Kind) -> bool { matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) }
/// Windows also makes thumbnails of videos.
pub fn has_thumbnail(kind: Kind) -> bool { can_show(kind) || (cfg!(windows) && kind == Kind::Video) }

/// The picture as it should be seen, no wider or higher than `side`.
pub fn decode(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
    match decode_ourselves(path, side) { Ours::Done(img) => img, Ours::AskSystem => decode_by_system(session, path, side) }
}

/// Asked for as a `side`: as large as the picture itself is.
pub const OWN_SIZE: u32 = u32::MAX;
/// Even then no larger than this many pixels, which take 600 MB.
const MOST_AT_ONCE: u64 = 150_000_000;

fn sized(img: DynamicImage, side: u32) -> RgbaImage {
    let (w, h) = (img.width() as u64, img.height() as u64);
    if side != OWN_SIZE { return img.thumbnail(side, side).to_rgba8() }
    if w * h <= MOST_AT_ONCE { return img.into_rgba8() }
    let k = (MOST_AT_ONCE as f64 / (w * h) as f64).sqrt();
    img.thumbnail((w as f64 * k) as u32, (h as f64 * k) as u32).to_rgba8()
}

/// What came of trying our own decoders.
pub enum Ours { Done(Option<RgbaImage>), AskSystem }

/// The quick part: never waits for another program.
pub fn decode_ourselves(path: &Path, side: u32) -> Ours {
    // Before anything opens it, and whatever its name says it is.
    let Ok(size) = pixels(path) else { return Ours::Done(None) };
    if size.is_some_and(|n| n > MOST_PIXELS) { return Ours::Done(None) }
    // To see a RAW photo's own pixels, it has to be developed.
    if Kind::of(path) == Kind::Raw && side != OWN_SIZE {
        if let Some(img) = crate::embedded::preview(path, side) { return Ours::Done(Some(sized(turned(img, path), side))) }
    }
    let ours = Kind::of(path) == Kind::Image && !matches!(ext_of(path).as_str(), "heic" | "avif" | "jxl" | "svg" | "exr" | "hdr");
    let own = if ours { open(path) } else { Err(Why::Unreadable) };
    match own {
        Ok(img) => Ours::Done(Some(sized(img, side))),
        Err(Why::TooLarge) => Ours::Done(None),
        Err(Why::Unreadable) => Ours::AskSystem,
    }
}

/// Windows may enlarge what it has to the size it is asked for.
const MOST_FROM_SYSTEM: u32 = 8192;

/// For what our own decoders can't read. This can take many seconds.
pub fn decode_by_system(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
    if files::is_online_only(path) { return None }
    let img = mac_converter(path, side).or_else(|| session.thumbnail(path, side.min(MOST_FROM_SYSTEM)).map(DynamicImage::from))?;
    Some(sized(turned(img, path), side))
}

/// As the `.xmp` file beside a RAW photo asks for.
fn turned(img: DynamicImage, path: &Path) -> DynamicImage {
    match crate::meta::turn::beside(path) { 1 => img.rotate90(), 2 => img.rotate180(), 3 => img.rotate270(), _ => img }
}

/// How many pixels a file claims to have, going by what is in it. `None` if
/// it doesn't say in a way we know, as with most RAW photos.
pub fn pixels(path: &Path) -> io::Result<Option<u64>> {
    let size = imagesize::reader_size(BufReader::new(files::open(path)?)).ok();
    Ok(size.map(|s| (s.width as u64).saturating_mul(s.height as u64)))
}

/// A JPEG of at most `most` bytes: smaller if need be. See-through parts become white.
pub fn jpeg(mut img: RgbaImage, most: usize) -> Result<Vec<u8>, String> {
    const QUALITY: u8 = 85;
    loop {
        let flat = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
            let [r, g, b, a] = img.get_pixel(x, y).0.map(u32::from);
            image::Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8))
        });
        let mut out = vec![];
        flat.write_with_encoder(JpegEncoder::new_with_quality(&mut out, QUALITY)).map_err(|e| e.to_string())?;
        if out.len() <= most { return Ok(out) }
        let side = img.width().max(img.height()) * 3 / 4;
        if side == 0 { return Err("the picture can't be made small enough".into()) }
        img = DynamicImage::from(img).thumbnail(side, side).to_rgba8();
    }
}

/// A small file can claim to be a huge picture. Past either of these, we don't try.
/// A page has far less room than a program.
const MOST_PIXELS: u64 = if cfg!(target_arch = "wasm32") { 100_000_000 } else { 500_000_000 };
const MOST_BYTES: u64 = if cfg!(target_arch = "wasm32") { 512 << 20 } else { 2 << 30 };

enum Why { TooLarge, Unreadable }

fn open(path: &Path) -> Result<DynamicImage, Why> {
    let file = files::open(path).map_err(|_| Why::Unreadable)?;
    // Some decoders read all of it first.
    if file.metadata().is_ok_and(|m| m.len() > files::LARGEST) { return Err(Why::TooLarge) }
    let known = ImageReader::new(BufReader::new(file)).with_guessed_format().map_err(|_| Why::Unreadable)?;
    let mut d = known.into_decoder().map_err(|_| Why::Unreadable)?;
    if d.total_bytes() > MOST_BYTES { return Err(Why::TooLarge) }
    let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).map_err(|_| Why::Unreadable)?;
    img.apply_orientation(turn);
    Ok(img)
}

/// On a Mac, RAW, layered and HEIC files go through its own image converter.
#[cfg(target_os = "macos")]
fn mac_converter(path: &Path, side: u32) -> Option<DynamicImage> {
    use std::os::unix::fs::PermissionsExt;
    let version = version(path)?;
    if STOPPED.lock().unwrap().get(path) == Some(&version) { return None }
    // A new folder with a name nobody can guess, that only we can use.
    let only_us = std::fs::Permissions::from_mode(0o700);
    let place = tempfile::Builder::new().prefix("bridgecraft-").permissions(only_us).tempdir().ok()?;
    let made = place.path().join("picture.png");
    let mut sips = Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "png"]);
    if side != OWN_SIZE { sips.args(["-Z", &side.to_string()]); }
    sips.arg(path).arg("--out").arg(&made);
    let time = longest(path);
    match within(limit_work(&mut sips, time), time, MOST_MEMORY) {
        End::Worked => open(&made).ok(),
        End::Failed => None,
        End::Stopped => { STOPPED.lock().unwrap().insert(path.into(), version); None }
    }
}

/// Files whose conversion had to be stopped, as they were then. Trying the same
/// file again, perhaps at another size, would only take as long again.
#[cfg(target_os = "macos")]
static STOPPED: Mutex<BTreeMap<PathBuf, Version>> = Mutex::new(BTreeMap::new());
#[cfg(target_os = "macos")]
type Version = (u64, SystemTime);
#[cfg(target_os = "macos")]
fn version(path: &Path) -> Option<Version> { let m = path.metadata().ok()?; Some((m.len(), m.modified().ok()?)) }

/// Lets files be tried again that took too long before.
pub fn try_all_again() {
    #[cfg(target_os = "macos")]
    STOPPED.lock().unwrap().clear();
}

/// Set once, when the program is about to end.
#[cfg(target_os = "macos")]
static ENDING: AtomicBool = AtomicBool::new(false);

/// Ends the converter, if it is at work, and starts no more. Call this when the
/// program ends: otherwise the converter would go on by itself until its own limit.
pub fn stop_converting() {
    #[cfg(target_os = "macos")]
    {
        ENDING.store(true, SeqCst);
        // Whoever holds this is stopping the converter now. That takes a moment, but a dead disk can take forever.
        let start = Instant::now();
        while TURN.try_lock().is_err() && start.elapsed() < Duration::from_secs(1) { std::thread::sleep(Duration::from_millis(5)) }
    }
}
#[cfg(not(target_os = "macos"))]
fn mac_converter(_: &Path, _: u32) -> Option<DynamicImage> { None }

/// Large RAW photos take a few seconds, and more from a slow disk.
#[cfg(target_os = "macos")]
const LONGEST: Duration = Duration::from_secs(30);
/// Drawings are quick unless they are made to be slow.
#[cfg(target_os = "macos")]
const LONGEST_SVG: Duration = Duration::from_secs(5);

#[cfg(target_os = "macos")]
fn longest(path: &Path) -> Duration { if is_svg(path) { LONGEST_SVG } else { LONGEST } }

/// Whatever its name says, as the converter goes by what is in a file too. An SVG
/// is XML, which starts with `<`, perhaps after a mark for the kind of text and some space.
#[cfg(target_os = "macos")]
fn is_svg(path: &Path) -> bool {
    let mut b = vec![];
    let _ = files::open(path).and_then(|f| f.take(4096).read_to_end(&mut b));
    ext_of(path) == "svg" || b.into_iter().find(|c| !matches!(c, 0 | 0xEF | 0xBB | 0xBF | 0xFE | 0xFF) && !c.is_ascii_whitespace()) == Some(b'<')
}

/// Not every format says how large its picture is before it is opened. A RAW photo
/// of 150 megapixels needs just under this much, and one of 100 about 1.4 GB.
#[cfg(target_os = "macos")]
const MOST_MEMORY: u64 = 2 << 30;

#[cfg(target_os = "macos")]
#[derive(Debug, PartialEq)]
enum End { Worked, Failed, Stopped }

/// Held while the converter works.
#[cfg(target_os = "macos")]
static TURN: Mutex<()> = Mutex::new(());

/// Has the system itself stop a program after this much processor time. That works
/// even when we have crashed and nobody watches it any more.
#[cfg(target_os = "macos")]
fn limit_work(program: &mut Command, time: Duration) -> &mut Command {
    use std::os::unix::process::CommandExt;
    let most = libc::rlimit { rlim_cur: time.as_secs(), rlim_max: time.as_secs() };
    // SAFETY: this runs in the new process before the program starts, where only few calls
    // are allowed. It makes one plain system call with a copy of `most`, and reads the
    // error number. It takes no memory and no locks.
    unsafe { program.pre_exec(move || if libc::setrlimit(libc::RLIMIT_CPU, &most) == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }) }
}

/// Runs a program within these limits. If it goes over one, it is
/// stopped. Only one runs at a time, so that two large pictures don't add up.
#[cfg(target_os = "macos")]
fn within(program: &mut Command, limit: Duration, memory: u64) -> End {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if ENDING.load(SeqCst) { return End::Failed }
    let start = Instant::now();
    let Ok(mut child) = program.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return End::Failed };
    while start.elapsed() < limit && !ENDING.load(SeqCst) {
        match child.try_wait() {
            Ok(None) if memory_of(child.id()) > memory => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Ok(Some(s)) if s.signal() == Some(libc::SIGXCPU) => return End::Stopped,
            done => return if done.is_ok_and(|s| s.is_some_and(|s| s.success())) { End::Worked } else { End::Failed },
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    End::Stopped
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_jpeg_shrinks_to_fit_and_see_through_is_white() {
        let noise = RgbaImage::from_fn(400, 300, |x, y| image::Rgba([((x * 7919) ^ (y * 104729)) as u8, (x * y) as u8, (x ^ y) as u8, 255]));
        let b = jpeg(noise, 20_000).unwrap();
        let small = image::load_from_memory(&b).unwrap();
        assert!(b.len() <= 20_000 && small.width() < 400 && small.width() > small.height());
        let clear = image::load_from_memory(&jpeg(RgbaImage::new(8, 8), 20_000).unwrap()).unwrap().to_rgb8();
        assert!(clear.pixels().all(|p| p.0 == [255; 3]));
        assert!(jpeg(RgbaImage::new(8, 8), 10).is_err());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_takes_too_long_is_stopped() {
        let start = Instant::now();
        assert_eq!(within(Command::new("/bin/sleep").arg("60"), Duration::from_millis(200), MOST_MEMORY), End::Stopped);
        assert!(start.elapsed() < Duration::from_secs(10));
        assert_eq!(["/usr/bin/true", "/usr/bin/false"].map(|p| within(&mut Command::new(p), LONGEST, MOST_MEMORY)), [End::Worked, End::Failed]);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_works_too_long_is_stopped_by_the_system() {
        let start = Instant::now();
        let mut busy = Command::new("/usr/bin/perl");
        busy.args(["-e", "1 while 1"]);
        assert_eq!(within(limit_work(&mut busy, Duration::from_secs(1)), Duration::from_secs(60), MOST_MEMORY), End::Stopped);
        assert!(start.elapsed() < Duration::from_secs(50), "by its own limit, not by us");
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_uses_too_much_memory_is_stopped() {
        let start = Instant::now();
        let mut greedy = Command::new("/usr/bin/perl");
        greedy.args(["-e", "$x = 'a' x 200_000_000; sleep 20"]);
        assert_eq!(within(&mut greedy, LONGEST, 50 << 20), End::Stopped);
        assert!(start.elapsed() < Duration::from_secs(10), "stopped for its memory, not when it was done");
        assert!(memory_of(std::process::id()) > 1 << 20);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn only_one_program_runs_at_a_time() {
        let start = Instant::now();
        std::thread::scope(|s| for _ in 0..3 { s.spawn(|| assert_eq!(within(Command::new("/bin/sleep").arg("0.3"), LONGEST, MOST_MEMORY), End::Worked)); });
        assert!(start.elapsed() > Duration::from_millis(850));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_drawing_gets_less_time_whatever_its_name() {
        let d = tempfile::tempdir().unwrap();
        let wide: Vec<u8> = "\u{feff}<svg/>".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for (name, b, time) in [("a.svg", &b"<svg/>"[..], LONGEST_SVG), ("a.svg", b"", LONGEST_SVG), ("a.cr2", b"\xEF\xBB\xBF\r\n <?xml?><svg/>", LONGEST_SVG), ("b.jpg", &wide, LONGEST_SVG),
            ("c.cr2", b"II*\0\x10\0\0\0CR", LONGEST), ("d.raf", b"FUJIFILMCCD-RAW ", LONGEST), ("e.psd", b"8BPS\0\x01", LONGEST), ("f.heic", b"\0\0\0\x18ftypheic", LONGEST), ("g.ai", b"%PDF-1.5", LONGEST)] {
            let p = d.path().join(name);
            std::fs::write(&p, b).unwrap();
            assert_eq!(longest(&p), time, "{name}");
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_that_was_stopped_waits_until_it_changes() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.svg");
        let draw = |color: &str| std::fs::write(&p, format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="{color}"/></svg>"#)).unwrap();
        let shows = || decode(&Session::start(), &p, 20).is_some();
        draw("red");
        assert!(shows());
        STOPPED.lock().unwrap().insert(p.clone(), version(&p).unwrap());
        assert!(!shows(), "not tried again");
        draw("yellow");
        assert!(shows(), "it is another file now");
    }
}
