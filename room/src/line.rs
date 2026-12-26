//! The connection to the relay. The prototype only goes to a relay on this computer.
use std::{io::ErrorKind, net::TcpStream, time::{Duration, Instant}};
use tungstenite::{client::client, Error, Message, WebSocket};

/// The relay drops more than 20 a second, after a first 40.
const PER_SECOND: f64 = 18.0;
const AT_ONCE: f64 = 20.0;
const WAIT: Duration = Duration::from_millis(10);

pub struct Line { socket: WebSocket<TcpStream>, left: f64, since: Instant, pub sent: (u64, u64) }

impl Line {
    pub fn to_this_computer(port: u16, room: &str, hello: String) -> Result<Line, String> {
        let tcp = TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("the relay can't be reached: {e}"))?;
        tcp.set_nodelay(true).map_err(|e| e.to_string())?;
        let (socket, _) = client(format!("ws://127.0.0.1:{port}/p/{room}"), tcp).map_err(|e| format!("the relay refused: {e}"))?;
        socket.get_ref().set_read_timeout(Some(WAIT)).map_err(|e| e.to_string())?;
        let mut line = Line { socket, left: AT_ONCE, since: Instant::now(), sent: (0, 0) };
        line.send(hello)?;
        Ok(line)
    }

    fn send(&mut self, frame: String) -> Result<(), String> {
        self.sent = (self.sent.0 + 1, self.sent.1 + frame.len() as u64);
        self.socket.send(Message::text(frame)).map_err(|e| e.to_string())
    }

    /// Sends what may go now and gives what came in, after a few milliseconds at most.
    pub fn turn(&mut self, mut next: impl FnMut() -> Option<String>) -> Result<Option<String>, String> {
        self.left = (self.left + self.since.elapsed().as_secs_f64() * PER_SECOND).min(AT_ONCE);
        self.since = Instant::now();
        while self.left >= 1.0 {
            let Some(frame) = next() else { break };
            self.send(frame)?;
            self.left -= 1.0;
        }
        match self.socket.read() {
            Ok(Message::Text(t)) => Ok(Some(t.as_str().to_owned())),
            Ok(Message::Close(why)) => Err(format!("the relay hung up: {why:?}")),
            Ok(_) => Ok(None),
            Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
}
