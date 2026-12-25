//! A rename whose program is really stopped, again and again, at any moment.
mod common;

use bridgecraft_core::rename::{self, Step};
use common::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const FILES: usize = 300;
const FOLDER: &str = "BRIDGECRAFT_TEST_CUT_OFF";
const BEGUN: &str = "begun";

fn photo(d: &Path, n: usize) -> PathBuf { d.join(format!("{n:03}.png")) }

/// Half of the photos swap names in pairs, the others all move up by one.
fn steps(d: &Path) -> Vec<Step> {
    (0..FILES).map(|n| Step { from: photo(d, n), to: photo(d, if n < FILES / 2 { n ^ 1 } else { n + 1 }) }).collect()
}

/// The program that is stopped: this same test program, asked to rename back and forth.
#[test]
#[ignore = "started by the test below"]
fn renames_until_it_is_stopped() {
    let Some(d) = std::env::var_os(FOLDER).map(PathBuf::from) else { return };
    fs::write(d.with_extension(BEGUN), "").unwrap();
    let there = steps(&d);
    loop { for s in [&there, &rename::undo(&there)] { apply(s).unwrap() } }
}

#[test]
fn a_program_that_is_stopped_loses_no_name_and_no_tags() {
    const STOPS: u64 = 12;
    let keep = scratch();
    for round in 0..STOPS {
        let d = keep.join(format!("photos {round}"));
        fs::create_dir(&d).unwrap();
        for n in 0..FILES { for p in [photo(&d, n), photo(&d, n).with_extension("png.xmp")] { fs::write(p, n.to_string()).unwrap() } }
        let mut program = Command::new(std::env::current_exe().unwrap()).args(["--exact", "renames_until_it_is_stopped", "--ignored"]).env(FOLDER, &d).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        while !d.with_extension(BEGUN).exists() { assert!(program.try_wait().unwrap().is_none()); std::thread::sleep(Duration::from_millis(1)) }
        std::thread::sleep(Duration::from_millis(7 * round));
        program.kill().unwrap();
        program.wait().unwrap();

        let hidden: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.starts_with('.')).collect();
        if let Some(found) = rename::cut_off(&d, &hidden, home()) { rename::put_back(&found, home()).unwrap() }
        let mut names: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert!(names.iter().all(|n| !n.starts_with('.')) && names.len() == 2 * FILES, "nothing is hidden or gone: {names:?}");
        let mut held: Vec<usize> = names.iter().filter(|n| n.ends_with(".png")).map(|n| {
            let held = fs::read_to_string(d.join(n)).unwrap();
            assert_eq!(held, fs::read_to_string(d.join(format!("{n}.xmp"))).unwrap(), "{n} has its own tags");
            held.parse().unwrap()
        }).collect();
        // All as before, or all renamed, if it was stopped between two renames.
        let before: Vec<usize> = (0..FILES).collect();
        let after: Vec<usize> = before.iter().map(|n| if *n < FILES / 2 { n ^ 1 } else { *n }).collect();
        assert!(held == before || held == after, "{held:?}");
        held.sort();
        assert_eq!(held, before);
    }
}
