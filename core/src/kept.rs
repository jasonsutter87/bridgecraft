//! Finished thumbnails, kept on this computer so that a folder seen before is quick to show.
//! They are small JPEGs that only this user can read. Their names don't say what they show,
//! and a photo that changes gets a new one. The oldest go when there are too many.
use crate::disk as fs;
use crate::entry::stamp;
use crate::{files, fsutil, library, meta::turn, pictures};
use image::{ImageFormat, RgbaImage};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

/// About 10,000 large thumbnails.
pub const MOST: u64 = 500 << 20;
/// How often to look whether there are too many.
const EVERY: u32 = 300;
const LARGEST: u64 = 4 << 20;
/// Goes up when pictures are made another way, so that old ones aren't used any more.
const VERSION: u32 = 1;

pub struct Kept { dir: PathBuf, most: u64, made: AtomicU32 }

fn hash(what: &impl Hash) -> u64 { let mut h = DefaultHasher::new(); what.hash(&mut h); h.finish() }
/// All those of a photo begin the same, also when it was changed in between.
fn start(path: &Path) -> String { format!("{:016x}", hash(&(VERSION, path))) }

impl Kept {
    pub fn new(dir: PathBuf, most: u64) -> Kept { Kept { dir, most, made: AtomicU32::new(0) } }

    fn file(&self, path: &Path, side: u32) -> Option<PathBuf> {
        let what = (VERSION, path, stamp(path)?, turn::beside(path), side);
        Some(self.dir.join(format!("{}{:016x}.jpg", start(path), hash(&what))))
    }

    pub fn get(&self, path: &Path, side: u32) -> Option<RgbaImage> {
        let b = files::read(&self.file(path, side)?, LARGEST).ok()?;
        image::load_from_memory_with_format(&b, ImageFormat::Jpeg).ok().map(|i| i.into_rgba8())
    }

    /// Not one with see-through parts, which a JPEG can't have.
    pub fn put(&self, path: &Path, side: u32, img: &RgbaImage) {
        if img.pixels().any(|p| p.0[3] < 255) { return }
        let Some(file) = self.file(path, side) else { return };
        let Ok(b) = pictures::jpeg(img.clone(), LARGEST as usize) else { return };
        if library::make_home(&file).is_err() { return }
        // Without room on the disk, it is made again next time.
        let _ = fsutil::replace_private(&file, &b);
        if self.made.fetch_add(1, Ordering::Relaxed).is_multiple_of(EVERY) { self.tidy() }
    }

    /// Only files of ours, whatever else is in the folder.
    fn all(&self) -> Vec<(SystemTime, u64, PathBuf)> {
        let ours = |p: &Path| p.extension().is_some_and(|e| e == "jpg") && p.file_stem().is_some_and(|s| s.len() == 32 && s.to_string_lossy().bytes().all(|b| b.is_ascii_hexdigit()));
        fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| ours(p))
            .filter_map(|p| { let (len, when) = stamp(&p)?; Some((when?, len, p)) }).collect()
    }
    fn tidy(&self) {
        let mut all = self.all();
        let mut total: u64 = all.iter().map(|a| a.1).sum();
        if total <= self.most { return }
        all.sort();
        for (_, len, p) in all {
            if total <= self.most / 10 * 9 { break }
            if fs::remove_file(&p).is_ok() { total -= len }
        }
    }
    /// Removes all of these photos', which left their place.
    pub fn forget(&self, photos: &[PathBuf]) {
        if photos.is_empty() { return }
        let gone: HashSet<String> = photos.iter().map(|p| start(p)).collect();
        for (_, _, p) in self.all() { if p.file_name().and_then(|n| n.to_str()?.get(..16)).is_some_and(|n| gone.contains(n)) { let _ = fs::remove_file(&p); } }
    }
    /// Removes all of them, and says how many bytes that was.
    pub fn clear(&self) -> u64 { self.all().into_iter().filter(|(_, _, p)| fs::remove_file(p).is_ok()).map(|a| a.1).sum() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn photo(p: &Path, shade: u8) -> RgbaImage { let i = RgbaImage::from_pixel(90, 60, image::Rgba([shade, 0, 0, 255])); image::DynamicImage::from(i.clone()).to_rgb8().save(p).unwrap(); i }

    #[test]
    fn a_thumbnail_is_there_again_until_the_photo_changes() {
        let d = tempfile::tempdir().unwrap();
        let (p, k) = (d.path().join("a.png"), Kept::new(d.path().join("kept"), MOST));
        let i = photo(&p, 200);
        assert!(k.get(&p, 90).is_none());
        k.put(&p, 90, &i);
        let again = Kept::new(d.path().join("kept"), MOST);
        assert!(again.get(&p, 90).unwrap().get_pixel(5, 5).0[0].abs_diff(200) < 4);
        assert!(again.get(&p, 360).is_none() && again.get(&d.path().join("b.png"), 90).is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&d.path().join("kept")), mode(&k.all()[0].2)), (0o700, 0o600));
        }
        // One from before it was changed, and one of another photo.
        std::fs::write(&p, [std::fs::read(&p).unwrap(), vec![0, 0]].concat()).unwrap();
        k.put(&p, 90, &i);
        let other = d.path().join("other.png");
        k.put(&other, 90, &photo(&other, 9));
        assert_eq!(k.all().len(), 3);
        std::fs::remove_file(&p).unwrap();
        again.forget(std::slice::from_ref(&p));
        assert!(k.all().len() == 1 && k.get(&other, 90).is_some(), "nothing of a photo that is gone");
        std::fs::remove_file(&other).unwrap();
        again.forget(&[other]);
        photo(&p, 200);
        std::fs::write(&p, [std::fs::read(&p).unwrap(), vec![0]].concat()).unwrap();
        assert!(again.get(&p, 90).is_none());
        k.put(&p, 90, &RgbaImage::new(9, 9));
        assert!(k.get(&p, 90).is_none(), "a see-through one isn't kept");
    }

    #[test]
    fn the_oldest_go_first_and_nothing_else_does() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("kept");
        let k = Kept::new(dir.clone(), 4000);
        std::fs::create_dir(&dir).unwrap();
        for n in ["mine.jpg", "0123456789abcdef0123456789abcdef.txt"] { std::fs::write(dir.join(n), vec![0; 9000]).unwrap() }
        for n in 0..6u64 {
            let f = dir.join(format!("{n:032x}.jpg"));
            std::fs::write(&f, vec![0; 1000]).unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + n)).unwrap();
        }
        k.tidy();
        let mut left: Vec<String> = k.all().iter().map(|a| a.2.file_stem().unwrap().to_string_lossy()[30..].to_owned()).collect();
        left.sort();
        assert_eq!(left, ["03", "04", "05"]);
        assert_eq!((k.clear(), k.all().len(), std::fs::read_dir(&dir).unwrap().count()), (3000, 0, 2));
    }
}
