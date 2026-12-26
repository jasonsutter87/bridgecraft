//! partyparrot's envelopes, with our own messages sealed inside its nudges.
use crate::keys::random;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, NONCE_LEN};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

/// The relay hangs up on anything longer.
pub const MOST_FRAME: usize = 64 * 1024;
/// Before sealing. With base64 and the envelope this stays below `MOST_FRAME`.
pub const MOST_PLAIN: usize = 45_000;
const PROP: &str = "bridgecraft-1";

/// 16 bytes the way partyparrot writes them.
pub fn ulid(bytes: [u8; 16]) -> String {
    const LETTERS: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let n = u128::from_be_bytes(bytes);
    (0..26).rev().map(|i| char::from(LETTERS[(n >> (5 * i)) as usize & 31])).collect()
}

/// One side's way of writing. `count` only goes up, so an old message can't be sent again.
/// The relay knows us by `me`, which is new for each connection. The friend knows us by `who`,
/// which the relay can't read.
pub struct Pen { me: String, who: [u8; 16], room: String, clock: u64, count: u64 }

impl Pen {
    pub fn new(room: &str) -> Pen {
        // From the time, so it is also higher than in an earlier session with the same code.
        let count = u64::try_from(jiff::Timestamp::now().as_microsecond()).unwrap_or(0);
        Pen { me: ulid(random()), who: random(), room: room.into(), clock: 0, count }
    }

    fn envelope(&mut self, kind: &str, payload: Value) -> String {
        let clock = self.clock;
        self.clock += 1;
        json!({ "proto": "partyparrot", "v": 1, "type": kind, "id": ulid(random()), "room": self.room, "from": self.me,
            "t": [clock, jiff::Timestamp::now().to_string()], "payload": payload }).to_string()
    }

    /// For a new connection. The relay can read this one, so it says nothing about the person.
    pub fn hello(&mut self) -> String {
        (self.me, self.clock) = (ulid(random()), 0);
        let me = self.me.clone();
        self.envelope("hello", json!({ "userId": me, "displayName": "Reviewer", "color": "#3D8AFF", "clientVersion": "bridgecraft-room/1" }))
    }

    pub fn seal(&mut self, key: &LessSafeKey, message: &impl Serialize, blob: &[u8]) -> String {
        self.count += 1;
        let head = serde_json::to_vec(message).expect("plain data");
        let mut body = self.who.to_vec();
        body.extend(self.count.to_be_bytes());
        body.extend((head.len() as u32).to_be_bytes());
        body.extend(head);
        body.extend(blob);
        debug_assert!(body.len() <= MOST_PLAIN, "{}", body.len());
        let nonce: [u8; NONCE_LEN] = random();
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad(&self.room, &self.me)), &mut body).expect("short enough");
        let sealed = STANDARD.encode([&nonce[..], &body].concat());
        self.envelope("nudge", json!({ "object": ulid(random()), "prop": PROP, "value": sealed }))
    }
}

/// Whether it is worth opening.
pub fn is_ours(frame: &str) -> bool { frame.contains(PROP) }

/// Who the relay says has left this room. That is the only thing it is believed about.
pub fn gone(room: &str, frame: &str) -> Option<String> {
    if frame.len() > MOST_FRAME || !frame.contains("presence") { return None }
    let v: Value = serde_json::from_str(frame).ok()?;
    let left = v["type"] == "presence" && v["room"] == room && v["from"] == "0".repeat(26) && v["payload"]["joined"] == false;
    left.then(|| v["payload"]["userId"].as_str().map(str::to_owned)).flatten()
}

fn aad(room: &str, from: &str) -> Vec<u8> { format!("{room}/{from}").into_bytes() }

pub struct Opened<M> { pub from: String, pub who: String, pub count: u64, pub message: M, pub blob: Vec<u8> }

/// None for all that isn't a message of ours, whole and written with this key.
pub fn open<M: DeserializeOwned>(room: &str, key: &LessSafeKey, frame: &str) -> Option<Opened<M>> {
    if frame.len() > MOST_FRAME { return None }
    let v: Value = serde_json::from_str(frame).ok()?;
    if v["type"] != "nudge" || v["room"] != room || v["payload"]["prop"] != PROP { return None }
    let from = v["from"].as_str()?.to_owned();
    let mut bytes = STANDARD.decode(v["payload"]["value"].as_str()?).ok()?;
    if bytes.len() < NONCE_LEN { return None }
    let mut body = bytes.split_off(NONCE_LEN);
    let nonce = Nonce::try_assume_unique_for_key(&bytes).ok()?;
    let plain = key.open_in_place(nonce, Aad::from(aad(room, &from)), &mut body).ok()?;
    let (who, plain) = plain.split_first_chunk::<16>()?;
    let (count, rest) = plain.split_first_chunk::<8>()?;
    let (len, rest) = rest.split_first_chunk::<4>()?;
    let (head, blob) = rest.split_at_checked(u32::from_be_bytes(*len) as usize)?;
    Some(Opened { from, who: ulid(*who), count: u64::from_be_bytes(*count), message: serde_json::from_slice(head).ok()?, blob: blob.to_vec() })
}
