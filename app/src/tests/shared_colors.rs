//! Tools > Shared color settings.
use super::*;
use bridgecraft_core::shared_colors::Places;

fn shows(t: &[Text], what: &str) -> bool { t.iter().any(|t| t.text.contains(what)) }
/// Never the folders of the computer that the test runs on.
fn made_up(home: &Path) -> Option<Places> { Some(Places { settings: home.join("adobe/Settings"), profiles: home.join("adobe/Profiles") }) }
fn ready(b: &mut Bridge) { until(b, "colors", |b| !b.colors.is_busy()) }

#[test]
fn settings_are_shared_and_put_back() {
    let home = scratch();
    let shared = home.join("Studio colors");
    fs::create_dir(&shared).unwrap();
    fs::write(shared.join("House.csf"), "new").unwrap();
    fs::write(shared.join("Fake.icc"), "no profile").unwrap();
    fs::create_dir_all(home.join("adobe/Settings")).unwrap();
    let own = home.join("adobe/Settings/House.csf");
    fs::write(&own, "old").unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &shared, &home);
    b.colors.places = made_up(&home);
    settle_files(&mut b);
    assert!(Command::Colors.enabled(&b));
    b.act(Act::Ask(Dialog::Colors));
    s.click_text(&mut b, "Use “Studio colors”");
    ready(&mut b);
    let t = s.rest(&mut b);
    for what in ["Different on this computer:", "House.csf", "Can't be used:", "Fake.icc"] { assert!(shows(&t, what), "{what}") }
    assert!(fs::read(&own).unwrap() == b"old", "nothing before a click");
    s.click_text(&mut b, "Copy 1 file to this computer");
    ready(&mut b);
    let t = s.rest(&mut b);
    assert!(fs::read(&own).unwrap() == b"new" && shows(&t, "Copied 1 file.") && shows(&t, "Color Settings") && !shows(&t, "Copy 1 file"));
    settle(&mut b);
    drop(b);

    // Another day, it is still known, and can still be undone.
    let mut b = open(&s.ctx, &home, &home);
    b.colors.places = made_up(&home);
    assert_eq!(b.library.color_folder.as_deref(), Some(&*shared));
    b.act(Act::Ask(Dialog::Colors));
    ready(&mut b);
    assert!(shows(&s.rest(&mut b), "The same on this computer:"));
    s.click_text(&mut b, "Put the old ones back");
    ready(&mut b);
    let t = s.rest(&mut b);
    assert!(fs::read(&own).unwrap() == b"old" && shows(&t, "Everything is as it was before.") && !shows(&t, "Put the old ones back"));
}

#[test]
fn it_says_so_when_the_shared_ones_are_new() {
    let home = scratch();
    let shared = home.join("shared");
    fs::create_dir(&shared).unwrap();
    fs::write(shared.join("House.csf"), "new").unwrap();
    let ctx = egui::Context::default();
    let mut b = open(&ctx, &home, &home);
    b.colors.places = made_up(&home);
    b.compare_colors();
    assert!(!b.colors.is_busy(), "without a folder there is nothing to do");
    b.library.color_folder = Some(shared.clone());
    b.message.clear();
    b.compare_colors();
    ready(&mut b);
    assert!(b.message.contains("Shared color settings") && b.forms.dialog == Dialog::None && !home.join("adobe").exists());
    // A folder that is gone is no news at the start, and is said in the window.
    fs::remove_dir_all(&shared).unwrap();
    b.message.clear();
    b.compare_colors();
    ready(&mut b);
    assert!(b.message.is_empty());
}
