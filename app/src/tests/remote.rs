//! An assistant's questions, over the real link, while the window's frames go on.
use super::*;
use bridgecraft_core::filter::Filter;
use bridgecraft_core::link::{ask, windows, Reply, Request, Show};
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
    assert!(r.s.rest(&mut r.b).iter().any(|t| t.text.contains("Assistants can use this window")), "a sign that it is on");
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
    while !r.s.ctx.has_requested_repaint() || start.elapsed() < Duration::from_millis(200) { std::thread::sleep(Duration::from_millis(2)); assert!(start.elapsed() < WAIT) }
    r.b.answer_assistants(&r.s.ctx);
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
