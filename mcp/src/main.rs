//! `bridgecraft-mcp`: lets an AI assistant use BridgeCraft. It speaks the Model
//! Context Protocol on standard input and output, and never on the network.
mod changing;
mod folders;
mod opening;
mod plans;
mod reading;
mod server;
mod text;
mod window;

use bridgecraft_core::{pictures, places};
use changing::Changes;
use folders::Folders;
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::ServiceExt;
use server::{Server, State, WORKERS};
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::sync::{Arc, MutexGuard, TryLockError};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, ReadBuf, Stdin};

const LONGEST_REQUEST: usize = 1024 * 1024;
const USAGE: &str = "Usage: bridgecraft-mcp --folder DIR [--folder DIR ...] [--any-path]

An assistant can only use files in the folders named here. With none, it can't
use any. --any-path also allows naming a whole drive or home folder.";

struct Options { folders: Vec<PathBuf>, any_path: bool }

fn options(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Options, String> {
    let (mut args, mut o) = (args, Options { folders: vec![], any_path: false });
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("--folder") => o.folders.push(args.next().ok_or("--folder needs a folder")?.into()),
            Some("--any-path") => o.any_path = true,
            _ => return Err(format!("unknown option {}", a.display())),
        }
    }
    Ok(o)
}

fn start() -> Result<(), String> {
    let o = options(std::env::args_os().skip(1)).map_err(|e| format!("{e}\n\n{USAGE}"))?;
    let home = places::home();
    let config = places::config(&home);
    let state = Arc::new(State { changes: Default::default(), folders: Folders::new(&o.folders, o.any_path, &home, config.clone())?, config });
    let io = AsyncRwTransport::new_server(Input(tokio::io::stdin()), tokio::io::stdout()).with_max_line_length(LONGEST_REQUEST);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().max_blocking_threads(WORKERS + 2).build().map_err(|e| e.to_string())?;
    let served = runtime.block_on(async {
        let running = Server::new(state.clone()).serve(io).await.map_err(|e| e.to_string())?;
        running.waiting().await.map(drop).map_err(|e| e.to_string())
    });
    // However it ended.
    pictures::stop_converting();
    // Let a rename finish, and start nothing new. Don't wait for a slow picture nobody will see.
    std::mem::forget(last_turn(&state, LAST_CHANGE));
    runtime.shutdown_background();
    served
}

/// Standard input. When it ends the assistant has gone, and nobody will see the
/// picture being made. Otherwise the server would wait for it.
struct Input(Stdin);
impl AsyncRead for Input {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let read = Pin::new(&mut self.0).poll_read(cx, buf);
        if matches!(read, Poll::Ready(Ok(()))) && buf.filled().len() == before && buf.remaining() > 0 { pictures::stop_converting() }
        read
    }
}

/// How long to wait for a change that is under way when the assistant has gone.
const LAST_CHANGE: Duration = Duration::from_secs(20);

fn last_turn(state: &State, patience: Duration) -> Option<MutexGuard<'_, Changes>> {
    let start = Instant::now();
    loop {
        match state.changes.try_lock() {
            Ok(turn) => return Some(turn),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) if start.elapsed() > patience => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn main() -> ExitCode {
    // Standard output belongs to the protocol. Everything for people goes here.
    match start() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("bridgecraft-mcp: {e}"); ExitCode::from(2) } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_change_that_never_ends_does_not_keep_the_server() {
        let state = State { changes: Default::default(), folders: Folders::new(&[], false, "/none".as_ref(), "/none".into()).unwrap(), config: "/none".into() };
        assert!(last_turn(&state, Duration::ZERO).is_some());
        let _busy = state.turn();
        assert!(last_turn(&state, Duration::from_millis(100)).is_none());
    }
}
