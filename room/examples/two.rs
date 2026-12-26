//! Both sides at once, through a real relay on this computer: `two <port> <folder>`.
use bridgecraft_room::{guest::Guest, host::Host, keys::{new_code, Keys}, line::Line};
use std::{path::PathBuf, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc}, thread, time::{Duration, Instant}};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let [_, port, folder] = &args[..] else { return Err("two <port> <folder>".into()) };
    let port: u16 = port.parse().map_err(|_| "not a port")?;
    let mut photos: Vec<(PathBuf, u8)> = std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|e| (e.path(), 0))
        .filter(|(p, _)| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jpg"))).collect();
    photos.sort();
    let code = new_code();
    let start = Instant::now();
    let mut host = Host::new(Keys::of(&code).ok_or("code")?, "Host", &photos);
    println!("code {code}, {} photos, keys in {:?}", photos.len(), start.elapsed());
    let hello = host.hello();
    let mut line = Line::to_this_computer(port, host.room(), hello)?;
    let done = Arc::new(AtomicBool::new(false));
    let stop = done.clone();
    let hosting = thread::spawn(move || -> Result<_, String> {
        host.give_stars(0, 5);
        while !stop.load(SeqCst) { if let Some(f) = line.turn(|| host.next_frame())? { host.take(&f) } }
        Ok((host.both(4), line.sent, host.chat))
    });
    let mut guest = Guest::new(Keys::of(&code).ok_or("code")?, "Guest");
    let hello = guest.hello();
    let mut line = Line::to_this_computer(port, guest.room(), hello)?;
    let start = Instant::now();
    guest.join();
    let (mut first, mut all, mut asked) = (None, None, None);
    loop {
        if start.elapsed() > Duration::from_secs(120) { return Err("took too long".into()) }
        if let Some(f) = line.turn(|| guest.next_frame())? { guest.take(&f) }
        if !guest.joined() { continue }
        let n = guest.items.iter().filter(|i| i.small.whole().is_some()).count();
        if n > 0 { first.get_or_insert(start.elapsed()); }
        if n < guest.items.len() { continue }
        all.get_or_insert(start.elapsed());
        if asked.is_none() { asked = Some(Instant::now()); guest.look_closer(0); guest.give_stars(0, 4); guest.write("this one"); }
        if let Some(l) = guest.items[0].large.whole() {
            println!("first preview {first:?}, all {all:?}, one large ({} KB) {:?}", l.len() / 1024, asked.map(|a| a.elapsed()));
            break;
        }
    }
    for _ in 0..40 { line.turn(|| guest.next_frame())?; }
    done.store(true, SeqCst);
    let (both, sent, chat) = hosting.join().map_err(|_| "the host stopped")??;
    println!("both picked {both:?}, chat {chat:?}\nhost sent {} messages, {} KB; guest sent {} messages", sent.0, sent.1 / 1024, line.sent.0);
    Ok(())
}
