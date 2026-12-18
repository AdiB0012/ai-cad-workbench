//! What both adapters do over HTTP: read the key at the moment of use,
//! send the request through the egress guard, and read the reply's event
//! stream or the provider's error (AD-08, F-306).

use std::future::Future;

use acw_net::{Header, Keychain, Net, NetError, Reply, Secret};
use serde_json::Value;

use crate::GatewayError;
use crate::sse::{Decoder, Event};

/// The most bytes of an error answer that are read. The message a person
/// needs is at its start.
const MAX_ERROR_BYTES: usize = 64 * 1024;

/// The most characters of a provider's error message that are kept.
const MAX_MESSAGE_CHARS: usize = 500;

/// What replaces a key a provider quotes back.
const REDACTED: &str = "[redacted]";

/// Where an adapter reads its API key: the OS keychain, at the moment of
/// use (F-306). Nothing keeps a copy between calls.
#[derive(Debug, Clone)]
pub struct Keys {
    keychain: Keychain,
    provider: &'static str,
}

impl Keys {
    /// The key saved for `provider` in `keychain`.
    pub fn new(keychain: Keychain, provider: &'static str) -> Self {
        Self { keychain, provider }
    }

    /// The provider whose key this is, as the keychain files it.
    pub fn provider(&self) -> &'static str {
        self.provider
    }

    /// Reads the key on a blocking thread: the keychain may wait for the
    /// user to unlock it.
    pub(crate) async fn read(&self) -> Result<Option<Secret>, NetError> {
        let keychain = self.keychain.clone();
        let provider = self.provider;
        tokio::task::spawn_blocking(move || keychain.read(provider))
            .await
            .map_err(|err| NetError::KeychainFailed(err.to_string()))?
    }
}

/// A request the guard refused, or that failed on its way.
pub(crate) fn net_failure(err: NetError) -> GatewayError {
    match err {
        NetError::BadUrl(_) | NetError::BadRequest(_) => GatewayError::Setup(err.to_string()),
        _ => GatewayError::Network(err.to_string()),
    }
}

/// POSTs `body` to `url` for `purpose`, and answers the reply once the
/// provider said it streams. An error status ends in
/// [`GatewayError::Provider`] with the message `message_of` finds in the
/// answer; `key`, if the answer quotes it, is taken out.
pub(crate) async fn open(
    net: &Net,
    purpose: &str,
    url: &str,
    headers: &[Header<'_>],
    body: Vec<u8>,
    key: Option<&str>,
    message_of: fn(&Value) -> Option<String>,
) -> Result<Reply, GatewayError> {
    let request = net.post_json(url, headers, body).map_err(net_failure)?;
    let mut reply = net.send(purpose, request).await.map_err(net_failure)?;
    let status = reply.status();
    if !status.is_success() {
        let text = error_text(&mut reply).await?;
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| message_of(&v))
            .unwrap_or(text);
        return Err(GatewayError::Provider {
            status: status.as_u16(),
            message: clean(&message, key),
        });
    }
    let streams = reply
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim_start().starts_with("text/event-stream"));
    if !streams {
        return Err(GatewayError::Protocol(
            "the provider answered without an event stream".into(),
        ));
    }
    Ok(reply)
}

/// The start of an error answer, as text.
async fn error_text(reply: &mut Reply) -> Result<String, GatewayError> {
    let mut body = Vec::new();
    while body.len() < MAX_ERROR_BYTES {
        match reply.chunk().await.map_err(net_failure)? {
            Some(piece) => body.extend_from_slice(&piece),
            None => break,
        }
    }
    body.truncate(MAX_ERROR_BYTES);
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// A provider's message as the window may show it: without the key, on
/// one line, and short.
pub(crate) fn clean(message: &str, key: Option<&str>) -> String {
    let mut text = match key {
        Some(key) if !key.is_empty() => message.replace(key, REDACTED),
        _ => message.to_string(),
    };
    text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() > MAX_MESSAGE_CHARS {
        text = text.chars().take(MAX_MESSAGE_CHARS).collect::<String>() + "…";
    }
    if text.is_empty() {
        "no message".into()
    } else {
        text
    }
}

/// What an event asks of the stream.
pub(crate) enum Flow {
    More,
    Done,
}

/// Reads the reply's events and hands each to `on_event`, until it says
/// the reply is done. Answers whether it did: `false` when the stream
/// ended first.
pub(crate) async fn read_events(
    reply: &mut Reply,
    mut on_event: impl FnMut(Event) -> Result<Flow, GatewayError>,
) -> Result<bool, GatewayError> {
    let mut decoder = Decoder::default();
    loop {
        let Some(piece) = reply.chunk().await.map_err(net_failure)? else {
            return Ok(false);
        };
        for event in decoder.feed(&piece)? {
            if let Flow::Done = on_event(event)? {
                return Ok(true);
            }
        }
    }
}

/// The error a stream that ended too early gives.
pub(crate) fn cut_short() -> GatewayError {
    GatewayError::Protocol("the stream ended before the reply did".into())
}

/// Reads `data` as JSON.
pub(crate) fn json(data: &str) -> Result<Value, GatewayError> {
    serde_json::from_str(data)
        .map_err(|err| GatewayError::Protocol(format!("an event is not JSON: {err}")))
}

/// A boxed future, as [`crate::Chat`] takes it.
pub(crate) fn boxed<'a, F>(future: F) -> crate::Chat<'a>
where
    F: Future<Output = Result<crate::Reply, GatewayError>> + Send + 'a,
{
    Box::pin(future)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_loses_the_key_and_its_length_and_keeps_its_meaning() {
        assert_eq!(
            clean(
                "invalid x-api-key: sk-ant-123\n  try again",
                Some("sk-ant-123")
            ),
            "invalid x-api-key: [redacted] try again"
        );
        assert_eq!(clean("  ", None), "no message");
        let long = "a".repeat(600);
        let cut = clean(&long, None);
        assert_eq!(cut.chars().count(), MAX_MESSAGE_CHARS + 1);
        assert!(cut.ends_with('…'));
        // An empty key would replace nothing.
        assert_eq!(clean("ab", Some("")), "ab");
    }

    #[test]
    fn a_refused_or_broken_request_says_which_it_was() {
        assert_eq!(
            net_failure(NetError::LocalOnly {
                host: "api.anthropic.com".into()
            })
            .code(),
            "model_unreachable"
        );
        assert_eq!(
            net_failure(NetError::BadUrl("x".into())).code(),
            "model_setup"
        );
        assert_eq!(
            net_failure(NetError::Failed("reset".into())).code(),
            "model_unreachable"
        );
    }
}
