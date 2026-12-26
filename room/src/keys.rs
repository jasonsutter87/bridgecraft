//! From the room's code to its address and its keys.
use ring::{aead, hkdf, pbkdf2, rand::{SecureRandom, SystemRandom}};
use std::num::NonZeroU32;

/// Nothing that reads as another: no 0, O, 1, I or L.
const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// About 59 bits. The relay knows the room's address and could try codes against it for as
/// long as it likes, so the code is longer than SketchCraft's, and each try is made slow.
const LENGTH: usize = 12;
const ROUNDS: NonZeroU32 = NonZeroU32::new(600_000).unwrap();
const SALT: &[u8] = b"bridgecraft/review-with-friends/v1";

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    SystemRandom::new().fill(&mut b).expect("this computer gives random numbers");
    b
}

pub fn new_code() -> String {
    // Bytes that would favour some letters are thrown away.
    let fair = 256 - 256 % LETTERS.len();
    let mut code = String::new();
    while code.len() < LENGTH {
        let [b] = random::<1>();
        if usize::from(b) < fair { code.push(LETTERS[usize::from(b) % LETTERS.len()].into()) }
    }
    code
}

/// What was typed, without spaces and dashes. None if it can't be a code.
pub fn tidy(typed: &str) -> Option<String> {
    let code: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (code.len() == LENGTH && code.bytes().all(|b| LETTERS.contains(&b))).then_some(code)
}

/// Each side writes with a key of its own, so nothing can be sent back to who wrote it.
pub struct Keys { pub room: String, pub host: aead::LessSafeKey, pub guest: aead::LessSafeKey }

struct Bytes(usize);
impl hkdf::KeyType for Bytes { fn len(&self) -> usize { self.0 } }

impl Keys {
    /// Slow on purpose: a fraction of a second.
    pub fn of(code: &str) -> Option<Keys> {
        let code = tidy(code)?;
        let mut slow = [0; 32];
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, SALT, code.as_bytes(), &mut slow);
        let root = hkdf::Salt::new(hkdf::HKDF_SHA256, SALT).extract(&slow);
        let fill = |what: &[u8], out: &mut [u8]| root.expand(&[what], Bytes(out.len())).and_then(|k| k.fill(out)).expect("a short key");
        let key = |what: &[u8]| {
            let mut k = [0; 32];
            fill(what, &mut k);
            aead::LessSafeKey::new(aead::UnboundKey::new(&aead::CHACHA20_POLY1305, &k).expect("32 bytes"))
        };
        let mut room = [0; 16];
        fill(b"room", &mut room);
        Some(Keys { room: crate::wire::ulid(room), host: key(b"host"), guest: key(b"guest") })
    }
}
