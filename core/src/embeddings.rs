//! Saved photo vectors (issue #79): one 768-number direction per photo, kept as
//! i8 in small shard files that are written once and never changed. No model
//! and no window live here: the caller says which model's SHA-256 the vectors
//! belong to, and only that model's shards are read back.
//!
//! A shard holds up to 1,024 photos of one source folder. Its name is made from
//! the folder's hash and a shard number, so a new photo writes a new shard and
//! never rewrites an old one, and a damaged shard costs only what was in it. No
//! photo name or path is stored: a photo is known by a key that is the SHA-256
//! of its path, size, modification time and sidecar modification time.

use crate::{disk as fs, files, fsutil, library, meta};
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How many numbers one vector has.
pub const DIMS: usize = 768;
/// How many photos one shard may hold.
pub const MOST_PHOTOS: usize = 1024;
/// How many shards there can be for all folders together. Each is a file.
const MOST_SHARDS: usize = if cfg!(test) { 20 } else { 100_000 };

const MAGIC: &[u8; 8] = b"BCVEC001";
const VERSION: u32 = 1;
const HEADER: usize = 8 + 4 + 4 + 32 + 4;
const KEY: usize = 32;
const ENTRY: usize = KEY + DIMS;
const CHECKSUM: usize = 32;
/// The largest shard file that is ever read: a full one.
pub const MOST_BYTES: u64 = (HEADER + MOST_PHOTOS * ENTRY + CHECKSUM) as u64;

/// One photo's saved direction: its key and 768 numbers as i8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub key: [u8; 32],
    pub vector: [i8; DIMS],
}

/// Why a shard was not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Wrong length, magic, version, dimensions or count, or the trailing checksum differs.
    Damaged,
    /// Made for another model (the SHA-256 in its header is not the one asked for).
    OtherModel,
}

/// What a folder's shards held when read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// One vector per photo, sorted by key.
    pub entries: Vec<Entry>,
    /// Shards left out because they were damaged, from another model, or unreadable.
    pub ignored: usize,
}

impl Found {
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    /// The saved vector for a photo key, if this model has one.
    pub fn vector(&self, key: &[u8; 32]) -> Option<&[i8; DIMS]> {
        self.entries.binary_search_by(|entry| entry.key.cmp(key)).ok().map(|at| &self.entries[at].vector)
    }
}

/// The shards of one kind of vector model, inside one folder.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
    model: [u8; 32],
}

impl Store {
    /// A store whose shards live in `dir` and are made for the model whose
    /// files hash to `model` (SHA-256). `dir` is created by the first write.
    pub fn new(dir: impl Into<PathBuf>, model: [u8; 32]) -> Store { Store { dir: dir.into(), model } }
    pub fn dir(&self) -> &Path { &self.dir }
    pub fn model(&self) -> &[u8; 32] { &self.model }
}

/// Round constants of SHA-256 (FIPS 180-4, section 4.2.2).
const K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
    0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
    0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
    0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7, 0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
    0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
    0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
    0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
];

/// SHA-256 (FIPS 180-4), written out here so the store depends only on the
/// standard library. Every call hashes at most one shard (under a megabyte),
/// so the whole slice is in memory.
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut state: [u32; 8] = [0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19];
    let bits = (bytes.len() as u64).wrapping_mul(8);
    let full = bytes.len() / 64 * 64;
    for block in bytes[..full].as_chunks::<64>().0 { compress(&mut state, block); }
    // The last one or two blocks: the rest, 0x80, zeros, and the length in bits, big-endian.
    let rest = &bytes[full..];
    let mut tail = [0u8; 128];
    tail[..rest.len()].copy_from_slice(rest);
    tail[rest.len()] = 0x80;
    let tail_len = if rest.len() < 56 { 64 } else { 128 };
    tail[tail_len - 8..tail_len].copy_from_slice(&bits.to_be_bytes());
    compress(&mut state, &tail[..64]);
    if tail_len == 128 { compress(&mut state, &tail[64..128]); }
    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() { out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes()); }
    out
}

fn compress(state: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 64];
    for (i, chunk) in block.as_chunks::<4>().0.iter().take(16).enumerate() {
        w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let t2 = s0.wrapping_add(maj);
        h = g; g = f; f = e; e = d.wrapping_add(t1);
        d = c; c = b; b = a; a = t1.wrapping_add(t2);
    }
    for (sum, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) { *sum = sum.wrapping_add(value); }
}

/// Rounds a 768-number direction to i8. The vector is first divided by its
/// largest absolute number (if that is not zero), so whatever scale the model
/// gave the vector, its largest number takes the whole scale. Each number is
/// then rounded to the nearest step of `round((x / max) * 127)`, clamped to
/// -127..=127. `round` takes halves away from zero (`0.5` becomes 64, `-0.5`
/// becomes -64), the same on every system. Each stored number is therefore off
/// by at most half a step of the scaled direction (about 0.004 on a typical
/// unit vector, where the largest number is around 0.13), and cosine does not
/// mind the scaling because it divides by the lengths anyway. A vector of all
/// zeros stays all zeros. `None` for another length or a number that is not
/// finite.
pub fn quantize(vector: &[f32]) -> Option<[i8; DIMS]> {
    if vector.len() != DIMS || vector.iter().any(|x| !x.is_finite()) { return None }
    let largest = vector.iter().fold(0.0f32, |most, x| most.max(x.abs()));
    let mut out = [0i8; DIMS];
    if largest <= 0.0 { return Some(out) }
    for (slot, &x) in out.iter_mut().zip(vector) {
        *slot = (x / largest * 127.0).round().clamp(-127.0, 127.0) as i8;
    }
    Some(out)
}

/// Cosine similarity of two saved directions. The sums are exact 64-bit
/// integers; only the last division is floating point.
pub fn cosine(a: &[i8; DIMS], b: &[i8; DIMS]) -> f32 {
    let (mut dot, mut aa, mut bb) = (0i64, 0i64, 0i64);
    for (&x, &y) in a.iter().zip(b) {
        let (x, y) = (i64::from(x), i64::from(y));
        dot += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa > 0 && bb > 0 { (dot as f64 / ((aa as f64) * (bb as f64)).sqrt()) as f32 } else { 0.0 }
}

/// The key that names one photo in the store: SHA-256 over its path, size,
/// modification time and sidecar modification time (`meta::sidecar`). No name
/// or path is ever written into a shard, only this.
///
/// Layout, all little-endian: the tag `bridgecraft.photo.v1\0`; the length of
/// the path in bytes and the path's own bytes (`OsStr::as_encoded_bytes`, so
/// the key is stable for a path on one system and differs for a path copied to
/// another); the size as u64; then two times, each a marker (0 for none, 1 for
/// a time at or after 1970, 2 for one before it) followed, when present, by
/// seconds and nanoseconds since 1970.
///
/// Times come from the filesystem: NTFS keeps 100-nanosecond steps, APFS and
/// ext4 finer ones, FAT two seconds, and a copied file whose time was not
/// preserved gets a new one. Whatever `metadata().modified()` reports is what
/// is hashed, so the key stays the same until the reported time changes; when
/// it does (or the sidecar appears, changes or goes), the old vector is simply
/// never asked for again and the photo is embedded again.
pub fn photo_key(path: &Path, size: u64, modified: Option<SystemTime>, sidecar_modified: Option<SystemTime>) -> [u8; 32] {
    let name = path.as_os_str().as_encoded_bytes();
    let mut bytes = Vec::with_capacity(32 + name.len());
    bytes.extend_from_slice(b"bridgecraft.photo.v1\0");
    bytes.extend((name.len() as u64).to_le_bytes());
    bytes.extend_from_slice(name);
    bytes.extend(size.to_le_bytes());
    put_time(&mut bytes, modified);
    put_time(&mut bytes, sidecar_modified);
    sha256(&bytes)
}

fn put_time(bytes: &mut Vec<u8>, time: Option<SystemTime>) {
    match time {
        None => bytes.push(0),
        Some(time) => match time.duration_since(UNIX_EPOCH) {
            Ok(since) => { bytes.push(1); put_duration(bytes, since) }
            Err(before) => { bytes.push(2); put_duration(bytes, before.duration()) }
        },
    }
}

fn put_duration(bytes: &mut Vec<u8>, span: Duration) {
    bytes.extend(span.as_secs().to_le_bytes());
    bytes.extend(span.subsec_nanos().to_le_bytes());
}

/// The same key, reading the file's size and modification time and its
/// sidecar's modification time from disk. A sidecar that is not there (or
/// cannot be asked about) counts as none.
pub fn photo_key_of(path: &Path) -> io::Result<[u8; 32]> {
    let photo = fs::metadata(path)?;
    let modified = photo.modified().ok();
    let sidecar_path = meta::sidecar(path);
    let sidecar_modified = fs::metadata(&sidecar_path).ok().and_then(|sidecar| sidecar.modified().ok());
    Ok(photo_key(path, photo.len(), modified, sidecar_modified))
}

/// The folder part of a shard's name: the first 8 bytes of SHA-256 of the
/// folder's path bytes, read big-endian. The caller names the folder the way
/// it will always be named (BridgeCraft uses the folder's path as listed).
pub fn folder_hash(folder: &Path) -> u64 {
    let digest = sha256(folder.as_os_str().as_encoded_bytes());
    u64::from_be_bytes([digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7]])
}

/// A shard's deterministic name: the folder hash in 16 hex digits, a dash, and
/// the shard number in at least four digits, then `.bin`
/// (`a1b2c3d4e5f60718-0000.bin`). Nothing about a photo is in it.
pub fn shard_name(folder: &Path, index: u32) -> String { format!("{:016x}-{index:04}.bin", folder_hash(folder)) }

/// The folder's hash and the number in a shard's name. Nothing if it isn't one: 16 hex digits,
/// a dash, at least four digits, then `.bin`.
fn shard_of(name: &str) -> Option<(u64, u32)> {
    let (head, rest) = name.split_once('-')?;
    let digits = rest.strip_suffix(".bin")?;
    if head.len() != 16 || !head.bytes().all(|b| b.is_ascii_hexdigit()) || digits.len() < 4 || !digits.bytes().all(|b| b.is_ascii_digit()) { return None }
    Some((u64::from_str_radix(head, 16).ok()?, digits.parse().ok()?))
}

/// A shard's bytes: header (magic, version, dimensions, the model's SHA-256,
/// the number of photos), then one `(key, i8 × 768)` per photo, then the
/// SHA-256 of everything before it as the trailing checksum. Every number is
/// little-endian. `entries` must be no more than [`MOST_PHOTOS`].
fn encode_shard(entries: &[Entry], model: &[u8; 32]) -> Vec<u8> {
    debug_assert!(entries.len() <= MOST_PHOTOS);
    let mut bytes = Vec::with_capacity(HEADER + entries.len() * ENTRY + CHECKSUM);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&(DIMS as u32).to_le_bytes());
    bytes.extend_from_slice(model);
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        bytes.extend_from_slice(&entry.key);
        bytes.extend(entry.vector.iter().map(|&value| value as u8));
    }
    let check = sha256(&bytes);
    bytes.extend_from_slice(&check);
    bytes
}

/// Reads and checks one shard file from its bytes. Nothing is trusted before
/// it is checked: the length is bounded by [`MOST_BYTES`], the count by
/// [`MOST_PHOTOS`], the length must be exactly what the count says, and the
/// trailing SHA-256 must match. A different model's SHA-256 is refused as
/// [`Refused::OtherModel`]; anything else wrong is [`Refused::Damaged`].
pub fn parse_shard(bytes: &[u8], model: &[u8; 32]) -> Result<Vec<Entry>, Refused> {
    if bytes.len() > MOST_BYTES as usize || bytes.len() < HEADER + CHECKSUM { return Err(Refused::Damaged) }
    if &bytes[..8] != MAGIC { return Err(Refused::Damaged) }
    if bytes_word(bytes, 8) != VERSION { return Err(Refused::Damaged) }
    if bytes_word(bytes, 12) != DIMS as u32 { return Err(Refused::Damaged) }
    if bytes[16..48] != model[..] { return Err(Refused::OtherModel) }
    let count = bytes_word(bytes, 48) as usize;
    if count > MOST_PHOTOS { return Err(Refused::Damaged) }
    let end = HEADER + count * ENTRY;
    if bytes.len() != end + CHECKSUM { return Err(Refused::Damaged) }
    if sha256(&bytes[..end])[..] != bytes[end..] { return Err(Refused::Damaged) }
    let mut entries = Vec::with_capacity(count);
    for n in 0..count {
        let at = HEADER + n * ENTRY;
        let mut key = [0u8; KEY];
        key.copy_from_slice(&bytes[at..at + KEY]);
        let mut vector = [0i8; DIMS];
        for (slot, byte) in vector.iter_mut().zip(&bytes[at + KEY..at + ENTRY]) { *slot = *byte as i8 }
        entries.push(Entry { key, vector });
    }
    Ok(entries)
}

fn bytes_word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The numbers of the shards that each folder has, by the folder's hash. Listing them takes a moment,
/// so whoever asks about many folders lists them once.
#[derive(Default)]
pub struct Shards { of: HashMap<u64, Vec<u32>>, all: usize }
impl Shards {
    /// In the order they were written.
    fn of(&self, folder: &Path) -> &[u32] { self.of.get(&folder_hash(folder)).map_or(&[], Vec::as_slice) }
}

impl Store {
    /// All shards that are there now.
    pub fn shards(&self) -> io::Result<Shards> {
        let mut found = Shards::default();
        let listing = match fs::read_dir(&self.dir) {
            Ok(listing) => listing,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
            Err(error) => return Err(error),
        };
        for item in listing.flatten() {
            let Some((hash, index)) = item.file_name().to_str().and_then(shard_of) else { continue };
            found.of.entry(hash).or_default().push(index);
            found.all += 1;
        }
        for all in found.of.values_mut() { all.sort_unstable() }
        Ok(found)
    }

    /// Every vector saved for `folder`'s photos under this model, read from the
    /// folder's shards. A shard from another model, a damaged one, one larger
    /// than any real shard, or one that cannot be read is skipped and counted
    /// in `ignored`; none of them is ever trusted, and the caller makes those
    /// photos again (in new shards). A shard refused because its header names
    /// another model is removed for this folder as well (best effort), so old
    /// models' shards do not stay for ever; damaged shards are left on disk
    /// (they may be a torn write, and their bytes are not trusted to tell why).
    /// A missing index folder, or one with no shards for this folder, is empty
    /// rather than an error. At most [`MOST_PHOTOS`] entries are taken from one
    /// shard and no shard larger than [`MOST_BYTES`] is read, so nothing on disk
    /// can ask for much memory.
    pub fn read_folder(&self, folder: &Path) -> io::Result<Found> { Ok(self.read_among(&self.shards()?, folder)) }

    /// The same, when the shards are listed already.
    pub fn read_among(&self, shards: &Shards, folder: &Path) -> Found {
        let mut kept: BTreeMap<[u8; 32], [i8; DIMS]> = BTreeMap::new();
        let mut ignored = 0usize;
        for &index in shards.of(folder) {
            let path = self.dir.join(shard_name(folder, index));
            let bytes = match files::read(&path, MOST_BYTES) {
                Ok(bytes) => bytes,
                Err(_) => { ignored += 1; continue }
            };
            match parse_shard(&bytes, &self.model) {
                // A key met in a later shard wins: the newer shard was written last.
                Ok(entries) => for entry in entries { kept.insert(entry.key, entry.vector); },
                Err(Refused::OtherModel) => { ignored += 1; let _ = fs::remove_file(&path); }
                Err(Refused::Damaged) => ignored += 1,
            }
        }
        Found { entries: kept.into_iter().map(|(key, vector)| Entry { key, vector }).collect(), ignored }
    }

    /// Saves new vectors for `folder`: `entries` are cut into shards of at
    /// most [`MOST_PHOTOS`], and each shard is written to a new file after the
    /// highest one this folder already has. No existing shard is ever changed
    /// or rewritten, so a new photo never touches old vectors, and a shard
    /// that is on disk stays exactly as it was written. A shard is never put
    /// in place of one that is there either: two windows on one folder may
    /// both pick the same number, and the one that arrives second finds the
    /// name taken and takes the next number (`write_shard`, with
    /// `fsutil::save_new_private` and `rename_new`). Each file is written to a
    /// private temporary beside it, synced, and moved without replacing;
    /// nothing about another window's shard is lost. Returns the paths written;
    /// nothing is written for no entries.
    pub fn append(&self, folder: &Path, entries: &[Entry]) -> io::Result<Vec<PathBuf>> { self.append_among(&mut self.shards()?, folder, entries) }

    /// The same, when the shards are listed already. The new ones are added to the list. With
    /// [`MOST_SHARDS`] there, nothing more is saved, so that a disk full of tiny folders can't fill this one.
    pub fn append_among(&self, shards: &mut Shards, folder: &Path, entries: &[Entry]) -> io::Result<Vec<PathBuf>> {
        if entries.is_empty() { return Ok(Vec::new()) }
        if shards.all >= MOST_SHARDS { return Err(io::Error::other("too many shards")) }
        library::make_home(&self.dir.join("shard")).map_err(io::Error::other)?;
        let mut next = match shards.of(folder).last() {
            Some(last) => last.checked_add(1).ok_or_else(|| io::Error::other("too many shards for one folder"))?,
            None => 0,
        };
        let mut written = Vec::with_capacity(entries.len().div_ceil(MOST_PHOTOS));
        for chunk in entries.chunks(MOST_PHOTOS) {
            let (path, used) = self.write_shard(folder, &encode_shard(chunk, &self.model), next)?;
            written.push(path);
            shards.of.entry(folder_hash(folder)).or_default().push(used);
            shards.all += 1;
            next = used.checked_add(1).ok_or_else(|| io::Error::other("too many shards for one folder"))?;
        }
        Ok(written)
    }

    /// Leaves only these for a folder, for when many saved ones are of photos that changed or left.
    /// The new shards are there before the old ones go, so nothing is lost if this is cut off.
    pub fn rewrite(&self, folder: &Path, entries: &[Entry]) -> io::Result<()> {
        let mut shards = self.shards()?;
        let old = shards.of(folder).to_vec();
        // Those go, so there is room for the new ones.
        shards.all -= old.len();
        self.append_among(&mut shards, folder, entries)?;
        for index in old { fsutil::remove_if_there(&self.dir.join(shard_name(folder, index)))? }
        Ok(())
    }

    /// Removes every shard in the store's folder — files named like shards
    /// (16 hex digits, a dash, at least four digits, `.bin`), for any source
    /// folder and any model — and nothing else. Returns the bytes freed, like
    /// `Kept::clear`: a missing folder, a name that is a folder, or a shard that
    /// cannot be removed counts for nothing and the rest still goes.
    pub fn clear(&self) -> u64 {
        let mut freed = 0u64;
        for item in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            if shard_of(name).is_none() { continue }
            let path = item.path();
            let size = fs::metadata(&path).map_or(0, |about| about.len());
            if fs::remove_file(&path).is_ok() { freed += size; }
        }
        freed
    }

    /// Writes one new shard for `folder`, starting at `index` and taking the
    /// first number that is free: a name already taken (`AlreadyExists`, from
    /// another window or anything else) is skipped, never replaced. Bounded by
    /// the shard number itself (a `u32` that cannot go further is an error).
    /// The temporary file is removed by `fsutil::save_new_private` on failure.
    fn write_shard(&self, folder: &Path, bytes: &[u8], mut index: u32) -> io::Result<(PathBuf, u32)> {
        loop {
            let path = self.dir.join(shard_name(folder, index));
            match fsutil::save_new_private(&path, bytes) {
                Ok(()) => return Ok((path, index)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    index = index.checked_add(1).ok_or_else(|| io::Error::other("too many shards for one folder"))?;
                }
                Err(error) => return Err(error),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs as std_fs;

    /// Deterministic pseudo-random numbers for the tests (SplitMix64).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        fn unit(&mut self) -> Vec<f32> {
            let mut v: Vec<f32> = (0..DIMS).map(|_| { let u = (self.next() >> 11) as f32 / ((1u64 << 53) as f32); u * 2.0 - 1.0 }).collect();
            let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            for x in &mut v { *x /= norm }
            v
        }
    }

    fn cosine_f32(a: &[f32], b: &[f32]) -> f32 {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let (aa, bb): (f32, f32) = (a.iter().map(|x| x * x).sum(), b.iter().map(|x| x * x).sum());
        dot / (aa * bb).sqrt()
    }

    fn key32(n: u32) -> [u8; 32] {
        let mut key = [0u8; 32];
        key[..4].copy_from_slice(&n.to_le_bytes());
        key
    }

    fn vector_of(seed: f32) -> [i8; DIMS] {
        let mut v = [0i8; DIMS];
        for (i, slot) in v.iter_mut().enumerate() { *slot = ((i as f32 * 0.37 + seed * 13.0).sin() * 100.0) as i8 }
        v
    }

    #[test]
    fn a_folder_can_be_left_with_fewer() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("s"), [7; 32]);
        let (here, other) = (Path::new("/photos/here"), Path::new("/photos/other"));
        let of = |n: u32| Entry { key: key32(n), vector: vector_of(n as f32) };
        for n in 0..5 { store.append(here, &[of(n)]).unwrap(); }
        store.append(other, &[of(9)]).unwrap();
        store.rewrite(here, &[of(1), of(3)]).unwrap();
        let keys = |p| store.read_folder(p).unwrap().entries.iter().map(|e| e.key).collect::<Vec<_>>();
        assert_eq!((keys(here), keys(other)), (vec![key32(1), key32(3)], vec![key32(9)]));
        assert_eq!(names_in(&d.path().join("s")).iter().filter(|n| n.ends_with(".bin")).count(), 2, "the old ones are gone");
        store.rewrite(here, &[]).unwrap();
        assert!(keys(here).is_empty() && keys(other).len() == 1);
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std_fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        all.sort();
        all
    }

    fn set_time(path: &Path, secs: u64) {
        let file = std_fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    fn hex(bytes: &[u8]) -> String { bytes.iter().map(|byte| format!("{byte:02x}")).collect() }

    #[test]
    fn sha256_matches_the_published_vectors() {
        // Empty, short, and the two lengths around the last-block boundary: 56 bytes (the padding spills
        // into a second block) and exactly 64 (no extra block at all).
        let fifty_six = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let sixty_four = b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmno";
        assert_eq!((fifty_six.len(), sixty_four.len()), (56, 64));
        for (input, expected) in [
            (&b""[..], "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
            (&b"abc"[..], "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
            (&fifty_six[..], "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"),
            (&sixty_four[..], "2ff100b36c386c65a1afc462ad53e25479bec9498ed00aa5a04de584bc25301b"),
        ] {
            assert_eq!(hex(&sha256(input)), expected, "SHA-256 of {} bytes", input.len());
        }
    }

    #[test]
    fn quantization_rounds_clamps_and_refuses_nonsense() {
        // The largest number (in size) takes the whole scale, whatever the vector's size.
        let mut vector = vec![0.0f32; DIMS];
        vector[0] = 2.0;
        vector[1] = -2.0;
        vector[2] = 1.0;
        vector[3] = -0.5;
        vector[4] = 0.25;
        vector[5] = 0.0;
        let q = quantize(&vector).expect("a 768-number direction quantizes");
        assert_eq!((q[0], q[1], q[2], q[3], q[4], q[5]), (127, -127, 64, -32, 16, 0), "x / max * 127, round half away from zero");
        // A vector of tiny numbers gives exactly the same steps: 0.036-sized numbers keep their full resolution.
        let small: Vec<f32> = vector.iter().map(|x| x * 0.018).collect();
        assert_eq!(quantize(&small).unwrap(), q, "scaling a vector must not change its stored steps");
        // All zeros stay all zeros; a huge vector is scaled the same way.
        assert_eq!(quantize(&[0.0; DIMS]).unwrap(), [0i8; DIMS]);
        let mut huge = vec![0.0f32; DIMS];
        huge[7] = -1.0e30;
        huge[8] = 5.0e29;
        let q = quantize(&huge).unwrap();
        assert_eq!((q[7], q[8]), (-127, 64));
        // Wrong length and non-finite numbers are refused.
        assert_eq!(quantize(&[0.0; 5]), None);
        let mut bad = vec![0.0f32; DIMS];
        bad[10] = f32::NAN;
        assert_eq!(quantize(&bad), None, "a direction must be finite");
        bad[10] = f32::INFINITY;
        assert_eq!(quantize(&bad), None);
    }

    #[test]
    fn a_quantized_direction_is_off_by_at_most_half_a_step_and_keeps_its_ranking() {
        let mut rng = Rng(42);
        // Each number is rounded to the nearest step after scaling by the largest, so it is off by at most half a step.
        // Typical model numbers are small (around 0.036); scaling them down must not cost steps.
        for _ in 0..8 {
            let direction: Vec<f32> = rng.unit().iter().map(|x| x * 0.036).collect();
            let largest = direction.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            let q = quantize(&direction).unwrap();
            let worst = direction.iter().zip(&q).map(|(x, &q)| (q as f32 - x / largest * 127.0).abs()).fold(0.0f32, f32::max);
            assert!(worst <= 0.5 + 1e-3, "a stored number was off by {worst} steps");
        }
        // Cosine is barely moved: far below the floors used for matching.
        let mut worst = 0.0f32;
        for _ in 0..300 {
            let (a, b) = (rng.unit(), rng.unit());
            let exact = cosine_f32(&a, &b);
            let stored = cosine(&quantize(&a).unwrap(), &quantize(&b).unwrap());
            worst = worst.max((exact - stored).abs());
        }
        assert!(worst < 0.01, "a cosine moved by {worst}");
        // A clear ranking stays the same after storing as i8.
        let query = rng.unit();
        let stored_query = quantize(&query).unwrap();
        let mut before = Vec::new();
        let mut after = Vec::new();
        for n in 0..48 {
            let wanted = 0.99 - n as f32 * 0.02;
            let mut other = rng.unit();
            let dot: f32 = other.iter().zip(&query).map(|(x, y)| x * y).sum();
            for (o, q) in other.iter_mut().zip(&query) { *o -= dot * q }
            let length = other.iter().map(|x| x * x).sum::<f32>().sqrt();
            let sin = (1.0 - wanted * wanted).max(0.0).sqrt();
            let candidate: Vec<f32> = (0..DIMS).map(|k| query[k] * wanted + other[k] / length * sin).collect();
            before.push(cosine_f32(&query, &candidate));
            after.push(cosine(&stored_query, &quantize(&candidate).unwrap()));
        }
        assert!(before.windows(2).all(|pair| pair[0] > pair[1]), "the test's own ranking is strictly descending");
        assert!(after.windows(2).all(|pair| pair[0] > pair[1]), "storing as i8 kept the order: {after:?}");
        assert!(after.iter().zip(&before).all(|(a, b)| (a - b).abs() < 0.02));
        assert!((cosine(&stored_query, &stored_query) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn a_photo_key_changes_with_every_part_and_never_holds_the_path() {
        let path = Path::new("/photos/holiday/secret beach.png");
        let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let base = photo_key(path, 1234, Some(time), None);
        assert_eq!(base, photo_key(path, 1234, Some(time), None), "same facts, same key");
        assert_ne!(base, photo_key(Path::new("/photos/holiday/other.png"), 1234, Some(time), None), "path");
        assert_ne!(base, photo_key(path, 1235, Some(time), None), "size");
        assert_ne!(base, photo_key(path, 1234, Some(time + Duration::from_secs(1)), None), "date");
        assert_ne!(base, photo_key(path, 1234, None, None), "no date");
        assert_ne!(base, photo_key(path, 1234, Some(time), Some(time)), "sidecar date");
        assert_eq!(base.len(), 32);
        // Times before 1970 and fractions of a second are part of the key too.
        let old = UNIX_EPOCH - Duration::from_secs(5);
        assert_ne!(photo_key(path, 1234, Some(old), None), photo_key(path, 1234, Some(old - Duration::from_secs(1)), None));
        assert_ne!(photo_key(path, 1234, Some(time), None), photo_key(path, 1234, Some(time + Duration::from_millis(1)), None));
        assert_eq!(photo_key(path, 1234, Some(old), None), photo_key(path, 1234, Some(old), None));
        // The key is a SHA-256-sized value, not the path itself.
        assert!(!base.windows(6).any(|w| w == b"secret") && !base.windows(7).any(|w| w == b"holiday"));
    }

    #[test]
    fn the_key_of_a_real_file_follows_its_size_date_and_sidecar_date() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("secret photo.png");
        std_fs::write(&photo, b"pixels").unwrap();
        set_time(&photo, 1_700_000_000);
        let plain = photo_key_of(&photo).unwrap();
        assert_eq!(plain, photo_key_of(&photo).unwrap());
        // A sidecar beside it changes the key; changing the sidecar's date changes it again.
        let sidecar = meta::sidecar(&photo);
        assert_eq!(sidecar, dir.path().join("secret photo.png.xmp"));
        std_fs::write(&sidecar, b"<xmp/>").unwrap();
        set_time(&sidecar, 1_700_000_100);
        let with_sidecar = photo_key_of(&photo).unwrap();
        assert_ne!(plain, with_sidecar, "a sidecar changes the key");
        set_time(&sidecar, 1_700_000_200);
        assert_ne!(with_sidecar, photo_key_of(&photo).unwrap(), "a changed sidecar date changes the key");
        std_fs::remove_file(&sidecar).unwrap();
        assert_eq!(photo_key_of(&photo).unwrap(), plain, "without a sidecar again the first key");
        // Changing the photo's size or date changes the key.
        std_fs::write(&photo, b"more pixels than before").unwrap();
        set_time(&photo, 1_700_000_000);
        let bigger = photo_key_of(&photo).unwrap();
        assert_ne!(plain, bigger, "a changed size changes the key");
        set_time(&photo, 1_700_000_050);
        assert_ne!(bigger, photo_key_of(&photo).unwrap(), "a changed date changes the key");
        assert!(photo_key_of(&dir.path().join("missing.png")).is_err());
    }

    #[test]
    fn many_folders_are_listed_once_and_have_an_end() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("photos"), [7; 32]);
        let entry = |n: usize| Entry { key: key32(n as u32), vector: vector_of(n as f32) };
        let folder = |n: usize| PathBuf::from(format!("/drive/{n}"));
        let mut shards = store.shards().unwrap();
        for n in 0..MOST_SHARDS { assert_eq!(store.append_among(&mut shards, &folder(n % 7), &[entry(n)]).unwrap().len(), 1) }
        assert!(store.append_among(&mut shards, &folder(1), &[entry(99)]).is_err() && store.append(&folder(8), &[entry(99)]).is_err(), "no more files than that");
        assert_eq!(names_in(&dir.path().join("photos")).len(), MOST_SHARDS);
        // What was added is in the list, and the same is there when it is made again.
        for shards in [shards, store.shards().unwrap()] {
            for n in 0..7 { assert_eq!(store.read_among(&shards, &folder(n)).entries.len(), (n..MOST_SHARDS).step_by(7).count()) }
        }
    }

    #[test]
    fn shard_names_are_made_from_the_folder_hash_and_index() {
        let (a, b) = (Path::new("/photos/holiday"), Path::new("/photos/work"));
        let name = shard_name(a, 0);
        assert_eq!(name, format!("{:016x}-0000.bin", folder_hash(a)));
        assert_eq!(name.len(), 16 + 1 + 4 + 4);
        assert_eq!(shard_name(a, 0), name, "deterministic");
        assert_eq!(shard_name(a, 42), format!("{:016x}-0042.bin", folder_hash(a)));
        assert_ne!(shard_name(a, 0), shard_name(b, 0), "different folders, different shards");
        assert_ne!(shard_name(a, 0), shard_name(a, 1), "different indexes, different shards");
        assert!(name.bytes().all(|b| b.is_ascii_hexdigit() || matches!(b, b'-' | b'.' | b'b' | b'i' | b'n')));
    }

    #[test]
    fn a_shard_round_trips_and_holds_no_names_or_paths() {
        let dir = tempfile::tempdir().unwrap();
        let model = [7u8; 32];
        let store = Store::new(dir.path(), model);
        let folder = Path::new("/a-secret-folder-name/photos");
        let keys = [key32(1), key32(2), key32(3)];
        let entries: Vec<Entry> = keys.iter().enumerate().map(|(n, key)| Entry { key: *key, vector: vector_of(n as f32 / 10.0) }).collect();
        let written = store.append(folder, &entries).unwrap();
        assert_eq!(written.len(), 1);
        assert_eq!(written[0], dir.path().join(shard_name(folder, 0)));
        let bytes = std_fs::read(&written[0]).unwrap();
        assert_eq!(bytes.len(), HEADER + 3 * ENTRY + CHECKSUM);
        assert!(bytes.starts_with(MAGIC));
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), VERSION);
        assert_eq!(u32::from_le_bytes(bytes[12..16].try_into().unwrap()), DIMS as u32);
        assert_eq!(&bytes[16..48], &model, "the header names the model by its SHA-256");
        assert_eq!(u32::from_le_bytes(bytes[48..52].try_into().unwrap()), 3);
        assert_eq!(&bytes[HEADER + 3 * ENTRY..], &sha256(&bytes[..HEADER + 3 * ENTRY]), "the file ends with its checksum");
        for secret in [&b"secret"[..], &b"Secret"[..], &b"photos"[..], &b".png"[..]] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret), "a name or path was written into the shard");
        }
        // Only the shard is there, and nothing else (no temporary left behind).
        assert_eq!(names_in(dir.path()), [written[0].file_name().unwrap().to_string_lossy().into_owned()]);
        // Reading it back gives one vector per photo, sorted by key.
        let found = store.read_folder(folder).unwrap();
        assert_eq!((found.ignored, found.len(), found.is_empty()), (0, 3, false));
        let mut expected = entries.clone();
        expected.sort_by_key(|entry| entry.key);
        assert_eq!(found.entries, expected);
        assert_eq!(found.vector(&keys[1]), Some(&entries[1].vector));
        assert_eq!(found.vector(&key32(9)), None);
        assert_eq!(parse_shard(&bytes, &model).unwrap(), expected);
    }

    #[test]
    fn a_new_photo_writes_a_new_shard_and_never_changes_an_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [1u8; 32]);
        let folder = Path::new("/photos/album");
        let entry = |n: u32| Entry { key: key32(n), vector: vector_of(n as f32) };
        let first = store.append(folder, &[entry(1), entry(2)]).unwrap();
        assert_eq!(first, vec![dir.path().join(shard_name(folder, 0))]);
        let before = std_fs::read(&first[0]).unwrap();

        let second = store.append(folder, &[entry(3)]).unwrap();
        assert_eq!(second, vec![dir.path().join(shard_name(folder, 1))], "a new photo gets a new shard");
        assert_eq!(std_fs::read(&first[0]).unwrap(), before, "the old shard is byte for byte what it was");

        let third = store.append(folder, &[entry(4), entry(5)]).unwrap();
        assert_eq!(third, vec![dir.path().join(shard_name(folder, 2))], "the open shard is not filled up later: written once, never changed");
        assert_eq!(std_fs::read(&first[0]).unwrap(), before);
        assert_eq!(std_fs::read(&second[0]).unwrap().len(), HEADER + ENTRY + CHECKSUM);
        let found = store.read_folder(folder).unwrap();
        assert_eq!((found.len(), found.ignored), (5, 0));
        assert_eq!(names_in(dir.path()).len(), 3);
        assert!(store.append(folder, &[]).unwrap().is_empty(), "nothing new, nothing written");
    }

    #[test]
    fn more_than_1024_photos_roll_to_the_next_shard() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [3u8; 32]);
        let folder = Path::new("/photos/big");
        let entries: Vec<Entry> = (0..2050u32).map(|n| Entry { key: key32(n), vector: vector_of(n as f32) }).collect();
        let written = store.append(folder, &entries).unwrap();
        assert_eq!(written, (0..3).map(|i| dir.path().join(shard_name(folder, i))).collect::<Vec<_>>());
        let sizes: Vec<u64> = written.iter().map(|p| std_fs::metadata(p).unwrap().len()).collect();
        assert_eq!(sizes, [MOST_BYTES, MOST_BYTES, (HEADER + 2 * ENTRY + CHECKSUM) as u64], "1,024 + 1,024 + 2 photos");
        let found = store.read_folder(folder).unwrap();
        assert_eq!((found.len(), found.ignored), (2050, 0));
        assert_eq!(found.vector(&key32(2049)), Some(&entries[2049].vector));
    }

    #[test]
    fn two_folders_never_share_a_shard() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [5u8; 32]);
        let (a, b) = (Path::new("/photos/a"), Path::new("/photos/b"));
        let (ea, eb) = (Entry { key: key32(1), vector: vector_of(1.0) }, Entry { key: key32(2), vector: vector_of(2.0) });
        store.append(a, std::slice::from_ref(&ea)).unwrap();
        store.append(b, std::slice::from_ref(&eb)).unwrap();
        assert_eq!(names_in(dir.path()).len(), 2);
        assert_eq!(store.read_folder(a).unwrap().entries, vec![ea]);
        assert_eq!(store.read_folder(b).unwrap().entries, vec![eb]);
        assert!(store.read_folder(Path::new("/photos/never")).unwrap().is_empty());
    }

    #[test]
    fn a_missing_index_folder_reads_as_empty_and_appending_creates_it() {
        let dir = tempfile::tempdir().unwrap();
        let index = dir.path().join("index").join("vectors");
        let store = Store::new(&index, [4u8; 32]);
        let folder = Path::new("/photos/a");
        assert!(!index.exists());
        assert_eq!(store.read_folder(folder).unwrap(), Found::default(), "a missing folder is not an error");
        let entry = Entry { key: key32(1), vector: vector_of(0.0) };
        store.append(folder, std::slice::from_ref(&entry)).unwrap();
        assert_eq!(store.read_folder(folder).unwrap().entries, vec![entry]);
        assert_eq!(store.dir(), index.as_path());
        assert_eq!(store.model(), &[4u8; 32]);
    }

    #[test]
    fn another_models_shards_are_removed_when_their_folder_is_read_and_made_again() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Path::new("/photos/a");
        let (old, new) = ([1u8; 32], [2u8; 32]);
        let first = Store::new(dir.path(), old);
        let entries: Vec<Entry> = [1u32, 2].map(|n| Entry { key: key32(n), vector: vector_of(n as f32) }).to_vec();
        let p0 = first.append(folder, &entries).unwrap()[0].clone();

        // Another model's store does not trust the old-model shard: it is counted and removed for this folder.
        let second = Store::new(dir.path(), new);
        let ignored = second.read_folder(folder).unwrap();
        assert_eq!((ignored.len(), ignored.ignored), (0, 1));
        assert!(!p0.exists(), "a shard of another model is removed when its folder is read");
        // Making the photos again writes a fresh shard (number 0 is free again) with the new model's number.
        let fresh = Entry { key: key32(2), vector: vector_of(9.0) };
        let p1 = second.append(folder, std::slice::from_ref(&fresh)).unwrap()[0].clone();
        assert_eq!(p1, dir.path().join(shard_name(folder, 0)));
        assert_eq!(std_fs::read(&p1).unwrap().len(), HEADER + ENTRY + CHECKSUM);
        let made = second.read_folder(folder).unwrap();
        assert_eq!((made.entries, made.ignored), (vec![fresh.clone()], 0));
        // Read with the old model, the new shard is the stranger: ignored and removed as well.
        let stale = first.read_folder(folder).unwrap();
        assert_eq!((stale.len(), stale.ignored), (0, 1));
        assert!(!p1.exists());
    }

    #[test]
    fn clear_removes_only_files_named_like_shards_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [13u8; 32]);
        let (a, b) = (Path::new("/photos/a"), Path::new("/photos/b"));
        let entry = |n: u32| Entry { key: key32(n), vector: vector_of(n as f32) };
        let pa = store.append(a, &[entry(1)]).unwrap()[0].clone();
        let pb = store.append(b, &[entry(2)]).unwrap()[0].clone();
        // A shard of another model in the same folder is cleared too.
        let other = Store::new(dir.path(), [14u8; 32]);
        let pc = other.append(a, &[entry(3)]).unwrap()[0].clone();
        // Things that are not shard names must survive.
        let keep = ["notes.txt", "abcdef0123456789-0000.bin.tmp", "abcdef0123456789-12.bin", "short-0000.bin", "zzzzzzzzzzzzzzzz-0000.bin", ".bridgecraft-1-2.tmp"];
        for name in keep { std_fs::write(dir.path().join(name), b"keep me").unwrap(); }
        // A folder named like a shard is left alone too.
        std_fs::create_dir(dir.path().join("abcdef0123456789-0001.bin")).unwrap();
        let sizes: u64 = [&pa, &pb, &pc].iter().map(|path| std_fs::metadata(path).unwrap().len()).sum();
        let freed = store.clear();
        assert_eq!(freed, sizes, "clearing reports the bytes of the shards removed");
        assert!(!pa.exists() && !pb.exists() && !pc.exists());
        for name in keep { assert!(dir.path().join(name).exists(), "{name} was removed by clear"); }
        assert!(dir.path().join("abcdef0123456789-0001.bin").is_dir(), "a folder named like a shard is not a shard");
        assert_eq!(store.clear(), 0, "nothing left to clear");
        assert!(store.read_folder(a).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_shard_is_never_trusted_whatever_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let model = [6u8; 32];
        let store = Store::new(dir.path(), model);
        let folder = Path::new("/photos/a");
        let entries = [Entry { key: key32(1), vector: vector_of(1.0) }, Entry { key: key32(2), vector: vector_of(2.0) }];
        let p0 = store.append(folder, &entries).unwrap()[0].clone();
        let good = std_fs::read(&p0).unwrap();
        assert_eq!(parse_shard(&good, &model).unwrap().len(), 2, "the bytes are good to begin with");

        // Flipping any single byte anywhere — header, keys, vectors, checksum — is caught.
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] ^= 0x5a;
            assert!(parse_shard(&bad, &model).is_err(), "byte {at} was not noticed");
        }
        // Every cut-short length and some longer ones are refused.
        for cut in (0..good.len()).step_by(13).chain([0, 1, 7, 8, HEADER - 1, HEADER, good.len() - CHECKSUM - 1, good.len() - CHECKSUM, good.len() - 1]) {
            assert!(parse_shard(&good[..cut], &model).is_err(), "a shard cut at {cut} was trusted");
        }
        let mut longer = good.clone();
        longer.push(0);
        assert_eq!(parse_shard(&longer, &model), Err(Refused::Damaged));
        assert_eq!(parse_shard(&[], &model), Err(Refused::Damaged));
        assert_eq!(parse_shard(&[0xAB; 200], &model), Err(Refused::Damaged));
        // A plausible header that claims too many photos is refused before any memory is asked for.
        let mut lying = good.clone();
        lying[48..52].copy_from_slice(&1025u32.to_le_bytes());
        assert_eq!(parse_shard(&lying, &model), Err(Refused::Damaged));
        // Another model's number in the header is not ours to read.
        assert_eq!(parse_shard(&good, &[9u8; 32]), Err(Refused::OtherModel));
        // A whole file larger than any real shard is refused without being read.
        assert_eq!(parse_shard(&vec![0u8; MOST_BYTES as usize + 1], &model), Err(Refused::Damaged));
    }

    #[test]
    fn read_folder_skips_damaged_huge_and_unreadable_shards_and_keeps_the_good_ones() {
        let dir = tempfile::tempdir().unwrap();
        let model = [8u8; 32];
        let store = Store::new(dir.path(), model);
        let folder = Path::new("/photos/a");
        let good = [Entry { key: key32(1), vector: vector_of(1.0) }];
        let p0 = store.append(folder, &good).unwrap()[0].clone();
        let valid = std_fs::read(&p0).unwrap();
        // Shard 1: cut short. Shard 2: a flipped byte. Shard 3: larger than any real shard.
        std_fs::write(dir.path().join(shard_name(folder, 1)), &valid[..valid.len() / 2]).unwrap();
        let mut flipped = valid.clone();
        flipped[HEADER + 5] ^= 0xff;
        std_fs::write(dir.path().join(shard_name(folder, 2)), &flipped).unwrap();
        std_fs::write(dir.path().join(shard_name(folder, 3)), vec![0u8; MOST_BYTES as usize + 1]).unwrap();
        // Shard 4: a folder where a shard should be. Something else entirely beside them.
        std_fs::create_dir(dir.path().join(shard_name(folder, 4))).unwrap();
        std_fs::write(dir.path().join("notes.txt"), b"not a shard").unwrap();
        let found = store.read_folder(folder).unwrap();
        assert_eq!(found.entries, good, "the good shard is still read");
        assert_eq!(found.ignored, 4, "each bad shard is ignored and counted; unrelated files are not shards");
        // A new photo is still saved to a fresh index after the bad ones.
        let next = store.append(folder, &[Entry { key: key32(2), vector: vector_of(2.0) }]).unwrap();
        assert_eq!(next, vec![dir.path().join(shard_name(folder, 5))]);
        // Damaged shards (and a folder that merely has a shard's name) stay on disk; only another model's is removed.
        assert!(dir.path().join(shard_name(folder, 1)).exists() && dir.path().join(shard_name(folder, 2)).exists());
        assert!(dir.path().join(shard_name(folder, 3)).exists() && dir.path().join(shard_name(folder, 4)).is_dir());
    }

    #[test]
    fn two_windows_taking_the_same_next_number_never_overwrite_each_others_shard() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [11u8; 32]);
        let folder = Path::new("/photos/shared");
        // Another window has just taken number 0 while this one was still working it out.
        let taken = dir.path().join(shard_name(folder, 0));
        let theirs = b"another window's shard".to_vec();
        std_fs::write(&taken, &theirs).unwrap();
        let entry = Entry { key: key32(1), vector: vector_of(1.0) };
        // Asking for a new shard "from 0" must never replace what is there: the next free number is used.
        let (path, used) = store.write_shard(folder, &encode_shard(std::slice::from_ref(&entry), &store.model), 0).unwrap();
        assert_eq!(std_fs::read(&taken).unwrap(), theirs, "another window's shard was overwritten");
        assert_eq!(used, 1, "the new shard takes the next free number");
        assert_eq!(path, dir.path().join(shard_name(folder, 1)));
        assert_eq!(parse_shard(&std_fs::read(&path).unwrap(), &[11u8; 32]).unwrap(), vec![entry]);
        // Nothing else was left beside the shards.
        assert_eq!(names_in(dir.path()), [shard_name(folder, 0), shard_name(folder, 1)]);
    }

    #[test]
    fn two_windows_appending_at_once_never_overwrite_and_lose_no_photo() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path(), [12u8; 32]);
        let folder = Path::new("/photos/shared").to_path_buf();
        let handles: Vec<_> = (0..2u32).map(|n| {
            let store = store.clone();
            let folder = folder.clone();
            std::thread::spawn(move || store.append(&folder, &[Entry { key: key32(n), vector: vector_of(n as f32) }]).unwrap())
        }).collect();
        let mut written: Vec<PathBuf> = handles.into_iter().flat_map(|h| h.join().unwrap()).collect();
        written.sort();
        assert_eq!(written.len(), 2);
        assert_ne!(written[0], written[1], "both windows wrote the same shard");
        let found = store.read_folder(&folder).unwrap();
        assert_eq!((found.len(), found.ignored), (2, 0), "neither window's photo was lost");
        assert!(found.vector(&key32(0)).is_some() && found.vector(&key32(1)).is_some());
    }
}
