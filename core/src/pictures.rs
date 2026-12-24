//! Turns a file into pixels: our own decoders first, then the system's.
use crate::entry::{ext_of, Kind};
use crate::icons::Session;
use image::codecs::jpeg::JpegEncoder;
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
}
