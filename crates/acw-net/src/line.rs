//! A line to the MCP server of the app's window, on this computer (F-310,
//! AD-26): one connection that both sides write messages to, one a line.
//! The app's `--mcp` start opens it for a program that only starts a
//! command, such as Claude Code.
//!
//! It is opened with an HTTP request that asks to change to the line's
//! protocol, and shows the token (NF-15). It blocks: a line has a thread
//! for each way.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

use zeroize::Zeroizing;

use crate::Session;

/// How long the server may take to answer the request.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// The most bytes the head of its answer may have.
const MAX_HEAD: usize = 8 * 1024;

/// Why there is no line.
#[derive(Debug)]
pub enum LineError {
    /// No server listens there any more.
    Gone(io::Error),
    /// The server is another one, or takes no lines: its status.
    Refused(u16),
}

impl std::fmt::Display for LineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gone(err) => write!(f, "the app's server does not answer: {err}"),
            Self::Refused(status) => {
                write!(f, "the app's server refused the connection ({status})")
            }
        }
    }
}

impl std::error::Error for LineError {}

/// Opens a line to the server of `session`, at `path` in `protocol`.
pub fn open(session: &Session, path: &str, protocol: &str) -> Result<TcpStream, LineError> {
    let mut stream =
        TcpStream::connect((Ipv4Addr::LOCALHOST, session.port)).map_err(LineError::Gone)?;
    let status = ask(&mut stream, session, path, protocol).map_err(LineError::Gone)?;
    if status == 101 {
        Ok(stream)
    } else {
        Err(LineError::Refused(status))
    }
}

/// Sends the request and answers the status, with the line's first byte
/// next in `stream`.
fn ask(stream: &mut TcpStream, session: &Session, path: &str, protocol: &str) -> io::Result<u16> {
    // A message goes out as it is written: none waits for the next.
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(ANSWER_WAIT))?;
    let request = Zeroizing::new(format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\n\
         Connection: upgrade\r\nUpgrade: {protocol}\r\n\r\n",
        session.port,
        session.token.expose()
    ));
    stream.write_all(request.as_bytes())?;
    // Byte by byte: what follows the head is the line's.
    let mut head = Vec::new();
    let mut byte = [0u8];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() == MAX_HEAD {
            return Err(io::Error::other("its answer has no end"));
        }
        stream.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    stream.set_read_timeout(None)?;
    let first = String::from_utf8_lossy(&head);
    let status = first.split(' ').nth(1).and_then(|s| s.parse().ok());
    status.ok_or_else(|| io::Error::other("its answer is no HTTP"))
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;
    use crate::Secret;

    /// A server that answers one request with `answer`, and what it got.
    fn server(answer: &'static str) -> (Session, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let session = Session {
            port: listener.local_addr().unwrap().port(),
            token: Secret::new("made-up").unwrap(),
        };
        let serves = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut byte = [0u8];
            while !got.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                got.push(byte[0]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(got).unwrap()
        });
        (session, serves)
    }

    #[test]
    fn a_line_shows_the_token_and_loses_no_byte_after_the_answer() {
        let (session, serves) =
            server("HTTP/1.1 101 Switching Protocols\r\nupgrade: l\r\n\r\n{\"first\":1}\n");
        let mut line = open(&session, "/line", "l").unwrap();
        let mut said = String::new();
        line.read_to_string(&mut said).unwrap();
        assert_eq!(said, "{\"first\":1}\n");
        let asked = serves.join().unwrap();
        assert!(asked.starts_with("GET /line HTTP/1.1\r\n"), "{asked}");
        assert!(asked.contains("Authorization: Bearer made-up\r\n"));
        assert!(asked.contains(&format!("Host: 127.0.0.1:{}\r\n", session.port)));
    }

    #[test]
    fn a_line_nobody_answers_or_that_is_refused_says_so() {
        let (session, serves) = server("HTTP/1.1 401 Unauthorized\r\n\r\n");
        let err = open(&session, "/line", "l").unwrap_err();
        assert!(matches!(err, LineError::Refused(401)), "{err}");
        serves.join().unwrap();
        // The server is gone, and so is its port.
        let err = open(&session, "/line", "l").unwrap_err();
        assert!(matches!(err, LineError::Gone(_)), "{err}");
        assert!(!err.to_string().contains("made-up"));
    }
}
