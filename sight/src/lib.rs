//! Tells what is in a photo, to find photos by describing them. No window, no network and
//! nothing on the disk: whoever uses this gives it the model's files, and keeps what it says.
//!
//! The model is Google's SigLIP 2 (base, 224 pixels, Apache-2.0). It turns a photo and a text
//! into 768 numbers each, which point the same way when the text describes the photo.
mod model;
mod picture;
mod tokens;

pub use model::{Eyes, Reader};

use ring::digest;
use std::io::{self, Read};
use std::path::Path;

/// How many numbers stand for a photo or a text.
pub const SIZE: usize = 768;

/// One of the model's files, as `sight/model.py` makes them. Only this very file is ever used.
pub struct ModelFile { pub name: &'static str, pub len: u64, pub sha256: &'static str }

/// For photos.
pub const VISION: ModelFile = ModelFile { name: "photos.onnx", len: 103_393_791, sha256: "1c458417ab2319f5d931dc85339c191338e0894b75ebca191085d1eb8dba5f9f" };
/// For what someone searches for.
pub const TEXT: ModelFile = ModelFile { name: "texts.onnx", len: 290_511_012, sha256: "d84671219b31d3c32550220e7e32ea6421b4ffa8212bf5f484bea9f07f4a25a8" };
/// The parts of words that the text model knows.
pub const TOKENS: ModelFile = ModelFile { name: "tokenizer.model", len: 4_241_003, sha256: "61a7b147390c64585d6c3543dd6fc636906c9af3865a5548f27f31aee1d4c8e2" };

impl ModelFile {
    /// The file's bytes, if they are the right ones. They are checked after they were read,
    /// so nobody can change them in between.
    pub fn read(&self, folder: &Path) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let file = std::fs::File::open(folder.join(self.name))?;
        // No need to read or remember a file of the wrong size.
        if file.metadata()?.len() != self.len { return Err(bad(format!("{} has the wrong size", self.name))) }
        file.take(self.len + 1).read_to_end(&mut bytes)?;
        if hex(digest::digest(&digest::SHA256, &bytes).as_ref()) != self.sha256 { return Err(bad(format!("{} isn't the right file", self.name))) }
        Ok(bytes)
    }
}

fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn bad(what: impl Into<String>) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, what.into()) }

/// How well two of them fit together: 1 is the same, and about 0 has nothing in common.
/// A photo that a text describes well is only at about 0.1 to 0.2.
pub fn likeness(a: &[f32], b: &[f32]) -> f32 { a.iter().zip(b).map(|(a, b)| a * b).sum() }

/// Makes it as long as all others, so that `likeness` compares only where they point.
fn unit(mut v: Vec<f32>) -> io::Result<Vec<f32>> {
    let len = likeness(&v, &v).sqrt();
    if v.len() != SIZE || !len.is_finite() || len <= f32::EPSILON { return Err(bad("the model gave nothing useful")) }
    v.iter_mut().for_each(|x| *x /= len);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_very_file_is_read() {
        let d = tempfile::tempdir().unwrap();
        // The SHA-256 of "abc", from the standard's own examples.
        let f = ModelFile { name: "f", len: 3, sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" };
        assert_eq!(f.read(d.path()).unwrap_err().kind(), io::ErrorKind::NotFound);
        for (what, right) in [("abc", true), ("abd", false), ("ab", false), ("abcd", false), ("", false)] {
            std::fs::write(d.path().join("f"), what).unwrap();
            assert_eq!(f.read(d.path()).is_ok(), right, "{what}");
        }
    }

    #[test]
    fn all_become_equally_long() {
        let v = unit((0..SIZE).map(|i| i as f32 - 300.).collect()).unwrap();
        assert!((likeness(&v, &v) - 1.).abs() < 1e-5);
        for useless in [vec![0.; SIZE], vec![f32::NAN; SIZE], vec![f32::INFINITY; SIZE], vec![1.; SIZE - 1], vec![]] { assert!(unit(useless).is_err()) }
    }
}
