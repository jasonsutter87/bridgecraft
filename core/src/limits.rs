//! Runs another program that may take too long or too much memory, and stops it then.
use crate::icons::memory_of;
use std::process::{Command, Stdio};
use std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
pub(crate) enum End { Worked, Failed, Stopped }

/// Held while a program works.
static TURN: Mutex<()> = Mutex::new(());
/// Set once, when BridgeCraft is about to end.
static ENDING: AtomicBool = AtomicBool::new(false);

/// Runs a program within these limits. If it goes over one, it is
/// stopped. Only one runs at a time, so that two large pictures don't add up.
pub(crate) fn within(program: &mut Command, limit: Duration, memory: u64) -> End {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if ENDING.load(SeqCst) { return End::Failed }
    let start = Instant::now();
    let Ok(mut child) = program.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return End::Failed };
    while start.elapsed() < limit && !ENDING.load(SeqCst) {
        match child.try_wait() {
            Ok(None) if memory_of(child.id()) > memory => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            #[cfg(unix)]
            Ok(Some(s)) if std::os::unix::process::ExitStatusExt::signal(&s) == Some(libc::SIGXCPU) => return End::Stopped,
            done => return if done.is_ok_and(|s| s.is_some_and(|s| s.success())) { End::Worked } else { End::Failed },
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    End::Stopped
}

/// Ends the program that is at work, and starts no more.
pub(crate) fn stop() {
    ENDING.store(true, SeqCst);
    // Whoever holds this is stopping the program now. That takes a moment, but a dead disk can take forever.
    let start = Instant::now();
    while TURN.try_lock().is_err() && start.elapsed() < Duration::from_secs(1) { std::thread::sleep(Duration::from_millis(5)) }
}
