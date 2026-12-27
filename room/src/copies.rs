//! Makes the small copies away from the conversation: a RAW photo can take seconds.
use crate::{MOST_PICTURE, MOST_SMALL, SIDES};
use bridgecraft_core::{files, icons::Session, pictures::{self, Ours}};
use std::{io::BufReader, path::{Path, PathBuf}, sync::mpsc, thread};

const SMALL: (u32, usize) = (SIDES[0], MOST_SMALL);
const LARGE: (u32, usize) = (SIDES[1], MOST_PICTURE);

pub struct Made { pub round: u32, pub item: usize, pub large: bool, pub bytes: Option<Vec<u8>> }
struct Job { round: u32, item: usize, large: bool, path: PathBuf }

/// The thread ends with this.
pub struct Copies { jobs: mpsc::Sender<Job>, made: mpsc::Receiver<Made>, pub waiting: usize }

impl Copies {
    pub fn new() -> Copies {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (out, made) = mpsc::channel();
        thread::spawn(move || for j in inbox {
            // One strange file must not cost the rest theirs.
            let bytes = std::panic::catch_unwind(|| copy_of(&j.path, if j.large { LARGE } else { SMALL })).unwrap_or(None);
            if out.send(Made { round: j.round, item: j.item, large: j.large, bytes }).is_err() { return }
        });
        Copies { jobs, made, waiting: 0 }
    }
    pub fn ask(&mut self, round: u32, item: usize, large: bool, path: PathBuf) { if self.jobs.send(Job { round, item, large, path }).is_ok() { self.waiting += 1 } }
    pub fn take(&mut self) -> Option<Made> { self.made.try_recv().ok().inspect(|_| self.waiting -= 1) }
}

/// Made from the pixels alone, so what the file says about the place, the camera or the person stays here.
fn copy_of(path: &Path, (side, most): (u32, usize)) -> Option<Vec<u8>> {
    // Decoding would make a smaller photo larger, which only costs time on the way.
    let side = files::open(path).ok().and_then(|f| imagesize::reader_size(BufReader::new(f)).ok()).map_or(side, |s| side.min(u32::try_from(s.width.max(s.height)).unwrap_or(side)));
    let img = match pictures::decode_ourselves(path, side) { Ours::Done(img) => img?, Ours::AskSystem => pictures::decode_by_system(&Session::start(), path, side)? };
    pictures::jpeg(img, most).ok()
}
