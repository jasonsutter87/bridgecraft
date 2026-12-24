//! `bridgecraft-mcp`: lets an AI assistant use BridgeCraft. It speaks the Model
//! Context Protocol on standard input and output, and never on the network.
mod changing;
mod folders;
mod opening;
mod plans;
mod reading;
mod server;
mod text;

use bridgecraft_core::places;
use folders::Folders;
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::ServiceExt;
use server::{Server, State, WORKERS};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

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
    let state = Arc::new(State { changes: Default::default(), library_file: config.join("library.json"), folders: Folders::new(&o.folders, o.any_path, &home, config)? });
    let io = AsyncRwTransport::new_server(tokio::io::stdin(), tokio::io::stdout()).with_max_line_length(LONGEST_REQUEST);
    let runtime = tokio::runtime::Builder::new_current_thread().enable_time().max_blocking_threads(WORKERS + 2).build().map_err(|e| e.to_string())?;
    let served = runtime.block_on(async {
        let running = Server::new(state.clone()).serve(io).await.map_err(|e| e.to_string())?;
        running.waiting().await.map(drop).map_err(|e| e.to_string())
    });
    // Let a rename finish, and start nothing new. Don't wait for a slow picture nobody will see.
    std::mem::forget(state.turn());
    runtime.shutdown_background();
    served
}

fn main() -> ExitCode {
    // Standard output belongs to the protocol. Everything for people goes here.
    match start() { Ok(()) => ExitCode::SUCCESS, Err(e) => { eprintln!("bridgecraft-mcp: {e}"); ExitCode::from(2) } }
}
