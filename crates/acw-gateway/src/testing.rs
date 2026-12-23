//! A provider that answers from a script: for the tests of the crates that
//! use the gateway, and later the evaluation runner (F-312).

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use serde_json::Value;

use crate::{
    Chat, ChatRequest, Detect, Detection, GatewayError, Opaque, Part, Piece, Provider, Reply, Sink,
    Stop, ToolCall, Usage,
};

/// One scripted reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The model thinks first: the sink hears so before the text.
    pub thinks: bool,
    /// The pieces of text, sent in order.
    pub pieces: Vec<String>,
    /// Opaque pieces, before the text in the reply's content.
    pub opaque: Vec<Opaque>,
    /// Tool calls, after the text in the reply's content.
    pub calls: Vec<ToolCall>,
    /// How the reply ends after its pieces.
    pub end: End,
}

/// How a scripted reply ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    Reply(Reply),
    Fail(GatewayError),
    /// The reply never ends: it waits until it is cancelled (F-309).
    Hang,
}

impl Script {
    /// A reply of `pieces` that ends normally.
    pub fn reply(pieces: &[&str]) -> Self {
        Self {
            thinks: false,
            pieces: pieces.iter().map(|p| (*p).to_string()).collect(),
            opaque: Vec::new(),
            calls: Vec::new(),
            end: End::Reply(Reply {
                stop: Stop::End,
                usage: Usage {
                    input_tokens: 10,
                    output_tokens: pieces.len() as u64,
                    ..Usage::default()
                },
                content: Vec::new(),
                thought: false,
            }),
        }
    }

    /// The same reply, from a model that thinks before its text.
    pub fn thinking(mut self) -> Self {
        self.thinks = true;
        if let End::Reply(reply) = &mut self.end {
            reply.thought = true;
        }
        self
    }

    /// The same reply, calling `name` with `input` after its text; it ends
    /// waiting for the results. The call's id is `call-<n>`, counted in
    /// the reply from 1.
    pub fn calling(mut self, name: &str, input: Value) -> Self {
        self.calls.push(ToolCall {
            id: format!("call-{}", self.calls.len() + 1),
            name: name.to_string(),
            input,
        });
        if let End::Reply(reply) = &mut self.end {
            reply.stop = Stop::ToolUse;
        }
        self
    }

    /// The same reply, with an opaque piece of `provider` before its text.
    pub fn with_opaque(mut self, provider: &str, data: Value) -> Self {
        self.opaque.push(Opaque {
            provider: provider.to_string(),
            data,
        });
        self
    }

    /// The same reply, ending as cut off at its token limit.
    pub fn cut_off(mut self) -> Self {
        if let End::Reply(reply) = &mut self.end {
            reply.stop = Stop::MaxTokens;
        }
        self
    }

    /// The reply's content, as a provider gives it.
    fn content(&self) -> Vec<Part> {
        let text: String = self.pieces.concat();
        self.opaque
            .iter()
            .cloned()
            .map(Part::Opaque)
            .chain((!text.is_empty()).then_some(Part::Text(text)))
            .chain(self.calls.iter().cloned().map(Part::ToolCall))
            .collect()
    }

    /// `pieces`, then the failure.
    pub fn fail(pieces: &[&str], error: GatewayError) -> Self {
        Self {
            end: End::Fail(error),
            ..Self::reply(pieces)
        }
    }

    /// `pieces`, then nothing until the reply is cancelled.
    pub fn hang(pieces: &[&str]) -> Self {
        Self {
            end: End::Hang,
            ..Self::reply(pieces)
        }
    }
}

/// Answers each `chat` call with the next script, and keeps every request.
#[derive(Debug)]
pub struct Scripted {
    model: String,
    /// What its `capabilities` call answers.
    detection: Result<Detection, GatewayError>,
    scripts: Mutex<VecDeque<Script>>,
    requests: Mutex<Vec<ChatRequest>>,
    /// The calls whose future has not been dropped yet.
    live: Arc<AtomicUsize>,
    /// How often a turn ended.
    turns_ended: AtomicUsize,
}

/// Counts a call as live until its future is dropped.
struct Live(Arc<AtomicUsize>);

impl Drop for Live {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Scripted {
    pub fn new(model: &str, scripts: impl IntoIterator<Item = Script>) -> Self {
        Self {
            model: model.to_string(),
            detection: Ok(Detection::default()),
            scripts: Mutex::new(scripts.into_iter().collect()),
            requests: Mutex::new(Vec::new()),
            live: Arc::new(AtomicUsize::new(0)),
            turns_ended: AtomicUsize::new(0),
        }
    }

    /// The same provider, answering `detection` when asked what its model
    /// can do.
    pub fn detecting(mut self, detection: Result<Detection, GatewayError>) -> Self {
        self.detection = detection;
        self
    }

    /// How many calls are still running: a cancelled call stops counting
    /// once its future is dropped (F-309).
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Acquire)
    }

    /// How often it was told that its turn ended, or waits for the user.
    pub fn turns_ended(&self) -> usize {
        self.turns_ended.load(Ordering::Acquire)
    }

    /// Adds a script after the ones waiting.
    pub fn push(&self, script: Script) {
        self.scripts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(script);
    }

    /// Every request so far, oldest first.
    pub fn requests(&self) -> Vec<ChatRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Provider for Scripted {
    fn model(&self) -> &str {
        &self.model
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        let script = self
            .scripts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        self.live.fetch_add(1, Ordering::AcqRel);
        let live = Live(Arc::clone(&self.live));
        Box::pin(async move {
            let _live = live;
            let Some(script) = script else {
                return Err(GatewayError::Protocol(
                    "the script has no reply left".into(),
                ));
            };
            if script.thinks {
                sink(Piece::Thinking);
                Yield(false).await;
            }
            for piece in &script.pieces {
                sink(Piece::Text(piece));
                // Each piece arrives on its own, as from a stream.
                Yield(false).await;
            }
            let content = script.content();
            match script.end {
                End::Reply(reply) => Ok(Reply { content, ..reply }),
                End::Fail(error) => Err(error),
                End::Hang => std::future::pending().await,
            }
        })
    }

    fn end_turn(&self) {
        self.turns_ended.fetch_add(1, Ordering::AcqRel);
    }

    fn capabilities(&self) -> Detect<'_> {
        let detection = self.detection.clone();
        Box::pin(async move { detection })
    }
}

/// Gives the executor one turn.
struct Yield(bool);

impl Future for Yield {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.0 {
            return Poll::Ready(());
        }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{Message, Part, Role};

    fn request(text: &str) -> ChatRequest {
        ChatRequest {
            system: "system".into(),
            messages: vec![Message {
                role: Role::User,
                parts: vec![Part::Text(text.into())],
            }],
            max_tokens: 100,
            tools: Vec::new(),
        }
    }

    #[tokio::test]
    async fn a_script_streams_its_pieces_then_ends_as_written() {
        let model = Scripted::new(
            "scripted",
            [
                Script::reply(&["Hel", "lo"]),
                Script::fail(&["Par"], GatewayError::Network("cut".into())),
            ],
        );
        let mut text = String::new();
        let mut sink = |piece: Piece| text.push_str(piece.text());
        let reply = model.chat(&request("one"), &mut sink).await.unwrap();
        assert_eq!(reply.stop, Stop::End);
        assert_eq!(text, "Hello");
        assert_eq!(reply.content, vec![Part::Text("Hello".into())]);

        let mut text = String::new();
        let mut sink = |piece: Piece| text.push_str(piece.text());
        let failed = model.chat(&request("two"), &mut sink).await;
        assert_eq!(failed, Err(GatewayError::Network("cut".into())));
        assert_eq!(text, "Par");

        // With no script left, the call fails instead of waiting.
        let mut sink = |_: Piece| {};
        assert!(model.chat(&request("three"), &mut sink).await.is_err());
        let asked: Vec<_> = model.requests().into_iter().map(|r| r.messages).collect();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[1], request("two").messages);
        assert_eq!(model.model(), "scripted");
    }

    #[tokio::test]
    async fn a_scripted_reply_can_call_tools_and_carry_opaque_pieces() {
        let model = Scripted::new(
            "scripted",
            [Script::reply(&["Let me look."])
                .with_opaque("anthropic", serde_json::json!({ "type": "thinking" }))
                .calling("get_model_summary", serde_json::json!({}))
                .calling("measure", serde_json::json!({ "part": "plate" }))],
        );
        let mut sink = |_: Piece| {};
        let reply = model.chat(&request("q"), &mut sink).await.unwrap();
        assert_eq!(reply.stop, Stop::ToolUse);
        let ids: Vec<&str> = reply.calls().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["call-1", "call-2"]);
        assert!(matches!(reply.content[0], Part::Opaque(_)));
        assert_eq!(reply.content[1], Part::Text("Let me look.".into()));
    }

    #[tokio::test]
    async fn a_hanging_reply_ends_only_when_it_is_dropped() {
        let model = Scripted::new("scripted", [Script::hang(&["Thinking"])]);
        let mut text = String::new();
        let mut sink = |piece: Piece| text.push_str(piece.text());
        let waited = tokio::time::timeout(
            Duration::from_millis(50),
            model.chat(&request("q"), &mut sink),
        )
        .await;
        assert!(waited.is_err(), "the reply should still be running");
        assert_eq!(text, "Thinking");
        // The timeout dropped the call.
        assert_eq!(model.live(), 0);
    }

    #[tokio::test]
    async fn a_thinking_script_says_so_first_and_answers_its_detection() {
        let model = Scripted::new("scripted", [Script::reply(&["Hi"]).thinking()]).detecting(Ok(
            Detection {
                found: crate::Capabilities {
                    images: Some(false),
                    ..crate::Capabilities::default()
                },
                source: None,
            },
        ));
        let mut pieces = Vec::new();
        let mut sink = |piece: Piece| pieces.push(piece.text().to_string());
        let reply = model.chat(&request("q"), &mut sink).await.unwrap();
        assert!(reply.thought);
        assert_eq!(pieces, ["", "Hi"]);
        let detected = model.capabilities().await.unwrap();
        assert_eq!(detected.found.images, Some(false));
    }
}
