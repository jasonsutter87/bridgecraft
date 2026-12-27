//! The conversation with the friend, on its own thread. The window sends orders and gets news.
use crate::lang::t;
use crate::tr;
use bridgecraft_room::{guest::Guest, host::Host, keys::Keys, line::{Line, Lost, Relay}, wire};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

pub enum Order { Stars(usize, u8), Closer(usize), Say(String) }

pub enum News {
    /// Who is here now, if anyone.
    Friend(Option<String>),
    /// What the host shares, with the host's stars and the guest's own.
    Items(Vec<(String, u8, u8)>),
    Theirs(usize, u8),
    Small(usize, Vec<u8>),
    Large(usize, Option<egui::ColorImage>),
    NoPicture(usize),
    Said(String),
    /// What to know about the connection now, or nothing.
    Note(String),
    Over(String),
}

pub enum Role { Host(Vec<(PathBuf, u8)>), Guest }
pub struct Plan { pub role: Role, pub code: String, pub name: String, pub relay: Relay }

enum Side { Host(Host), Guest(Guest) }

impl Side {
    fn next_frame(&mut self) -> Option<String> { match self { Side::Host(h) => h.next_frame(), Side::Guest(g) => g.next_frame() } }
    fn take(&mut self, frame: &str) { match self { Side::Host(h) => h.take(frame), Side::Guest(g) => g.take(frame) } }
    fn obey(&mut self, o: Order) {
        match (self, o) {
            (Side::Host(h), Order::Stars(i, n)) => h.give_stars(i, n),
            (Side::Guest(g), Order::Stars(i, n)) => g.give_stars(i, n),
            (Side::Guest(g), Order::Closer(i)) => g.look_closer(i),
            (Side::Host(_), Order::Closer(_)) => {}
            (Side::Host(h), Order::Say(t)) => h.write(&t),
            (Side::Guest(g), Order::Say(t)) => g.write(&t),
        }
    }
    fn hello(&mut self) -> String { match self { Side::Host(h) => h.hello(), Side::Guest(g) => g.hello() } }
    fn ask(&mut self) { match self { Side::Host(h) => h.ask(), Side::Guest(g) => g.ask() } }
    /// Something is wrong at the friend's side, or nobody is there.
    fn trouble(&self, waited: Duration) -> String {
        const LONG: Duration = Duration::from_secs(8);
        let gone = |name: &str| if name.is_empty() { t("Your friend's connection broke. Waiting for them to come back…").into() } else { tr!("{name}'s connection broke. Waiting for them to come back…", name) };
        match self {
            Side::Host(h) if h.is_away() => gone(&h.guest_name),
            Side::Guest(g) if g.is_away() => gone(&g.host_name),
            Side::Guest(g) if g.full => t("Someone else is in this room. If that was you a moment ago, this can take a minute or two…").into(),
            Side::Guest(g) if !g.joined() && waited > LONG => t("Nobody has answered yet. Is the code right, and is the room still open?").into(),
            _ => String::new(),
        }
    }
    fn leave(&mut self) { match self { Side::Host(h) => h.end(), Side::Guest(g) => g.leave() } }
}

/// A picture from the friend, if it is one of a size we would send. A plain one of many megapixels
/// is a small file as well, and hundreds of them would fill the memory.
pub fn decode(jpeg: &[u8], large: bool) -> Option<egui::ColorImage> {
    let longest = bridgecraft_room::SIDES[large as usize];
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(longest), Some(longest), Some(64 << 20));
    r.limits(limits);
    let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.decode().ok())).ok()??.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

pub fn start(ctx: egui::Context, plan: Plan, orders: Receiver<Order>, news: Sender<News>) {
    std::thread::spawn(move || {
        let end = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| talk(&ctx, plan, &orders, &news)));
        // The window must not wait for someone who isn't there any more.
        if let Err(why) = end.unwrap_or_else(|_| Err(t("Something went wrong in this room. Please start a new one").into())) { let _ = news.send(News::Over(why)); }
        ctx.request_repaint();
    });
}

/// What the window was told so far.
#[derive(Default)]
struct Told { /** Since when someone else is in the room. */ full: Option<Instant>, friend: Option<String>, items: bool, theirs: Vec<u8>, missing: Vec<bool>, note: String }

const ASK_AGAIN: Duration = Duration::from_secs(2);
const LONGEST_REST: Duration = Duration::from_secs(10);
const GIVE_UP: Duration = Duration::from_secs(10 * 60);
const NAP: Duration = Duration::from_millis(30);

/// The line to the relay, and what it takes to get it back when it breaks.
struct Link {
    relay: Relay,
    room: String,
    line: Option<Line>,
    /// When the friend was asked for last, on this line.
    asked: Option<Instant>,
    /// Since when there is no connection, when to try again, and how long to rest after that.
    since: Instant,
    next: Instant,
    rest: Duration,
}

impl Link {
    fn new(relay: Relay, room: String, line: Option<Line>) -> Link {
        Link { relay, room, line, asked: None, since: Instant::now(), next: Instant::now(), rest: Duration::from_secs(1) }
    }

    /// Tries to get the line back, if it is time to. An error if that is over.
    fn again(&mut self, side: &mut Side) -> Result<(), String> {
        if self.since.elapsed() > GIVE_UP { return Err(t("The connection broke and didn't come back").into()) }
        if Instant::now() < self.next { std::thread::sleep(NAP); return Ok(()) }
        let hello = side.hello();
        match Line::open(self.relay, &self.room, hello) {
            Ok(l) => { self.line = Some(l); self.asked = None }
            Err(Lost::Refused(why)) => return Err(why),
            Err(Lost::Broken(_)) => { self.rest = (self.rest * 2).min(LONGEST_REST); self.next = Instant::now() + self.rest }
        }
        Ok(())
    }

    /// Sends what there is to say, and gives what came from the friend or about them.
    fn turn(&mut self, side: &mut Side) -> Result<Option<String>, String> {
        let Some(l) = &mut self.line else { self.again(side)?; return Ok(None) };
        if self.asked.is_none_or(|a| a.elapsed() > ASK_AGAIN) { side.ask(); self.asked = Some(Instant::now()) }
        match l.turn(|| side.next_frame()) {
            Ok(Some(frame)) if wire::is_ours(&frame) || frame.contains("presence") => {
                self.rest = Duration::from_secs(1);
                return Ok(Some(frame));
            }
            Ok(_) => {}
            Err(Lost::Refused(why)) => return Err(why),
            Err(Lost::Broken(_)) => { self.line = None; self.since = Instant::now(); self.next = self.since + self.rest / 4 }
        }
        Ok(None)
    }
}

/// Does what the window ordered. False if the window left.
fn obey_all(side: &mut Side, orders: &Receiver<Order>) -> bool {
    loop {
        match orders.try_recv() {
            Ok(o) => side.obey(o),
            Err(TryRecvError::Empty) => return true,
            Err(TryRecvError::Disconnected) => return false,
        }
    }
}

fn talk(ctx: &egui::Context, plan: Plan, orders: &Receiver<Order>, news: &Sender<News>) -> Result<(), String> {
    let keys = Keys::of(&plan.code).ok_or_else(|| t("That isn't a room code"))?;
    let room = keys.room.clone();
    let mut side = match plan.role {
        Role::Host(photos) => Side::Host(Host::new(keys, &plan.name, &photos)),
        Role::Guest => Side::Guest(Guest::new(keys, &plan.name)),
    };
    let hello = side.hello();
    // If the first try fails, the person is right there to try again.
    let line = Line::open(plan.relay, &room, hello).map_err(Lost::why)?;
    let mut link = Link::new(plan.relay, room, Some(line));
    let (start, mut told) = (Instant::now(), Told::default());
    loop {
        if !obey_all(&mut side, orders) {
            // The window left. Say so, if that can still be done.
            side.leave();
            if let Some(l) = link.line { l.finish(|| side.next_frame()) }
            return Ok(());
        }
        let note = if link.line.is_none() { t("The connection broke. Trying again…").into() } else { side.trouble(start.elapsed()) };
        if note != told.note { told.note = note.clone(); let _ = news.send(News::Note(note)); ctx.request_repaint() }
        if let Some(frame) = link.turn(&mut side)? {
            side.take(&frame);
            for n in what_is_new(&mut side, &mut told)? { let _ = news.send(n); }
            ctx.request_repaint();
        }
    }
}

fn what_is_new(side: &mut Side, told: &mut Told) -> Result<Vec<News>, String> {
    let mut out = vec![];
    match side {
        Side::Host(h) => {
            let friend = h.has_guest().then(|| h.guest_name.clone());
            if friend != told.friend { told.friend = friend.clone(); out.push(News::Friend(friend)) }
            told.theirs.resize(h.items().len(), 0);
            for (n, (i, was)) in h.items().iter().zip(&mut told.theirs).enumerate() { if i.theirs != *was { *was = i.theirs; out.push(News::Theirs(n, i.theirs)) } }
            out.extend(std::mem::take(&mut h.chat).into_iter().filter(|c| !c.0).map(|c| News::Said(c.1)));
        }
        Side::Guest(g) => {
            // It can be this same person, whose connection broke or who opened BridgeCraft again.
            const GHOST: Duration = Duration::from_secs(120);
            told.full = g.full.then(|| told.full.unwrap_or_else(Instant::now));
            if told.full.is_some_and(|t| t.elapsed() > GHOST) { return Err(t("Someone else is in this room already").into()) }
            if g.over { return Err(if g.host_name.is_empty() { t("Your friend closed the room").into() } else { tr!("{name} closed the room", name = g.host_name) }) }
            if !g.joined() { return Ok(out) }
            if told.friend.is_none() { told.friend = Some(g.host_name.clone()); out.push(News::Friend(told.friend.clone())) }
            // The names come in a few messages, one right after the other.
            if !told.items && g.items.iter().all(|i| !i.name.is_empty()) {
                told.items = true;
                told.theirs = g.items.iter().map(|i| i.theirs).collect();
                told.missing = vec![false; g.items.len()];
                out.push(News::Items(g.items.iter().map(|i| (i.name.clone(), i.theirs, i.mine)).collect()));
            }
            if !told.items { return Ok(out) }
            for (n, i) in g.items.iter_mut().enumerate() {
                if i.theirs != told.theirs[n] { told.theirs[n] = i.theirs; out.push(News::Theirs(n, i.theirs)) }
                if i.no_picture && !told.missing[n] { told.missing[n] = true; out.push(News::NoPicture(n)) }
                if let Some(b) = i.small.collect() { out.push(News::Small(n, b)) }
                if let Some(b) = i.large.collect() { out.push(News::Large(n, decode(&b, true))) }
            }
            out.extend(std::mem::take(&mut g.chat).into_iter().filter(|c| c.0).map(|c| News::Said(c.1)));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_friends_picture_is_no_larger_than_ours() {
        let jpeg = |side: u32| { let mut out = std::io::Cursor::new(vec![]); image::GrayImage::from_pixel(side, side / 2, image::Luma([255])).write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 20)).unwrap(); out.into_inner() };
        let [small, large] = bridgecraft_room::SIDES;
        assert!(decode(&jpeg(small), false).is_some() && decode(&jpeg(large), true).is_some());
        // All white, it is a small file, but it takes 8 MB on screen.
        let plain = jpeg(2000);
        assert!(plain.len() < bridgecraft_room::MOST_SMALL);
        assert!(decode(&plain, false).is_none() && decode(&plain, true).is_none() && decode(&jpeg(small + 1), false).is_none());
    }

    #[test]
    fn a_broken_line_is_tried_again_after_a_rest_that_grows() {
        let mut side = Side::Guest(Guest::new(Keys::of(&bridgecraft_room::keys::new_code()).unwrap(), "Ben"));
        // Nothing listens there.
        let mut link = Link::new(Relay::Here(1), "room".into(), None);
        link.again(&mut side).unwrap();
        assert_eq!(link.rest, Duration::from_secs(2));
        // Not before it is time.
        link.again(&mut side).unwrap();
        assert_eq!(link.rest, Duration::from_secs(2));
        for _ in 0..4 { link.next = Instant::now(); link.again(&mut side).unwrap() }
        assert!(link.rest == LONGEST_REST && link.line.is_none() && link.next > Instant::now());
    }
}
