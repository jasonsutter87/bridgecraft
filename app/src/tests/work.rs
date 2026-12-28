//! What the actions do to real files.
use super::*;
#[cfg(target_os = "macos")]
use std::process::Command;

#[test]
fn every_picture_loads_every_time() {
    let d = scratch();
    let files: Vec<PathBuf> = (0..24).map(|i| d.join(format!("{i}.{}", if i % 2 == 0 { "png" } else { "jpg" }))).collect();
    for f in &files { picture(f) }
    let ctx = egui::Context::default();
    for round in 0..5 {
        let mut t = Thumbs::new(&ctx, None);
        let start = Instant::now();
        loop {
            t.update(&ctx);
            let loading = files.iter().filter(|f| matches!(t.get(f, THUMB), Pic::Loading)).count();
            if loading == 0 { break }
            assert!(start.elapsed() < WAIT, "round {round}: {loading} never loaded");
            std::thread::sleep(Duration::from_millis(5));
        }
        let failed = files.iter().filter(|f| !matches!(t.get(f, THUMB), Pic::Ready(_))).count();
        assert_eq!(failed, 0, "round {round}");
        println!("round {round}: 24 pictures in {:?}", start.elapsed());
    }
}

#[test]
fn tag_filter_collect_rename_undo() {
    let d = scratch();
    let home = scratch();
    for n in ["a.jpg", "b.jpg", "c.png"] { picture(&d.join(n)) }
    let ctx = egui::Context::default();
    let mut b = open(&ctx, &d, &home);
    settle(&mut b);

    b.act(Act::Pick(0));
    b.act(Act::Click(2, egui::Modifiers::COMMAND));
    b.act(Act::Tag(Edit::Rating(4)));
    b.act(Act::Tag(Edit::AddKeyword("sea".into())));
    settle(&mut b);
    assert_eq!(b.files.tags_of(&d.join("a.jpg")).rating, 4);
    assert_eq!(b.files.tags_of(&d.join("c.png")).keywords, ["sea"]);
    assert_eq!(b.files.tags_of(&d.join("b.jpg")).rating, 0);

    b.files.filter.toggle(Facet::Rating, "4");
    b.files.refilter();
    assert_eq!(b.files.shown.len(), 2);

    b.act(Act::NewCollection("Best".into()));
    b.forms.rename.pattern = "best_{n:2}".into();
    b.act(Act::Rename);
    settle(&mut b);
    assert!(d.join("best_01.jpg").exists() && d.join("best_02.png").exists() && !d.join("a.jpg").exists());
    assert_eq!(b.files.tags_of(&d.join("best_02.png")).rating, 4, "the sidecar moved too");
    assert_eq!(b.library.collections["Best"], [d.join("best_01.jpg"), d.join("best_02.png")]);

    b.act(Act::UndoRename);
    settle(&mut b);
    b.act(Act::Go(Place::Collection("Best".into())));
    settle(&mut b);
    assert_eq!(b.files.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.jpg", "c.png"]);
    b.act(Act::Back);
    assert_eq!(b.files.entries.len(), 3);

    drop(b);
    let again = open(&ctx, &d, &home);
    assert_eq!(again.library.collections["Best"].len(), 2, "collections survive a restart");
}

#[test]
fn a_kept_filter_survives_a_folder_change() {
    let d = scratch();
    let home = scratch();
    fs::create_dir(d.join("sub")).unwrap();
    for n in ["a.png", "sub/b.png", "sub/c.jpg"] { picture(&d.join(n)) }
    let mut b = open(&egui::Context::default(), &d, &home);
    for (keep, shown) in [(true, 1), (false, 2)] {
        b.files.keep_filter = keep;
        if b.files.filter.is_empty() { b.files.filter.toggle(Facet::Type, "PNG image") }
        b.act(Act::Go(Place::Folder(d.join("sub"))));
        assert_eq!(b.files.shown.len(), shown);
        b.act(Act::Back);
    }
    assert_eq!(b.library.recent[..2], [d.clone(), d.join("sub")]);
}

/// Two copies of the app can be open. Each must keep what the other one saved.
#[test]
fn two_open_copies_keep_each_others_collections_and_favorites() {
    let (d, home) = (scratch(), scratch());
    fs::create_dir(d.join("sub")).unwrap();
    picture(&d.join("a.png"));
    let ctx = egui::Context::default();
    let (mut a, mut b) = (open(&ctx, &d, &home), open(&ctx, &d, &home));
    a.act(Act::NewCollection("From A".into()));
    a.act(Act::Favorite(d.to_path_buf()));
    b.act(Act::Go(Place::Folder(d.join("sub")))); // saved as a recent folder
    b.act(Act::NewCollection("From B".into()));
    a.act(Act::Go(Place::Folder(d.join("sub"))));
    for l in [&a.library, &open(&ctx, &d, &home).library] {
        assert_eq!(l.collections.keys().collect::<Vec<_>>(), ["From A", "From B"]);
        assert_eq!((l.favorites.len(), l.favorites.first()), (1, Some(&*d)));
    }
}

#[test]
fn asks_before_opening_what_could_run_a_program() {
    let (d, home) = (scratch(), scratch());
    let tool = d.join(if cfg!(windows) { "tool.cmd" } else if cfg!(target_os = "macos") { "tool.command" } else { "tool.desktop" });
    for p in [&tool, &d.join("z.txt")] { fs::write(p, "").unwrap() }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    // Gone from the disk before anything is opened, so that this test never runs or shows a thing.
    for p in [&tool, &d.join("z.txt")] { fs::remove_file(p).unwrap() }
    b.act(Act::Pick(0));
    b.act(Act::Open);
    assert_eq!((b.forms.dialog, b.message.as_str()), (Dialog::Run, ""), "asked, and nothing was opened");
    let shown = s.frame(&mut b, vec![]).into_iter().chain(s.frame(&mut b, vec![])).map(|t| t.text).collect::<Vec<_>>();
    for text in ["Open anyway", "Cancel"] { assert!(shown.iter().any(|t| t == text), "{shown:?}") }
    assert!(shown.iter().any(|t| t.contains("tool.")));
    b.act(Act::Ask(Dialog::None));
    assert_eq!((b.forms.dialog, b.message.as_str()), (Dialog::None, ""));
}

#[test]
fn a_photo_with_countless_keywords_does_not_fill_the_filter() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let many = (0..3_000).map(|i| Edit::AddKeyword(format!("k{i:04}"))).collect::<Vec<_>>();
    meta::edit(&d.join("a.png"), &many).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    b.files.filter.toggle(Facet::Keyword, "k2999");
    b.files.refilter();
    let rows = |b: &mut Bridge| {
        let mut out = s.ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100_000.0))), ..Default::default() }, |ui| b.facet_rows(ui, Facet::Keyword));
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None }).collect::<Vec<_>>()
    };
    let shown = rows(&mut b);
    let names = shown.iter().filter(|t| t.starts_with('k')).count();
    assert!((100..=400).contains(&names), "{names}");
    assert!(shown.iter().any(|t| t == "k2999"), "what is ticked can be unticked");
    assert!(shown.iter().any(|t| t.starts_with("3000 in all")));
}

#[test]
fn asks_before_sending_a_script_to_an_app() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.jsx", "b.psd"] { fs::write(d.join(n), "").unwrap() }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    // There is no such app, so nothing can start.
    b.apps = vec![bridgecraft_core::handoff::App { name: "Nowhere".into(), path: d.join("none.app") }];
    b.act(Act::Pick(0));
    b.act(Act::OpenIn(0));
    assert_eq!((b.forms.dialog, b.message.as_str()), (Dialog::Run, ""));
    let shown = s.frame(&mut b, vec![]).into_iter().chain(s.frame(&mut b, vec![])).any(|t| t.text.contains("in Nowhere"));
    assert!(shown, "it says which app");
    b.act(Act::OpenAnyway);
    assert!(b.forms.dialog == Dialog::None && !b.message.is_empty() && b.forms.to_app.is_none(), "tried, with that app");
    b.message.clear();
    b.act(Act::Pick(1));
    b.act(Act::OpenIn(0));
    assert!(b.forms.dialog == Dialog::None && !b.message.is_empty(), "a document needs no question");
}

#[cfg(target_os = "macos")]
fn slow_drawing() -> String {
    let line: String = (0..5000).map(|i| format!("L{} {}", i * 1919 % 3000, i * 2729 % 3000)).collect();
    let path = format!(r#"<path d="M0 0{line}" opacity=".5"/>"#);
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="3000" height="3000">{}</svg>"#, path.repeat(100))
}

/// These take the Mac's converter as long as we let it.
#[cfg(target_os = "macos")]
#[test]
fn slow_pictures_do_not_hold_up_the_others() {
    let d = scratch();
    let (good, slow) = (d.join("good.jpg"), ["a.svg", "b.svg"].map(|n| d.join(n)));
    picture(&good);
    let drawing = slow_drawing();
    for p in &slow { fs::write(p, &drawing).unwrap() }
    let ctx = egui::Context::default();
    let mut t = Thumbs::new(&ctx, None);
    for p in &slow { t.get(p, THUMB); }
    std::thread::sleep(Duration::from_millis(500)); // Both are taken up before the good one comes.
    let start = Instant::now();
    let mut wait = |ok: &dyn Fn(&mut Thumbs) -> bool| while !ok(&mut t) {
        t.update(&ctx);
        assert!(start.elapsed() < Duration::from_secs(90));
        std::thread::sleep(Duration::from_millis(5));
    };
    wait(&|t| matches!(t.get(&good, THUMB), Pic::Ready(_)));
    wait(&|t| { assert!(slow.iter().all(|p| matches!(t.get(p, THUMB), Pic::Loading)), "the good one had to wait"); true });
    // Leaves no converter behind when the tests end.
    wait(&|t| slow.iter().all(|p| !matches!(t.get(p, THUMB), Pic::Loading)));
}

/// Closing ends the converter for this whole program, so this has one to itself.
#[cfg(target_os = "macos")]
#[test]
fn closing_ends_the_picture_under_way() {
    let run = Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "tests::work::closes_during_a_picture"]).output().unwrap();
    let said = String::from_utf8_lossy(&run.stdout);
    assert!(run.status.success() && said.contains("1 passed"), "{said}");
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "run by the test above"]
fn closes_during_a_picture() {
    let (d, home) = (scratch(), scratch());
    let slow = d.join("a.svg");
    fs::write(&slow, slow_drawing()).unwrap();
    let mut b = open(&egui::Context::default(), &d, &home);
    let converters = || Command::new("/usr/bin/pgrep").args(["-P", &std::process::id().to_string(), "sips"]).output().unwrap().stdout;
    until(&mut b, "a picture under way", |b| { b.thumbs.get(&slow, THUMB); !converters().is_empty() });
    eframe::App::on_exit(&mut b, None);
    assert!(converters().is_empty());
}

/// What was shown is what happens, tag files included.
#[test]
fn the_window_lists_every_change_before_the_old_names_come_back() {
    let (d, home) = (scratch(), scratch());
    let names = ["a.png", "a.png.xmp", "b.png", "b.png.xmp", "c.png"];
    for n in names { if n.ends_with(".png") { picture(&d.join(n)) } else { fs::write(d.join(n), n).unwrap() } }
    let step = |a: &str, b: &str| bridgecraft_core::rename::Step { from: d.join(a), to: d.join(b) };
    let steps = [step("a.png", "b.png"), step("b.png", "a.png"), step("c.png", "d.png")];
    let config = home.join("config");
    for keeps in [false, true] {
        bridgecraft_core::rename::stop_after(6, &steps, &config).unwrap();
        let s = Screen::new(vec2(1360.0, 860.0));
        let mut b = open(&s.ctx, &d, &home);
        b.act(Act::Pick(2));
        b.forms.rename.pattern = "new {n}".into();
        b.act(Act::Rename);
        assert!(b.message.contains("cut off"), "{}", b.message);
        s.click_text(&mut b, "Put the old names back…");
        let texts: Vec<String> = s.rest(&mut b).into_iter().map(|t| t.text).collect();
        for change in ["a.png  to  b.png", "b.png  to  a.png", "a.png.xmp  to  b.png.xmp", "b.png.xmp  to  a.png.xmp"] { assert!(texts.iter().any(|t| t == change), "{change}: {texts:?}") }
        s.click_text(&mut b, if keeps { "Keep these names" } else { "Put back" });
        assert_eq!(b.message, if keeps { "The names stay as they are" } else { "The old names are back" });
        assert!(b.taking_back.cut_off.is_none());
        b.act(Act::Pick(2));
        b.act(Act::Rename);
        assert_eq!(b.message, "Renamed 1 file");
        b.act(Act::UndoRename);
    }
}

/// Two RAW photos share a tag file, and another app saves one as a new file after the stop.
#[test]
fn the_window_names_the_photos_that_are_not_beside_their_tags() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.cr2", "a.dng", "a.xmp", "z.jpg"] { fs::write(d.join(n), n).unwrap() }
    let steps = [("a.cr2", "b.cr2"), ("a.dng", "b.dng"), ("z.jpg", "y.jpg")].map(|(a, b)| bridgecraft_core::rename::Step { from: d.join(a), to: d.join(b) });
    bridgecraft_core::rename::stop_after(2, &steps, &home.join("config")).unwrap();
    // The first photo has its new name, and so do the tags.
    assert!(d.join("b.cr2").exists() && d.join("b.xmp").exists() && d.join("a.dng").exists());
    fs::write(d.join("new"), "saved by another app").unwrap();
    fs::rename(d.join("new"), d.join("b.cr2")).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    s.click_text(&mut b, "Put the old names back…");
    let texts: Vec<String> = s.rest(&mut b).into_iter().map(|t| t.text).collect();
    let says = |t: &str| texts.iter().any(|x| x.contains(t));
    assert!(says("Not beside their tags: a.dng") && says("No name can be put back") && !says("Tags stay with their files"), "{texts:?}");
    s.click_text(&mut b, "Keep these names");
    assert!(b.taking_back.cut_off.is_none() && d.join("a.dng").exists() && d.join("b.xmp").exists());
}

/// Putting names back can take long on a slow disk.
#[test]
fn files_wait_while_the_names_are_put_back() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let mut b = open(&egui::Context::default(), &d, &home);
    let (done, answer) = std::sync::mpsc::channel();
    b.taking_back.putting_back = Some(answer);
    b.act(Act::SelectAll);
    for a in [Act::Rename, Act::Tag(Edit::Rating(5))] {
        b.act(a);
        assert!(b.message.contains("still being put back"), "{}", b.message);
    }
    done.send(Ok("Back".into())).unwrap();
    until(&mut b, "the names are back", |b| b.taking_back.putting_back.is_none());
    assert!(b.message == "Back" && d.join("a.png").exists());
}

/// What a rename leaves when it stops after its first part: one file hidden, under a name that carries its own.
#[test]
fn a_folder_with_a_rename_that_was_cut_off_offers_the_old_names() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    const OFFER: &str = "Show hidden files again…";
    assert!(s.rest(&mut b).iter().all(|t| t.text != OFFER));

    fs::rename(d.join("a.png"), d.join(".bridgecraft-1-1.a.png.tmp")).unwrap();
    bridgecraft_core::rename::QUIET.store(0, std::sync::atomic::Ordering::Relaxed);
    b.act(Act::Refresh);
    assert_eq!(b.files.entries.len(), 1);
    s.click_text(&mut b, OFFER);
    assert!(s.rest(&mut b).iter().any(|t| t.text == "a.png  (hidden now)"));
    s.click_text(&mut b, "Show again");
    assert_eq!((b.files.entries.len(), b.message.as_str()), (2, "The hidden files are here again"));
    assert!(d.join("a.png").exists() && s.rest(&mut b).iter().all(|t| t.text != OFFER));
}

#[test]
fn the_rename_window_plans_again_only_when_something_changed() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    b.act(Act::SelectAll);
    b.act(Act::Ask(Dialog::Rename));
    let made = |b: &mut Bridge| { let before = PLANS.get(); s.rest(b); PLANS.get() - before };
    assert_eq!((made(&mut b), made(&mut b)), (1, 0));
    b.forms.rename.pattern = "trip {n}".into();
    assert_eq!((made(&mut b), made(&mut b)), (1, 0));
    b.act(Act::Pick(0));
    assert_eq!((made(&mut b), made(&mut b)), (1, 0));
    // Something appeared at the new name, and nothing told the window.
    fs::write(d.join("trip 1.png"), "someone else's").unwrap();
    assert_eq!(made(&mut b), 0);
    b.act(Act::Rename);
    assert_eq!(b.message, "trip 1.png already exists");
    assert!(d.join("a.png").exists() && made(&mut b) == 1, "the window says so too");
}

/// Another program can use the library for seconds, and a large one takes long to write.
#[test]
fn the_window_goes_on_while_the_library_is_saved() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let ctx = egui::Context::default();
    let mut b = open(&ctx, &d, &home);
    b.patience.library = Duration::ZERO;
    let saved = |home: &Path| bridgecraft_core::library::Library::load(&home.join("config/library.json")).unwrap().collections;
    let lock = fs::File::options().write(true).create(true).truncate(false).open(home.join("config/library.lock")).unwrap();
    lock.lock().unwrap();
    b.act(Act::SelectAll);
    b.act(Act::NewCollection("First".into()));
    b.act(Act::NewCollection("Second".into()));
    assert_eq!((b.library.collections.len(), saved(&home).len()), (2, 0), "here already, and not saved yet");
    drop(lock);
    drop(b);
    assert_eq!(saved(&home).len(), 2, "closing waits for it");
}

#[test]
fn a_change_that_cant_be_saved_is_saved_with_the_next_one() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png"] { picture(&d.join(n)) }
    let file = home.join("config/library.json");
    let mut b = open(&egui::Context::default(), &d, &home);
    b.act(Act::Pick(0));
    b.act(Act::NewCollection("First".into()));
    // Damaged for now, so nothing is written over it.
    let good = fs::read(&file).unwrap();
    fs::write(&file, "x").unwrap();
    b.act(Act::NewCollection("Second".into()));
    assert!(b.message.contains("Couldn't save"), "{}", b.message);
    b.forms.rename.pattern = "z".into();
    b.act(Act::Rename);
    fs::write(&file, good).unwrap();
    b.act(Act::NewCollection("Third".into()));
    let expected = ["First", "Second", "Third"].map(|n| (n.to_owned(), vec![d.join("z.png")]));
    assert_eq!(b.library.collections, expected.clone().into());
    assert_eq!(bridgecraft_core::library::Library::load(&file).unwrap().collections, expected.into());
}

#[test]
fn changes_that_are_lost_when_closing_are_said_the_next_time() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let (file, ctx) = (home.join("config/library.json"), egui::Context::default());
    let mut b = open(&ctx, &d, &home);
    let good = fs::read(&file).unwrap();
    fs::write(&file, "x").unwrap();
    b.act(Act::SelectAll);
    b.act(Act::NewCollection("Lost".into()));
    drop(b);
    fs::write(&file, good).unwrap();
    for said in [true, false] { assert_eq!(open(&ctx, &d, &home).message.contains("couldn't be saved"), said) }
}

#[test]
fn the_keywords_and_details_of_a_photo_with_countless_keywords_stay_short() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    b.act(Act::Pick(0));
    b.files.tags.get_mut(&d.join("a.png")).unwrap().keywords = (0..3_000).map(|i| format!("k{i:04}")).collect();
    // Texts as they were asked for, also where they are cut off.
    let texts = |b: &mut Bridge, add: fn(&mut Bridge, &mut egui::Ui)| {
        let mut out = s.ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100_000.0))), ..Default::default() }, |ui| add(b, ui));
        out.textures_delta.clear();
        out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.job.text.clone()) } else { None }).collect::<Vec<_>>()
    };
    let shown = texts(&mut b, |b, ui| b.keywords(ui, &mut vec![]));
    assert_eq!(shown.iter().filter(|t| t.starts_with('k')).count(), 300);
    assert!(shown.iter().any(|t| t == "and 2700 more"), "{shown:?}");
    let shown = texts(&mut b, |b, ui| b.metadata(ui, &mut vec![], false));
    assert!(shown.iter().any(|t| t.starts_with("k0000, k0001")) && shown.iter().all(|t| t.len() < 3_000));
}

#[test]
fn a_long_name_leaves_the_reason_in_sight() {
    let (d, home) = (scratch(), scratch());
    let long = format!("{}.png", "x".repeat(200));
    picture(&d.join(&long));
    let mut b = open(&egui::Context::default(), &d, &home);
    settle(&mut b);
    fs::write(d.join(&long), "no picture").unwrap();
    b.act(Act::Pick(0));
    b.act(Act::Tag(Edit::Rating(4)));
    settle(&mut b);
    assert!(b.message.starts_with("Couldn't tag xxx") && b.message.chars().count() < 200, "{}", b.message);
}

/// Two windows can change the collections. A menu stays with its collection when others go.
#[test]
fn the_menu_of_a_collection_belongs_to_its_name() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    for n in ["aaa", "bbb", "ccc"] { b.act(Act::NewCollection(n.into())) }
    b.look.left_bottom = 0;
    let at = s.rest(&mut b).iter().find(|t| t.text == "bbb").expect("on screen").at.center();
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
    s.frame(&mut b, vec![egui::Event::PointerMoved(at)]);
    s.frame(&mut b, vec![button(true)]);
    s.frame(&mut b, vec![button(false)]);
    s.click_text(&mut b, "Delete collection");
    b.library.collections.remove("aaa");
    s.click_text(&mut b, "Delete it, and leave the files");
    assert_eq!(b.library.collections.keys().collect::<Vec<_>>(), ["aaa", "ccc"], "as saved, without the one whose menu it was");
}

#[test]
fn a_font_shows_its_letters_and_a_preset_a_card() {
    let (d, home) = (scratch(), scratch());
    std::fs::write(d.join("ours.ttf"), include_bytes!("../../assets/FamiljenGrotesk.ttf")).unwrap();
    std::fs::write(d.join("broken.otf"), "no font").unwrap();
    std::fs::write(d.join("warm.lcpreset"), "{}").unwrap();
    let ctx = egui::Context::default();
    let mut b = open(&ctx, &d, &home);
    settle(&mut b);
    until(&mut b, "letters", |b| matches!(b.thumbs.get(&d.join("ours.ttf"), THUMB), Pic::Ready(_)));
    until(&mut b, "no letters", |b| matches!(b.thumbs.get(&d.join("broken.otf"), THUMB), Pic::Failed));
    let kinds: Vec<_> = b.files.shown.iter().map(|&i| b.files.entries[i].type_name.as_str()).collect();
    assert_eq!(kinds, ["Font", "Font", "LightCraft preset"]);
    // They aren't photos, so there is nothing to review or to zoom.
    b.act(Act::Pick(1));
    assert!(!b.can_review());
}

/// The window has read what photos say in the background, so typing never waits for a file.
#[test]
fn a_new_name_can_have_what_the_photo_says() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png"] { picture(&d.join(n)) }
    meta::edit(&d.join("a.png"), &[Edit::Rating(4)]).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    until(&mut b, "the details", |b| b.files.facts.len() == 2);
    b.act(Act::SelectAll);
    b.act(Act::Ask(Dialog::Rename));
    b.forms.rename.pattern = "{name}-{rating}".into();
    let new = |b: &Bridge| b.rename_plan().map(|all| all.iter().map(|s| s.to.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>());
    assert_eq!(new(&b).unwrap(), ["a-4.png", "b-0.png"]);
    let facts = b.files.facts.remove(&d.join("b.png")).unwrap();
    assert!(new(&b).unwrap_err().starts_with("Still reading"));
    let says = |b: &mut Bridge, what: &str| s.rest(b).iter().any(|t| t.text.contains(what));
    assert!(says(&mut b, "Still reading") && !says(&mut b, "b-0.png"));
    b.files.facts.insert(d.join("b.png"), facts);
    assert!(says(&mut b, "b-0.png"), "it goes on by itself");
    b.act(Act::Rename);
    assert!(d.join("a-4.png").exists() && d.join("b-0.png").exists());
}

#[test]
fn renaming_starts_with_the_name_that_was_saved() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    let s = Screen::new(vec2(1360.0, 860.0));
    let started = |pattern: &str| {
        let mut b = open(&s.ctx, &d, &home);
        let was = std::mem::replace(&mut b.forms.rename.pattern, pattern.into());
        b.save_pattern();
        assert!(b.message.starts_with("Renaming starts with this name"), "{}", b.message);
        was
    };
    assert_eq!([started("{date}_{n:3}"), started(""), started("x")], ["{name}_{n:3}", "{date}_{n:3}", "{name}_{n:3}"]);
}
