//! Opens files for real and adds a file type for this user, so it only runs when
//! asked for: on a Windows computer that is thrown away afterwards.
#![cfg(windows)]
mod common;

use bridgecraft_core::handoff;
use common::scratch;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn wait_for(p: &Path, limit: Duration) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if let Some(s) = fs::read_to_string(p).ok().filter(|s| s.ends_with('\n')) { return Some(s) }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

#[test]
#[ignore = "opens files for real"]
fn opens_the_named_document_and_nothing_else() {
    let keep = scratch();
    let d = PathBuf::from(keep.to_str().unwrap().trim_start_matches(r"\\?\"));
    let (opened, ran) = (d.join("opened.log"), d.join("ran.log"));
    // The app for our file type writes down what it was given. The program beside the documents only leaves a note.
    fs::write(d.join("viewer.cmd"), "@echo off\r\necho %1> \"%~dp0opened.log\"\r\n").unwrap();
    fs::write(d.join("tool.cmd"), "@echo off\r\necho ran> \"%~dp0ran.log\"\r\n").unwrap();
    let classes = r"HKCU\Software\Classes";
    for (key, value) in [(r"\.bctest", "bctestfile".to_owned()), (r"\bctestfile\shell\open\command", format!("cmd.exe /d /c call \"{}\" \"%1\"", d.join("viewer.cmd").display()))] {
        assert!(Command::new("reg").args(["add", &format!("{classes}{key}"), "/ve", "/f", "/d", &value]).status().unwrap().success());
    }
    let mut wrong = vec![];
    for name in ["plain.bctest", "with space.bctest", "a,b.bctest", "tool.cmd,.bctest", "tool.cmd, x.bctest"] {
        let _ = fs::remove_file(&opened);
        let _ = fs::remove_file(&ran);
        fs::write(d.join(name), "x").unwrap();
        let answer = handoff::open_default(&[d.join(name)]);
        let got = wait_for(&opened, Duration::from_secs(15));
        if ran.exists() { wrong.push(format!("{name}: the program beside it ran")) }
        if !got.as_ref().is_some_and(|g| g.contains(name)) { wrong.push(format!("{name}: {answer:?}, its app got {got:?}")) }
    }
    for key in [r"\.bctest", r"\bctestfile"] { let _ = Command::new("reg").args(["delete", &format!("{classes}{key}"), "/f"]).status(); }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
