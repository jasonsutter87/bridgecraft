//! What the two sides say to each other. There is no message to rename, move, delete or save
//! a file: the host doesn't have to refuse what can't be asked.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToHost {
    /// For the first time, or after a connection broke. `have` has a bit for each photo whose
    /// small picture arrived, and `chat` counts the lines that did.
    Join { name: String, tries: u64, have: Vec<u8>, chat: usize },
    /// This many messages with pictures have arrived.
    Got(u32),
    Stars { item: usize, stars: u8 },
    Large { item: usize },
    Chat { n: usize, text: String },
    Leave,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToGuest {
    /// The answer to the `Join` with this `tries`.
    Welcome { host: String, items: usize, tries: u64, chat: usize },
    /// Names of files, never of folders, with the host's stars and the guest's.
    Items { from: usize, items: Vec<(String, u8, u8)> },
    /// The bytes of these follow each other after the message.
    Pictures(Vec<Part>),
    /// The host's.
    Stars { item: usize, stars: u8 },
    Chat { n: usize, text: String },
    /// This photo has no preview.
    NoPicture { item: usize, large: bool },
    /// The host's connection broke, so the guest should join again.
    Back,
    /// Someone else is here already. The answer to the `Join` with this `tries`.
    Full { tries: u64 },
    End,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part { pub item: usize, pub large: bool, pub at: usize, pub len: usize, pub total: usize }
