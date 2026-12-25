//! The link between an assistant's server and an open window.
use bridgecraft_core::entry::SortBy;
use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::library::Place;
use bridgecraft_core::link::{ask, windows, Host, Reply, Request, Show, State, View};
use std::fs;
use std::path::Path;

fn state(place: &str) -> State {
    State { place: Place::Folder(place.into()), files: vec!["é.jpg".into()], shown: 1, selected: vec![], current: None, filter: Filter::default(), sort: (SortBy::Name, false), view: View::List, on_map: false, review: false, reading: false, used: 7 }
}
fn host(config: &Path) -> Host {
    Host::open(config, |r| -> Reply {
        match r {
            Request::State => Ok((state("here"), vec![])),
            Request::Show(s) => { assert!(s.filter.unwrap().has(Facet::Rating, "5")); Err("busy".into()) }
            Request::Picture => Ok((state("here"), vec![9; 3 << 20])),
        }
    }).unwrap()
}

#[test]
fn a_question_gets_its_answer() {
    let d = tempfile::tempdir().unwrap();
    assert!(windows(d.path()).is_empty());
    let (one, two) = (host(d.path()), host(d.path()));
    let all = windows(d.path());
    assert_eq!(all.len(), 2, "each window has its own");
    for w in &all {
        let (s, picture) = ask(w, &Request::State).unwrap();
        assert_eq!((s.place, s.files, s.view, s.used, picture.len()), (Place::Folder("here".into()), vec!["é.jpg".into()], View::List, 7, 0));
        assert_eq!(ask(w, &Request::Picture).unwrap().1, vec![9; 3 << 20]);
        let mut filter = Filter::default();
        filter.toggle(Facet::Rating, "5");
        assert_eq!(ask(w, &Request::Show(Box::new(Show { filter: Some(filter), ..Default::default() }))).unwrap_err(), "busy");
    }
    drop(one);
    assert_eq!(windows(d.path()).len(), 1);
    drop(two);
    assert!(windows(d.path()).is_empty() && all.iter().all(|w| ask(w, &Request::State).is_err()));
}

/// The name is predictable, so something could wait there first.
#[test]
fn a_name_that_is_taken_is_left_alone() {
    let d = tempfile::tempdir().unwrap();
    drop(host(d.path()));
    let names: Vec<_> = (0..40).map(|n| d.path().join(format!("windows/{}-{n}", std::process::id()))).collect();
    for n in &names { fs::write(n, "planted").unwrap() }
    assert!(Host::open(d.path(), |_| Err(String::new())).is_err());
    assert!(names.iter().all(|n| fs::read_to_string(n).is_ok_and(|t| t == "planted")));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::io::{Read, Write};
    use std::time::{Duration, SystemTime};

    fn mode(p: &Path) -> u32 { fs::metadata(p).unwrap().permissions().mode() & 0o777 }
    fn age(p: &Path) {
        // A socket can't be opened to set its date, so do as `touch` does.
        assert!(std::process::Command::new("touch").args(["-t", "202001010000"]).arg(p).status().unwrap().success());
        assert!(fs::metadata(p).unwrap().modified().unwrap() < SystemTime::now() - Duration::from_secs(60));
    }

    #[test]
    fn only_this_user_can_come_in() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("windows");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(windows(d.path()).is_empty(), "a folder open to others is not believed");
        let _h = host(d.path());
        assert_eq!((mode(&dir), mode(&windows(d.path())[0])), (0o700, 0o600));
    }

    #[test]
    fn a_link_in_place_of_the_folder_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        symlink(elsewhere.path(), d.path().join("windows")).unwrap();
        assert!(Host::open(d.path(), |_| Err(String::new())).is_err());
        assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);
    }

    #[test]
    fn what_a_crashed_window_left_is_cleaned_up() {
        let d = tempfile::tempdir().unwrap();
        let live = host(d.path());
        let at = windows(d.path())[0].clone();
        let dir = d.path().join("windows");
        let (old, young, live_too) = (dir.join("1-0"), dir.join("2-0"), dir.join("3-0"));
        for p in [&old, &young] { drop(UnixListener::bind(p).unwrap()) }
        let listening = UnixListener::bind(&live_too).unwrap();
        fs::write(dir.join("notes"), "not ours to remove").unwrap();
        for p in [&old, &live_too, &at, &dir.join("notes")] { age(p) }
        windows(d.path());
        assert_eq!([old.exists(), young.exists(), live_too.exists(), at.exists(), dir.join("notes").exists()], [false, true, true, true, true]);
        drop((live, listening));
    }

    #[test]
    fn nonsense_and_silence_do_not_stop_it() {
        let d = tempfile::tempdir().unwrap();
        let _h = host(d.path());
        let at = windows(d.path())[0].clone();
        for bytes in [&b"\xff\xff\xff\xff"[..], b"\x05\0\0\0hello", b"GET / HTTP/1.1\r\n\r\n", b"\x02\0\0\0{"] {
            let mut s = UnixStream::connect(&at).unwrap();
            s.write_all(bytes).unwrap();
            s.shutdown(std::net::Shutdown::Write).unwrap();
            let mut reply = vec![];
            let _ = s.read_to_end(&mut reply);
            assert!(reply.is_empty());
        }
        // Too long to accept, so it hangs up at once instead of waiting for the rest.
        let mut s = UnixStream::connect(&at).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        s.write_all(&u32::MAX.to_le_bytes()).unwrap();
        assert_eq!(s.read(&mut [0]).unwrap(), 0);
        let quiet: Vec<_> = (0..3).map(|_| UnixStream::connect(&at).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(100));
        assert!(ask(&at, &Request::State).is_ok(), "one place is left");
        drop(quiet);
    }
}
