//! The conversation with the friend, on its own thread. The window sends orders and gets news.
use bridgecraft_room::{guest::Guest, host::Host, keys::Keys, line::Line, wire};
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
    /// Not a problem yet.
    Note(&'static str),
    Over(String),
}

pub enum Role { Host(Vec<(PathBuf, u8)>), Guest }
pub struct Plan { pub role: Role, pub code: String, pub name: String, pub port: u16 }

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
    fn leave(&mut self) { match self { Side::Host(h) => h.end(), Side::Guest(g) => g.leave() } }
}

/// A picture from the friend, if it is one of a size we would send.
pub fn decode(jpeg: &[u8]) -> Option<egui::ColorImage> {
    const LONGEST: u32 = 2000;
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(jpeg), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(LONGEST), Some(LONGEST), Some(64 << 20));
    r.limits(limits);
    let img = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.decode().ok())).ok()??.into_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

pub fn start(ctx: egui::Context, plan: Plan, orders: Receiver<Order>, news: Sender<News>) {
    std::thread::spawn(move || {
        if let Err(why) = talk(&ctx, plan, &orders, &news) { let _ = news.send(News::Over(why)); }
        ctx.request_repaint();
    });
}

/// What the window was told so far.
#[derive(Default)]
struct Told { friend: Option<String>, items: bool, theirs: Vec<u8>, missing: Vec<bool> }

fn talk(ctx: &egui::Context, plan: Plan, orders: &Receiver<Order>, news: &Sender<News>) -> Result<(), String> {
    const ASK_AGAIN: Duration = Duration::from_secs(2);
    const LONG: Duration = Duration::from_secs(8);
    const GOODBYE: Duration = Duration::from_millis(600);
    let keys = Keys::of(&plan.code).ok_or("That isn't a room code")?;
    let room = keys.room.clone();
    let hello;
    let mut side = match plan.role {
        Role::Host(photos) => { let mut h = Host::new(keys, &plan.name, &photos); hello = h.hello(); Side::Host(h) }
        Role::Guest => { let mut g = Guest::new(keys, &plan.name); hello = g.hello(); Side::Guest(g) }
    };
    let mut line = Line::to_this_computer(plan.port, &room, hello)?;
    let (start, mut asked, mut noted, mut told) = (Instant::now(), None::<Instant>, false, Told::default());
    loop {
        loop {
            match orders.try_recv() {
                Ok(o) => side.obey(o),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    // The window left. Say so, if that can still be done.
                    side.leave();
                    let until = Instant::now() + GOODBYE;
                    while Instant::now() < until { line.turn(|| side.next_frame())?; }
                    return Ok(());
                }
            }
        }
        if let Side::Guest(g) = &mut side { if !g.joined() {
            if asked.is_none_or(|a| a.elapsed() > ASK_AGAIN) { g.join(); asked = Some(Instant::now()) }
            if !noted && start.elapsed() > LONG { noted = true; let _ = news.send(News::Note("Nobody has answered yet. Is the code right, and is the room still open?")); ctx.request_repaint() }
        } }
        let Some(frame) = line.turn(|| side.next_frame())? else { continue };
        if wire::is_ours(&frame) || frame.contains("presence") {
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
            if g.full { return Err("Someone else is in this room already".into()) }
            if g.over { return Err(format!("{} closed the room", if g.host_name.is_empty() { "Your friend" } else { &g.host_name })) }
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
                if let Some(b) = i.large.collect() { out.push(News::Large(n, decode(&b))) }
            }
            out.extend(std::mem::take(&mut g.chat).into_iter().filter(|c| c.0).map(|c| News::Said(c.1)));
        }
    }
    Ok(out)
}
