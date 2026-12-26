//! "Open in" > Add an app. Apps are made up, and none is started.
use super::*;
use bridgecraft_core::handoff::App;

/// What counts as an app on this system.
fn app(d: &Path, name: &str) -> PathBuf {
    if cfg!(target_os = "macos") { let p = d.join(format!("{name}.app")); fs::create_dir(&p).unwrap(); return p }
    if cfg!(windows) { let p = d.join(format!("{name}.exe")); fs::write(&p, "x").unwrap(); return p }
    let p = d.join(format!("org.example.{}.desktop", name.replace(' ', "")));
    fs::write(&p, format!("[Desktop Entry]\nType=Application\nName={name}\nExec=none %F\n")).unwrap();
    p
}

#[test]
fn an_app_is_picked_by_name_and_taken_out_in_the_menu() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let (paint, other) = (app(&home, "Paint Shop"), app(&home, "Other"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    b.apps.clear();
    b.act(Act::PickAll(vec![0], 0));
    s.rest(&mut b);
    s.click_text(&mut b, "Open in");
    s.click_text(&mut b, "Add an app…");
    assert_eq!(b.forms.dialog, Dialog::AddApp);
    until(&mut b, "listed", |b| !b.adding.is_busy());
    b.adding.found = vec![App { name: "Other".into(), path: other.clone() }, App { name: "Paint Shop".into(), path: paint.clone() }];
    s.rest(&mut b);
    s.frame(&mut b, vec![egui::Event::Text("paint".into())]);
    assert!(!s.rest(&mut b).iter().any(|t| t.text == "Other"), "only those with that name");
    s.click_text(&mut b, "Paint Shop");
    until(&mut b, "added", |b| b.library.droplets == [paint.clone()]);
    assert_eq!((b.forms.dialog, b.app_at(0).unwrap().name.as_str()), (Dialog::None, "Paint Shop"));
    // By where it is.
    b.act(Act::Ask(Dialog::AddApp));
    until(&mut b, "listed", |b| !b.adding.is_busy());
    b.adding.found.clear();
    b.adding.find = other.display().to_string();
    s.click_text(&mut b, "Other");
    until(&mut b, "added", |b| b.library.droplets.len() == 2);
    s.click_text(&mut b, "Open in");
    let t = s.rest(&mut b);
    let row = t.iter().find(|t| t.text == "Other").expect("it is in the menu").at;
    // The cross is just before the name.
    s.click(&mut b, pos2(row.min.x - 26.0, row.center().y));
    until(&mut b, "taken out", |b| b.library.droplets == [paint.clone()]);
    fs::rename(&paint, home.join("gone")).unwrap();
    assert!(b.app_at(0).is_none(), "one that isn't there can't be started");
    b.act(Act::SwitchApp(paint));
    until(&mut b, "that one goes too", |b| b.library.droplets.is_empty());
}
