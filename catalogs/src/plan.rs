//! What an import would change: the catalog's stars, labels and keywords beside those the photo has already.
use crate::{Catalog, Photo};
use bridgecraft_core::meta::Edit;
use bridgecraft_core::xmp::Tags;

/// What to do with a photo that has something already. Keywords are never taken away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    /// Only what it doesn't have yet.
    #[default]
    Fill,
    /// It stays as it is, all of it.
    Leave,
    /// The catalog's stars and label take the place of its own.
    Replace,
}
pub const CHOICES: [Choice; 3] = [Choice::Fill, Choice::Leave, Choice::Replace];

/// What a photo gets. Nothing, if it has all of that: so a second import changes nothing.
pub fn edits(all: &Catalog, photo: &Photo, has: &Tags, choice: Choice) -> Vec<Edit> {
    if choice == Choice::Leave && *has != Tags::default() { return vec![] }
    let over = choice == Choice::Replace;
    let mut out = vec![];
    if photo.rating != 0 && photo.rating != has.rating && (over || has.rating == 0) { out.push(Edit::Rating(photo.rating)) }
    if let Some(l) = photo.label.filter(|l| *l != has.label && (over || has.label.is_empty())) { out.push(Edit::Label(l.into())) }
    let words = photo.keywords.iter().filter_map(|&w| all.words.get(w as usize));
    out.extend(words.filter(|w| !has.keywords.contains(w)).cloned().map(Edit::AddKeyword));
    out
}

/// Whether the photo has other stars or another label than the catalog says.
pub fn differs(photo: &Photo, has: &Tags) -> bool {
    let stars = photo.rating != 0 && has.rating != 0 && photo.rating != has.rating;
    stars || photo.label.is_some_and(|l| !has.label.is_empty() && l != has.label)
}

/// The numbers to decide by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outlook {
    /// How many photos have stars, a label or keywords in the catalog, among those with a file.
    pub stars: usize,
    pub labels: usize,
    pub keywords: usize,
    pub differ: usize,
    /// How many would change, for each of the choices.
    pub change: [usize; 3],
    /// Those whose own tags can't be read. They are left alone.
    pub unread: usize,
}
impl Outlook {
    pub fn add(&mut self, all: &Catalog, photo: &Photo, has: Option<&Tags>) {
        self.stars += (photo.rating != 0) as usize;
        self.labels += photo.label.is_some() as usize;
        self.keywords += !photo.keywords.is_empty() as usize;
        let Some(has) = has else { self.unread += 1; return };
        self.differ += differs(photo, has) as usize;
        for (n, c) in self.change.iter_mut().zip(CHOICES) { *n += !edits(all, photo, has, c).is_empty() as usize }
    }
    pub fn changes(&self, choice: Choice) -> usize { CHOICES.iter().position(|c| *c == choice).map_or(0, |i| self.change[i]) }
}
impl Photo { pub fn has_something(&self) -> bool { self.rating != 0 || self.label.is_some() || !self.keywords.is_empty() } }
