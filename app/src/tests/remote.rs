//! An assistant's questions, over the real link, while the window's frames go on.
use super::*;
use bridgecraft_core::filter::Filter;
use bridgecraft_core::link::{ask, windows, Reply, Request, Show, State};
use bridgecraft_core::library::Library;

struct Room { s: Screen, b: Bridge, photos: Scratch, home: Scratch }

fn room() -> Room {
    let (photos, home) = (scratch(), scratch());
    for n in ["a.jpg", "b.jpg", "c.jpg"] { picture(&photos.join(n)) }
    fs::create_dir(photos.join("sub")).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let b = open(&s.ctx, &photos, &home);
    Room { s, b, photos, home }
}

impl Room {
    fn windows(&self) -> Vec<PathBuf> { windows(&self.home.join("config")) }
    /// Asks from another thread, as another program would, while frames go on here.
    fn ask(&mut self, r: Request) -> Reply {
        let at = self.windows().pop().expect("a window that lets assistants in");
        let asking = std::thread::spawn(move || ask(&at, &r));
        while !asking.is_finished() { self.step(); std::thread::sleep(Duration::from_millis(2)) }
        asking.join().unwrap()
    }
    /// What eframe does for each frame, with a grey picture if one is asked for.
    fn step(&mut self) {
        self.b.answer_assistants(&self.s.ctx);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.s.size)), ..Default::default() };
        let mut out = self.s.ctx.run_ui(input, |ui| self.b.frame(ui));
        out.textures_delta.clear();
        for c in out.viewport_output.into_values().flat_map(|v| v.commands) {
            if let egui::ViewportCommand::Screenshot(call) = c { call.complete(std::sync::Arc::new(egui::ColorImage::filled([136, 86], egui::Color32::GRAY))) }
        }
    }
    fn show(&mut self, s: Show) -> Reply { self.ask(Request::Show(Box::new(s))) }
}

#[test]
fn assistants_need_a_yes_that_can_be_taken_back() {
    let mut r = room();
    assert!(r.windows().is_empty(), "off at first");
    r.s.click_text(&mut r.b, "Window");
    r.s.click_text(&mut r.b, "Let assistants use this window");
    assert_eq!(r.windows().len(), 1);
    assert!(r.s.rest(&mut r.b).iter().any(|t| t.text.starts_with("Assistants allowed")), "a sign that it is on");
    let next = open(&r.s.ctx, &r.photos, &r.home);
    assert!(next.remote.is_on() && r.windows().len() == 2, "remembered for the next window");
    drop(next);
    let at = r.windows();
    r.b.act(Act::Assistants(false));
    assert!(r.windows().is_empty() && ask(&at[0], &Request::State).is_err());
    assert!(!open(&r.s.ctx, &r.photos, &r.home).remote.is_on());
}

#[test]
fn an_assistant_sees_and_steers_the_window() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Pick(1));
    let (s, _) = r.ask(Request::State).unwrap();
    assert_eq!((s.place, s.files.len(), s.shown, s.selected), (Place::Folder(r.photos.to_path_buf()), 4, 4, vec![r.photos.join("a.jpg")]));

    meta::edit(&r.photos.join("b.jpg"), &[Edit::Rating(5)]).unwrap();
    r.b.act(Act::Refresh);
    while r.ask(Request::State).unwrap().0.reading {}
    let mut endless = Filter::default();
    endless.text = "x".repeat(900_000);
    assert!(r.show(Show { filter: Some(endless), view: Some(View::List), ..Default::default() }).is_err(), "it would hold up the window");
    assert!(r.b.files.filter.is_empty() && r.b.look.view != View::List, "and nothing at all is done");
    let mut filter = Filter::default();
    filter.toggle(Facet::Rating, "5");
    let (s, _) = r.show(Show { filter: Some(filter), select: Some(vec![r.photos.join("b.jpg"), r.photos.join("a.jpg")]), view: Some(View::List), review: Some(true), ..Default::default() }).unwrap();
    assert_eq!((s.shown, s.selected, s.view, s.review), (1, vec![r.photos.join("b.jpg")], View::List, true));
    let (s, _) = r.show(Show { place: Some(Place::Folder(r.photos.join("sub"))), ..Default::default() }).unwrap();
    assert_eq!((s.place, s.review), (Place::Folder(r.photos.join("sub")), false));
    r.b.act(Act::Back);
    assert_eq!(r.b.history.place, Place::Folder(r.photos.to_path_buf()), "the person can go back");

    let (s, jpeg) = r.ask(Request::Picture).unwrap();
    assert_eq!((s.place, image::load_from_memory(&jpeg).unwrap().width()), (Place::Folder(r.photos.to_path_buf()), 136));
}

#[test]
fn hidden_files_and_the_tree_stay_with_the_person() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    picture(&r.photos.join(".d.jpg"));
    r.b.act(Act::Hidden(true));
    assert_eq!(names(&r.b).len(), 5);
    r.b.act(Act::SelectAll);
    let (s, _) = r.ask(Request::State).unwrap();
    assert_eq!((s.files.len(), s.shown, s.selected.len()), (4, 4, 4));
    assert!(s.files.iter().chain(&s.selected).all(|p| !p.ends_with(".d.jpg")));
    assert!(r.ask(Request::Picture).unwrap_err().contains("hidden files"));
    r.b.act(Act::Hidden(false));
    // The folders of the tree are gone from the picture, and back right after it.
    r.b.look.left_top = 1;
    let home = crate::text::file_name(&r.b.home);
    let seen = |r: &mut Room| r.s.rest(&mut r.b).iter().any(|t| t.text == home);
    assert!(seen(&mut r));
    let first = r.b.remote.pose();
    let second = r.b.remote.pose();
    assert!(!seen(&mut r));
    drop(first);
    assert!(!seen(&mut r), "another picture is still on its way");
    drop(second);
    r.ask(Request::Picture).unwrap();
    assert!(seen(&mut r) && !r.b.remote.is_posing());
}

/// Everything an assistant is told while it tries to find out whether a hidden file passes
/// a filter. It may change files too, which here is a tag.
fn probe(text: &str, person: &str, extra: &[&str]) -> Vec<String> {
    let mut r = room();
    picture(&r.photos.join(".taxes.jpg"));
    for n in extra { picture(&r.photos.join(n)) }
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Hidden(true));
    settle_files(&mut r.b);
    let at = |r: &Room, n: &str| names(&r.b).iter().position(|m| *m == n).unwrap();
    match person {
        "picked it" => r.b.act(Act::Pick(at(&r, ".taxes.jpg"))),
        "all" => { r.b.act(Act::Pick(at(&r, "b.jpg"))); r.b.act(Act::SelectAll) }
        "all from it" => { r.b.act(Act::Pick(at(&r, ".taxes.jpg"))); r.b.act(Act::SelectAll) }
        _ => {}
    }
    let mut told = vec![];
    let mut note = |s: State| {
        let name = |p: &PathBuf| crate::text::file_name(p);
        told.push(format!("{} {} {:?} {:?} {} {}", s.files.len(), s.shown, s.selected.iter().map(name).collect::<Vec<_>>(), s.current.as_ref().map(name), s.review, s.reading));
    };
    let filter = |t: &str| { let mut f = Filter::default(); f.text = t.into(); Some(f) };
    if person.is_empty() { note(r.show(Show { select: Some(vec![r.photos.join("b.jpg")]), review: Some(true), ..Default::default() }).unwrap().0) }
    note(r.show(Show { filter: filter(text), review: person.starts_with('p').then_some(true), ..Default::default() }).unwrap().0);
    if person == "all later" { r.b.act(Act::Pick(0)); r.b.act(Act::SelectAll); note(r.ask(Request::State).unwrap().0) }
    // The folder changes, and with it what is under review.
    fs::create_dir(r.photos.join("new")).unwrap();
    until(&mut r.b, "news", |b| b.files.entries.iter().any(|e| e.name == "new"));
    note(r.ask(Request::State).unwrap().0);
    note(r.show(Show { filter: filter(""), ..Default::default() }).unwrap().0);
    note(r.show(Show { select: Some(vec![r.photos.join("a.jpg")]), ..Default::default() }).unwrap().0);
    note(r.show(Show { filter: filter(text), review: Some(true), ..Default::default() }).unwrap().0);
    told
}

#[test]
fn a_filter_gives_no_hidden_name_away() {
    for person in ["", "picked it", "all", "all from it", "all later"] {
        let none = probe("divorce", person, &[]);
        assert_eq!(probe("taxes", person, &[]), none, "{person:?}, only a hidden file passes");
        assert!(none.last().unwrap().contains("false"));
        // Files of its own can pass as well, so that review goes on with one of them.
        let own = ["divorce 1 taxes.jpg", "divorce 2 taxes.jpg", "divorce 3 taxes.jpg"];
        assert_eq!(probe("taxes", person, &own), probe("divorce", person, &own), "{person:?}, others pass too");
    }
}

/// The folder changes twice: review goes on with a hidden file, and then something else passes too.
#[test]
fn choosing_a_file_gives_no_hidden_name_away() {
    let told = |hidden: &str| {
        let mut r = room();
        picture(&r.photos.join(hidden));
        r.b.act(Act::Assistants(true));
        r.b.act(Act::Hidden(true));
        settle_files(&mut r.b);
        let mut filter = Filter::default();
        r.show(Show { select: Some(vec![r.photos.join("b.jpg")]), filter: Some(filter.clone()), review: Some(true), ..Default::default() }).unwrap();
        filter.text = "taxes".into();
        r.show(Show { filter: Some(filter), ..Default::default() }).unwrap();
        for n in ["new", "taxes 1"] {
            fs::create_dir(r.photos.join(n)).unwrap();
            until(&mut r.b, "news", |b| b.files.entries.iter().any(|e| e.name == n));
        }
        let (s, _) = r.show(Show { select: Some(vec![r.photos.join("taxes 1")]), ..Default::default() }).unwrap();
        (s.review, s.shown, s.selected.len(), s.current.map(|p| crate::text::file_name(&p)))
    };
    assert_eq!(told(".taxes.jpg"), told(".divorce.jpg"));
}

/// Takes pictures when eframe does: at the end of the frame after the one that asked.
#[derive(Default)]
struct Camera { asked: Vec<egui::ScreenshotCallback> }
impl Camera {
    /// What the picture that was taken shows, if one was.
    fn frame(&mut self, r: &mut Room) -> Option<Vec<String>> {
        r.b.answer_assistants(&r.s.ctx);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), r.s.size)), ..Default::default() };
        let mut out = r.s.ctx.run_ui(input, |ui| r.b.frame(ui));
        out.textures_delta.clear();
        let seen = (!self.asked.is_empty()).then(|| out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None }).collect());
        for call in self.asked.drain(..) { call.complete(std::sync::Arc::new(egui::ColorImage::filled([136, 86], egui::Color32::GRAY))) }
        for c in out.viewport_output.into_values().flat_map(|v| v.commands) { if let egui::ViewportCommand::Screenshot(call) = c { self.asked.push(call) } }
        seen
    }
}

#[test]
fn two_pictures_at_once_both_leave_out_the_tree() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.look.left_top = 1;
    let home = crate::text::file_name(&r.b.home);
    assert!(r.s.rest(&mut r.b).iter().any(|t| t.text == home));
    let at = r.windows().pop().unwrap();
    let ask_one = || { let at = at.clone(); std::thread::spawn(move || ask(&at, &Request::Picture)) };
    let (mut camera, mut shots) = (Camera::default(), vec![]);
    let first = ask_one();
    let start = Instant::now();
    while camera.asked.is_empty() { shots.extend(camera.frame(&mut r)); std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    // The second question comes in with the frame that ends in the first picture.
    let second = ask_one();
    while r.b.remote.pictures < 2 { r.b.answer_assistants(&r.s.ctx); std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    while !first.is_finished() || !second.is_finished() { shots.extend(camera.frame(&mut r)); std::thread::sleep(Duration::from_millis(2)) }
    assert!(first.join().unwrap().is_ok() && second.join().unwrap().is_ok());
    assert!(shots.len() == 2 && shots.iter().all(|s| !s.contains(&home)), "{shots:?}");
}

#[test]
fn a_hidden_file_that_just_came_is_in_no_picture() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Hidden(true));
    let at = r.windows().pop().unwrap();
    let asking = std::thread::spawn(move || ask(&at, &Request::Picture));
    let start = Instant::now();
    while r.b.remote.pictures == 0 { r.b.answer_assistants(&r.s.ctx); std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    picture(&r.photos.join(".private.jpg"));
    until(&mut r.b, "news", |b| b.files.entries.iter().any(|e| e.hidden));
    while !asking.is_finished() { r.step() }
    assert!(asking.join().unwrap().unwrap_err().contains("moved on"));
}

#[test]
fn the_person_is_not_disturbed() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Pick(1));
    r.b.act(Act::Ask(Dialog::Rename));
    r.b.forms.rename.pattern = "half typ".into();
    let there = || Show { place: Some(Place::Folder("/".into())), ..Default::default() };
    assert!(r.show(there()).unwrap_err().contains("in the middle"));
    assert!(r.ask(Request::Picture).is_err());
    assert_eq!((r.b.forms.dialog, r.b.forms.rename.pattern.as_str()), (Dialog::Rename, "half typ"));
    r.b.act(Act::Ask(Dialog::None));
    r.b.act(Act::Find);
    r.s.rest(&mut r.b);
    assert!(r.show(there()).is_err(), "typing in the search box");
    assert_eq!(r.b.history.place, Place::Folder(r.photos.to_path_buf()));
}

#[test]
fn a_picture_is_never_of_the_next_place() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    let at = r.windows().pop().unwrap();
    let asking = std::thread::spawn(move || ask(&at, &Request::Picture));
    // The person leaves between the question and the picture.
    let start = Instant::now();
    while r.b.remote.pictures == 0 { r.b.answer_assistants(&r.s.ctx); std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    r.b.act(Act::Go(Place::Folder(r.photos.join("sub"))));
    while !asking.is_finished() { r.step() }
    assert!(asking.join().unwrap().unwrap_err().contains("moved on"));
}

#[test]
fn a_question_nobody_waits_for_changes_nothing() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    let at = r.windows().pop().unwrap();
    let to = r.photos.join("sub");
    // No frames, as if the window hung.
    let late = std::thread::spawn(move || ask(&at, &Request::Show(Box::new(Show { place: Some(Place::Folder(to)), ..Default::default() }))));
    assert!(late.join().unwrap().unwrap_err().contains("in time"));
    r.step();
    assert_eq!(r.b.history.place, Place::Folder(r.photos.to_path_buf()));
}

#[test]
fn consent_is_apart_from_the_library() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Favorite(r.photos.to_path_buf()));
    assert_eq!(Library::load(&r.home.join("config/library.json")).unwrap().favorites, [r.photos.to_path_buf()]);
    assert!(r.b.remote.is_on());
}

/// Three photos at one place and one far away, on the map.
fn map_room() -> Room {
    let r = room();
    for n in ["a.jpg", "b.jpg", "c.jpg"] { super::map::photo_at(&r.photos.join(n), 20.0, 30.0) }
    super::map::photo_at(&r.photos.join("far.jpg"), -40.0, -70.0);
    let mut r = Room { b: open(&r.s.ctx, &r.photos, &r.home), ..r };
    until(&mut r.b, "every header read", |b| b.files.facts.len() == 4);
    r.b.act(Act::Assistants(true));
    r.b.act(Act::View(View::Map));
    r.s.rest(&mut r.b);
    r
}

#[test]
fn the_map_stays_private_until_the_person_says_otherwise() {
    use bridgecraft_core::locations::{read, Locations};
    let mut r = map_room();
    let config = r.home.join("config");
    assert_eq!(read(&config), Locations::Private, "without being asked");
    assert!(r.ask(Request::Picture).unwrap_err().contains("turned off"));
    // The menu says what Full means before anyone picks it.
    r.s.click_text(&mut r.b, "Window");
    assert!(r.s.rest(&mut r.b).iter().any(|t| t.text == crate::bars::full() && t.clip.contains_rect(t.at)));
    r.s.click_text(&mut r.b, "Full");
    assert_eq!(read(&config), Locations::Full);
    r.s.press(&mut r.b, egui::KeyboardShortcut::new(Default::default(), egui::Key::Escape));
    r.s.rest(&mut r.b);
    assert!(r.ask(Request::Picture).is_ok());
    r.b.act(Act::Locations(Locations::Private));
    assert!(read(&config) == Locations::Private && r.ask(Request::Picture).is_err(), "and back at once");
}

#[test]
fn photos_picked_on_the_map_say_so_in_every_view() {
    let mut r = map_room();
    let hotspot = r.b.files.shown.iter().enumerate().filter(|(_, &i)| r.b.files.entries[i].name.len() == 5).map(|(at, _)| at).collect::<Vec<_>>();
    r.b.act(Act::PickPlace(hotspot, [0.5, 0.5], false));
    assert_eq!(picked(&r.b).len(), 3);
    for v in [View::Map, View::List, View::Thumbnails] {
        // An assistant may change the view, but not to find out what was picked.
        let (s, _) = r.show(Show { view: (v != View::Map).then_some(v), ..Default::default() }).unwrap();
        assert!(s.on_map && s.view == v && r.ask(Request::Picture).is_err(), "{v:?}");
    }
    let shift = egui::Modifiers { command: true, ..Default::default() };
    r.b.act(Act::Click(0, shift));
    r.b.act(Act::Step(1));
    assert!(r.ask(Request::State).unwrap().0.on_map, "more or fewer, but still from there");
    // A new choice, by the person or by the assistant, isn't.
    r.b.act(Act::Pick(1));
    assert!(!r.ask(Request::State).unwrap().0.on_map && r.ask(Request::Picture).is_ok());
}

/// Picks one photo on the map and leaves the map.
fn picked_on_the_map(name: &str) -> Room {
    let mut r = map_room();
    let at = (0..r.b.files.shown.len()).filter(|&i| r.b.files.at(i).unwrap().name == name).collect();
    r.b.act(Act::PickPlace(at, [0.5, 0.5], false));
    r.b.act(Act::View(View::Thumbnails));
    r
}

#[test]
fn nothing_tells_what_was_picked_on_the_map() {
    use bridgecraft_core::entry::SortBy;
    let text = |t: &str| { let mut f = Filter::default(); f.text = t.into(); Show { filter: Some(f), ..Default::default() } };
    // Whether the filter leaves the picked one or not.
    for name in ["far.jpg", "a.jpg"] {
        let mut r = picked_on_the_map(name);
        let steps = [text("far"), Show { review: Some(false), ..Default::default() }, text(""),
            Show { sort: Some((SortBy::Name, true)), ..Default::default() }, Show { view: Some(View::List), ..Default::default() }];
        for (n, s) in steps.into_iter().enumerate() {
            assert!(r.show(s).unwrap().0.on_map && r.ask(Request::Picture).is_err(), "{name}, step {n}");
        }
        // The current file is still from there after these.
        for a in [Act::SelectNone, Act::SelectAll, Act::Step(1), Act::Refresh] { r.b.act(a); assert!(r.ask(Request::State).unwrap().0.on_map); }
        // The assistant's own choice, even of nothing, leaves no trace of it.
        let (s, _) = r.show(Show { select: Some(vec![]), ..Default::default() }).unwrap();
        assert_eq!((s.on_map, s.current, s.selected.len(), r.b.files.cursor), (false, None, 0, 0));
        r.b.act(Act::Click(1, egui::Modifiers::SHIFT));
        assert_eq!(picked(&r.b).len(), 2, "from the first file on, not from the one on the map");
    }
    let mut r = picked_on_the_map("far.jpg");
    let to = Place::Folder(r.photos.join("sub"));
    assert!(!r.show(Show { place: Some(to), ..Default::default() }).unwrap().0.on_map, "another folder");
}

/// One thing that happens in a window after a photo was picked on the map.
enum Turn { Asks(Show), Does(Act), News, Looks }

/// "Today, 23:59" is "2026-03-09, 23:59" a minute later, and both are only the time here.
fn undated(text: &str) -> &str {
    let time = |t: &&str| t.len() == 5 && t.as_bytes()[2] == b':';
    text.rsplit_once(", ").map(|t| t.1).filter(time).unwrap_or(text)
}

/// All an assistant learns from this, by the rules the server has for what the window says.
fn told(r: Room, name: &str, turns: Vec<Turn>) -> (Room, Vec<String>) {
    // The same folder in a new window.
    let Room { b, photos, home, .. } = r;
    drop(b);
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut r = Room { b: open(&s.ctx, &photos, &home), s, photos, home };
    until(&mut r.b, "every header read", |b| b.files.facts.len() == 5);
    r.b.act(Act::View(View::Map));
    r.s.rest(&mut r.b);
    let at = (0..r.b.files.shown.len()).filter(|&i| r.b.files.at(i).unwrap().name == name).collect();
    r.b.act(Act::PickPlace(at, [0.5, 0.5], false));
    r.b.message = format!("Couldn't tag {name}");
    let all = turns.into_iter().map(|t| {
        let looks = matches!(t, Turn::Looks);
        let reply = match t {
            Turn::Asks(s) => r.show(s),
            Turn::Does(a) => { r.b.act(a); r.ask(Request::State) }
            Turn::News => { r.b.keep_reviewing(); r.ask(Request::State) }
            Turn::Looks => r.ask(Request::Picture),
        };
        let looks = looks && reply.is_ok();
        let said = reply.map(|(mut s, _)| {
            if s.on_map { (s.selected, s.current, s.review) = (vec![], None, false) }
            let at = |p: &PathBuf| p.file_name().unwrap().to_owned();
            format!("{:?} {:?} {:?} {} {:?} {:?}", s.selected.iter().map(at).collect::<Vec<_>>(), s.current.as_ref().map(at), (s.on_map, s.review, s.shown), s.filter.text, s.sort, s.view)
        });
        // A picture has all the words in the window. "TXT" goes once the note's icon is there.
        let words = if looks { r.s.rest(&mut r.b).iter().filter(|t| t.text != "TXT").map(|t| format!("{}{:?}", undated(&t.text), t.at.min)).collect() } else { vec![] };
        format!("{said:?} {words:?}")
    }).collect();
    (r, all)
}

#[test]
fn no_way_through_the_window_tells_what_was_picked_on_the_map() {
    use Turn::*;
    let text = |t: &str| { let mut f = Filter::default(); f.text = t.into(); Some(f) };
    let filter = |t: &str| Asks(Show { filter: text(t), ..Default::default() });
    let filter_review = |t: &str| Asks(Show { filter: text(t), review: Some(true), ..Default::default() });
    let review = |on| Asks(Show { review: Some(on), ..Default::default() });
    let select = |r: &str| Asks(Show { select: Some(if r.is_empty() { vec![] } else { vec![r.into()] }), filter: text(""), ..Default::default() });
    let leave = || Does(Act::View(View::Thumbnails));
    // The same each time, for a photo that the filters leave and one that they don't.
    let ways = || [
        vec![leave(), filter_review("far"), select(""), Looks],
        vec![leave(), filter("far"), review(true), select(""), Looks],
        vec![leave(), filter_review("far"), filter(""), Does(Act::Pick(1)), Looks],
        vec![filter_review("far"), leave(), filter(""), Does(Act::Click(1, Default::default())), Looks],
        vec![leave(), Does(Act::Review(true)), filter("txt"), filter(""), Does(Act::Review(false)), Does(Act::Pick(2)), Looks],
        // Review goes on with the picked photo, or with the note, which it can't show.
        vec![leave(), Does(Act::Review(true)), filter("far"), News, select(""), Looks],
        vec![leave(), Does(Act::Review(true)), filter("far"), News, Does(Act::Review(false)), Does(Act::Pick(0)), Looks],
        vec![leave(), Does(Act::Review(true)), select(""), Looks],
        vec![leave(), Asks(Show { filter: text("far"), select: Some(vec![]), review: Some(true), ..Default::default() }), Looks],
        vec![leave(), Asks(Show { view: Some(View::List), review: Some(true), ..Default::default() }), Asks(Show { view: Some(View::List), ..Default::default() }), Does(Act::Pick(0)), Looks],
    ];
    for (n, (one, two)) in ways().into_iter().zip(ways()).enumerate() {
        let r = map_room();
        fs::write(r.photos.join("far.txt"), "not a picture").unwrap();
        let (r, far) = told(r, "far.jpg", one);
        let (_r, near) = told(r, "a.jpg", two);
        for (step, (a, b)) in far.iter().zip(&near).enumerate() { assert_eq!(a, b, "way {n}, step {step}") }
        assert!(far.last().unwrap().starts_with("Ok"), "way {n} ends with a picture: {}", far.last().unwrap());
    }
}

#[test]
fn a_refused_review_changes_nothing_else() {
    let mut r = picked_on_the_map("far.jpg");
    let mut f = Filter::default();
    f.text = "a".into();
    let all = |select| Show { place: Some(Place::Folder(r.photos.join("sub"))), view: Some(View::List), filter: Some(f.clone()), review: Some(true), select, ..Default::default() };
    let (no, yes) = (all(None), Show { place: None, select: Some(vec![r.photos.join("a.jpg")]), ..all(None) });
    assert!(r.show(no).unwrap_err().contains("turned off"));
    assert_eq!((&r.b.history.place, r.b.look.view, r.b.files.filter.text.as_str(), r.b.review), (&Place::Folder(r.photos.to_path_buf()), View::Thumbnails, "", false));
    // With a choice of its own it may, and with locations shared as well.
    assert!(r.show(yes).unwrap().0.review);
    let mut r = picked_on_the_map("far.jpg");
    r.b.act(Act::Locations(bridgecraft_core::locations::Locations::Full));
    assert!(r.show(Show { review: Some(true), ..Default::default() }).unwrap().0.review);
}

#[test]
fn a_picture_doesnt_show_how_far_the_files_were_scrolled_for_the_map() {
    let seen = |pick: usize| {
        let (photos, home) = (scratch(), scratch());
        for i in 0..80 { super::map::photo_at(&photos.join(format!("{i:02}.jpg")), 20.0, 30.0) }
        let s = Screen::new(vec2(1360.0, 860.0));
        let mut r = Room { b: open(&s.ctx, &photos, &home), s, photos, home };
        until(&mut r.b, "every header read", |b| b.files.facts.len() == 80);
        r.b.act(Act::Assistants(true));
        r.b.act(Act::View(View::Map));
        r.b.act(Act::PickPlace(vec![pick], [0.5, 0.5], false));
        r.b.act(Act::View(View::Thumbnails));
        r.s.rest(&mut r.b);
        r.b.act(Act::Pick(40));
        r.ask(Request::Picture).unwrap();
        r.s.rest(&mut r.b).into_iter().filter(|t| t.text.ends_with(".jpg")).map(|t| format!("{}{:?}", t.text, t.at.min)).collect::<Vec<_>>()
    };
    assert_eq!(seen(3), seen(77));
}

#[test]
fn an_assistant_cant_take_the_street_map_elsewhere() {
    let mut r = map_room();
    let to = |r: &Room, sub: bool, view| Show { place: Some(Place::Folder(if sub { r.photos.join("sub") } else { r.photos.to_path_buf() })), view, ..Default::default() };
    // The built-in map asks nobody.
    let s = to(&r, true, None);
    assert_eq!(r.show(s).unwrap().0.view, View::Map);
    // Never drawn while it is on, so nothing is asked for in this test.
    r.b.act(Act::View(View::Thumbnails));
    r.b.act(Act::Streets(true));
    r.b.look.view = View::Map;
    r.b.streets.rest();
    for (sub, view) in [(false, None), (true, Some(View::Map))] {
        r.b.look.view = View::Map;
        let s = to(&r, sub, view);
        r.b.show(&r.s.ctx, s).unwrap();
        assert_eq!((r.b.look.view, r.b.streets.is_on()), (View::Thumbnails, true));
    }
}

#[test]
fn a_picture_asked_for_under_the_old_choice_is_not_sent() {
    use bridgecraft_core::locations::Locations;
    let mut r = map_room();
    r.b.act(Act::Locations(Locations::Full));
    let at = r.windows().pop().unwrap();
    let asking = std::thread::spawn(move || ask(&at, &Request::Picture));
    let start = Instant::now();
    while r.b.remote.pictures == 0 { r.b.answer_assistants(&r.s.ctx); std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    r.b.act(Act::Locations(Locations::Private));
    while !asking.is_finished() { r.step() }
    assert!(asking.join().unwrap().is_err());
}

#[test]
fn a_room_with_a_friend_is_out_of_sight() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    assert!(r.ask(Request::State).is_ok());
    r.b.together.relay = bridgecraft_room::line::Relay::Here(1);
    r.b.act(Act::StartRoom);
    for q in [Request::State, Request::Picture] { assert!(r.ask(q).unwrap_err().contains("with a friend")) }
    r.b.act(Act::LeaveRoom(true));
    assert!(r.ask(Request::State).is_ok());
}

/// A picture asked for, taken a frame later: `go` runs between the question and the picture.
fn picture_while(r: &mut Room, go: impl FnOnce(&mut Room)) -> Reply {
    let at = r.windows().pop().unwrap();
    let asking = std::thread::spawn(move || ask(&at, &Request::Picture));
    let mut calls = vec![];
    let start = Instant::now();
    while calls.is_empty() {
        if asking.is_finished() { return asking.join().unwrap() }
        assert!(start.elapsed() < WAIT, "no picture was started");
        r.b.answer_assistants(&r.s.ctx);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), r.s.size)), ..Default::default() };
        let mut out = r.s.ctx.run_ui(input, |ui| r.b.frame(ui));
        out.textures_delta.clear();
        for c in out.viewport_output.into_values().flat_map(|v| v.commands) { if let egui::ViewportCommand::Screenshot(call) = c { calls.push(call) } }
        std::thread::sleep(Duration::from_millis(2));
    }
    go(r);
    r.s.rest(&mut r.b);
    for c in calls { c.complete(std::sync::Arc::new(egui::ColorImage::filled([136, 86], egui::Color32::GRAY))) }
    while !asking.is_finished() { r.step(); std::thread::sleep(Duration::from_millis(2)) }
    asking.join().unwrap()
}

/// What was asked for was the view before.
#[test]
fn a_picture_is_never_of_the_next_view() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    let got = picture_while(&mut r, |r| r.b.act(Act::View(View::Details)));
    assert!(got.unwrap_err().contains("moved on"));
}

/// Such as "Check before sharing", which says what photos tell about the person.
#[test]
fn what_opens_after_a_picture_was_asked_for_is_not_in_it() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.act(Act::Pick(1));
    assert!(picture_while(&mut r, |_| {}).is_ok());
    for d in [Dialog::Sharing, Dialog::Colors, Dialog::MoveFiles, Dialog::AddApp, Dialog::Import, Dialog::Rename] {
        let got = picture_while(&mut r, |r| r.b.act(Act::Ask(d)));
        assert!(r.b.forms.dialog == d && got.unwrap_err().contains("moved on"), "{d:?}");
        r.b.act(Act::Ask(Dialog::None));
        r.s.rest(&mut r.b);
    }
}

/// Such as that a hidden folder was put in the trash.
#[test]
fn what_the_last_action_said_is_not_in_a_picture() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.message = "Moved .secret-clients to the Trash".into();
    let shows = |r: &mut Room| r.s.rest(&mut r.b).iter().any(|t| t.text.contains(".secret-clients"));
    assert!(shows(&mut r));
    let posing = r.b.remote.pose();
    assert!(!shows(&mut r));
    drop(posing);
    assert!(shows(&mut r));
    // The same in full-size review, which has a line of its own.
    r.b.act(Act::Pick(1));
    r.b.act(Act::Review(true));
    r.b.message = "Moved .secret-clients to the Trash".into();
    assert!(shows(&mut r));
    let _posing = r.b.remote.pose();
    assert!(!shows(&mut r));
}

#[test]
fn a_window_that_was_closed_to_the_tray_answers_nothing() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    r.b.tray.hidden = true;
    for q in [Request::State, Request::Picture] { assert!(r.ask(q).unwrap_err().contains("closed")) }
    r.b.tray.hidden = false;
    assert!(r.ask(Request::State).is_ok());
}

/// The filmstrip starts with a photo for the person only. When an assistant opens it, nothing is
/// selected by itself, or it could tell whether a hidden file was.
#[test]
fn an_assistant_opens_the_filmstrip_without_selecting() {
    let mut r = room();
    r.b.act(Act::Assistants(true));
    let (s, _) = r.show(Show { view: Some(View::Filmstrip), ..Default::default() }).unwrap();
    assert_eq!((s.view, s.selected, r.b.files.selected.len()), (View::Filmstrip, vec![], 0));
    r.b.act(Act::View(View::Filmstrip));
    assert_eq!(r.ask(Request::State).unwrap().0.selected, [r.photos.join("a.jpg")]);
}
