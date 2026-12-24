//! Turns a file into pixels: our own decoders first, then the system's.
use crate::entry::{ext_of, Kind};
use crate::files;
use crate::icons::Session;
use image::codecs::jpeg::JpegEncoder;
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::io::{self, BufReader};
use std::path::Path;
#[cfg(target_os = "macos")]
use {crate::icons::memory_of, std::{process::{Command, Stdio}, sync::Mutex, time::{Duration, Instant}}};

pub fn can_show(kind: Kind) -> bool { matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) }
/// Windows also makes thumbnails of videos.
pub fn has_thumbnail(kind: Kind) -> bool { can_show(kind) || (cfg!(windows) && kind == Kind::Video) }

/// The picture as it should be seen, no wider or higher than `side`.
pub fn decode(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
    // Before anything opens it, and whatever its name says it is.
    if pixels(path).ok()?.is_some_and(|n| n > MOST_PIXELS) { return None }
    let ours = Kind::of(path) == Kind::Image && !matches!(ext_of(path).as_str(), "heic" | "avif" | "jxl" | "svg" | "exr" | "hdr");
    let own = if ours { open(path) } else { Err(Why::Unreadable) };
    let img = match own {
        Ok(img) => img,
        Err(Why::TooLarge) => return None,
        Err(Why::Unreadable) => mac_converter(path, side).or_else(|| session.thumbnail(path, side).map(DynamicImage::from))?,
    };
    Some(img.thumbnail(side, side).to_rgba8())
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
const MOST_PIXELS: u64 = 500_000_000;
const MOST_BYTES: u64 = 2 << 30;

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
    // A new folder with a name nobody can guess, that only we can use.
    let only_us = std::fs::Permissions::from_mode(0o700);
    let place = tempfile::Builder::new().prefix("bridgecraft-").permissions(only_us).tempdir().ok()?;
    let made = place.path().join("picture.png");
    let mut sips = Command::new("/usr/bin/sips");
    sips.args(["-s", "format", "png", "-Z", &side.to_string()]).arg(path).arg("--out").arg(&made);
    if within(&mut sips, LONGEST, MOST_MEMORY) { open(&made).ok() } else { None }
}
#[cfg(not(target_os = "macos"))]
fn mac_converter(_: &Path, _: u32) -> Option<DynamicImage> { None }

/// Large RAW photos take a few seconds, and more from a slow disk.
#[cfg(target_os = "macos")]
const LONGEST: Duration = Duration::from_secs(30);

/// Not every format says how large its picture is before it is opened. A RAW photo
/// of 150 megapixels needs just under this much, and one of 100 about 1.4 GB.
#[cfg(target_os = "macos")]
const MOST_MEMORY: u64 = 2 << 30;

/// Whether a program did its work within these limits. If it goes over one, it is
/// stopped. Only one runs at a time, so that two large pictures don't add up.
#[cfg(target_os = "macos")]
fn within(program: &mut Command, limit: Duration, memory: u64) -> bool {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let start = Instant::now();
    let Ok(mut child) = program.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    while start.elapsed() < limit {
        match child.try_wait() {
            Ok(None) if memory_of(child.id()) > memory => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            done => return done.is_ok_and(|s| s.is_some_and(|s| s.success())),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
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
        assert!(!within(Command::new("/bin/sleep").arg("60"), Duration::from_millis(200), MOST_MEMORY));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(within(&mut Command::new("/usr/bin/true"), LONGEST, MOST_MEMORY) && !within(&mut Command::new("/usr/bin/false"), LONGEST, MOST_MEMORY));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_program_that_uses_too_much_memory_is_stopped() {
        let start = Instant::now();
        let mut greedy = Command::new("/usr/bin/perl");
        greedy.args(["-e", "$x = 'a' x 200_000_000; sleep 20"]);
        assert!(!within(&mut greedy, LONGEST, 50 << 20));
        assert!(start.elapsed() < Duration::from_secs(10), "stopped for its memory, not when it was done");
        assert!(memory_of(std::process::id()) > 1 << 20);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn only_one_program_runs_at_a_time() {
        let start = Instant::now();
        std::thread::scope(|s| for _ in 0..3 { s.spawn(|| assert!(within(Command::new("/bin/sleep").arg("0.3"), LONGEST, MOST_MEMORY))); });
        assert!(start.elapsed() > Duration::from_millis(850));
    }
}
