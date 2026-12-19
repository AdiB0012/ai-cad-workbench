//! What both adapters do over HTTP: read the key at the moment of use,
//! send the request through the egress guard, and read the reply's event
//! stream or the provider's error (AD-08, F-306).

use std::future::Future;
use std::time::Duration;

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

/// How long an adapter waits for the provider's answer, and for each new
/// piece of it, before it gives up. Generous: a local server may load a
/// large model first, and a cloud model may think a while between pieces,
/// though Anthropic sends a ping now and then.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(300);

/// Where an adapter reads its API key: the OS keychain, at the moment of
/// use (F-306). Nothing keeps a copy between calls.
#[derive(Debug, Clone)]
pub struct Keys {
    /// `None` for an adapter that must send no key.
    keychain: Option<Keychain>,
    provider: &'static str,
}

impl Keys {
    /// The key saved for `provider` in `keychain`.
    pub fn new(keychain: Keychain, provider: &'static str) -> Self {
        Self {
            keychain: Some(keychain),
            provider,
        }
    }

    /// No key, for a request to an address the saved key does not belong
    /// to, such as a server the user has not picked yet (F-306).
    pub fn none(provider: &'static str) -> Self {
        Self {
            keychain: None,
            provider,
        }
    }

    /// The provider whose key this is, as the keychain files it.
    pub fn provider(&self) -> &'static str {
        self.provider
    }

    /// Reads the key on a blocking thread: the keychain may wait for the
    /// user to unlock it.
    pub(crate) async fn read(&self) -> Result<Option<Secret>, NetError> {
        let Some(keychain) = self.keychain.clone() else {
            return Ok(None);
        };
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

/// The error of a provider that sent nothing for `wait`.
fn silent(wait: Duration) -> GatewayError {
    GatewayError::Network(format!(
        "the provider sent nothing for {} s",
        wait.as_secs_f64()
    ))
}

/// `future`, or the error of a provider that sent nothing for `wait`.
async fn within<T>(
    wait: Duration,
    future: impl Future<Output = Result<T, GatewayError>>,
) -> Result<T, GatewayError> {
    tokio::time::timeout(wait, future)
        .await
        .unwrap_or_else(|_| Err(silent(wait)))
}

/// One request of an adapter: where it goes, what for, and how long to
/// wait for each piece of the answer.
pub(crate) struct Call<'a> {
    pub net: &'a Net,
    /// The provider's name, as the connection log shows it.
    pub purpose: &'a str,
    pub url: &'a str,
    /// The key the request carries, if any: a provider's message that
    /// quotes it loses it (NF-13).
    pub key: Option<&'a str>,
    pub wait: Duration,
    /// Finds the message in the provider's error answer.
    pub message_of: fn(&Value) -> Option<String>,
}

/// POSTs `body` with `headers`, and answers the reply once the provider
/// said it streams. An error status ends in [`GatewayError::Provider`]
/// with the message the call's `message_of` finds in the answer.
pub(crate) async fn open(
    call: &Call<'_>,
    headers: &[Header<'_>],
    body: Vec<u8>,
) -> Result<Reply, GatewayError> {
    let request = call
        .net
        .post_json(call.url, headers, body)
        .map_err(net_failure)?;
    let mut reply = within(call.wait, async {
        call.net
            .send(call.purpose, request)
            .await
            .map_err(net_failure)
    })
    .await?;
    let status = reply.status();
    if !status.is_success() {
        let text = within(call.wait, error_text(&mut reply)).await?;
        let message_of = call.message_of;
        let key = call.key;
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

/// The most bytes of a JSON answer to a GET that are read, such as a
/// server's list of models.
const MAX_JSON_BYTES: usize = 4 * 1024 * 1024;

/// GETs the call's address with `headers` and reads the answer as JSON. An
/// error status ends in [`GatewayError::Provider`], as for a chat.
pub(crate) async fn get_json(
    call: &Call<'_>,
    headers: &[Header<'_>],
) -> Result<Value, GatewayError> {
    json_answer(call, headers, None).await
}

/// POSTs `body` with `headers` and reads the answer as JSON, whole: for a
/// question to a server, or a reply that does not stream. An error status
/// ends in [`GatewayError::Provider`], as for a chat.
pub(crate) async fn post_json(
    call: &Call<'_>,
    headers: &[Header<'_>],
    body: Vec<u8>,
) -> Result<Value, GatewayError> {
    json_answer(call, headers, Some(body)).await
}

/// GETs the call's address, or POSTs `body` there, and reads the answer as
/// JSON, at most [`MAX_JSON_BYTES`]. Each piece of the answer may take the
/// call's wait.
async fn json_answer(
    call: &Call<'_>,
    headers: &[Header<'_>],
    body: Option<Vec<u8>>,
) -> Result<Value, GatewayError> {
    let request = match body {
        Some(body) => call.net.post_json(call.url, headers, body),
        None => call.net.get(call.url, headers),
    }
    .map_err(net_failure)?;
    let mut reply = within(call.wait, async {
        call.net
            .send(call.purpose, request)
            .await
            .map_err(net_failure)
    })
    .await?;
    let status = reply.status();
    let mut body = Vec::new();
    loop {
        let piece = within(call.wait, async {
            reply.chunk().await.map_err(net_failure)
        })
        .await?;
        let Some(piece) = piece else { break };
        body.extend_from_slice(&piece);
        if body.len() > MAX_JSON_BYTES {
            return Err(GatewayError::Protocol(format!(
                "the answer is over {MAX_JSON_BYTES} bytes"
            )));
        }
    }
    let text = String::from_utf8_lossy(&body);
    if !status.is_success() {
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| (call.message_of)(&v))
            .unwrap_or_else(|| text.into_owned());
        return Err(GatewayError::Provider {
            status: status.as_u16(),
            message: clean(&message, call.key),
        });
    }
    serde_json::from_str(&text)
        .map_err(|err| GatewayError::Protocol(format!("the answer is not JSON: {err}")))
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
/// ended first. A provider's message in an event's error loses the call's
/// key (NF-13).
pub(crate) async fn read_events(
    call: &Call<'_>,
    reply: &mut Reply,
    mut on_event: impl FnMut(Event) -> Result<Flow, GatewayError>,
) -> Result<bool, GatewayError> {
    let mut decoder = Decoder::default();
    let read = async {
        loop {
            let chunk = within(call.wait, async {
                reply.chunk().await.map_err(net_failure)
            });
            let Some(piece) = chunk.await? else {
                return Ok(false);
            };
            for event in decoder.feed(&piece)? {
                if let Flow::Done = on_event(event)? {
                    return Ok(true);
                }
            }
        }
    };
    read.await.map_err(|err| match err {
        GatewayError::Provider { status, message } => GatewayError::Provider {
            status,
            message: clean(&message, call.key),
        },
        other => other,
    })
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
