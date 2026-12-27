//! What each act leads to, where nothing else says so: which of two arms that overlap
//! is taken, and what stays as it was.
use super::*;
use crate::fetch::Plan;
use bridgecraft_core::handoff::App;
use bridgecraft_core::kept::{Kept, MOST};
use bridgecraft_core::locations::Locations;

/// Some pictures, a folder, and the app on them in a window that isn't there.
fn desk(pictures: usize) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("sub")).unwrap();
    for n in 0..pictures { picture(&d.join(format!("{n:02}.png"))) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    (d, home, s, b)
}

#[test]
fn a_dialog_with_work_of_its_own_is_not_just_opened() {
    let (_d, _home, _s, mut b) = desk(1);
    b.act(Act::Ask(Dialog::Keys));
    // Nothing is online only, nothing is selected, and there is nothing to share.
    for d in [Dialog::Download, Dialog::Sharing] {
        b.act(Act::Ask(d));
        assert_eq!(b.forms.dialog, Dialog::Keys, "{d:?}");
    }
    // Duplicates are looked for in a folder.
    b.act(Act::Go(Place::Collection("none".into())));
    b.act(Act::Ask(Dialog::Duplicates));
    assert_eq!(b.forms.dialog, Dialog::Keys);
}

#[test]
fn what_a_new_dialog_leaves_behind() {
    let (d, _home, _s, mut b) = desk(2);
    (b.forms.new_folder, b.forms.move_to) = ("half".into(), "typed".into());
    b.act(Act::Ask(Dialog::Duplicates));
    b.act(Act::FindDuplicates);
    until(&mut b, "the search is done", |b| b.duplicates.found.is_some());
    // Where to move starts empty, and the search stays for coming back to.
    b.act(Act::Ask(Dialog::MoveFiles));
    assert_eq!((b.forms.dialog, b.forms.move_to.as_str(), b.forms.new_folder.as_str()), (Dialog::MoveFiles, "", "half"));
    assert!(b.duplicates.found.is_some());
    b.forms.move_to = "typed".into();
    b.act(Act::Ask(Dialog::Keys));
    assert_eq!((b.forms.dialog, b.forms.move_to.as_str(), b.forms.new_folder.as_str()), (Dialog::Keys, "typed", "half"));
    assert!(b.duplicates.found.is_none());
    b.act(Act::Ask(Dialog::NewFolder));
    assert_eq!((b.forms.dialog, b.forms.new_folder.as_str()), (Dialog::NewFolder, ""));

    // Copies that are still being saved are stopped, and it says so.
    b.act(Act::SelectAll);
    b.act(Act::Ask(Dialog::Sharing));
    until(&mut b, "it looked", |b| !b.sharing.is_busy());
    b.patience.files = Duration::ZERO;
    b.act(Act::SaveClean);
    assert!(b.sharing.is_busy() && d.join("00.png").exists());
    b.act(Act::Ask(Dialog::None));
    assert!(!b.sharing.is_busy() && b.message.starts_with("Stopped saving clean copies"), "{}", b.message);
}

#[test]
fn shift_extends_even_with_command_held() {
    let (_d, _home, _s, mut b) = desk(4);
    b.act(Act::Click(1, Default::default()));
    b.act(Act::Click(3, egui::Modifiers::SHIFT.plus(egui::Modifiers::COMMAND)));
    assert_eq!(picked(&b), ["00.png", "01.png", "02.png"]);
}

#[test]
fn the_first_photo_of_a_hotspot_is_current_or_else_the_first_that_stays() {
    let (_d, _home, _s, mut b) = desk(4);
    // The folder is at 0, so the pictures are at 1 to 4.
    let pick = |b: &mut Bridge, photos: &[usize], more| b.act(Act::PickPlace(photos.to_vec(), [0.5, 0.5], more));
    pick(&mut b, &[4, 3], false);
    assert_eq!((picked(&b), current(&b)), (vec!["02.png", "03.png"], "02.png"));
    pick(&mut b, &[2, 1], true);
    assert_eq!((picked(&b).len(), current(&b)), (4, "00.png"));
    pick(&mut b, &[2, 1], true);
    assert_eq!((picked(&b), current(&b)), (vec!["02.png", "03.png"], "02.png"), "these were taken out");
    pick(&mut b, &[4, 3], true);
    assert!(picked(&b).is_empty());
}

#[test]
fn the_computer_has_no_map_and_no_timeline() {
    let (_d, _home, _s, mut b) = desk(1);
    b.act(Act::Go(Place::Computer));
    for v in [View::Map, View::Timeline] {
        b.look.reveal = false;
        b.act(Act::View(v));
        assert!(b.look.view == View::Thumbnails && !b.look.reveal, "{v:?}");
    }
    b.act(Act::View(View::List));
    assert_eq!(b.look.view, View::List);
}

#[test]
fn a_view_scrolls_to_the_current_file_but_the_timeline_only_to_a_selected_one() {
    let (_d, _home, _s, mut b) = desk(1);
    let reveals = |b: &mut Bridge, v| { b.look.reveal = false; b.act(Act::View(v)); b.look.reveal };
    assert!(reveals(&mut b, View::List) && !reveals(&mut b, View::Timeline));
    b.act(Act::View(View::List));
    b.act(Act::SelectAll);
    assert!(reveals(&mut b, View::Timeline));
}

#[test]
fn another_order_of_time_starts_the_timeline_over_unless_something_is_selected() {
    let (_d, _home, s, mut b) = desk(12);
    until(&mut b, "every header read", |b| b.files.facts.len() == b.files.entries.len() - 1);
    b.act(Act::View(View::Timeline));
    s.rest(&mut b);
    let below = |b: &Bridge| b.timeline.steps(0, true);
    assert!(below(&b) > 0);
    b.act(Act::Pick(0));
    b.look.reveal = false;
    b.act(Act::OldestFirst(true));
    assert!(b.files.oldest_first && b.look.reveal && below(&b) > 0);
    b.act(Act::SelectNone);
    b.act(Act::OldestFirst(false));
    assert!(!b.files.oldest_first && !b.look.reveal && below(&b) == 0);
}

#[test]
fn undo_says_what_it_did_and_does_nothing_when_there_is_nothing() {
    let (d, _home, _s, mut b) = desk(2);
    b.message = "before".into();
    b.act(Act::UndoRename);
    assert_eq!(b.message, "before");
    b.act(Act::Pick(1));
    b.forms.rename.pattern = "new".into();
    b.act(Act::Rename);
    b.act(Act::UndoRename);
    assert_eq!(b.message, "Restored 1 file");
    settle_files(&mut b);
    b.act(Act::Pick(1));
    b.act(Act::MoveFiles(d.join("sub"), false));
    until(&mut b, "it moved", |b| !b.moving.is_busy());
    b.act(Act::UndoRename);
    until(&mut b, "it came back", |b| !b.moving.is_busy());
    assert!(b.message.starts_with("Moved 1 file back") && d.join("00.png").exists(), "{}", b.message);
}

#[test]
fn open_anyway_waits_for_room_and_then_uses_what_was_asked_about() {
    let (d, _home, _s, mut b) = desk(0);
    // Neither the file nor the app is there, so nothing can start.
    let app = App { name: "Nowhere".into(), path: d.join("none.app") };
    (b.forms.dialog, b.forms.to_open, b.forms.to_app) = (Dialog::Run, vec![d.join("none.jpg")], Some(app.clone()));
    b.forms.download = Plan { files: vec![], bytes: 10, free: Some(5) };
    b.act(Act::OpenAnyway);
    assert_eq!((b.forms.dialog, &b.forms.to_open, &b.forms.to_app, b.message.as_str()), (Dialog::Run, &vec![d.join("none.jpg")], &Some(app), ""));
    b.forms.download = Plan::default();
    b.act(Act::OpenAnyway);
    assert!(b.forms.dialog == Dialog::None && b.forms.to_open.is_empty() && b.forms.to_app.is_none() && !b.message.is_empty());
}

#[test]
fn opening_a_folder_goes_there() {
    let (d, _home, _s, mut b) = desk(1);
    b.act(Act::Pick(0));
    b.act(Act::Open);
    assert_eq!(b.history.place, Place::Folder(d.join("sub")));
}

#[test]
fn an_app_that_is_neither_listed_nor_there_changes_nothing() {
    let (d, _home, _s, mut b) = desk(0);
    (b.forms.dialog, b.message) = (Dialog::AddApp, "before".into());
    b.act(Act::SwitchApp(d.join("none.app")));
    assert_eq!((b.forms.dialog, b.message.as_str(), b.library.droplets.len()), (Dialog::AddApp, "before", 0));
}

#[test]
fn going_nowhere_keeps_the_message_and_the_selection() {
    let (d, _home, _s, mut b) = desk(1);
    b.act(Act::Pick(1));
    b.message = "before".into();
    for a in [Act::Go(Place::Folder(d.to_path_buf())), Act::Back, Act::Forward] {
        b.act(a);
        assert_eq!((b.message.as_str(), picked(&b)), ("before", vec!["00.png"]));
    }
}

#[test]
fn a_step_is_scrolled_to_and_review_needs_a_picture() {
    let (_d, _home, _s, mut b) = desk(1);
    b.look.reveal = false;
    b.act(Act::Step(1));
    assert!(b.look.reveal);
    b.look.reveal = false;
    b.act(Act::Review(true));
    assert!(!b.review && b.look.reveal, "a folder isn't reviewed");
}

#[test]
fn files_move_one_place_only_where_there_is_an_order_of_ones_own() {
    let (_d, _home, _s, mut b) = desk(3);
    b.act(Act::Pick(3));
    for no in [Act::View(View::Map), Act::View(View::Thumbnails)] {
        b.act(no);
        // Neither on the map, nor with the folders inside shown too.
        b.open.inside = b.look.view != View::Map;
        for a in [Act::Shift(false), Act::MoveTo(1)] { b.act(a) }
        assert_eq!(names(&b), ["sub", "00.png", "01.png", "02.png"]);
    }
    b.open.inside = false;
    b.look.reveal = false;
    b.act(Act::Shift(false));
    assert!(b.look.reveal);
    assert_eq!(names(&b), ["sub", "00.png", "02.png", "01.png"]);
}

#[test]
fn saved_thumbnails_are_cleared_and_counted() {
    let (d, home, _s, mut b) = desk(1);
    b.message = "before".into();
    b.act(Act::ClearKept);
    assert_eq!(b.message, "before", "none are kept");
    let saved = home.join("saved");
    let kept = Kept::new(saved.clone(), MOST);
    kept.put(&d.join("00.png"), THUMB, &image::RgbaImage::from_pixel(9, 9, image::Rgba([9, 9, 9, 255])));
    b.thumbs.kept = Some(std::sync::Arc::new(kept));
    b.act(Act::ClearKept);
    assert!(b.message.ends_with("of saved thumbnails cleared. Photos you look at are saved again") && !b.message.starts_with("0 "), "{}", b.message);
    assert_eq!(fs::read_dir(&saved).unwrap().count(), 0);
}

#[test]
fn a_download_and_a_move_can_be_stopped() {
    let (d, _home, _s, mut b) = desk(2);
    b.forms.download = Plan { files: vec![d.join("none.jpg")], bytes: 0, free: None };
    b.act(Act::Download);
    b.act(Act::StopDownload);
    assert!(b.fetching.is_none());
    assert_eq!(b.message, "Stopped after 0 of 1 file");
    b.patience.files = Duration::ZERO;
    b.copy_until_stopped(d.join("sub"));
    assert_eq!(b.moving.text().as_deref(), Some("Copying 1 of 2…"));
    b.act(Act::StopMoving);
    assert_eq!(b.moving.text().as_deref(), Some("Stopping after this file…"));
    until(&mut b, "it stopped", |b| !b.moving.is_busy());
}

/// A folder where each choice is saved, so that none can be.
#[test]
fn a_choice_that_cant_be_saved_is_said() {
    let (_d, home, _s, mut b) = desk(0);
    for n in ["assistants-allowed", "assistants-locations", "street-map-allowed"] { fs::create_dir_all(home.join("config").join(n).join("x")).unwrap() }
    for (a, said) in [(Act::Assistants(true), "Assistants can't use this window: "), (Act::Locations(Locations::Full), "Couldn't change what assistants see: "), (Act::Streets(true), "Couldn't turn the street map on: ")] {
        b.forms.dialog = Dialog::Streets;
        let street = matches!(a, Act::Streets(_));
        b.act(a);
        assert!(b.message.starts_with(said), "{}", b.message);
        assert_eq!(b.forms.dialog, if street { Dialog::None } else { Dialog::Streets }, "the question goes either way");
    }
}
