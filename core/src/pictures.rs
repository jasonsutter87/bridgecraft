//! Turns a file into pixels: our own decoders first, then the system's.
use crate::entry::{ext_of, Kind};
use crate::icons::Session;
use image::{metadata::Orientation, DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

pub fn can_show(kind: Kind) -> bool { matches!(kind, Kind::Image | Kind::Raw | Kind::Layered) }
/// Windows also makes thumbnails of videos.
pub fn has_thumbnail(kind: Kind) -> bool { can_show(kind) || (cfg!(windows) && kind == Kind::Video) }

/// The picture as it should be seen, no wider or higher than `side`.
pub fn decode(session: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
    let ours = Kind::of(path) == Kind::Image && !matches!(ext_of(path).as_str(), "heic" | "avif" | "jxl" | "svg" | "exr" | "hdr");
    let own = if ours { open(path) } else { None };
    let img = own.or_else(|| mac_converter(path, side)).or_else(|| session.thumbnail(path, side).map(DynamicImage::from))?;
    Some(img.thumbnail(side, side).to_rgba8())
}

/// A small file can claim to be a huge picture. Past this, we don't try.
const MOST_BYTES: u64 = 2 << 30;

fn open(path: &Path) -> Option<DynamicImage> {
    let mut d = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    if d.total_bytes() > MOST_BYTES { return None }
    let turn = d.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(d).ok()?;
    img.apply_orientation(turn);
    Some(img)
}

/// On a Mac, RAW, layered and HEIC files go through its own image converter.
fn mac_converter(path: &Path, side: u32) -> Option<DynamicImage> {
    static N: AtomicU64 = AtomicU64::new(0);
    if !cfg!(target_os = "macos") { return None }
    let tmp = std::env::temp_dir().join(format!("bridgecraft-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let ok = Command::new("/usr/bin/sips").args(["-s", "format", "png", "-Z", &side.to_string()])
        .arg(path).arg("--out").arg(&tmp).output().is_ok_and(|o| o.status.success());
    let img = if ok { open(&tmp) } else { None };
    let _ = std::fs::remove_file(&tmp);
    img
}
