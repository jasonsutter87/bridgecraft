//! Whether AI assistants may know where photos were taken. The person chooses it
//! in the app, and only the app writes it. Every answer reads it again, so a
//! change counts at once.
use crate::{files, fsutil};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Locations { #[default] Private, Full }

const FULL: &[u8] = b"full\n";

fn file(config: &Path) -> PathBuf { config.join("assistants-locations") }

/// Private, unless the file is there and says exactly the right word.
pub fn read(config: &Path) -> Locations {
    const MOST: u64 = 64;
    if files::read(&file(config), MOST).is_ok_and(|b| b == FULL) { Locations::Full } else { Locations::Private }
}

pub fn write(config: &Path, to: Locations) -> io::Result<()> {
    if to == Locations::Private { return fs::remove_file(file(config)).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) }
    fs::create_dir_all(config)?;
    fsutil::replace_private(&file(config), FULL)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anything_but_a_clear_yes_is_private() {
        let d = tempfile::tempdir().unwrap();
        let config = d.path().join("config");
        assert_eq!(read(&config), Locations::Private);
        write(&config, Locations::Private).unwrap();
        write(&config, Locations::Full).unwrap();
        assert_eq!(read(&config), Locations::Full);
        write(&config, Locations::Private).unwrap();
        assert_eq!(read(&config), Locations::Private);
        for odd in [&b""[..], b"full", b"Full\n", b"full\nprivate\n", b"private\n", b"\xFF\xFE", &[b'x'; 5000]] {
            fs::write(file(&config), odd).unwrap();
            assert_eq!(read(&config), Locations::Private, "{odd:?}");
        }
        fs::remove_file(file(&config)).unwrap();
        fs::create_dir(file(&config)).unwrap();
        assert_eq!(read(&config), Locations::Private, "a folder");
    }
}
