//! Server-sent events, as both R1 providers stream a reply
//! (<https://html.spec.whatwg.org/multipage/server-sent-events.html>).
//!
//! The decoder takes the body in whatever pieces the network gives and
//! hands back each whole event. A line ends with LF or CR LF; the providers
//! send no lone CR. A byte order mark at the start is dropped, as are
//! comment lines, `id` and `retry`.

use crate::GatewayError;

/// The longest line the decoder holds while it waits for the line's end.
/// A provider's longest event is one piece of text, far shorter; a body
/// with a longer line is not a stream.
pub const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The most data one event may gather over its lines, for the same reason.
pub const MAX_EVENT_BYTES: usize = MAX_LINE_BYTES;

/// One event: its type, `message` when the stream names none, and its
/// data, the lines joined with LF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub event: String,
    pub data: String,
}

/// Turns the body's bytes into events.
#[derive(Debug, Default)]
pub struct Decoder {
    /// The bytes of a line whose end has not arrived yet.
    line: Vec<u8>,
    /// The event being read: its type and data so far.
    event: Option<String>,
    data: Option<String>,
    /// Whether the first line was read, which may start with a byte order
    /// mark.
    started: bool,
}

impl Decoder {
    /// Takes in the next piece of the body, and answers the events it
    /// completes, in order.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Event>, GatewayError> {
        let mut events = Vec::new();
        let mut rest = bytes;
        while let Some(end) = rest.iter().position(|b| *b == b'\n') {
            self.line.extend_from_slice(&rest[..end]);
            rest = &rest[end + 1..];
            let mut line = std::mem::take(&mut self.line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            // A line is whole, so a character split between two pieces of
            // the body is whole again here.
            let line = String::from_utf8(line)
                .map_err(|_| GatewayError::Protocol("the stream is not UTF-8 text".into()))?;
            let line = match self.started {
                true => line.as_str(),
                false => line.strip_prefix('\u{feff}').unwrap_or(&line),
            };
            self.started = true;
            if let Some(event) = self.line_done(line)? {
                events.push(event);
            }
        }
        if self.line.len() + rest.len() > MAX_LINE_BYTES {
            return Err(GatewayError::Protocol(format!(
                "a line of the stream is longer than {MAX_LINE_BYTES} bytes"
            )));
        }
        self.line.extend_from_slice(rest);
        Ok(events)
    }

    fn line_done(&mut self, line: &str) -> Result<Option<Event>, GatewayError> {
        if line.is_empty() {
            let event = self.event.take();
            // An event without data is not dispatched.
            return Ok(self.data.take().map(|data| Event {
                event: event.unwrap_or_else(|| "message".into()),
                data,
            }));
        }
        if line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.event = Some(value.to_string()),
            "data" => {
                let held = self.data.as_ref().map_or(0, |data| data.len() + 1);
                if held + value.len() > MAX_EVENT_BYTES {
                    return Err(GatewayError::Protocol(format!(
                        "an event of the stream is longer than {MAX_EVENT_BYTES} bytes"
                    )));
                }
                match &mut self.data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(value);
                    }
                    None => self.data = Some(value.to_string()),
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(event: &str, data: &str) -> Event {
        Event {
            event: event.into(),
            data: data.into(),
        }
    }

    #[test]
    fn events_are_read_whatever_pieces_the_body_comes_in() {
        let body = "event: message_start\r\ndata: {\"a\":1}\r\n\r\n: a comment\n\
                    data: first\ndata: second\nid: 7\nretry: 10\n\n\
                    event: ping\ndata\n\ndata: Grüße\n\n";
        let expected = vec![
            event("message_start", "{\"a\":1}"),
            event("message", "first\nsecond"),
            event("ping", ""),
            event("message", "Grüße"),
        ];
        // Whole, and split at every byte, which cuts the CR LF pairs and
        // the two bytes of each umlaut.
        let mut whole = Decoder::default();
        assert_eq!(whole.feed(body.as_bytes()).unwrap(), expected);
        let mut split = Decoder::default();
        let mut got = Vec::new();
        for byte in body.as_bytes() {
            got.extend(split.feed(&[*byte]).unwrap());
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn an_unfinished_event_is_held_and_text_that_is_not_utf8_is_refused() {
        let mut decoder = Decoder::default();
        assert_eq!(decoder.feed(b"data: half").unwrap(), vec![]);
        assert_eq!(decoder.feed(b"\n").unwrap(), vec![]);
        assert_eq!(decoder.feed(b"\n").unwrap(), vec![event("message", "half")]);
        let refused = Decoder::default().feed(b"data: \xff\n\n").unwrap_err();
        assert_eq!(refused.code(), "model_garbled");
    }

    #[test]
    fn a_byte_order_mark_at_the_start_is_dropped() {
        let mut decoder = Decoder::default();
        let body = "\u{feff}event: ping\ndata: {}\n\n";
        // Split inside the mark's three bytes.
        let mut got = decoder.feed(&body.as_bytes()[..2]).unwrap();
        got.extend(decoder.feed(&body.as_bytes()[2..]).unwrap());
        assert_eq!(got, vec![event("ping", "{}")]);
        // Later in the stream the mark is the field name's own text.
        let later = decoder.feed("\u{feff}data: x\n\n".as_bytes()).unwrap();
        assert_eq!(later, vec![]);
    }

    #[test]
    fn an_event_cannot_gather_data_without_bound() {
        let mut decoder = Decoder::default();
        let line = format!("data: {}\n", "a".repeat(MAX_EVENT_BYTES / 4));
        for _ in 0..3 {
            assert_eq!(decoder.feed(line.as_bytes()).unwrap(), vec![]);
        }
        assert_eq!(
            decoder.feed(line.as_bytes()).unwrap_err().to_string(),
            format!(
                "the model's answer could not be read: an event of the stream is longer than \
                 {MAX_EVENT_BYTES} bytes"
            )
        );
    }

    #[test]
    fn a_line_without_an_end_cannot_grow_without_bound() {
        let mut decoder = Decoder::default();
        let piece = vec![b'a'; MAX_LINE_BYTES / 2];
        assert!(decoder.feed(&piece).is_ok());
        assert!(decoder.feed(&piece).is_ok());
        assert_eq!(decoder.feed(b"a").unwrap_err().code(), "model_garbled");
    }
}
