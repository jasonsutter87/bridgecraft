//! A small stand-in for partyparrot, for tests: it passes nudges on and says who left.
use serde_json::{json, Value};
use std::{collections::HashMap, net::{TcpListener, TcpStream}, sync::{atomic::{AtomicU32, Ordering::SeqCst}, mpsc, Arc, Mutex}, thread, time::Duration};
use tungstenite::{accept, Message};

type People = Arc<Mutex<HashMap<String, (String, mpsc::Sender<String>)>>>;

/// On this computer only.
#[derive(Clone)]
pub struct TestRelay { pub port: u16, people: People, breaks: Arc<AtomicU32> }

pub fn start() -> TestRelay {
    let l = TcpListener::bind(("127.0.0.1", 0)).expect("a free port");
    let relay = TestRelay { port: l.local_addr().expect("an address").port(), people: People::default(), breaks: Arc::default() };
    let r = relay.clone();
    thread::spawn(move || for s in l.incoming().flatten() { let r = r.clone(); thread::spawn(move || r.serve(s)); });
    relay
}

impl TestRelay {
    /// Every connection breaks at once, without a goodbye.
    pub fn break_all(&self) { self.breaks.fetch_add(1, SeqCst); }

    fn tell(&self, room: &str, me: &str, text: &str) { for (id, (r, to)) in self.people.lock().unwrap().iter() { if id != me && r == room { let _ = to.send(text.to_owned()); } } }

    fn serve(&self, s: TcpStream) -> Option<()> {
        let born = self.breaks.load(SeqCst);
        let mut ws = accept(s).ok()?;
        ws.get_ref().set_read_timeout(Some(Duration::from_millis(3))).ok()?;
        let (send, inbox) = mpsc::channel();
        let (mut me, mut room) = (String::new(), String::new());
        while self.breaks.load(SeqCst) == born {
            while let Ok(t) = inbox.try_recv() { if ws.send(Message::text(t)).is_err() { break } }
            match ws.read() {
                Ok(Message::Text(t)) => {
                    let v: Value = serde_json::from_str(t.as_str()).ok()?;
                    if v["type"] == "hello" {
                        (me, room) = (v["from"].as_str()?.into(), v["room"].as_str()?.into());
                        self.people.lock().unwrap().insert(me.clone(), (room.clone(), send.clone()));
                    } else { self.tell(&room, &me, t.as_str()) }
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        }
        self.people.lock().unwrap().remove(&me);
        self.tell(&room, &me, &json!({ "type": "presence", "room": room, "from": "0".repeat(26), "payload": { "userId": me, "joined": false } }).to_string());
        Some(())
    }
}
