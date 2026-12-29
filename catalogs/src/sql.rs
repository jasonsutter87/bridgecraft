//! Opens a database that someone else made, so that nothing in it can do more than be read.
use crate::Refused;
use rusqlite::config::DbConfig;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags, Row};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

/// The longest text or row, and the longest statement. Names and paths are much shorter.
const LONGEST: i32 = 1 << 16;
/// All text of one catalog together. A small file can make up any amount of it while it is read.
const MOST_TEXT: usize = if cfg!(test) { 4 << 20 } else { 256 << 20 };
/// What SQLite may use itself, as to put millions of photos in order.
const MOST_MEMORY: usize = if cfg!(test) { 64 << 20 } else { 1 << 30 };
/// How many steps SQLite does before it asks whether to stop.
const STEPS: i32 = 10_000;

pub struct Db { it: Connection, stop: Arc<AtomicBool>, text: Cell<usize> }

impl Db {
    pub fn open(file: &Path, stop: &Arc<AtomicBool>) -> Result<Db, Refused> {
        if ["-wal", "-journal"].iter().any(|end| beside(file, end).metadata().is_ok_and(|m| m.len() > 0)) { return Err(Refused::InUse) }
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut it = Connection::open_with_flags(address(file)?, flags)?;
        // Nothing the file brings along is run, and no other file is opened.
        it.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
        it.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
        it.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
        it.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
        for (what, most) in [(Limit::SQLITE_LIMIT_LENGTH, LONGEST), (Limit::SQLITE_LIMIT_SQL_LENGTH, LONGEST), (Limit::SQLITE_LIMIT_ATTACHED, 0)] { it.set_limit(what, most)?; }
        it.execute_batch("PRAGMA query_only = 1; PRAGMA cell_size_check = 1; PRAGMA mmap_size = 0; PRAGMA temp_store = 2;")?;
        it.execute_batch(&format!("PRAGMA hard_heap_limit = {MOST_MEMORY};"))?;
        // One question can take long by itself, too.
        let told = stop.clone();
        it.progress_handler(STEPS, Some(move || told.load(SeqCst)))?;
        Ok(Db { it, stop: stop.clone(), text: Cell::new(0) })
    }

    /// Whether it has all of these tables.
    pub fn has(&self, tables: &[&str]) -> Result<bool, Refused> {
        for t in tables { if self.one("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", t)? != Some(1) { return Ok(false) } }
        Ok(true)
    }

    /// A number that is alone in its answer.
    pub fn one(&self, ask: &str, about: &str) -> Result<Option<i64>, Refused> {
        let mut ask = self.it.prepare(ask)?;
        let mut rows = ask.query([about])?;
        Ok(match rows.next()? { Some(r) => r.get(0)?, None => None })
    }

    /// Hands over each row, until there are more than `most`.
    pub fn each(&self, ask: &str, most: usize, mut take: impl FnMut(&Row) -> rusqlite::Result<()>) -> Result<(), Refused> {
        let mut ask = self.it.prepare(ask)?;
        let wide = ask.column_count();
        let (mut rows, mut n) = (ask.query([])?, 0);
        while let Some(r) = rows.next()? {
            if self.stop.load(SeqCst) { return Err(Refused::Stopped) }
            n += 1;
            for i in 0..wide { if let ValueRef::Text(t) | ValueRef::Blob(t) = r.get_ref(i)? { self.text.set(self.text.get() + t.len()) } }
            if n > most || self.text.get() > MOST_TEXT { return Err(Refused::TooLarge) }
            take(r)?;
        }
        Ok(())
    }
}

fn beside(file: &Path, end: &str) -> PathBuf { let mut p = file.as_os_str().to_owned(); p.push(end); p.into() }

/// How SQLite wants to be told that nobody writes to a file, us included: then it makes no file beside it and takes no lock.
fn address(file: &Path) -> Result<String, Refused> {
    let whole = std::path::absolute(file).map_err(|e| Refused::Damaged(e.to_string()))?;
    let text = whole.to_str().ok_or(Refused::Missing)?;
    let text = if cfg!(windows) { text.replace('\\', "/") } else { text.into() };
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() { if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) { out.push(b as char) } else { out += &format!("%{b:02X}") } }
    Ok(out + "?mode=ro&immutable=1")
}
