//! A scripted assistant: starts the real program and talks to it over its pipes.
#![allow(dead_code)] // Each test file uses its own part of this.
use bridgecraft_core::library::Library;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(40);

#[derive(Clone, Copy, PartialEq)]
pub enum Speaks { Old(&'static str), Current }
pub const OLD: Speaks = Speaks::Old("2025-06-18");

pub struct Client { child: Child, input: Option<ChildStdin>, lines: Receiver<String>, next: u64, speaks: Speaks }

/// A folder that is allowed, one that isn't, and a home for the library.
pub struct Place { _keep: tempfile::TempDir, pub inside: PathBuf, pub outside: PathBuf, pub home: PathBuf }

pub fn place() -> Place {
    let keep = tempfile::tempdir().unwrap();
    // As the server says them: links resolved, and Windows paths in their usual form.
    let root = fs::canonicalize(keep.path()).unwrap();
    let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    let p = Place { _keep: keep, inside: root.join("in"), outside: root.join("out"), home: root.join("home") };
    for d in [&p.inside, &p.outside, &p.home] { fs::create_dir(d).unwrap() }
    p
}

impl Place {
    pub fn library(&self) -> Library { Library::load(&self.home.join("library.json")).unwrap() }
    pub fn save(&self, l: &Library) { l.save(&self.home.join("library.json")).unwrap() }
    pub fn command(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_bridgecraft-mcp"));
        c.env("BRIDGECRAFT_HOME", &self.home).env("HOME", &self.home).env("USERPROFILE", &self.home);
        c
    }
    pub fn start(&self, speaks: Speaks) -> Client { Client::start(self.command().arg("--folder").arg(&self.inside), speaks) }
    /// A small picture inside the allowed folder.
    pub fn picture(&self, name: &str) -> PathBuf { picture(&self.inside.join(name)) }
}

pub fn picture(p: &Path) -> PathBuf {
    image::RgbImage::from_fn(48, 32, |x, y| image::Rgb([x as u8 * 5, y as u8 * 7, 90])).save_with_format(p, image::ImageFormat::Jpeg).unwrap();
    p.to_path_buf()
}

impl Client {
    pub fn start(command: &mut Command, speaks: Speaks) -> Client {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let (send, lines) = channel();
        let out = child.stdout.take().unwrap();
        std::thread::spawn(move || for l in BufReader::new(out).lines().map_while(Result::ok) { if send.send(l).is_err() { break } });
        let mut c = Client { input: child.stdin.take(), child, lines, next: 0, speaks };
        if let Speaks::Old(version) = speaks {
            let hello = c.ask("initialize", json!({ "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
            assert_eq!(hello["result"]["protocolVersion"], version, "{hello}");
            c.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string());
        }
        c
    }

    pub fn send(&mut self, line: &str) { let i = self.input.as_mut().unwrap(); i.write_all(line.as_bytes()).unwrap(); i.write_all(b"\n").unwrap(); i.flush().unwrap() }

    /// The next line. Whatever comes out must be the protocol and nothing else.
    pub fn receive(&mut self) -> Value {
        let line = self.lines.recv_timeout(PATIENCE).expect("the server stopped answering");
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e} in {line}"));
        assert_eq!(v["jsonrpc"], "2.0");
        v
    }

    pub fn ask(&mut self, method: &str, mut params: Value) -> Value {
        self.next += 1;
        if self.speaks == Speaks::Current {
            params["_meta"] = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" }, "io.modelcontextprotocol/clientCapabilities": {} });
        }
        self.send(&json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params }).to_string());
        let v = self.receive();
        assert_eq!(v["id"], self.next, "{v}");
        v
    }

    /// The whole result of a tool.
    pub fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let v = self.ask("tools/call", json!({ "name": format!("bridgecraft_{name}"), "arguments": arguments }));
        assert!(v["error"].is_null(), "{name}: {v}");
        v["result"].clone()
    }
    /// What a tool answers when it works.
    pub fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let v = self.tool(name, arguments);
        assert_eq!(v["isError"], false, "{name}: {v}");
        v["structuredContent"].clone()
    }
    /// Why a tool refuses.
    pub fn refused(&mut self, name: &str, arguments: Value) -> String {
        let v = self.tool(name, arguments);
        assert_eq!(v["isError"], true, "{name}: {v}");
        v["structuredContent"]["error"].as_str().unwrap().into()
    }
    pub fn tools(&mut self) -> Vec<Value> { self.ask("tools/list", json!({}))["result"]["tools"].as_array().unwrap().clone() }

    /// Hangs up, as an assistant does, and returns how it ended and what it logged.
    pub fn finish(mut self) -> (bool, String) {
        drop(self.input.take());
        let ok = self.child.wait().unwrap().success();
        let mut said = String::new();
        self.child.stderr.take().unwrap().read_to_string(&mut said).unwrap();
        assert!(self.lines.recv_timeout(PATIENCE).is_err(), "nothing more on standard output");
        (ok, said)
    }
}
impl Client {
    /// Hangs up while calls are at work, and returns the answers that still came.
    pub fn leave(mut self) -> Vec<Value> {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
        self.lines.iter().map(|l| serde_json::from_str(&l).unwrap()).collect()
    }
}
impl Drop for Client { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
