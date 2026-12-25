//! Updates: what is believed, unpacked and put in place. The signed files are in
//! `updates/`, made by its make.sh.
use bridgecraft_core::entry::Stamp;
use bridgecraft_core::update::archive::unpack;
use bridgecraft_core::update::place::{turn, Place, Turn};
use bridgecraft_core::update::{Keys, Manifest, News, Offer, Seen, Signed, Signer, Version};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn file(name: &str) -> Vec<u8> { fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/updates").join(name)).unwrap() }
fn text(name: &str) -> String { String::from_utf8(file(name)).unwrap() }
fn keys() -> Keys { Keys::read(&text("main.pub"), &text("spare.pub")).unwrap() }
fn signed(name: &str) -> Result<Signed, String> { Signed::open(&file(&format!("{name}.json")), &file(&format!("{name}.json.minisig")), &keys()) }
fn v(s: &str) -> Version { s.to_owned().try_into().unwrap() }
fn offer(name: &str, platform: &str) -> Offer {
    let News::Offer(o) = signed(name).unwrap().news(v("0.1.0"), Some(platform)).unwrap() else { panic!("nothing offered") };
    o
}

#[test]
fn only_our_two_keys_are_believed() {
    assert_eq!((signed("good").unwrap().signer, signed("spare").unwrap().signer), (Signer::Main, Signer::Spare));
    assert!(signed("stranger").is_err());
    let (manifest, signature) = (file("good.json"), file("good.json.minisig"));
    let open = |m: &[u8], s: &[u8]| Signed::open(m, s, &keys()).is_ok();
    assert!(open(&manifest, &signature));
    for other in [&b""[..], b"\xff\xfe", b"untrusted comment: x", &file("broken.json.minisig")] { assert!(!open(&manifest, other)) }
    // Any byte that is changed or missing is noticed, in the file and in what the signature says.
    for at in [0, manifest.len() / 2, manifest.len() - 1] {
        let mut m = manifest.clone();
        m[at] ^= 1;
        assert!(!open(&m, &signature));
    }
    assert!(!open(&manifest[..manifest.len() - 1], &signature));
    let said = text("good.json.minisig");
    let other = said.replace("trusted comment: timestamp", "trusted comment: timestomp");
    assert!(said != other && !open(&manifest, other.as_bytes()));
}

#[test]
fn without_two_different_keys_there_are_no_updates() {
    let (main, spare) = (text("main.pub"), text("spare.pub"));
    assert!(Keys::read(&main, &main).is_none() && Keys::read(&main, "").is_none());
    let placeholder = "untrusted comment: not made yet\nPLACEHOLDER\n";
    assert!(Keys::read(&main, placeholder).is_none() && Keys::read(placeholder, &spare).is_none());
    // Nobody may ship the keys of these tests, or none.
    assert!(Keys::built_in().is_some());
    for shipped in [include_str!("../keys/main.pub"), include_str!("../keys/spare.pub")] {
        for ours in [&main, &spare] { assert_ne!(shipped.lines().nth(1), ours.lines().nth(1)) }
    }
}

#[test]
fn only_a_newer_version_for_this_system_is_offered() {
    let s = signed("good").unwrap();
    let news = |s: &Signed, now: &str, platform| s.news(v(now), platform);
    assert!(matches!(news(&s, "0.1.9", Some("mac-universal")), Ok(News::Offer(o)) if o.version == v("0.2.0")));
    for now in ["0.2.0", "0.2.1", "1.0.0"] { assert!(matches!(news(&s, now, Some("mac-universal")), Ok(News::None)), "{now}") }
    for (now, platform) in [("0.1.0", None), ("0.1.0", Some("windows-arm64")), ("0.0.9", Some("mac-universal"))] { assert!(matches!(news(&s, now, platform), Ok(News::ByHand(_)))) }
    let changed = |change: &dyn Fn(&mut Manifest)| { let mut s = s.clone(); change(&mut s.manifest); s };
    // Of another version, or of another system under this one's name.
    for name in ["BridgeCraft-0.1.0-windows-x64.update.tar.gz", "BridgeCraft-0.2.0-mac-universal.update.tar.gz", "../x"] {
        assert!(news(&changed(&|m| m.packages.get_mut("windows-x64").unwrap().name = name.into()), "0.1.0", Some("windows-x64")).is_err());
    }
    for size in [0, u64::MAX] { assert!(news(&changed(&|m| m.packages.get_mut("windows-x64").unwrap().size = size), "0.1.0", Some("windows-x64")).is_err()) }
}

#[test]
fn versions_are_plain() {
    assert!(v("0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.99"));
    for odd in ["", "1", "1.2", "1.2.3.4", "1.2.3-beta", "01.2.3", "+1.2.3", "1.2.x", " 1.2.3", "1.2.4294967296"] { assert!(Version::try_from(odd.to_owned()).is_err(), "{odd}") }
    assert_eq!(Version::of_this_app().to_string(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn an_older_version_than_one_seen_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let (mut seen, at) = (Seen::read(&d.path().join("none")), d.path().join("seen"));
    let of = |version: &str, signer| { let mut s = signed("good").unwrap(); s.manifest.version = v(version); s.signer = signer; s };
    seen.take(&of("0.3.0", Signer::Main), &keys()).unwrap();
    seen.save(&at).unwrap();
    let mut seen = Seen::read(&at);
    assert!(seen.take(&of("0.2.0", Signer::Main), &keys()).is_err());
    assert!(seen.take(&of("0.3.0", Signer::Main), &keys()).is_ok());
    // Whoever stole the main key can't keep out what the spare signs, but not the other way round.
    seen.take(&of("999.0.0", Signer::Main), &keys()).unwrap();
    seen.take(&of("0.4.0", Signer::Spare), &keys()).unwrap();
    assert!(seen.take(&of("0.3.9", Signer::Spare), &keys()).is_err());
    // Once the stolen key is replaced, the version it signed doesn't count any more.
    let replaced = Keys::read(&text("stranger.pub"), &text("spare.pub")).unwrap();
    assert!(seen.take(&of("0.4.1", Signer::Main), &replaced).is_ok());
    let mut seen = Seen::default();
    seen.take(&of("0.4.0", Signer::Spare), &keys()).unwrap();
    assert!(seen.take(&of("0.3.0", Signer::Main), &keys()).is_err());
}

#[test]
fn a_package_must_be_the_one_offered() {
    let (o, good) = (offer("good", "windows-x64"), file("good-windows.tar.gz"));
    o.check(&good, &keys()).unwrap();
    let mut changed = good.clone();
    *changed.last_mut().unwrap() ^= 1;
    for bad in [&good[..good.len() - 1], &[&good[..], b"x"].concat(), &changed, &file("good-mac.tar.gz"), &file("broken-windows.tar.gz"), b""] { assert!(o.check(bad, &keys()).is_err()) }
    // Signed by us, but with another key than what names it.
    let mut mixed = o.clone();
    mixed.package.signature = offer("spare", "windows-x64").package.signature;
    assert!(mixed.check(&good, &keys()).is_err());
}

/// A file in an archive: its name, kind and contents.
type Part<'a> = (&'a str, u8, &'a [u8]);
fn tar(parts: &[Part]) -> Vec<u8> {
    let mut all = vec![];
    for (name, kind, contents) in parts {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000755");
        h[124..135].copy_from_slice(format!("{:011o}", contents.len()).as_bytes());
        h[156] = *kind;
        h[148..156].fill(b' ');
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        all.extend(h);
        all.extend(*contents);
        all.resize(all.len().next_multiple_of(512), 0);
    }
    all.extend([0; 1024]);
    zip(&all)
}
fn zip(bytes: &[u8]) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    z.write_all(bytes).unwrap();
    z.finish().unwrap()
}

#[test]
fn nothing_is_unpacked_outside_its_folder() {
    let d = tempfile::tempdir().unwrap();
    let mut n = 0;
    let mut open = |package: &[u8]| { n += 1; let to = d.path().join(format!("{n}")); fs::create_dir(&to).unwrap(); unpack(package, &to, |f| f != Path::new("stray.txt")).map(|_| to) };
    let to = open(&tar(&[("a", b'5', b""), ("a/b.txt", b'0', b"hello"), ("c.exe", b'0', &[7; 1500])])).unwrap();
    assert_eq!((fs::read(to.join("a/b.txt")).unwrap(), fs::read(to.join("c.exe")).unwrap()), (b"hello".to_vec(), vec![7; 1500]));
    for name in ["../x", "a/../../x", "/x", "", ".", ".hidden", "a/.hidden", "C:\\x", "C:x", "a\\b", "x ", "x.", "é", "a:b", "stray.txt", "CON.txt", "nul.exe", "com1", "-rf"] { assert!(open(&tar(&[(name, b'0', b"x")])).is_err(), "{name:?}") }
    for kind in *b"12346xgLK\0" { assert!(open(&tar(&[("x", kind, b"")])).is_err(), "kind {kind}") }
    assert!(open(&tar(&[("x", b'0', b"1"), ("x", b'0', b"2")])).is_err(), "the same name twice");
    assert!(open(&tar(&vec![("x", b'5', &b""[..]); 300])).is_err(), "too many");
    let whole = tar(&[("x", b'0', &[1; 5000])]);
    for part in [0, 5, whole.len() / 2] { assert!(open(&whole[..part]).is_err()) }
    assert!(open(&zip(&[1; 512])).is_err() && open(b"not an archive").is_err());
    assert!(!d.path().join("x").exists());
}

/// A copy of 0.1.0 as on Windows, with a file of the person's own in the same folder.
struct Copy { _keep: tempfile::TempDir, #[cfg_attr(windows, allow(dead_code))] home: PathBuf, folder: PathBuf, place: Place, opened: Option<Stamp> }
fn copy() -> Copy {
    let d = tempfile::tempdir().unwrap();
    let (home, folder) = (d.path().join("home"), d.path().join("app"));
    fs::create_dir_all(&folder).unwrap();
    for (n, t) in [("BridgeCraft.exe", "old app"), ("bridgecraft-mcp.exe", "old server"), ("THIRD-PARTY.txt", "old licences"), ("mine.txt", "mine")] { fs::write(folder.join(n), t).unwrap() }
    turn(&home).unwrap();
    let place = Place::Folder(folder.clone());
    Copy { _keep: d, home, opened: place.opened(), place, folder }
}
impl Copy {
    fn turn(&self) -> Result<Turn, String> { self.place.turn(self.opened) }
    /// As when a window of what is in place now is opened.
    fn again(&mut self) { self.opened = self.place.opened(); }
    /// Files as if they were unpacked.
    fn unpacked(&self) {
        drop(self.turn().unwrap());
        fs::create_dir(self.beside().join("new")).unwrap();
        for f in PROGRAMS { fs::write(self.beside().join("new").join(f), "new").unwrap() }
    }
    fn beside(&self) -> PathBuf { self.folder.join(".BridgeCraft-update") }
    fn install(&self, name: &str) -> Result<(), String> { self.place.install(&self.turn()?, &offer(name, "windows-x64"), &file(&format!("{name}-windows.tar.gz")), &keys()) }
    fn now(&self) -> Vec<(String, String)> {
        let mut all: Vec<_> = fs::read_dir(&self.folder).unwrap().flatten().filter(|f| f.path().is_file()).map(|f| (f.file_name().into_string().unwrap(), fs::read_to_string(f.path()).unwrap())).collect();
        all.sort();
        all
    }
    fn is_old(&self) -> bool { self.now().iter().filter(|f| f.1.starts_with("old")).count() == 3 && self.now().len() == 4 }
}

#[test]
fn a_new_version_goes_in_and_the_old_one_can_come_back() {
    let c = copy();
    c.install("good").unwrap();
    let texts: Vec<_> = c.now().into_iter().map(|f| f.1).collect();
    assert!(texts[0].contains("--updated") && texts[1..] == ["licences 0.2.0\n", "server 0.2.0\n", "mine"], "{texts:?}");
    c.place.swap_back().unwrap();
    assert!(c.is_old());
    c.place.tidy(c.opened);
    assert!(!c.beside().exists() && c.is_old());
}

#[test]
fn whatever_goes_wrong_the_old_version_stays() {
    let c = copy();
    assert!(c.place.install(&c.turn().unwrap(), &offer("good", "windows-x64"), &file("broken-windows.tar.gz"), &keys()).is_err() && c.is_old());
    // Rightly signed, but for a Mac: nothing in it belongs here.
    assert!(c.place.install(&c.turn().unwrap(), &offer("good", "mac-universal"), &file("good-mac.tar.gz"), &keys()).is_err());
    assert!(c.is_old() && !c.beside().exists());
    // Left by an update that was cut short.
    c.unpacked();
    c.install("good").unwrap();
    assert!(!c.is_old());
}

#[cfg(unix)]
#[test]
fn a_folder_that_cant_be_changed_is_explained() {
    use std::os::unix::fs::PermissionsExt;
    let c = copy();
    let allow = |mode| fs::set_permissions(&c.folder, fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    // Root may write anywhere.
    let can = fs::write(c.folder.join("x"), "").is_ok();
    let done = c.install("good");
    allow(0o755);
    if !can { assert!(done.unwrap_err().contains("can't change the folder") && c.is_old()) }
}

const PROGRAMS: [&str; 3] = ["BridgeCraft.exe", "bridgecraft-mcp.exe", "THIRD-PARTY.txt"];
/// Something is in the way of each of the steps.
#[test]
fn a_swap_that_stops_half_way_is_undone() {
    for n in PROGRAMS {
        let c = copy();
        c.unpacked();
        fs::create_dir_all(c.beside().join("old").join(n).join("x")).unwrap();
        assert!(c.place.swap_in().is_err());
        assert!(c.is_old() && !c.beside().exists(), "{n}: {:?}", c.now());
    }
}

/// As on a USB stick. A folder has no second name on any disk, so one stands in for a file there.
#[test]
fn a_disk_without_second_names_works_too() {
    let c = copy();
    let (at, new) = (c.folder.join("stand-in"), c.beside().join("new/stand-in"));
    for (folder, text) in [(&at, "old"), (&new, "new")] { fs::create_dir_all(folder).unwrap(); fs::write(folder.join("x"), text).unwrap() }
    let now = || fs::read_to_string(at.join("x")).unwrap();
    c.place.swap_in().unwrap();
    assert_eq!(now(), "new");
    c.place.swap_back().unwrap();
    assert_eq!(now(), "old");
}

/// The program is killed in the middle of swaps, as when the power goes.
#[test]
fn there_is_always_a_whole_program() {
    const SWAP: &str = "BRIDGECRAFT_TEST_SWAP";
    if let Some(p) = std::env::var_os(SWAP) { let place = Place::Folder(p.into()); loop { place.swap_in().unwrap(); place.swap_back().unwrap() } }
    for n in 0..60 {
        let c = copy();
        c.unpacked();
        let mut swaps = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "there_is_always_a_whole_program"]).env(SWAP, &c.folder)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        // On a busy computer it takes a while to begin.
        let start = std::time::Instant::now();
        while !c.beside().join("old").exists() { assert!(start.elapsed().as_secs() < 60, "no swap was begun"); std::thread::sleep(std::time::Duration::from_millis(1)) }
        std::thread::sleep(std::time::Duration::from_micros(n * 337));
        swaps.kill().unwrap();
        swaps.wait().unwrap();
        for f in PROGRAMS { let t = fs::read_to_string(c.folder.join(f)); assert!(t.as_ref().is_ok_and(|t| t == "new" || t.starts_with("old")), "{f} after {n}: {t:?}") }
        c.place.swap_back().unwrap();
        assert!(c.is_old(), "after {n}: {:?}", c.now());
    }
}

#[test]
fn one_copy_at_a_time_whatever_its_library() {
    let c = copy();
    let first = c.turn();
    assert!(first.is_ok() && c.turn().is_err_and(|e| e.contains("another copy")));
    c.place.tidy(c.opened);
    assert!(c.beside().exists() && c.turn().is_err(), "nobody clears away what someone uses");
    drop(first);
    c.place.tidy(c.opened);
    assert_eq!(fs::read_dir(&c.folder).unwrap().count(), 4, "and nothing is left of it");
}

/// Everybody may open the folder that the app is in, and hold it.
#[cfg(unix)]
#[test]
fn a_strangers_lock_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let c = copy();
    let theirs = fs::File::open(&c.folder).unwrap();
    theirs.try_lock().unwrap();
    let turn = c.turn().unwrap();
    for (at, mode) in [(c.beside(), 0o700), (c.beside().join("lock"), 0o600)] { assert_eq!(fs::metadata(at).unwrap().permissions().mode() & 0o777, mode) }
    drop(turn);
    c.install("good").unwrap();
}

#[test]
fn the_way_back_stays_until_the_new_version_runs() {
    let mut c = copy();
    c.install("broken").unwrap();
    // Whoever installed it is gone. A window that is still open from before changes nothing.
    c.place.tidy(c.opened);
    assert!(c.beside().join("old/BridgeCraft.exe").exists());
    assert!(c.install("good").unwrap_err().contains("open BridgeCraft again") && c.beside().join("old/BridgeCraft.exe").exists());
    c.again();
    c.place.tidy(c.opened);
    assert!(!c.beside().exists() && !c.is_old());
}

/// Someone else, or an update that was cut short, left a folder with other programs.
#[test]
fn what_lies_beside_the_app_is_never_put_in() {
    let names = ["BridgeCraft.exe", "version.dll"];
    let mut c = copy();
    for n in ["old", "new"] { fs::create_dir_all(c.beside().join(n)).unwrap(); for f in names { fs::write(c.beside().join(n).join(f), "not ours").unwrap() } }
    fs::write(c.beside().join("unproven"), "9.9.9 0").unwrap();
    let is_ours = |c: &Copy| assert!(c.now().iter().all(|f| f.1 != "not ours"), "{:?}", c.now());
    // An update that fails, and then one that works.
    assert!(c.place.install(&c.turn().unwrap(), &offer("good", "mac-universal"), &file("good-mac.tar.gz"), &keys()).is_err() && c.is_old());
    c.install("good").unwrap();
    is_ours(&c);
    // 0.1.5 is then put in by hand. An update that fails doesn't bring back an older one.
    for f in PROGRAMS { fs::write(c.folder.join(f), "0.1.5").unwrap() }
    c.again();
    assert!(c.place.install(&c.turn().unwrap(), &offer("good", "mac-universal"), &file("good-mac.tar.gz"), &keys()).is_err());
    assert_eq!(c.now().iter().filter(|f| f.1 == "0.1.5").count(), 3);
}

/// The same, where it can't be cleared away, or is a link to somewhere else.
#[cfg(unix)]
#[test]
fn a_folder_in_the_way_stops_an_update_or_goes() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let c = copy();
    let stuck = c.beside().join("old/stuck");
    fs::create_dir_all(&stuck).unwrap();
    fs::write(stuck.join("x"), "").unwrap();
    fs::write(c.beside().join("old/BridgeCraft.exe"), "not ours").unwrap();
    fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();
    let done = c.install("good");
    if stuck.exists() {
        assert!(done.is_err() && c.is_old());
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (c, theirs) = (copy(), tempfile::tempdir().unwrap());
    fs::write(theirs.path().join("photo.jpg"), "mine").unwrap();
    symlink(theirs.path(), c.beside()).unwrap();
    c.install("good").unwrap();
    assert!(!c.is_old() && fs::read_dir(theirs.path()).unwrap().count() == 1);
}

#[cfg(unix)]
#[test]
fn a_version_that_doesnt_start_goes_away_again() {
    use bridgecraft_core::update::place::started;
    use std::time::Duration;
    const LONG: Duration = Duration::from_secs(20);
    let c = copy();
    let open = c.folder.as_path();
    c.install("good").unwrap();
    // It says that it is 0.2.0, so it can't pass for another version. It isn't waited for any longer.
    assert!(c.place.start(&c.place.turn(c.place.opened()).unwrap(), v("0.2.1"), open, &c.home, Duration::from_millis(400)).unwrap_err().contains("didn't start"));
    assert!(c.is_old() && !c.beside().exists());
    c.install("good").unwrap();
    c.place.start(&c.place.turn(c.place.opened()).unwrap(), v("0.2.0"), open, &c.home, LONG).unwrap();
    assert!(!c.is_old());
    // A mark from before doesn't count.
    let c = copy();
    c.install("broken").unwrap();
    fs::write(started(&c.home), "0.3.0").unwrap();
    assert!(c.place.start(&c.place.turn(c.place.opened()).unwrap(), v("0.3.0"), &c.folder, &c.home, LONG).is_err());
    assert!(c.is_old() && !c.beside().exists());
}

#[cfg(target_os = "macos")]
#[test]
fn a_mac_app_is_swapped_as_a_whole() {
    let d = tempfile::tempdir().unwrap();
    let (app, home) = (d.path().join("My BridgeCraft.app"), d.path().join("home"));
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    for n in ["BridgeCraft", "old"] { fs::write(app.join("Contents/MacOS").join(n), "old").unwrap() }
    let place = Place::of(&app.join("Contents/MacOS/BridgeCraft")).unwrap();
    assert_eq!(place, Place::App(app.clone()));
    turn(&home).unwrap();
    let turn = place.turn(place.opened()).unwrap();
    place.install(&turn, &offer("good", "mac-universal"), &file("good-mac.tar.gz"), &keys()).unwrap();
    assert_eq!(fs::read_to_string(app.join("Contents/Info.plist")).unwrap(), "plist 0.2.0\n");
    assert!(!app.join("Contents/MacOS/old").exists());
    place.start(&turn, v("0.2.0"), d.path(), &home, std::time::Duration::from_secs(20)).unwrap();
    drop(turn);
    // The next one is broken. While it is tried, the one that ran stays beside it.
    let turn = place.turn(place.opened()).unwrap();
    place.install(&turn, &offer("broken", "mac-universal"), &file("broken-mac.tar.gz"), &keys()).unwrap();
    assert_eq!(fs::read_to_string(app.join("Contents/Info.plist")).unwrap(), "plist 0.3.0\n");
    assert!(place.start(&turn, v("0.3.0"), d.path(), &home, std::time::Duration::from_secs(20)).is_err());
    assert_eq!(fs::read_to_string(app.join("Contents/Info.plist")).unwrap(), "plist 0.2.0\n");
    assert!(!d.path().join(".BridgeCraft-update").exists());
    for odd in ["/private/var/folders/x/AppTranslocation/1/d/BridgeCraft.app/Contents/MacOS/BridgeCraft", "/work/target/debug/bridgecraft"] { assert!(Place::of(Path::new(odd)).is_err()) }
}

#[test]
fn one_window_at_a_time() {
    let d = tempfile::tempdir().unwrap();
    let first = turn(d.path());
    assert!(first.is_some() && turn(d.path()).is_none());
    drop(first);
    assert!(turn(d.path()).is_some());
}
