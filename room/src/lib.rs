//! Review with friends, a prototype: two people go through one folder together.
//! The host's computer keeps the photos and has the last word. The guest gets small copies,
//! without names of folders or places. A partyparrot relay passes the messages on and can't read them.
mod copies;
pub mod guest;
pub mod host;
pub mod keys;
pub mod line;
pub mod messages;
#[cfg(feature = "test-relay")]
pub mod relay;
pub mod wire;

/// Most photos in a room.
pub const MOST_ITEMS: usize = 2000;
/// Most bytes of one picture, on either side.
pub const MOST_PICTURE: usize = 700_000;
/// The same for the small ones, which a guest keeps for all photos at once.
pub const MOST_SMALL: usize = 40_000;
/// The longest side of a small copy and of a large one.
pub const SIDES: [u32; 2] = [320, 1600];
pub const MOST_STARS: u8 = 5;
pub const MOST_PERSON: usize = 24;
const MOST_NAME: usize = 120;
const MOST_CHAT: usize = 300;

/// Words from the other side as they may be shown: one line, nothing hidden, not too long.
pub(crate) fn clean(s: &str, most: usize) -> String {
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    s.chars().filter(|c| !hidden(*c)).take(most).collect::<String>().trim().to_owned()
}
