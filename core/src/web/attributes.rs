//! What the system keeps beside a file's contents. The disk in a browser's memory
//! has none of it, no other users, no cloud and no other copies of BridgeCraft.
use crate::disk::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::Path;

pub fn is_online_only(_: &Metadata) -> bool { false }
pub fn is_marked_hidden(_: &Metadata) -> bool { false }
pub fn allow_downloads() {}
pub fn room(_: &Path) -> Option<u64> { Some(disk::room()) }
pub fn open_at_once(file: &Path) -> io::Result<File> { File::open(file) }
pub fn may_wait(_: &File) -> io::Result<()> { Ok(()) }
pub fn as_private(_: &mut OpenOptions, _: &Metadata) {}
pub fn for_us_only(_: &mut OpenOptions) {}
pub fn close_to_others(_: &Path) {}
pub fn make_hidden(_: &Path) -> io::Result<()> { Ok(()) }
pub fn copy(_: &Path, _: &File) {}
pub fn swap(new: &Path, old: &Path) -> io::Result<()> { disk::rename(new, old) }
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    if disk::there_is(to) { return Err(io::ErrorKind::AlreadyExists.into()) }
    disk::rename(from, to)
}
pub fn hold(_: &Path) -> io::Result<Option<File>> { Ok(None) }
