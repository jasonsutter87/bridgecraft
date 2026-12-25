//! The way an assistant's server reaches an open window, on this computer and
//! for this user only. It carries what the window shows and nothing that changes
//! a file. The window listens; the server asks once per connection.
//!
//! Each window leaves a file in a private folder beside the library. On Mac and
//! Linux that is the socket itself. On Windows it holds the name of a pipe that
//! can't be guessed, so no other program can wait there in the window's place.
use crate::entry::SortBy;
use crate::filter::Filter;
use crate::library::Place;
use interprocess::local_socket::{prelude::*, Listener, ListenerOptions, Stream};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, thread};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View { Thumbnails, Details, List, Map }

#[derive(Debug, Serialize, Deserialize)]
pub enum Request { State, Show(Box<Show>), Picture }

/// What the window should show. Anything left out stays as it is.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Show {
    pub place: Option<Place>,
    pub select: Option<Vec<PathBuf>>,
    pub filter: Option<Filter>,
    pub sort: Option<(SortBy, bool)>,
    pub view: Option<View>,
    pub review: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub place: Place,
    /// Everything in the place, so that the server can tell whether all of it is allowed.
    pub files: Vec<PathBuf>,
    /// How many of them pass the filter.
    pub shown: usize,
    pub selected: Vec<PathBuf>,
    pub current: Option<PathBuf>,
    pub filter: Filter,
    pub sort: (SortBy, bool),
    pub view: View,
    /// The window shows the map, or files that were picked on it. Those were taken
    /// close together, which is private like the places themselves.
    pub on_map: bool,
    pub review: bool,
    /// Tags are still being read, so a filter may not show everything yet.
    pub reading: bool,
    /// When the person last used this window, in seconds since 1970.
    pub used: u64,
}

/// The state, and a JPEG if a picture was asked for.
pub type Reply = Result<(State, Vec<u8>), String>;

const MOST_REQUEST: u32 = 4 << 20;
const MOST_REPLY: u32 = 64 << 20;
const MOST_AT_ONCE: usize = 4;
const PATIENCE: Duration = Duration::from_secs(10);
/// A window that has just made its socket may not listen yet. Older ones that
/// don't answer were left by a program that ended.
const NEWBORN: Duration = Duration::from_secs(10);

fn folder(config: &Path) -> PathBuf { config.join("windows") }

/// Listens until it is dropped.
pub struct Host { at: PathBuf, stop: Arc<AtomicBool> }

impl Host {
    /// `answer` runs on a thread of its own.
    pub fn open(config: &Path, answer: impl Fn(Request) -> Reply + Send + Sync + 'static) -> io::Result<Host> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = folder(config);
        fs::create_dir_all(config)?;
        system::make_private(&dir)?;
        remove_stale(&dir);
        let at = dir.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let listener = system::listen(&at)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || serve(listener, Arc::new(answer), stopped));
        Ok(Host { at, stop })
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = system::connect(&self.at); // wakes the listener, so it sees that it should stop
        let _ = fs::remove_file(&self.at);
    }
}

fn serve(listener: Listener, answer: Arc<impl Fn(Request) -> Reply + Send + Sync + 'static>, stop: Arc<AtomicBool>) {
    let busy = Arc::new(AtomicUsize::new(0));
    loop {
        let stream = listener.accept();
        if stop.load(Ordering::SeqCst) { return }
        let Ok(stream) = stream else { thread::sleep(Duration::from_millis(50)); continue };
        if !system::same_user(&stream) || busy.load(Ordering::SeqCst) >= MOST_AT_ONCE { continue }
        busy.fetch_add(1, Ordering::SeqCst);
        let (answer, busy, stop) = (answer.clone(), Free(busy.clone()), stop.clone());
        thread::spawn(move || {
            let _busy = busy;
            // Pipes have no time limits. There, a client that says nothing keeps one of the few places.
            let _ = (stream.set_recv_timeout(Some(PATIENCE)), stream.set_send_timeout(Some(PATIENCE)));
            let Ok(request) = receive::<Request>(&stream, MOST_REQUEST) else { return };
            let reply = if stop.load(Ordering::SeqCst) { Err("the window no longer lets assistants in".into()) } else { answer(request) };
            let (head, picture) = match reply { Ok((state, picture)) => (Ok(state), picture), Err(e) => (Err(e), vec![]) };
            let _ = send(&stream, &head).and_then(|_| send_bytes(&stream, &picture));
        });
    }
}

/// Gives a place back however its thread ends.
struct Free(Arc<AtomicUsize>);
impl Drop for Free { fn drop(&mut self) { self.0.fetch_sub(1, Ordering::SeqCst); } }

/// The windows that let assistants in now.
pub fn windows(config: &Path) -> Vec<PathBuf> {
    let dir = folder(config);
    if system::check_private(&dir).is_err() { return vec![] }
    remove_stale(&dir);
    let mut all = files(&dir);
    all.sort();
    all
}

fn files(dir: &Path) -> Vec<PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect() }

fn remove_stale(dir: &Path) {
    for p in files(dir) {
        let old = fs::symlink_metadata(&p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > NEWBORN));
        if old && system::is_ours(&p) && system::connect(&p).is_err_and(|e| matches!(e.kind(), io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound)) { let _ = fs::remove_file(&p); }
    }
}

/// Asks one of `windows` and waits for its answer.
pub fn ask(window: &Path, request: &Request) -> Reply {
    let says = |e: io::Error| format!("the window can't be reached: {e}");
    let stream = system::connect(window).map_err(says)?;
    if !system::same_user(&stream) || !system::is_the_window(&stream, window) { return Err("another program is in the window's place".into()) }
    let _ = (stream.set_recv_timeout(Some(PATIENCE)), stream.set_send_timeout(Some(PATIENCE)));
    send(&stream, request).map_err(says)?;
    let state = receive::<Result<State, String>>(&stream, MOST_REPLY).map_err(says)??;
    let picture = receive_bytes(&stream, MOST_REPLY).map_err(says)?;
    Ok((state, picture))
}

/// Each part is its length and then its bytes.
fn send_bytes(mut to: &Stream, b: &[u8]) -> io::Result<()> {
    let n = u32::try_from(b.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    to.write_all(&[&n.to_le_bytes(), b].concat())
}
fn receive_bytes(from: &Stream, most: u32) -> io::Result<Vec<u8>> {
    let mut from = from;
    let mut n = [0; 4];
    from.read_exact(&mut n)?;
    let n = u32::from_le_bytes(n);
    if n > most { return Err(io::ErrorKind::InvalidData.into()) }
    // Grows as bytes arrive: a length alone never claims memory.
    let mut b = vec![];
    from.take(n.into()).read_to_end(&mut b)?;
    if b.len() == n as usize { Ok(b) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}
fn send(to: &Stream, v: &impl Serialize) -> io::Result<()> { send_bytes(to, &serde_json::to_vec(v)?) }
fn receive<T: DeserializeOwned>(from: &Stream, most: u32) -> io::Result<T> { Ok(serde_json::from_slice(&receive_bytes(from, most)?)?) }

#[cfg(unix)]
mod system {
    use super::*;
    use interprocess::local_socket::GenericFilePath;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};

    // SAFETY: only returns a number, and can't fail.
    fn me() -> u32 { unsafe { libc::geteuid() } }

    /// Only this user can enter the folder, which is what protects the sockets in it.
    pub fn make_private(dir: &Path) -> io::Result<()> {
        match fs::DirBuilder::new().mode(0o700).create(dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let m = fs::symlink_metadata(dir)?;
        if m.is_dir() && m.uid() == me() && m.mode() & 0o077 != 0 { fs::set_permissions(dir, fs::Permissions::from_mode(0o700))? }
        check_private(dir)
    }

    pub fn check_private(dir: &Path) -> io::Result<()> {
        let m = fs::symlink_metadata(dir)?;
        if m.is_dir() && m.uid() == me() && m.mode() & 0o077 == 0 { Ok(()) } else { Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("{} is open to others", dir.display()))) }
    }

    pub fn is_ours(p: &Path) -> bool { fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_socket() && m.uid() == me()) }

    /// Never takes over a name that is in use, whoever put it there.
    pub fn listen(at: &Path) -> io::Result<Listener> {
        let l = ListenerOptions::new().name(at.to_fs_name::<GenericFilePath>()?).try_overwrite(false).reclaim_name(false).create_sync()?;
        fs::set_permissions(at, fs::Permissions::from_mode(0o600))?;
        Ok(l)
    }

    pub fn connect(at: &Path) -> io::Result<Stream> {
        if !is_ours(at) { return Err(io::ErrorKind::NotFound.into()) }
        Stream::connect(at.to_fs_name::<GenericFilePath>()?)
    }

    pub fn same_user(s: &Stream) -> bool { s.peer_creds().is_ok_and(|c| c.euid() == Some(me())) }
    /// Its place in a folder only this user can enter says so.
    pub fn is_the_window(_: &Stream, _: &Path) -> bool { true }
}

#[cfg(windows)]
mod system {
    use super::*;
    use interprocess::local_socket::GenericFilePath;
    use interprocess::os::windows::local_socket::ListenerOptionsExt;
    use interprocess::os::windows::security_descriptor::SecurityDescriptor;
    use std::hash::BuildHasher;
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    const PREFIX: &str = r"\\.\pipe\bridgecraft-";

    /// The library's folder already belongs to this user. The pipe has its own lock.
    pub fn make_private(dir: &Path) -> io::Result<()> { fs::create_dir_all(dir) }
    pub fn check_private(dir: &Path) -> io::Result<()> { fs::read_dir(dir).map(drop) }
    pub fn is_ours(p: &Path) -> bool { p.is_file() }

    /// This user's identity, as text like "S-1-5-21-…".
    fn me() -> io::Result<String> {
        let mut token = HANDLE::default();
        // SAFETY: the token is closed below, and nothing else uses it.
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)? };
        let mut room = [0u64; 32]; // aligned for TOKEN_USER, and larger than any identity
        let mut used = 0;
        // SAFETY: the size given is the size of `room`, which outlives the call.
        let got = unsafe { GetTokenInformation(token, TokenUser, Some(room.as_mut_ptr().cast()), size_of_val(&room) as u32, &mut used) };
        // SAFETY: opened above, closed once.
        unsafe { let _ = CloseHandle(token); }
        got?;
        let mut text = PWSTR::null();
        // SAFETY: Windows filled `room` with a TOKEN_USER whose identity also lies in `room`.
        unsafe { ConvertSidToStringSidW((*room.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)? };
        // SAFETY: a zero-ended text that is ours to free, once.
        unsafe {
            let id = text.to_string();
            LocalFree(Some(HLOCAL(text.0.cast())));
            id.map_err(io::Error::other)
        }
    }

    /// Lets in this user and nobody else. The library refuses other computers,
    /// and fails if a pipe by this name already exists.
    pub fn listen(at: &Path) -> io::Result<Listener> {
        let random = || std::collections::hash_map::RandomState::new().hash_one(0);
        let name = format!("{PREFIX}{:016x}{:016x}", random(), random());
        let rules = HSTRING::from(format!("D:P(A;;GA;;;{})", me()?));
        let rules: Vec<u16> = rules.iter().copied().chain([0]).collect();
        let rules = SecurityDescriptor::deserialize(widestring::U16CStr::from_slice(&rules).map_err(io::Error::other)?)?;
        let l = ListenerOptions::new().name(name.as_str().to_fs_name::<GenericFilePath>()?).security_descriptor(rules).create_sync()?;
        fs::OpenOptions::new().write(true).create_new(true).open(at)?.write_all(name.as_bytes())?;
        Ok(l)
    }

    pub fn connect(at: &Path) -> io::Result<Stream> {
        let name = crate::files::text(at, 256)?;
        let random = name.strip_prefix(PREFIX).is_some_and(|r| r.len() == 32 && r.bytes().all(|b| b.is_ascii_hexdigit()));
        if !random { return Err(io::ErrorKind::InvalidData.into()) }
        Stream::connect(name.as_str().to_fs_name::<GenericFilePath>()?)
    }

    /// The pipe admits only this user.
    pub fn same_user(_: &Stream) -> bool { true }
    /// The program behind the pipe is the one that the file is named after.
    pub fn is_the_window(s: &Stream, at: &Path) -> bool {
        let named = at.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('-').next()).and_then(|n| n.parse().ok());
        named.is_some() && s.peer_creds().ok().and_then(|c| c.pid()) == named
    }
}
