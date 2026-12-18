//! The wire format: JSON-RPC 2.0 messages, each with a length prefix
//! (architecture, "Worker API").
//!
//! A message is a header line, a blank line and the JSON body:
//!
//! ```text
//! Content-Length: 54\r\n
//! \r\n
//! {"jsonrpc":"2.0","id":1,"method":"health","params":{}}
//! ```
//!
//! The length counts the body's bytes. The form is the one the Language
//! Server Protocol uses, so any language reads it with a few lines of code,
//! and a Rust worker can replace the Python one without a change here. The
//! worker sends its own and the kernel's printed output to a log file, so
//! the pipe carries messages only. Anything else on it is a protocol error,
//! never part of a reply.

use std::io;

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The largest message body. Meshes travel through the cache by handle, so
/// messages stay small (AD-05); this only stops a broken worker from
/// filling memory.
pub const MAX_BODY: usize = 64 * 1024 * 1024;

/// The longest header line.
const MAX_HEADER_LINE: usize = 128;

/// Write one message.
pub async fn write<W: AsyncWrite + Unpin>(writer: &mut W, body: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(body).map_err(io::Error::other)?;
    if body.len() > MAX_BODY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("a message of {} bytes is over the limit", body.len()),
        ));
    }
    let header = format!("Content-Length: {}\r\n\r\n", body.len());
    writer.write_all(header.as_bytes()).await?;
    writer.write_all(&body).await?;
    writer.flush().await
}

/// Read one message. `Ok(None)` means the stream ended cleanly before a new
/// message began.
pub async fn read<R: AsyncBufRead + Unpin>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut length: Option<usize> = None;
    let mut first = true;
    loop {
        let mut line = Vec::new();
        let n = (&mut *reader)
            .take(MAX_HEADER_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .await?;
        if n == 0 {
            return if first {
                Ok(None)
            } else {
                Err(invalid("the stream ended inside a header"))
            };
        }
        first = false;
        if line.len() > MAX_HEADER_LINE || !line.ends_with(b"\n") {
            return Err(invalid("a header line is too long"));
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| invalid("a header line is not text"))?
            .trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            break;
        }
        let (name, value) = text
            .split_once(':')
            .ok_or_else(|| invalid(format!("not a header line: {text:?}")))?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            let n: usize = value
                .trim()
                .parse()
                .map_err(|_| invalid(format!("not a length: {:?}", value.trim())))?;
            if n > MAX_BODY {
                return Err(invalid(format!("a message of {n} bytes is over the limit")));
            }
            length = Some(n);
        }
    }
    let length = length.ok_or_else(|| invalid("a message without Content-Length"))?;
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| invalid(format!("the body is not JSON: {e}")))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::BufReader;

    async fn read_all(bytes: &[u8]) -> Vec<io::Result<Option<Value>>> {
        let mut reader = BufReader::new(bytes);
        let mut out = Vec::new();
        loop {
            let result = read(&mut reader).await;
            let done = !matches!(result, Ok(Some(_)));
            out.push(result);
            if done {
                return out;
            }
        }
    }

    #[tokio::test]
    async fn messages_round_trip() {
        let mut bytes = Vec::new();
        let a = json!({"jsonrpc": "2.0", "id": 1, "method": "health", "params": {}});
        let b = json!({"text": "ünïcode and\nnewlines"});
        write(&mut bytes, &a).await.unwrap();
        write(&mut bytes, &b).await.unwrap();
        let got = read_all(&bytes).await;
        assert_eq!(got.len(), 3);
        assert_eq!(got[0].as_ref().unwrap(), &Some(a));
        assert_eq!(got[1].as_ref().unwrap(), &Some(b));
        assert!(matches!(got[2], Ok(None)));
    }

    #[tokio::test]
    async fn stray_text_is_an_error_not_a_reply() {
        let got = read_all(b"hello from print()\n").await;
        let err = got[0].as_ref().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("not a header line"), "{err}");
    }

    #[tokio::test]
    async fn broken_frames_are_errors() {
        for bytes in [
            &b"Content-Length: 10\r\n\r\n{}"[..],
            b"Content-Length: x\r\n\r\n",
            b"Content-Length: 999999999999\r\n\r\n",
            b"Content-Type: json\r\n\r\n{}",
            b"Content-Length: 2\r\n",
            b"Content-Length: 2\r\n\r\nno",
        ] {
            let got = read_all(bytes).await;
            assert!(got[0].is_err(), "{:?}", String::from_utf8_lossy(bytes));
        }
        let long = vec![b'a'; 1000];
        assert!(read_all(&long).await[0].is_err());
    }
}
