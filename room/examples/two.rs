//! Both sides at once, through a real relay: `two <port|ours> <folder> [seconds to sit still]`.
//! `ours` is the one on the internet. The host's connection is also broken once, on purpose.
use bridgecraft_room::{guest::Guest, host::Host, keys::{new_code, Keys}, line::{Line, Lost, Relay}};
use std::{path::PathBuf, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc}, thread, time::{Duration, Instant}};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [relay, folder, rest @ ..] = &args[..] else { return Err("two <port|ours> <folder> [seconds]".into()) };
    let relay = if relay == "ours" { Relay::Ours } else { Relay::Here(relay.parse().map_err(|_| "not a port")?) };
    let still = Duration::from_secs(rest.first().and_then(|s| s.parse().ok()).unwrap_or(0));
    let mut photos: Vec<(PathBuf, u8)> = std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|e| (e.path(), 0))
        .filter(|(p, _)| p.extension().is_some_and(|x| ["jpg", "webp", "heic", "psd", "dng", "cr2", "cr3", "nef", "arw", "raf"].iter().any(|e| x.eq_ignore_ascii_case(e)))).collect();
    photos.sort();
    let code = new_code();
    let mut host = Host::new(Keys::of(&code).ok_or("code")?, "Host", &photos);
    let start = Instant::now();
    let hello = host.hello();
    let mut line = Line::open(relay, host.room(), hello).map_err(Lost::why)?;
    println!("{} photos, connected in {:?}", photos.len(), start.elapsed());
    let (done, cut) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (stop, broken) = (done.clone(), cut.clone());
    let hosting = thread::spawn(move || -> Result<_, String> {
        host.give_stars(0, 5);
        let (mut asked, mut sent) = (Instant::now(), 0);
        while !stop.load(SeqCst) {
            if broken.swap(false, SeqCst) {
                sent += line.sent.0;
                drop(line);
                // Longer than the relay waits before it says that someone left.
                thread::sleep(Duration::from_secs(6));
                let hello = host.hello();
                line = Line::open(relay, host.room(), hello).map_err(Lost::why)?;
            }
            if asked.elapsed() > Duration::from_secs(2) { host.ask(); asked = Instant::now() }
            if let Some(f) = line.turn(|| host.next_frame()).map_err(Lost::why)? { host.take(&f) }
        }
        Ok((host.both(4), sent + line.sent.0, host.chat))
    });
    let mut guest = Guest::new(Keys::of(&code).ok_or("code")?, "Guest");
    let hello = guest.hello();
    let mut line = Line::open(relay, guest.room(), hello).map_err(Lost::why)?;
    let start = Instant::now();
    guest.ask();
    let mut asked = Instant::now();
    let mut until = |what: &str, guest: &mut Guest, ok: &dyn Fn(&Guest) -> bool| -> Result<(), String> {
        let from = Instant::now();
        while !ok(guest) {
            if from.elapsed() > Duration::from_secs(40) + still { return Err(format!("never: {what}")) }
            if asked.elapsed() > Duration::from_secs(2) { guest.ask(); asked = Instant::now() }
            if let Some(f) = line.turn(|| guest.next_frame()).map_err(Lost::why)? { guest.take(&f) }
        }
        println!("{what}: {:?}", from.elapsed());
        Ok(())
    };
    until("joined", &mut guest, &|g| g.joined())?;
    until("first preview", &mut guest, &|g| g.items.iter().any(|i| i.small.whole().is_some()))?;
    until("all previews", &mut guest, &|g| g.items.iter().all(|i| i.small.whole().is_some()))?;
    guest.look_closer(0);
    until("one large", &mut guest, &|g| g.items[0].large.whole().is_some())?;
    println!("large: {} KB", guest.items[0].large.whole().map_or(0, <[u8]>::len) / 1024);
    if !still.is_zero() { let from = Instant::now(); until("sat still", &mut guest, &move |_| from.elapsed() > still)?; }
    cut.store(true, SeqCst);
    until("the host's connection broke", &mut guest, &|g| g.is_away())?;
    guest.give_stars(0, 4);
    guest.write("this one");
    until("the host is back", &mut guest, &|g| !g.is_away())?;
    let from = Instant::now();
    until("last words", &mut guest, &move |_| from.elapsed() > Duration::from_secs(2))?;
    done.store(true, SeqCst);
    let (both, sent, chat) = hosting.join().map_err(|_| "the host stopped")??;
    println!("both picked {both:?}, chat {chat:?}\n{:?} in all, {sent} messages from the host", start.elapsed());
    Ok(())
}
