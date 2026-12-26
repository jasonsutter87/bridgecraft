//! A small stand-in for partyparrot, for tests: it passes nudges on and says who left.
use serde_json::{json, Value};
use std::{collections::HashMap, net::{TcpListener, TcpStream}, sync::{mpsc, Arc, Mutex}, thread, time::Duration};
use tungstenite::{accept, Message};

type People = Arc<Mutex<HashMap<String, (String, mpsc::Sender<String>)>>>;

/// Its port, on this computer only.
pub fn start() -> u16 {
    let l = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
    let port = l.local_addr().expect("an address").port();
    let people = People::default();
    thread::spawn(move || for s in l.incoming().flatten() { let p = people.clone(); thread::spawn(move || serve(s, &p)); });
    port
}

fn serve(s: TcpStream, people: &People) -> Option<()> {
    let mut ws = accept(s).ok()?;
    ws.get_ref().set_read_timeout(Some(Duration::from_millis(3))).ok()?;
    let (send, inbox) = mpsc::channel();
    let (mut me, mut room) = (String::new(), String::new());
    let tell = |room: &str, me: &str, text: &str| for (id, (r, to)) in people.lock().unwrap().iter() { if id != me && r == room { let _ = to.send(text.to_owned()); } };
    loop {
        while let Ok(t) = inbox.try_recv() { if ws.send(Message::text(t)).is_err() { break } }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let v: Value = serde_json::from_str(t.as_str()).ok()?;
                if v["type"] == "hello" {
                    (me, room) = (v["from"].as_str()?.into(), v["room"].as_str()?.into());
                    people.lock().unwrap().insert(me.clone(), (room.clone(), send.clone()));
                } else { tell(&room, &me, t.as_str()) }
            }
            Ok(Message::Close(_)) => {}
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    people.lock().unwrap().remove(&me);
    tell(&room, &me, &json!({ "type": "presence", "room": room, "from": "0".repeat(26), "payload": { "userId": me, "joined": false } }).to_string());
    Some(())
}
