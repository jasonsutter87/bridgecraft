//! The open place, and the way back and forward.
use bridgecraft_core::library::Place;

pub struct History { pub place: Place, past: Vec<Place>, future: Vec<Place> }

/// Each move says whether it went anywhere.
impl History {
    pub fn new(place: Place) -> History { History { place, past: vec![], future: vec![] } }
    pub fn go(&mut self, to: Place) -> bool {
        if to == self.place { return false }
        self.past.push(std::mem::replace(&mut self.place, to));
        self.future.clear();
        true
    }
    pub fn back(&mut self) -> bool {
        let Some(p) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.place, p));
        true
    }
    pub fn forward(&mut self) -> bool {
        let Some(p) = self.future.pop() else { return false };
        self.past.push(std::mem::replace(&mut self.place, p));
        true
    }
    pub fn can_go(&self, forward: bool) -> bool { !if forward { &self.future } else { &self.past }.is_empty() }
    /// For places that no longer exist.
    pub fn forget(&mut self, gone: impl Fn(&Place) -> bool) { for list in [&mut self.past, &mut self.future] { list.retain(|p| !gone(p)) } }
}
