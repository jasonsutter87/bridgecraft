//! Two windows that review together, through a small relay on this computer.
use super::*;
use bridgecraft_room::line::Relay;
use egui::{Key, KeyboardShortcut, Modifiers};

struct Two { relay: bridgecraft_room::relay::TestRelay, d: Scratch, _homes: [Scratch; 2], s: Screen, a: Bridge, b: Bridge }

fn key(k: Key) -> KeyboardShortcut { KeyboardShortcut::new(Modifiers::NONE, k) }
fn has(s: &Screen, b: &mut Bridge, what: &str) -> bool { s.rest(b).iter().any(|t| t.text.contains(what)) }

impl Two {
    /// Lets both take in what arrived until `ok`.
    fn until(&mut self, what: &str, ok: impl Fn(&Bridge, &Bridge) -> bool) {
        let start = Instant::now();
        loop {
            for w in [&mut self.a, &mut self.b] { w.collect_room(); w.collect_tags(); w.collect_news() }
            if ok(&self.a, &self.b) { return }
            assert!(start.elapsed() < WAIT, "never happened: {what}. {:?}", [&self.a, &self.b].map(|w| w.together.room.as_ref().map(|r| (r.over.clone(), r.note.clone(), r.friend.clone()))));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
fn room(b: &Bridge) -> &crate::together::Room { b.together.room.as_ref().unwrap() }

fn windows() -> Two {
    let (d, homes) = (scratch(), [scratch(), scratch()]);
    for n in ["a.jpg", "b.jpg", "c.png"] { picture(&d.join(n)) }
    fs::write(d.join("d.txt"), "words").unwrap();
    meta::edit(&d.join("c.png"), &[Edit::Rating(2)]).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let (mut a, mut b) = (open(&s.ctx, &d, &homes[0]), open(&s.ctx, &homes[1], &homes[1]));
    settle(&mut a);
    let relay = bridgecraft_room::relay::start();
    (a.together.relay, b.together.relay) = (Relay::Here(relay.port), Relay::Here(relay.port));
    (a.together.name, b.together.name) = ("Ann".into(), "Ben".into());
    Two { relay, d, _homes: homes, s, a, b }
}

fn together() -> Two {
    let mut t = windows();
    t.a.act(Act::StartRoom);
    t.b.together.code = crate::together::spaced(&room(&t.a).code).to_lowercase();
    t.b.act(Act::JoinRoom);
    t.until("both are in", |a, b| room(a).friend.is_some() && room(b).items.len() == 3);
    t
}

#[test]
fn a_room_from_start_to_saved_stars() {
    let mut t = windows();
    t.a.act(Act::Ask(Dialog::Together));
    assert!(has(&t.s, &mut t.a, "Share 3 photos"), "not the text file");
    t.s.click_text(&mut t.a, "Start a room");
    let code = crate::together::spaced(&room(&t.a).code);
    assert!(has(&t.s, &mut t.a, &code) && has(&t.s, &mut t.a, "Waiting for your friend"));
    t.b.together.code = code;
    t.b.act(Act::Ask(Dialog::Together));
    t.s.click_text(&mut t.b, "Join");
    t.until("both are in", |a, b| room(a).friend.is_some() && room(b).items.len() == 3);
    assert!(has(&t.s, &mut t.a, "Reviewing with Ben") && has(&t.s, &mut t.b, "Reviewing with Ann") && has(&t.s, &mut t.b, "b.jpg"));
    assert_eq!(room(&t.b).items[2].theirs, 2, "the stars it had");

    // Each gives stars from the keyboard, and the other sees them.
    t.s.press(&mut t.a, key(Key::Num5));
    t.s.press(&mut t.a, key(Key::ArrowRight));
    t.s.press(&mut t.a, key(Key::Num4));
    t.s.press(&mut t.b, key(Key::Num4));
    t.until("the stars crossed", |a, b| room(a).items[0].theirs == 4 && room(b).items[0].theirs == 5 && room(b).items[1].theirs == 4);
    t.s.click_text(&mut t.a, "Both picked");
    assert_eq!(room(&t.a).visible(), [0]);
    t.s.rest(&mut t.a);
    assert_eq!(room(&t.a).at, 0, "the current photo is one of those shown");

    // Nothing is in a file until the host says so, and leaving asks first.
    let rating = |n: &str| meta::read(&t.d.join(n)).unwrap().rating;
    assert_eq!([rating("a.jpg"), rating("b.jpg"), rating("c.png")], [0, 0, 2]);
    t.a.act(Act::LeaveRoom(false));
    assert!(t.a.in_room() && t.a.forms.dialog == Dialog::LeaveRoom && has(&t.s, &mut t.a, "2 photos"));
    t.s.click_text(&mut t.a, "Save and leave");
    assert!(!t.a.in_room());
    settle(&mut t.a);
    assert_eq!([rating("a.jpg"), rating("b.jpg"), rating("c.png")], [5, 4, 2], "the host's own stars");
    t.until("the friend is told", |_, b| room(b).over.as_deref() == Some("Ann closed the room"));
    assert!(has(&t.s, &mut t.b, "Ann closed the room"));
    t.b.act(Act::LeaveRoom(false));
    assert!(!t.b.in_room(), "a guest has nothing to save");
}

#[test]
fn chat_pictures_and_a_friend_who_comes_back() {
    let mut t = together();
    t.b.together.room.as_mut().unwrap().typing = " look at the first ".into();
    t.b.together.room.as_mut().unwrap().say();
    t.until("chat", |a, _| room(a).chat == [(false, "look at the first".into())]);
    assert!(has(&t.s, &mut t.a, "look at the first"));
    let r = t.a.together.room.as_mut().unwrap();
    for n in 0..2000 { r.said(false, n.to_string()) }
    assert!(r.chat.len() == 500 && r.chat[499].1 == "1999", "only the newest lines are kept");
    // The friend's window draws pictures it has no file for. The large one is asked for by looking.
    let drawn = |t: &mut Two, i: usize, large: bool| {
        let start = Instant::now();
        while !room(&t.b).has_picture(i, large) { t.s.rest(&mut t.b); assert!(start.elapsed() < WAIT, "no picture {i} {large}"); std::thread::sleep(Duration::from_millis(10)) }
    };
    for i in 0..3 { drawn(&mut t, i, false) }
    t.s.press(&mut t.b, key(Key::Space));
    assert!(room(&t.b).large);
    drawn(&mut t, 0, true);
    t.s.press(&mut t.b, key(Key::Escape));
    assert!(!room(&t.b).large);

    t.b.act(Act::LeaveRoom(false));
    t.until("the host is told", |a, _| room(a).friend.is_none());
    assert!(has(&t.s, &mut t.a, "Ben left. The room is still open"));
    assert_eq!(room(&t.a).friend_name(), "Ben", "his stars and words are still his");
    t.b.act(Act::JoinRoom);
    t.until("back again", |a, b| room(a).friend.is_some() && room(b).items.len() == 3);
}

#[test]
fn the_top_fits_a_small_window() {
    let mut t = windows();
    let s = Screen::new(vec2(820.0, 520.0));
    t.a.act(Act::StartRoom);
    let check = |b: &mut Bridge, what: &str| {
        let mut row: Vec<Text> = s.rest(b).into_iter().filter(|x| x.at.min.y < 36.0).collect();
        row.sort_by(|a, b| a.at.min.x.total_cmp(&b.at.min.x));
        assert!(row.iter().any(|x| x.text == "Leave"), "{what}");
        for p in row.windows(2) { assert!(p[0].at.max.x <= p[1].at.min.x, "{what}: {} runs into {}", p[0].text, p[1].text) }
        assert!(row.iter().all(|x| x.at.min.x >= 0.0 && x.at.max.x <= 820.0), "{what}");
    };
    let r = t.a.together.room.as_mut().unwrap();
    r.both = Some(3);
    for i in 0..3 { r.give(i, 5) }
    check(&mut t.a, "waiting");
    t.b.together.name = "W".repeat(24);
    t.b.together.code = room(&t.a).code.clone();
    t.b.act(Act::JoinRoom);
    t.until("both are in", |a, _| room(a).friend.is_some());
    check(&mut t.a, "with the longest name");
}

#[test]
fn what_cannot_be_done() {
    let mut t = windows();
    // Typed wrong, nothing happens.
    t.b.together.code = "ABC".into();
    t.b.act(Act::JoinRoom);
    // There is nothing to share in the other window.
    t.b.act(Act::StartRoom);
    assert!(!t.b.in_room());
    // No relay.
    t.a.together.relay = Relay::Here(1);
    t.a.act(Act::StartRoom);
    t.until("a reason", |a, _| room(a).over.as_ref().is_some_and(|w| w.contains("can't be reached")));
    assert!(has(&t.s, &mut t.a, "The room is closed"));
    // The usual keys do nothing to files here, and assistants can't come along.
    t.a.act(Act::Pick(0));
    for k in [keys_of(Command::Bin), keys_of(Command::Rename), keys_of(Command::NewFolder)] { t.s.press(&mut t.a, k); assert_eq!(t.a.forms.dialog, Dialog::None) }
    assert!(!Command::Together.enabled(&t.a));
    // Selected photos are shared alone, when there are several.
    t.a.act(Act::LeaveRoom(true));
    assert_eq!(t.a.photos_to_share().len(), 3);
    t.a.act(Act::Click(1, Modifiers::COMMAND));
    assert_eq!(t.a.photos_to_share().len(), 2);
}

#[test]
fn a_broken_connection_comes_back_by_itself() {
    let mut t = together();
    t.a.together.room.as_mut().unwrap().give(0, 3);
    t.until("before", |_, b| room(b).items[0].theirs == 3);
    t.relay.break_all();
    // Given while nothing gets through.
    t.a.together.room.as_mut().unwrap().give(1, 4);
    let r = t.b.together.room.as_mut().unwrap();
    r.give(2, 5);
    r.typing = "still there?".into();
    r.say();
    t.until("after", |a, b| room(b).items[1].theirs == 4 && room(a).items[2].theirs == 5 && room(a).chat == [(false, "still there?".into())]);
    t.until("quiet again", |a, b| room(a).note.is_empty() && room(b).note.is_empty() && room(a).over.is_none() && room(b).over.is_none());
}

#[test]
fn closing_the_window_asks_about_stars_and_says_goodbye() {
    let mut t = together();
    t.a.together.room.as_mut().unwrap().give(0, 5);
    let close = |t: &mut Two| {
        let mut input = egui::RawInput::default();
        input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        let ctx = t.s.ctx.clone();
        let mut out = ctx.run_ui(input, |ui| { let c = ui.ctx().clone(); t.a.mind_closing(&c) });
        out.textures_delta.clear();
        out.viewport_output.values().any(|v| v.commands.contains(&egui::ViewportCommand::CancelClose))
    };
    assert!(close(&mut t) && t.a.in_room() && t.a.forms.dialog == Dialog::LeaveRoom);
    t.a.act(Act::SaveRoomStars);
    t.a.act(Act::Ask(Dialog::None));
    assert!(!close(&mut t), "nothing would be lost");
    t.a.say_goodbye();
    t.until("the friend is told", |_, b| room(b).over.as_deref() == Some("Ann closed the room"));
}

#[test]
fn a_room_stays_when_something_is_dropped() {
    let (mut t, there) = (together(), scratch());
    let was = t.a.history.place.clone();
    assert!(!dropped::frame(&t.s, &mut t.a, &[&there], &[]).iter().any(|x| x == "Drop to open"));
    dropped::frame(&t.s, &mut t.a, &[], &[&there]);
    assert!(t.a.in_room() && t.a.history.place == was);
}
