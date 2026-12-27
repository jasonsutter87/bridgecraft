//! A folder's own order, made by dragging. It is kept where Adobe Bridge keeps it, in a
//! hidden file `.BridgeSort` in the folder, so that both show the same.
//!
//! Adobe doesn't describe that file. People who looked into theirs found one line for each
//! file: its name, and right behind it when the file was made, as in `a.jpg20180923184225`.
//! They also found that Bridge goes by the name, and shows the order with another time as well.
//! So we don't write one down: whoever gets the folder would learn it.
use crate::words::t;
use crate::disk as fs;
use crate::entry::{natural, Entry, Kind};
use crate::rename::Step;
use crate::{attributes, files, fsutil};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use crate::clock::Instant;
use std::time::Duration;

pub const NAME: &str = ".BridgeSort";
const MOST_BYTES: u64 = 16 << 20;
/// Of a list that can be read back quickly.
const MOST_FILES: usize = 200_000;
/// Year to second.
const TIME: usize = 14;
const NO_TIME: &str = "19000101000000";

/// The names in order. None if the folder has no order, or not one that can be read.
pub fn read(dir: &Path) -> Option<Vec<PathBuf>> { names(&dir.join(NAME)).ok().map(|all| all.into_iter().map(|n| dir.join(n)).collect()) }

fn names(file: &Path) -> io::Result<Vec<String>> {
    let text = files::text(file, MOST_BYTES)?;
    let damaged = || io::Error::new(io::ErrorKind::InvalidData, t("its order can't be read"));
    // As with XMP: more than this is no list of files, and would take long. Each file is a tag and its `key`.
    const MOST_NAMES: usize = 2 * MOST_FILES + 10;
    crate::xmp::size_within(&text, MOST_BYTES as usize, MOST_NAMES).map_err(|_| damaged())?;
    let doc = roxmltree::Document::parse(&text).map_err(|_| damaged())?;
    let list = doc.root_element().children().find(|n| n.has_tag_name("files")).ok_or_else(damaged)?;
    Ok(list.children().filter(|n| n.has_tag_name("item")).filter_map(|n| n.attribute("key")).filter_map(|key| {
        let at = key.len().checked_sub(TIME).filter(|at| key.is_char_boundary(*at) && key[*at..].bytes().all(|b| b.is_ascii_digit()));
        let name = &key[..at.unwrap_or(key.len())];
        // Only names, never a way to somewhere else.
        (!name.is_empty() && !name.contains(['/', '\\']) && name != "..").then(|| name.to_owned())
    }).collect())
}

/// Saves the order of the files in a folder.
pub fn save(dir: &Path, order: &[PathBuf]) -> io::Result<()> {
    let mut out = String::from("<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n<dirinfo>\n<files>\n");
    for p in order.iter().filter(|p| p.parent() == Some(dir)) {
        // Neither could be written down so that it reads back as it was.
        let Some(name) = p.file_name().and_then(|n| n.to_str()).filter(|n| !n.contains(char::is_control)) else { continue };
        let name = name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&apos;");
        out += &format!("<item key='{name}{NO_TIME}' />\n");
    }
    out += "</files>\n</dirinfo>\n";
    // Better no new order than one that can't be read again.
    if order.len() > MOST_FILES || out.len() as u64 > MOST_BYTES { return Err(io::Error::other(t("there are too many files in it"))) }
    let file = dir.join(NAME);
    // In a shared folder it could lead to a file of someone else's choice.
    if fs::is_symlink(&file) { return Err(io::Error::other(t("its .BridgeSort is a link"))) }
    // An order from Bridge that can't be read, or isn't on this computer, isn't ours to replace.
    if !fs::there_is(&file) { attributes::make_hidden(&file)? } else if files::about(&file)?.0.len() > 0 { names(&file)?; }
    fsutil::replace(&file, out.as_bytes())
}

/// Renamed files keep their place.
pub fn follow(steps: &[Step]) -> io::Result<()> {
    let mut by_folder: BTreeMap<&Path, HashMap<&PathBuf, &PathBuf>> = BTreeMap::new();
    for s in steps { if let Some(d) = s.from.parent() { by_folder.entry(d).or_default().insert(&s.from, &s.to); } }
    for (dir, moved) in by_folder {
        let Some(all) = read(dir) else { continue };
        if !all.iter().any(|p| moved.contains_key(p)) { continue }
        save(dir, &all.into_iter().map(|p| moved.get(&p).map_or(p, |to| to.to_path_buf())).collect::<Vec<_>>())?;
    }
    Ok(())
}

/// The order of one folder before and after files left it.
pub struct Left { dir: PathBuf, was: Vec<PathBuf>, is: Vec<PathBuf> }

/// How long to look for the files of an order. The window waits, a list can be made with hundreds of
/// thousands of names, and a drive in the network takes its time for each.
const MOMENT: Duration = Duration::from_secs(1);

/// Without those that are gone, as far as that can be found out in time.
fn still_there(all: Vec<PathBuf>, time: Duration) -> Vec<PathBuf> {
    let start = Instant::now();
    all.into_iter().filter(|p| start.elapsed() >= time || fsutil::is_taken(p)).collect()
}

/// Takes files that left out of the order of their folder. Their names would stay in the hidden
/// file, for whoever gets the folder later.
pub fn forget(gone: &[PathBuf]) -> io::Result<Vec<Left>> {
    let gone: HashSet<&PathBuf> = gone.iter().collect();
    let mut all = vec![];
    for dir in gone.iter().filter_map(|p| p.parent()).collect::<HashSet<_>>() {
        let Some(was) = read(dir) else { continue };
        let is: Vec<PathBuf> = was.iter().filter(|p| !gone.contains(p)).cloned().collect();
        if is.len() == was.len() { continue }
        // Those that went with another program needn't stay either.
        let is = still_there(is, MOMENT);
        save(dir, &is)?;
        all.push(Left { dir: dir.into(), was, is });
    }
    Ok(all)
}

/// Files that came back get their place again, unless the order was changed since.
/// What it returns is for those that are still to come.
pub fn remember(left: Vec<Left>) -> io::Result<Vec<Left>> {
    let mut rest = vec![];
    for l in left.into_iter().filter(|l| read(&l.dir).is_some_and(|now| now == l.is)) {
        let is = still_there(l.was.clone(), MOMENT);
        save(&l.dir, &is)?;
        if is.len() < l.was.len() { rest.push(Left { is, ..l }) }
    }
    Ok(rest)
}

/// Folders first, by name. Files that the order doesn't have yet come last, by name.
pub fn sort(items: &mut [Entry], order: &[PathBuf]) {
    let place: HashMap<&PathBuf, usize> = order.iter().enumerate().map(|(n, p)| (p, n)).collect();
    let of = |e: &Entry| if e.kind == Kind::Folder { None } else { Some(place.get(&e.path).copied().unwrap_or(usize::MAX)) };
    items.sort_by(|a, b| of(a).cmp(&of(b)).then_with(|| natural(&a.name, &b.name)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry;

    #[test]
    fn an_order_that_is_saved_can_be_read_again() {
        let d = tempfile::tempdir().unwrap();
        let mut all: Vec<PathBuf> = (0..MOST_FILES).map(|n| d.path().join(format!("{n}.jpg"))).collect();
        save(d.path(), &all).unwrap();
        assert!(read(d.path()).unwrap() == all);
        all.push(d.path().join("one more.jpg"));
        assert!(save(d.path(), &all).is_err());
        assert_eq!(read(d.path()).unwrap().len(), MOST_FILES, "the one before stays");
    }

    #[test]
    fn looking_for_what_is_gone_ends_in_time() {
        let d = tempfile::tempdir().unwrap();
        let all: Vec<PathBuf> = ["a.jpg", "gone.jpg"].iter().map(|n| d.path().join(n)).collect();
        std::fs::write(&all[0], b"x").unwrap();
        assert_eq!(still_there(all.clone(), MOMENT), all[..1]);
        assert_eq!(still_there(all.clone(), Duration::ZERO), all, "nobody loses their place because a drive is slow");
    }

    /// One of 3.5 MB took 20 seconds, wherever its folder was opened.
    #[test]
    fn an_order_made_to_be_slow_is_refused_at_once() {
        let d = tempfile::tempdir().unwrap();
        for word in ["a", "xmlns:a"] {
            let many: String = (0..60_000).map(|n| format!(" {word}{n}='x'")).collect();
            std::fs::write(d.path().join(NAME), format!("<dirinfo><files>{}</files></dirinfo>", format!("<item{many}/>").repeat(6))).unwrap();
            let start = std::time::Instant::now();
            assert!(read(d.path()).is_none());
            assert!(start.elapsed().as_secs() < 3, "{word}: {:?}", start.elapsed());
        }
        // A long honest one is still read.
        let items: String = (0..100_000).map(|n| format!("<item key='{n}.jpg{NO_TIME}' />\n")).collect();
        std::fs::write(d.path().join(NAME), format!("<dirinfo><files>{items}</files></dirinfo>")).unwrap();
        assert_eq!(read(d.path()).unwrap().len(), 100_000);
    }

    #[test]
    fn bridges_own_file_is_understood() {
        let d = tempfile::tempdir().unwrap();
        // As people have shown theirs.
        std::fs::write(d.path().join(NAME), "<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>\n<dirinfo>\n<files>\n<item key='5D_L0218.CR220180923184225' />\n<item key='a &amp; b.jpg19000101000000' />\n<item key='../x.jpg20180923183949' />\n<item key='plain.jpg' />\n<item />\n</files>\n</dirinfo>").unwrap();
        assert_eq!(read(d.path()).unwrap(), ["5D_L0218.CR2", "a & b.jpg", "plain.jpg"].map(|n| d.path().join(n)));
        for bad in ["", "<dirinfo>", "<other/>", "\0\0"] { std::fs::write(d.path().join(NAME), bad).unwrap(); assert!(read(d.path()).is_none(), "{bad:?}") }
        assert!(save(d.path(), &[d.path().join("a.jpg")]).is_err(), "and one that isn't understood stays as it is");
        assert_eq!(std::fs::read(d.path().join(NAME)).unwrap(), b"\0\0");
    }

    #[test]
    fn what_left_is_not_named_any_more_and_gets_its_place_back() {
        let d = tempfile::tempdir().unwrap();
        let all = ["c.jpg", "secret.jpg", "a.jpg"].map(|n| d.path().join(n));
        for p in &all { std::fs::write(p, "").unwrap() }
        let text = || std::fs::read_to_string(d.path().join(NAME)).unwrap();
        save(d.path(), &all).unwrap();
        assert!(text().contains("'secret.jpg19000101000000'"), "nor is it said when it was made: {}", text());
        std::fs::remove_file(&all[1]).unwrap();
        let left = forget(&all[1..2]).unwrap();
        assert!(!text().contains("secret") && read(d.path()).unwrap() == [all[0].clone(), all[2].clone()]);
        std::fs::write(&all[1], "").unwrap();
        assert!(remember(left).unwrap().is_empty() && read(d.path()).unwrap() == all);
        // Two went, and come back one after the other.
        for p in &all[..2] { std::fs::remove_file(p).unwrap() }
        let mut left = forget(&all[..2]).unwrap();
        for (p, now) in [(&all[1], &all[1..]), (&all[0], &all[..])] {
            std::fs::write(p, "").unwrap();
            left = remember(left).unwrap();
            assert_eq!((read(d.path()).unwrap().as_slice(), left.len()), (now, 3 - now.len()));
        }
        // Someone arranged them again meanwhile.
        let left = forget(&all[1..2]).unwrap();
        let new = [all[2].clone(), all[0].clone()];
        save(d.path(), &new).unwrap();
        assert!(remember(left).unwrap().is_empty());
        assert_eq!(read(d.path()).unwrap(), new);
        assert!(forget(&[d.path().join("other.jpg")]).unwrap().is_empty());
    }

    #[test]
    fn an_order_is_there_again_and_follows_a_rename() {
        let d = tempfile::tempdir().unwrap();
        let names = ["b.jpg", "it's <odd> & é 2.png", "c.jpg", "a.jpg"].map(|n| if cfg!(windows) { n.replace(['<', '>'], "") } else { n.into() });
        for n in names.iter().map(String::as_str).chain(["new 10.jpg", "new 2.jpg"]) { std::fs::write(d.path().join(n), n).unwrap() }
        std::fs::create_dir(d.path().join("folder")).unwrap();
        let order = names.clone().map(|n| d.path().join(n));
        save(d.path(), &order).unwrap();
        assert_eq!(read(d.path()).unwrap(), order);
        let listed = || { let mut all = entry::scan(d.path()).unwrap(); sort(&mut all, &read(d.path()).unwrap()); all.into_iter().map(|e| e.path.file_name().unwrap().to_str().unwrap().to_owned()).collect::<Vec<_>>() };
        assert_eq!(listed(), [["folder"].map(String::from).as_slice(), &names, &["new 2.jpg", "new 10.jpg"].map(String::from)].concat(), "and the file itself stays out of sight");
        let steps = [("a.jpg", "z.jpg"), ("new 2.jpg", "new 3.jpg")].map(|(a, b)| Step { from: d.path().join(a), to: d.path().join(b) });
        for s in &steps { std::fs::rename(&s.from, &s.to).unwrap() }
        follow(&steps).unwrap();
        assert_eq!(listed()[4..], ["z.jpg", "new 3.jpg", "new 10.jpg"]);
        #[cfg(unix)]
        {
            let (away, file) = (d.path().join("empty.txt"), d.path().join(NAME));
            std::fs::write(&away, "").unwrap();
            std::fs::remove_file(&file).unwrap();
            std::os::unix::fs::symlink(&away, &file).unwrap();
            assert!(save(d.path(), &order).is_err() && std::fs::read(&away).unwrap().is_empty());
        }
        // One without an order doesn't get one.
        let other = tempfile::tempdir().unwrap();
        follow(&[Step { from: other.path().join("a"), to: other.path().join("b") }]).unwrap();
        assert!(!other.path().join(NAME).exists());
    }
}
