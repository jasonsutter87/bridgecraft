//! Hidden files that nothing is known about: another computer may be renaming right now.
mod common;

use bridgecraft_core::rename::{cut_off, put_back, QUIET};
use common::*;
use std::fs;
use std::sync::atomic::Ordering::Relaxed;

#[test]
fn hidden_files_are_shown_only_once_nothing_changed_for_a_while() {
    const HIDDEN: &str = ".bridgecraft-1-1.a.png.tmp";
    let d = scratch();
    fs::write(d.join(HIDDEN), "a").unwrap();
    let look = || cut_off(&d, &[HIDDEN.into()], home());
    assert!(look().is_none(), "it has just changed");
    let wait = QUIET.swap(0, Relaxed);
    let found = look().unwrap();
    // The time is up in the list, but a rename goes on when the button is clicked.
    QUIET.store(wait, Relaxed);
    assert!(put_back(&found, home()).unwrap_err().contains("changed meanwhile") && d.join(HIDDEN).exists());
    QUIET.store(0, Relaxed);
    put_back(&found, home()).unwrap();
    assert!(d.join("a.png").exists());
}
