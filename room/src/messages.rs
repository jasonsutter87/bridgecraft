//! What the two sides say to each other. There is no message to rename, move, delete or save
//! a file: the host doesn't have to refuse what can't be asked.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToHost {
    Join { name: String },
    /// This many messages with pictures have arrived.
    Got(u32),
    Stars { item: usize, stars: u8 },
    Large { item: usize },
    Chat(String),
    Leave,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToGuest {
    Welcome { host: String, items: usize },
    /// Names of files, never of folders, with the host's stars and the guest's.
    Items { from: usize, items: Vec<(String, u8, u8)> },
    /// The bytes of these follow each other after the message.
    Pictures(Vec<Part>),
    Stars { by_host: bool, item: usize, stars: u8 },
    Chat { by_host: bool, text: String },
    /// This photo has no preview.
    NoPicture { item: usize },
    /// Someone else is here already.
    Full,
    End,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part { pub item: usize, pub large: bool, pub at: usize, pub len: usize, pub total: usize }
