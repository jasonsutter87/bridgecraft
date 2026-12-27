//! The connection to the relay: ours over TLS, or one on this computer. Nowhere else.
use bridgecraft_core::words::t;
use bridgecraft_core::tr;
use crate::wire::MOST_FRAME;
use rustls::{pki_types::ServerName, ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::{io::{ErrorKind, Read, Write}, net::{TcpStream, ToSocketAddrs}, sync::Arc, time::{Duration, Instant}};
use tungstenite::{client::client_with_config, protocol::WebSocketConfig, Error, Message, WebSocket};

/// partyparrot on Cloudflare's free plan, which SketchCraft uses as well.
const OURS: &str = "partyparrot.jasonsutter87.workers.dev";

/// The relay drops more than 20 a second, after a first 40.
const PER_SECOND: f64 = 18.0;
const AT_ONCE: f64 = 20.0;
const WAIT: Duration = Duration::from_millis(10);
/// For connecting, and for sending when the network is stuck.
const PATIENCE: Duration = Duration::from_secs(10);
/// When nothing else was heard, ask whether the relay is still there. The relay isn't billed for these.
const ASK_AFTER: Duration = Duration::from_secs(20);
const DEAD_AFTER: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Relay { Ours, Here(u16) }

#[derive(Clone, Debug, PartialEq)]
pub enum Lost { /// It may work again.
    Broken(String), /// There is no use in trying again.
    Refused(String) }
impl Lost { pub fn why(self) -> String { match self { Lost::Broken(s) | Lost::Refused(s) => s } } }

trait Stream: Read + Write + Send {
    /// How long reading waits. Asked of the connection itself: on Windows, what is set on a copy
    /// from `try_clone` does nothing for the one it was made from.
    fn patience(&self, d: Duration) -> std::io::Result<()>;
}
impl Stream for TcpStream { fn patience(&self, d: Duration) -> std::io::Result<()> { self.set_read_timeout(Some(d)) } }
impl Stream for StreamOwned<ClientConnection, TcpStream> { fn patience(&self, d: Duration) -> std::io::Result<()> { self.sock.patience(d) } }

pub struct Line {
    socket: WebSocket<Box<dyn Stream>>,
    left: f64, since: Instant, heard: Instant, asked: Instant, pub sent: (u64, u64),
}

fn broken(e: impl std::fmt::Display) -> Lost { Lost::Broken(tr!("The relay can't be reached: {why}", why = e)) }

fn tcp(host: &str, port: u16) -> Result<TcpStream, Lost> {
    let mut last = t("no address").to_owned();
    for a in (host, port).to_socket_addrs().map_err(broken)? {
        match TcpStream::connect_timeout(&a, PATIENCE) { Ok(s) => return Ok(s), Err(e) => last = e.to_string() }
    }
    Err(broken(last))
}

// Set aside by its makers for having no post-quantum keys. What matters is sealed before it
// gets here, with keys that never cross the wire.
#[allow(deprecated)]
fn tls(host: &'static str, tcp: TcpStream) -> Result<StreamOwned<ClientConnection, TcpStream>, Lost> {
    let mut roots = RootCertStore::empty();
    // The certificates this computer trusts, as for everything else.
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().map_err(broken)?.with_root_certificates(roots).with_no_client_auth();
    let name = ServerName::try_from(host).map_err(broken)?;
    Ok(StreamOwned::new(ClientConnection::new(Arc::new(config), name).map_err(broken)?, tcp))
}

impl Line {
    pub fn open(relay: Relay, room: &str, hello: String) -> Result<Line, Lost> {
        let (host, port, scheme) = match relay { Relay::Ours => (OURS, 443, "wss"), Relay::Here(p) => ("127.0.0.1", p, "ws") };
        let tcp = tcp(host, port)?;
        tcp.set_nodelay(true).map_err(broken)?;
        for set in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] { set(&tcp, Some(PATIENCE)).map_err(broken)? }
        let stream: Box<dyn Stream> = if relay == Relay::Ours { Box::new(tls(host, tcp)?) } else { Box::new(tcp) };
        let url = if relay == Relay::Ours { format!("{scheme}://{host}/p/{room}") } else { format!("{scheme}://{host}:{port}/p/{room}") };
        // The relay lets nothing longer through, so it has no reason to send it.
        let config = WebSocketConfig::default().max_message_size(Some(MOST_FRAME)).max_frame_size(Some(MOST_FRAME));
        let (socket, _) = client_with_config(url, stream, Some(config)).map_err(broken)?;
        // It was longer for the greeting.
        socket.get_ref().patience(WAIT).map_err(broken)?;
        let now = Instant::now();
        let mut line = Line { socket, left: AT_ONCE, since: now, heard: now, asked: now, sent: (0, 0) };
        line.send(hello)?;
        Ok(line)
    }

    fn send(&mut self, frame: String) -> Result<(), Lost> {
        self.sent = (self.sent.0 + 1, self.sent.1 + frame.len() as u64);
        self.socket.send(Message::text(frame)).map_err(broken)
    }

    /// Sends what may go now and gives what came in, after a few milliseconds at most.
    pub fn turn(&mut self, next: impl FnMut() -> Option<String>) -> Result<Option<String>, Lost> {
        self.send_some(next)?;
        if self.heard.elapsed() > DEAD_AFTER { return Err(broken(t("it stopped answering"))) }
        if self.heard.elapsed() > ASK_AFTER && self.asked.elapsed() > ASK_AFTER {
            self.asked = Instant::now();
            self.socket.send(Message::Ping(Default::default())).map_err(broken)?;
        }
        let m = match self.socket.read() {
            Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
            other => other.map_err(broken)?,
        };
        self.heard = Instant::now();
        match m {
            Message::Text(t) => Ok(Some(t.as_str().to_owned())),
            Message::Close(Some(c)) if c.reason.as_str() == "room full" => Err(Lost::Refused(t("The room is full").into())),
            Message::Close(c) => Err(broken(c.map_or(t("it hung up").into(), |c| tr!("it hung up ({why})", why = c.reason)))),
            _ => Ok(None),
        }
    }

    /// Whether everything was sent.
    fn send_some(&mut self, mut next: impl FnMut() -> Option<String>) -> Result<bool, Lost> {
        self.left = (self.left + self.since.elapsed().as_secs_f64() * PER_SECOND).min(AT_ONCE);
        self.since = Instant::now();
        while self.left >= 1.0 {
            let Some(frame) = next() else { return Ok(true) };
            self.send(frame)?;
            self.left -= 1.0;
        }
        Ok(false)
    }

    /// Says the last things and hangs up, if that can be done soon.
    pub fn finish(mut self, mut next: impl FnMut() -> Option<String>) {
        const SOON: Duration = Duration::from_millis(800);
        let start = Instant::now();
        while start.elapsed() < SOON && matches!(self.send_some(&mut next), Ok(false)) { std::thread::sleep(WAIT) }
        let _ = self.socket.close(None);
        let _ = self.socket.flush();
    }
}

#[cfg(all(test, feature = "test-relay"))]
mod tests {
    use super::*;

    /// On Windows each turn once took ten seconds, and stars and pictures waited for it.
    #[test]
    fn a_turn_is_short_when_nobody_says_anything() {
        const TURNS: u32 = 10;
        let relay = crate::relay::start();
        let mut line = Line::open(Relay::Here(relay.port), "a", serde_json::json!({ "type": "hello", "from": "me", "room": "a" }).to_string()).unwrap();
        let start = Instant::now();
        for _ in 0..TURNS { assert_eq!(line.turn(|| None), Ok(None)) }
        assert!(start.elapsed() < PATIENCE / 2, "{:?}", start.elapsed());
    }
}
