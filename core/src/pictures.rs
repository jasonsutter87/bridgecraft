//! Turns a file into pixels: our own decoders first, then the system's.
use crate::words::t;
use crate::colours::{self, Space};
use crate::entry::{ext_of, Kind};
use crate::{files, fonts, photoshop};
use crate::icons::Session;
use image::codecs::jpeg::JpegEncoder;
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::{self, BufReader};
use std::path::Path;
#[cfg(unix)]
use {
    crate::icons::memory_of,
    std::collections::BTreeMap, std::io::Read, std::os::unix::process::ExitStatusExt, std::path::PathBuf, std::process::{Command, Stdio},
    std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex}, std::time::{Duration, Instant, SystemTime},
};

pub fn can_show(kind: Kind) -> bool { matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) }
/// Every system can have something that takes a picture from a video, and something that draws the first page of a PDF.
pub fn has_thumbnail(path: &Path, kind: Kind) -> bool { can_show(kind) || (kind == Kind::Video && has_still(path)) || (cfg!(not(target_arch = "wasm32")) && (is_pdf(path) || fonts::can_draw(path))) }
/// A Mac hangs on the kinds of video that it can't play.
fn has_still(path: &Path) -> bool { !cfg!(target_arch = "wasm32") && (!cfg!(target_os = "macos") || is_mp4(path)) }
fn is_mp4(path: &Path) -> bool { matches!(ext_of(path).as_str(), "mp4" | "m4v" | "mov") }
fn is_pdf(path: &Path) -> bool { ext_of(path) == "pdf" }

/// The picture as it should be seen, no wider or higher than `side`.
pub fn decode(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
    match decode_ourselves(path, side) { Ours::Done(img) => img, Ours::AskSystem => decode_by_system(session, path, side) }
}

/// Asked for as a `side`: as large as the picture itself is.
pub const OWN_SIZE: u32 = u32::MAX;
/// Even then no larger than this many pixels, which take 600 MB.
const MOST_AT_ONCE: u64 = 150_000_000;

/// A picture as it was decoded, and what its numbers mean.
pub struct Opened { pub img: DynamicImage, pub space: Space }

/// As it goes to the screen. The colours come last, when there are fewer pixels to change.
fn finished(o: Opened, side: u32) -> RgbaImage {
    let mut img = sized(o.img, side);
    colours::to_srgb(&mut img, &o.space);
    img
}

fn sized(img: DynamicImage, side: u32) -> RgbaImage {
    let (w, h) = (img.width() as u64, img.height() as u64);
    if side != OWN_SIZE { return img.thumbnail(side, side).to_rgba8() }
    if w * h <= MOST_AT_ONCE { return img.into_rgba8() }
    let k = (MOST_AT_ONCE as f64 / (w * h) as f64).sqrt();
    img.thumbnail((w as f64 * k) as u32, (h as f64 * k) as u32).to_rgba8()
}

/// A copy of a picture no wider or higher than `side`. One decode of a photo can make every
/// smaller size that is kept or shown from it.
pub fn shrink(img: &RgbaImage, side: u32) -> RgbaImage {
    if img.width() <= side && img.height() <= side { return img.clone() }
    DynamicImage::ImageRgba8(img.clone()).thumbnail(side, side).to_rgba8()
}

/// What came of trying our own decoders.
pub enum Ours { Done(Option<RgbaImage>), AskSystem }

/// The quick part: never waits for another program.
pub fn decode_ourselves(path: &Path, side: u32) -> Ours { decode_ourselves_with(path, side, Before::default()) }

/// What is known about a photo before it is opened, so that nobody has to look again.
#[derive(Clone, Copy, Default)]
pub struct Before { pub online_only: Option<bool>, /** The quarter turns that a sidecar asks for. */ pub turn: Option<u8> }

/// Whether our own decoders open this kind, by the name, from its bytes alone.
pub fn is_ours(path: &Path) -> bool { Kind::of(path) == Kind::Image && !matches!(ext_of(path).as_str(), "heic" | "avif" | "jxl" | "svg" | "exr" | "hdr") }

/// The same, for a file whose folder listing already says whether it is online only: that is then
/// believed instead of asking the file's metadata again before opening it (the opened handle is
/// still checked). One open reads everything the decode needs; there is no separate size pass.
pub fn decode_ourselves_with(path: &Path, side: u32, Before { online_only, turn }: Before) -> Ours {
    if online_only == Some(true) { return Ours::Done(None) }
    if fonts::can_draw(path) { return Ours::Done(fonts::picture(path, side)) }
    // Posters can have more pixels than we would open. This reads only some of them.
    if matches!(ext_of(path).as_str(), "psd" | "psb") {
        if let Some(o) = photoshop::picture(path, side) { return Ours::Done(Some(finished(o, side))) }
    }
    // To see a RAW photo's own pixels, it has to be developed. The camera's finished picture is
    // read straight from the file, with no size pass before it.
    if Kind::of(path) == Kind::Raw && side != OWN_SIZE {
        if let Some(o) = crate::embedded::preview_with(path, side, online_only) { return Ours::Done(Some(finished(turned(o, path, turn), side))) }
        return opened_elsewhere(path, online_only);
    }
    if !is_ours(path) { return opened_elsewhere(path, online_only) }
    match open_known(path, online_only) {
        Ok(o) => Ours::Done(Some(finished(o, side))),
        Err(Why::NoFile) | Err(Why::TooLarge) => Ours::Done(None),
        Err(Why::Unreadable) => Ours::AskSystem,
    }
}

/// A kind our own decoders do not draw: one open confirms it is an ordinary, readable file that
/// is not a tiny lie about its size, then the system is asked. A missing or online-only file
/// gets nothing, as it never did.
fn opened_elsewhere(path: &Path, online_only: Option<bool>) -> Ours {
    let file = match online_only { Some(false) => files::open_known(path, false), _ => files::open(path) };
    let Ok(file) = file else { return Ours::Done(None) };
    let size = imagesize::reader_size(BufReader::new(file)).ok().map(|s| (s.width as u64).saturating_mul(s.height as u64));
    if size.is_some_and(|pixels| pixels > MOST_PIXELS) { return Ours::Done(None) }
    Ours::AskSystem
}

/// Decodes a picture already in the computer's memory — bytes read once from a network share —
/// with the same checks as `decode_ourselves`. What our decoders can't read is for the system to
/// try. Only for the kinds that `is_ours` names.
pub fn decode_from_bytes(bytes: &[u8], side: u32) -> Ours {
    if bytes.len() as u64 > files::LARGEST { return Ours::Done(None) }
    let known = match ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format() {
        Ok(reader) => reader,
        Err(_) => return Ours::AskSystem,
    };
    let most = most_for_a_byte(known.format());
    let Ok(mut d) = known.into_decoder() else { return Ours::AskSystem };
    let (w, h) = d.dimensions();
    if w as u64 * h as u64 > MOST_PIXELS || d.total_bytes() > MOST_BYTES || !could_hold(bytes.len() as u64, (w, h), most) {
        return Ours::Done(None)
    }
    let (turn, space) = what_decoder_says(&mut d);
    match DynamicImage::from_decoder(d) {
        Ok(mut img) => { img.apply_orientation(turn); Ours::Done(Some(finished(Opened { img, space }, side))) }
        Err(_) => Ours::AskSystem,
    }
}

/// Windows may enlarge what it has to the size it is asked for.
const MOST_FROM_SYSTEM: u32 = 8192;

/// For what our own decoders can't read. This can take many seconds.
pub fn decode_by_system(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> { decode_by_system_with(session, path, side, None) }
/// The same, if it is known how many quarter turns a sidecar asks for.
pub fn decode_by_system_with(session: &Session, path: &Path, side: u32, turn: Option<u8>) -> Option<RgbaImage> {
    if files::is_online_only(path) { return None }
    let o = converter(path, side).or_else(|| session.thumbnail(path, side.min(MOST_FROM_SYSTEM)).map(|i| Opened { img: i.into(), space: Space::Srgb })).or_else(|| photoshop::small(path))
        // Smaller than asked for, but better than none.
        .or_else(|| crate::embedded::largest(path).filter(|_| Kind::of(path) == Kind::Raw))?;
    Some(finished(turned(o, path, turn), side))
}

/// As the `.xmp` file beside a RAW photo asks for. One read of the sidecar and the photo's own
/// orientation per decode; cache lookups never come here.
fn turned(o: Opened, path: &Path, turn: Option<u8>) -> Opened {
    let img = match turn.unwrap_or_else(|| crate::meta::turn::beside(path)) { 1 => o.img.rotate90(), 2 => o.img.rotate180(), 3 => o.img.rotate270(), _ => o.img };
    Opened { img, ..o }
}

/// What a decoder found about colours. Whatever is wrong with that, the picture can still be shown.
pub fn space_of(d: &mut impl ImageDecoder) -> Space {
    match d.icc_profile() { Ok(Some(b)) => Space::Icc(b), _ => colours::said_in_exif(d.exif_metadata().ok().flatten()) }
}

/// What a decoder says about orientation and colour. The decoder's own orientation is asked
/// once for the decode (TIFF stores it in its own tags, JPEG and PNG in EXIF); colour comes
/// from the ICC profile, or from EXIF when there is none.
fn what_decoder_says(d: &mut impl ImageDecoder) -> (Orientation, Space) {
    let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
    let icc = d.icc_profile().ok().flatten();
    let space = match icc { Some(b) => Space::Icc(b), None => colours::said_in_exif(d.exif_metadata().ok().flatten()) };
    (turn, space)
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
        if side == 0 { return Err(t("the picture can't be made small enough").into()) }
        img = DynamicImage::from(img).thumbnail(side, side).to_rgba8();
    }
}

/// A small file can claim to be a huge picture. Past either of these, we don't try.
/// A page has far less room than a program.
const MOST_PIXELS: u64 = if cfg!(target_arch = "wasm32") { 100_000_000 } else { 500_000_000 };
/// The largest picture file read at once; also the cap for a network share's one read.
pub const MOST_BYTES: u64 = if cfg!(target_arch = "wasm32") { 512 << 20 } else { 2 << 30 };

/// Whether a picture of this many bytes can be this large, if a byte holds at most so many pixels.
/// More is a lie that would cost a lot of memory.
fn could_hold(bytes: u64, (w, h): (u32, u32), for_a_byte: u64) -> bool {
    const SMALL: u64 = 10_000_000;
    let pixels = w as u64 * h as u64;
    pixels < SMALL || pixels / for_a_byte < bytes
}
/// Even one colour needs a bit for each 8 by 8 pixels, so it is 512 at most, and some to spare.
pub(crate) fn jpeg_could_hold(bytes: u64, size: (u32, u32)) -> bool { could_hold(bytes, size, 2_000) }
/// The most pixels for a byte in the best case of each kind. The others don't take their memory at once.
fn most_for_a_byte(of: Option<image::ImageFormat>) -> u64 {
    match of { Some(image::ImageFormat::Jpeg | image::ImageFormat::Bmp) => 2_000, Some(image::ImageFormat::Gif) => 4_000, Some(image::ImageFormat::Png) => 10_000, _ => u64::MAX }
}
enum Why { TooLarge, Unreadable, NoFile }

#[cfg(any(test, unix))]
fn open(path: &Path) -> Result<Opened, Why> { open_known(path, None) }

/// Opens the file once and reads everything the decode needs from that handle: its length, the
/// format and dimensions the decoder reports, the orientation and colour blocks. The safety
/// checks are the same as always: at most `MOST_BYTES` of decoder memory, at most `MOST_PIXELS`
/// pixels, and a tiny file may not claim to be huge. Without a listing's word on it, the file's
/// metadata is asked once by `files::open`; with it (`Some(online_only)`), only the opened file
/// is checked.
fn open_known(path: &Path, online_only: Option<bool>) -> Result<Opened, Why> {
    let file = match online_only {
        Some(online) => files::open_known(path, online).map_err(|_| Why::NoFile)?,
        None => files::open(path).map_err(|_| Why::NoFile)?,
    };
    // Some decoders read all of it first.
    let size = file.metadata().map_or(u64::MAX, |m| m.len());
    if size > files::LARGEST { return Err(Why::TooLarge) }
    let known = ImageReader::new(BufReader::new(file)).with_guessed_format().map_err(|_| Why::Unreadable)?;
    let most = most_for_a_byte(known.format());
    let mut d = known.into_decoder().map_err(|_| Why::Unreadable)?;
    let dims = d.dimensions();
    if dims.0 as u64 * dims.1 as u64 > MOST_PIXELS || d.total_bytes() > MOST_BYTES || !could_hold(size, dims, most) {
        return Err(Why::TooLarge)
    }
    let (turn, space) = what_decoder_says(&mut d);
    let mut img = DynamicImage::from_decoder(d).map_err(|_| Why::Unreadable)?;
    img.apply_orientation(turn);
    Ok(Opened { img, space })
}

/// Another program that draws the file. On a Mac, its own image converter does that for RAW,
/// layered and HEIC files and PDFs, and Quick Look for videos. On Linux, only PDFs and videos have one.
#[cfg(unix)]
fn converter(path: &Path, side: u32) -> Option<Opened> {
    let video = Kind::of(path) == Kind::Video;
    if video && !(has_still(path) && starts_like_a_video(path)) { return None }
    if !cfg!(target_os = "macos") && !is_pdf(path) && !video { return None }
    use std::os::unix::fs::PermissionsExt;
    let version = version(path)?;
    if STOPPED.lock().unwrap().get(path) == Some(&version) { return None }
    // A new folder with a name nobody can guess, that only we can use.
    let only_us = std::fs::Permissions::from_mode(0o700);
    let place = tempfile::Builder::new().prefix("bridgecraft-").permissions(only_us).tempdir().ok()?;
    let made = place.path().join("picture.png");
    let time = longest(path);
    let programs = match (video, cfg!(target_os = "macos")) {
        (true, true) => vec![quick_look(path, side, place.path())],
        // The first pictures are often black. A clip of less than a second has no later one.
        (true, false) => vec![ffmpeg(path, side, &made, "1"), ffmpeg(path, side, &made, "0")],
        (false, true) => vec![sips(path, side, &made)],
        (false, false) => vec![pdftoppm(path, side, &made)],
    };
    for mut program in programs {
        match within(limit_work(&mut program, time), time, MOST_MEMORY) {
            // Quick Look names it after the video. Nothing else is in there.
            End::Worked => if let Some(o) = std::fs::read_dir(place.path()).ok()?.flatten().find_map(|f| open(&f.path()).ok()) { return Some(o) },
            End::Failed => {}
            End::Stopped => { STOPPED.lock().unwrap().insert(path.into(), version); return None }
        }
    }
    None
}

#[cfg(unix)]
fn sips(path: &Path, side: u32, made: &Path) -> Command {
    let mut c = Command::new("/usr/bin/sips");
    c.args(["-s", "format", "png"]);
    if side != OWN_SIZE { c.args(["-Z", &side.to_string()]); }
    c.arg(path).arg("--out").arg(made);
    c
}

/// Poppler's own program, which most Linux desktops have. It is under the GPL and no part of
/// BridgeCraft: where it isn't installed, a PDF has a plain card.
#[cfg(unix)]
fn pdftoppm(path: &Path, side: u32, made: &Path) -> Command {
    const LARGE: u32 = 4096;
    let mut c = Command::new("pdftoppm");
    // Libraries that came with an AppImage are for BridgeCraft alone.
    c.env_remove("LD_LIBRARY_PATH");
    c.args(["-f", "1", "-l", "1", "-singlefile", "-png", "-scale-to", &side.min(LARGE).to_string()]);
    // It adds the ending itself. A path that starts at the top can't be taken for an option.
    c.arg(path).arg(made.with_extension(""));
    c
}

/// As large as a still of a video gets.
#[cfg(unix)]
const LARGEST_STILL: u32 = 2048;

/// The Mac's own previews, as in Finder.
#[cfg(unix)]
fn quick_look(path: &Path, side: u32, into: &Path) -> Command {
    let mut c = Command::new("/usr/bin/qlmanage");
    c.args(["-t", "-s", &side.min(LARGEST_STILL).to_string(), "-o"]).arg(into).arg(path);
    c
}

/// Many Linux desktops have it. Like `pdftoppm`, it is no part of BridgeCraft: where it isn't installed, a video has a plain card.
#[cfg(unix)]
fn ffmpeg(path: &Path, side: u32, made: &Path, second: &str) -> Command {
    let side = side.min(LARGEST_STILL);
    // By the name alone. Going by what is in it, a list of other files or addresses could pass for a video.
    let format = match ext_of(path).as_str() { "mkv" | "webm" => "matroska", "avi" => "avi", "mxf" => "mxf", _ => "mov" };
    let mut c = Command::new("ffmpeg");
    c.env_remove("LD_LIBRARY_PATH");
    c.args(["-nostdin", "-v", "quiet", "-protocol_whitelist", "file", "-f", format, "-ss", second, "-i"]).arg(path);
    c.args(["-an", "-sn", "-dn", "-frames:v", "1", "-vf", &format!("scale=w=min({side}\\,iw):h=min({side}\\,ih):force_original_aspect_ratio=decrease")]).arg(made);
    c
}

/// Quick Look never ends for a file that is no video, so the name of its first part is looked at first.
#[cfg(unix)]
fn starts_like_a_video(path: &Path) -> bool {
    if !is_mp4(path) { return true }
    let mut b = vec![];
    let _ = files::open(path).and_then(|f| f.take(8).read_to_end(&mut b));
    b.get(4..8).is_some_and(|n| [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip", b"pnot"].iter().any(|k| n == *k))
}

/// Files whose conversion had to be stopped, as they were then. Trying the same
/// file again, perhaps at another size, would only take as long again.
#[cfg(unix)]
static STOPPED: Mutex<BTreeMap<PathBuf, Version>> = Mutex::new(BTreeMap::new());
#[cfg(unix)]
type Version = (u64, SystemTime);
#[cfg(unix)]
fn version(path: &Path) -> Option<Version> { let m = path.metadata().ok()?; Some((m.len(), m.modified().ok()?)) }

/// Lets files be tried again that took too long before.
pub fn try_all_again() {
    #[cfg(unix)]
    STOPPED.lock().unwrap().clear();
}

/// Set once, when the program is about to end.
#[cfg(unix)]
static ENDING: AtomicBool = AtomicBool::new(false);

/// Ends the converter, if it is at work, and starts no more. Call this when the
/// program ends: otherwise the converter would go on by itself until its own limit.
pub fn stop_converting() {
    #[cfg(unix)]
    {
        ENDING.store(true, SeqCst);
        // Whoever holds this is stopping the converter now. That takes a moment, but a dead disk can take forever.
        let start = Instant::now();
        while TURN.try_lock().is_err() && start.elapsed() < Duration::from_secs(1) { std::thread::sleep(Duration::from_millis(5)) }
    }
}
#[cfg(not(unix))]
fn converter(_: &Path, _: u32) -> Option<Opened> { None }

/// Large RAW photos take a few seconds, and more from a slow disk.
#[cfg(unix)]
const LONGEST: Duration = Duration::from_secs(30);
/// Drawings and pages are quick unless they are made to be slow.
#[cfg(unix)]
const LONGEST_SVG: Duration = Duration::from_secs(5);

/// Quick Look never ends for some damaged videos either, and other pictures wait for it.
#[cfg(unix)]
const LONGEST_VIDEO: Duration = Duration::from_secs(8);

#[cfg(unix)]
fn longest(path: &Path) -> Duration { if Kind::of(path) == Kind::Video { LONGEST_VIDEO } else if is_svg(path) || is_pdf(path) { LONGEST_SVG } else { LONGEST } }

/// Whatever its name says, as the converter goes by what is in a file too. An SVG
/// is XML, which starts with `<`, perhaps after a mark for the kind of text and some space.
#[cfg(unix)]
fn is_svg(path: &Path) -> bool {
    let mut b = vec![];
    let _ = files::open(path).and_then(|f| f.take(4096).read_to_end(&mut b));
    ext_of(path) == "svg" || b.into_iter().find(|c| !matches!(c, 0 | 0xEF | 0xBB | 0xBF | 0xFE | 0xFF) && !c.is_ascii_whitespace()) == Some(b'<')
}

/// Not every format says how large its picture is before it is opened. A RAW photo
/// of 150 megapixels needs just under this much, and one of 100 about 1.4 GB.
#[cfg(unix)]
const MOST_MEMORY: u64 = 2 << 30;

#[cfg(unix)]
#[derive(Debug, PartialEq)]
enum End { Worked, Failed, Stopped }

/// Held while the converter works.
#[cfg(unix)]
static TURN: Mutex<()> = Mutex::new(());

/// Has the system itself stop a program after this much processor time. That works
/// even when we have crashed and nobody watches it any more.
#[cfg(unix)]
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
#[cfg(unix)]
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
    fn tiny_files_of_other_kinds_that_claim_to_be_huge_are_not_tried() {
        let d = tempfile::tempdir().unwrap();
        let gif = [b"GIF89a".to_vec(), [22_000u16.to_le_bytes(), 22_000u16.to_le_bytes()].concat(), vec![0x80, 0, 0, 0, 0, 0, 255, 255, 255], vec![0x2C, 0, 0, 0, 0], [22_000u16.to_le_bytes(), 22_000u16.to_le_bytes()].concat(), vec![0, 2, 1, 0x44, 0, 0x3B]].concat();
        let p = d.path().join("a.gif");
        std::fs::write(&p, gif).unwrap();
        assert!(matches!(open(&p), Err(Why::TooLarge)));
        // One colour all over, as small as such files get.
        for (name, format) in [("b.png", image::ImageFormat::Png), ("b.gif", image::ImageFormat::Gif), ("b.bmp", image::ImageFormat::Bmp)] {
            let p = d.path().join(name);
            image::RgbImage::from_pixel(3400, 3400, image::Rgb([9; 3])).save_with_format(&p, format).unwrap();
            assert!(open(&p).is_ok(), "{name}, {} bytes", std::fs::metadata(&p).unwrap().len());
        }
    }

    /// 634 bytes that claimed 10,000 by 10,000 pixels took 300 MB and ten seconds.
    #[test]
    fn a_tiny_jpeg_that_claims_to_be_huge_is_not_tried() {
        assert!(!jpeg_could_hold(634, (10_000, 10_000)) && !jpeg_could_hold(90_000, (22_000, 22_000)));
        // The emptiest ones that can be made still open, and so do small ones that were cut off.
        assert!(jpeg_could_hold(100_000_000 / 512, (10_000, 10_000)) && jpeg_could_hold(600, (3_000, 3_000)));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.jpg");
        image::RgbImage::from_pixel(4000, 4000, image::Rgb([255; 3])).save(&p).unwrap();
        assert!(open(&p).is_ok(), "one white picture of {} bytes", p.metadata().unwrap().len());
        let mut b = std::fs::read(&p).unwrap();
        let at = b.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        b[at + 5..at + 9].copy_from_slice(&[0xF0, 0, 0xF0, 0]);
        std::fs::write(&p, b).unwrap();
        assert!(matches!(open(&p), Err(Why::TooLarge)));
    }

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
    #[test]
    fn photos_look_the_same_whatever_their_profile() {
        use image::{codecs::{jpeg::JpegEncoder, png::PngEncoder}, ExtendedColorType::Rgb8, ImageEncoder};
        use moxcms::ColorProfile;
        let d = tempfile::tempdir().unwrap();
        let green = [60u8, 160, 80];
        let all = [("srgb", green, None), ("named", green, Some(ColorProfile::new_srgb())), ("adobe", [102, 159, 86], Some(ColorProfile::new_adobe_rgb())), ("p3", [89, 158, 89], Some(ColorProfile::new_display_p3()))];
        for (name, c, profile) in all {
            let px = c.repeat(64 * 48);
            for ending in ["jpg", "png"] {
                let (p, mut out) = (d.path().join(format!("{name}.{ending}")), vec![]);
                let icc = profile.as_ref().map(|p| p.encode().unwrap());
                if ending == "jpg" { let mut e = JpegEncoder::new_with_quality(&mut out, 100); if let Some(b) = icc { e.set_icc_profile(b).unwrap() } e.write_image(&px, 64, 48, Rgb8).unwrap() }
                else { let mut e = PngEncoder::new(&mut out); if let Some(b) = icc { e.set_icc_profile(b).unwrap() } e.write_image(&px, 64, 48, Rgb8).unwrap() }
                std::fs::write(&p, &out).unwrap();
                for side in [32, OWN_SIZE] {
                    let Ours::Done(Some(i)) = decode_ourselves(&p, side) else { panic!("{name}.{ending}") };
                    assert!(i.pixels().all(|x| (0..3).all(|n| x.0[n].abs_diff(green[n]) <= 4)), "{name}.{ending}: {:?}", i[(5, 5)]);
                }
                assert_eq!(std::fs::read(&p).unwrap(), out, "nothing is written to it");
            }
        }
    }
    /// One page, 200 by 100 points: red, with a blue right half.
    #[cfg(unix)]
    fn pdf() -> Vec<u8> {
        let draw = "1 0 0 rg 0 0 200 100 re f 0 0 1 rg 100 0 100 100 re f";
        let parts = ["<</Type/Catalog/Pages 2 0 R>>".into(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(), "<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents 4 0 R>>".into(), format!("<</Length {}>>stream\n{draw}\nendstream", draw.len())];
        let (mut out, mut at) = ("%PDF-1.4\n".to_owned(), vec![]);
        for (i, p) in parts.iter().enumerate() { at.push(out.len()); out += &format!("{} 0 obj\n{p}\nendobj\n", i + 1) }
        let table = out.len();
        out += "xref\n0 5\n0000000000 65535 f \n";
        for a in at { out += &format!("{a:010} 00000 n \n") }
        (out + &format!("trailer<</Size 5/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n")).into_bytes()
    }
    #[cfg(unix)]
    #[test]
    fn a_pdf_shows_its_first_page() {
        if cfg!(not(target_os = "macos")) && Command::new("pdftoppm").arg("-v").output().is_err() {
            assert!(std::env::var_os("CI").is_none(), "pdftoppm is needed for this test");
            return;
        }
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("-a b.pdf");
        std::fs::write(&p, pdf()).unwrap();
        for side in [64, 400] {
            let img = decode(&Session::start(), &p, side).expect("it is drawn");
            assert_eq!((img.width(), img.height()), (side, side / 2));
            let at = |x: u32| img.get_pixel(side * x / 4, side / 4).0;
            assert!(at(1)[0] > 200 && at(1)[2] < 90 && at(3)[2] > 200 && at(3)[0] < 90, "{:?} {:?}", at(1), at(3));
        }
        for bad in [&b"%PDF-1.4 nothing"[..], b"", &pdf()[..90]] { std::fs::write(&p, bad).unwrap(); assert!(decode(&Session::start(), &p, 64).is_none()) }
        assert!(has_thumbnail(&p, Kind::Document) && !has_thumbnail(Path::new("a.docx"), Kind::Document));
    }
    /// Under two seconds, red with a blue right half. No videos are kept in the project, so ffmpeg makes it.
    /// `None` where that isn't installed, which GitHub's Linux has to have.
    #[cfg(unix)]
    fn clip(at: &Path) -> Option<Vec<u8>> {
        let half = |c: &str| format!("color={c}:size=80x80:rate=5:duration=1.6");
        let made = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", &half("red"), "-f", "lavfi", "-i", &half("blue"), "-filter_complex", "hstack", "-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-q:v", "2"]).arg(at).output();
        let Ok(made) = made else { assert!(cfg!(target_os = "macos") || std::env::var_os("CI").is_none(), "ffmpeg is needed for this test"); return None };
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        Some(std::fs::read(at).unwrap())
    }
    #[cfg(unix)]
    #[test]
    fn a_video_shows_a_still_picture_and_a_damaged_one_does_not() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("-a b.mp4");
        let Some(clip) = clip(&p) else { return };
        let img = decode(&Session::start(), &p, 80).expect("it has a still");
        assert_eq!((img.width(), img.height()), (80, 40));
        let at = |x: u32| img.get_pixel(x, 20).0;
        assert!(at(20)[0] > 180 && at(20)[2] < 100 && at(60)[2] > 180 && at(60)[0] < 100, "{:?} {:?}", at(20), at(60));
        assert_eq!(std::fs::read(&p).unwrap(), clip, "nothing is written to it");
        for bad in [&b"hello, I am no video"[..], b"", b"#EXTM3U\nfile:///etc/hosts"] {
            std::fs::write(&p, bad).unwrap();
            assert!(!starts_like_a_video(&p) && decode(&Session::start(), &p, 64).is_none());
        }
        assert!(has_thumbnail(&p, Kind::Video) && has_thumbnail(Path::new("a.mkv"), Kind::Video) != cfg!(target_os = "macos"));
    }
    /// It may take all of its time. After that, `STOPPED` keeps it from being tried again.
    #[cfg(unix)]
    #[test]
    fn a_video_that_was_cut_off_is_given_up() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a.mp4");
        // The first part of any mp4, and nothing after it.
        std::fs::write(&p, b"\0\0\0\x18ftypisom\0\0\x02\0isommp42").unwrap();
        assert!(starts_like_a_video(&p));
        // Quick Look gives up by itself on some Macs, and has to be stopped on others.
        assert!(decode(&Session::start(), &p, 64).is_none());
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
