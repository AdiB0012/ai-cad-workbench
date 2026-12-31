//! Which model a run evaluates, and how it is connected: as the app
//! connects it from the settings (F-300), with the key in a keychain that
//! lives in memory for the run (F-306), or the reference solutions.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use acw_agent::look::LOOK;
use acw_gateway::testing::{Script, Scripted};
use acw_gateway::{Chat, ChatRequest, Detect, GatewayError, Part, Provider, Reply, Sink, Usage};
use acw_net::keychain::KeyStore;
use acw_net::{NetError, Secret};

use crate::Error;
use crate::harness::Play;
use crate::task::{Reference, ReferenceReply};

/// The variable that holds the Anthropic key: the same secret as the
/// weekly live check (`crates/acw-app/tests/live.rs`).
pub const ANTHROPIC_KEY_VAR: &str = "ACW_LIVE_ANTHROPIC_KEY";

/// The variable that holds a key for an OpenAI-compatible server, if it
/// takes one. Ollama on this computer takes none.
pub const OPENAI_KEY_VAR: &str = "ACW_EVAL_OPENAI_KEY";

/// A model to evaluate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelSpec {
    /// Each task's reference solution, played by a scripted model: it
    /// costs nothing, and proves the suite and the machine work.
    Reference,
    /// A Claude model through the Messages API, with an API key.
    Anthropic { model: String },
    /// A model on an OpenAI-compatible server, such as Ollama.
    OpenaiCompatible { model: String, base_url: String },
    /// Claude on the user's own plan, through their Claude Code (AD-22).
    ClaudeCode { model: String },
}

impl ModelSpec {
    /// Reads `reference`, `anthropic:<model>`, `claude-code:<model>` or
    /// `openai-compatible:<model>@<base url>`. A model id may hold a
    /// colon, as Ollama's do (`qwen3-vl:8b`).
    pub fn parse(text: &str) -> Result<Self, Error> {
        let bad = || {
            Error::Usage(format!(
                "{text:?} is not a model: give reference, anthropic:<model>, \
                 claude-code:<model> or openai-compatible:<model>@<base url>"
            ))
        };
        if text == "reference" {
            return Ok(Self::Reference);
        }
        let (provider, rest) = text.split_once(':').ok_or_else(bad)?;
        if rest.is_empty() {
            return Err(bad());
        }
        let model = rest.to_string();
        match provider {
            "anthropic" => Ok(Self::Anthropic { model }),
            "claude-code" => Ok(Self::ClaudeCode { model }),
            "openai-compatible" => {
                let (model, base_url) = rest.rsplit_once('@').ok_or_else(bad)?;
                if model.is_empty() || base_url.is_empty() {
                    return Err(bad());
                }
                Ok(Self::OpenaiCompatible {
                    model: model.to_string(),
                    base_url: base_url.to_string(),
                })
            }
            _ => Err(bad()),
        }
    }

    /// The adapter's name in the app's settings, or `reference`.
    pub fn provider(&self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Anthropic { .. } => acw_gateway::anthropic::PROVIDER,
            Self::OpenaiCompatible { .. } => acw_gateway::openai::PROVIDER,
            Self::ClaudeCode { .. } => acw_gateway::claude_code::PROVIDER,
        }
    }

    /// The model's id, or `reference`.
    pub fn model(&self) -> &str {
        match self {
            Self::Reference => "reference",
            Self::Anthropic { model }
            | Self::OpenaiCompatible { model, .. }
            | Self::ClaudeCode { model } => model,
        }
    }

    /// The model as the report names it, such as `anthropic:claude-sonnet-5-5`.
    pub fn label(&self) -> String {
        match self {
            Self::Reference => "reference".into(),
            Self::Anthropic { model } => format!("anthropic:{model}"),
            Self::ClaudeCode { model } => format!("claude-code:{model}"),
            Self::OpenaiCompatible { model, base_url } => {
                format!("openai-compatible:{model}@{base_url}")
            }
        }
    }

    /// A name for the model's folder of results: letters, digits, `-`,
    /// `_` and `.` only.
    pub fn slug(&self) -> String {
        let label = match self {
            Self::OpenaiCompatible { model, .. } => format!("openai-compatible-{model}"),
            other => other.label(),
        };
        label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '-'
                }
            })
            .collect()
    }
}

/// One key in memory, for the run: the app reads it at the moment of use,
/// as from the OS keychain (F-306). Nothing is written to disk.
#[derive(Default)]
pub struct MemoryKeys {
    keys: Mutex<Vec<(String, Secret)>>,
}

impl KeyStore for MemoryKeys {
    fn set(&self, account: &str, key: &Secret) -> Result<(), NetError> {
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.retain(|(a, _)| a != account);
        keys.push((account.to_string(), key.clone()));
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, NetError> {
        let keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(keys
            .iter()
            .find(|(a, _)| a == account)
            .map(|(_, k)| k.clone()))
    }

    fn has(&self, account: &str) -> Result<bool, NetError> {
        Ok(self.get(account)?.is_some())
    }

    fn delete(&self, account: &str) -> Result<(), NetError> {
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(a, _)| a != account);
        Ok(())
    }
}

/// What a provider's prompt cache would hold of the requests so far, to
/// estimate a run's cost (F-305). A request reads all of the one before it
/// when it starts with it, as in a turn that grows, else the instructions
/// and tools when an earlier request had the same; it writes the rest. So
/// the Anthropic adapter marks its requests. Nothing here grows old, while
/// the API forgets after 5 minutes: a run's requests follow each other
/// faster.
#[derive(Default)]
pub struct PromptCache {
    /// The last request for each set of instructions and tools.
    last: Mutex<Vec<ChatRequest>>,
}

impl PromptCache {
    /// The tokens `request` reads from the cache, by the context builder's
    /// estimate. The cache then holds the request.
    fn read(&self, request: &ChatRequest) -> u64 {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let same = |r: &&mut ChatRequest| r.system == request.system && r.tools == request.tools;
        let Some(before) = last.iter_mut().find(same) else {
            last.push(request.clone());
            return 0;
        };
        let read = if request.messages.starts_with(&before.messages) {
            acw_agent::context::request_tokens(before)
        } else {
            acw_agent::context::fixed_tokens(&request.system, &request.tools)
        };
        before.messages.clone_from(&request.messages);
        read
    }
}

/// A provider whose replies report the tokens the context builder
/// estimates (F-307), in place of what it reports itself: the reference
/// solutions' scripted model reports none, and a run of them estimates
/// what a real model's run would send, and what of it a prompt cache would
/// hold.
pub struct Estimating<P> {
    inner: P,
    cache: Arc<PromptCache>,
}

impl<P: Provider> Estimating<P> {
    pub fn new(inner: P, cache: Arc<PromptCache>) -> Self {
        Self { inner, cache }
    }
}

/// The tokens a reply's content takes, by the context builder's estimate:
/// its text and its calls' names and inputs.
pub fn reply_tokens(reply: &Reply) -> u64 {
    reply
        .content
        .iter()
        .map(|part| match part {
            Part::Text(text) => acw_agent::context::text_tokens(text),
            Part::ToolCall(call) => {
                acw_agent::context::text_tokens(&call.name)
                    + acw_agent::context::text_tokens(&call.input.to_string())
            }
            other => acw_agent::context::part_tokens(other),
        })
        .sum()
}

impl<P: Provider> Provider for Estimating<P> {
    fn model(&self) -> &str {
        self.inner.model()
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        let input_tokens = acw_agent::context::request_tokens(request);
        let cache_read_tokens = self.cache.read(request);
        let reply = self.inner.chat(request, sink);
        Box::pin(async move {
            let mut reply = reply.await?;
            // No real model can call what its request does not offer.
            if let Some(call) = reply
                .calls()
                .find(|call| request.tools.iter().all(|tool| tool.name != call.name))
            {
                return Err(GatewayError::Protocol(format!(
                    "the reply calls {}, which its request does not offer: the plan has to name it",
                    call.name
                )));
            }
            reply.usage = Usage {
                input_tokens,
                cache_read_tokens,
                cache_write_tokens: input_tokens - cache_read_tokens,
                output_tokens: reply_tokens(&reply),
            };
            Ok(reply)
        })
    }

    fn end_turn(&self) {
        self.inner.end_turn();
    }

    fn capabilities(&self) -> Detect<'_> {
        self.inner.capabilities()
    }
}

/// The scripted model that plays a reference solution, reporting the
/// tokens a real model's replies would take.
pub fn reference_model(reference: &Reference, cache: &Arc<PromptCache>) -> Arc<dyn Provider> {
    Arc::new(Estimating::new(
        Playing::new(&reference.replies),
        Arc::clone(cache),
    ))
}

/// Gives each task its reference solution as the model. `cache` holds what a
/// prompt cache would, over all the tasks of a run.
pub fn play(cache: &Arc<PromptCache>) -> Play {
    let cache = Arc::clone(cache);
    Arc::new(move |suite, id| Ok(reference_model(&suite.reference(id)?, &cache)))
}

/// What a reference says to pictures of a build it leaves as it is.
const AS_ASKED: &str = "The pictures show what was asked for.";

/// Plays the replies of a reference solution, one for each request.
///
/// Whether a build brings pictures is the app's to say (F-206): the switch,
/// the window and the changed parts decide. So a reference holds no reply to
/// pictures that show nothing wrong, and this gives [`AS_ASKED`]. The
/// replies marked `looks` are for pictures that do; without the pictures
/// they are left out.
pub struct Playing {
    model: Scripted,
    left: Mutex<Left>,
}

struct Left {
    replies: VecDeque<ReferenceReply>,
    /// The replies marked `looks` are due: pictures came, and no reply to
    /// something else since.
    looking: bool,
}

impl Playing {
    pub fn new(replies: &[ReferenceReply]) -> Self {
        Self {
            model: Scripted::new("reference", []),
            left: Mutex::new(Left {
                replies: replies.iter().cloned().collect(),
                looking: false,
            }),
        }
    }

    /// The reply to `request`; `None` when there is none left.
    fn next(&self, request: &ChatRequest) -> Option<ReferenceReply> {
        let shown = request.messages.last().is_some_and(|m| {
            m.parts
                .iter()
                .any(|part| matches!(part, Part::Text(text) if text.starts_with(LOOK)))
        });
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        left.looking |= shown;
        if left.looking && left.replies.front().is_some_and(|r| r.looks) {
            return left.replies.pop_front();
        }
        left.looking = false;
        if shown {
            return Some(ReferenceReply {
                text: AS_ASKED.into(),
                calls: Vec::new(),
                looks: true,
            });
        }
        while left.replies.front().is_some_and(|r| r.looks) {
            left.replies.pop_front();
        }
        left.replies.pop_front()
    }
}

impl Provider for Playing {
    fn model(&self) -> &str {
        self.model.model()
    }

    fn chat<'a>(&'a self, request: &'a ChatRequest, sink: &'a mut Sink<'_>) -> Chat<'a> {
        if let Some(reply) = self.next(request) {
            let script = Script::reply(&[reply.text.as_str()]);
            self.model
                .push(reply.calls.iter().fold(script, |script, call| {
                    script.calling(&call.tool, call.input.clone())
                }));
        }
        self.model.chat(request, sink)
    }

    fn end_turn(&self) {
        self.model.end_turn();
    }

    fn capabilities(&self) -> Detect<'_> {
        self.model.capabilities()
    }
}

#[cfg(test)]
mod tests {
    use acw_gateway::{Message, Role};

    use super::*;

    #[test]
    fn a_request_reads_from_the_cache_what_came_before_it() {
        use acw_agent::context::{fixed_tokens, request_tokens};
        let cache = PromptCache::default();
        let said = |role, text: &str| Message {
            role,
            parts: vec![Part::Text(text.into())],
        };
        let first = ChatRequest {
            system: "Lengths are in millimetres.".into(),
            messages: vec![said(Role::User, "A plate.")],
            max_tokens: 10,
            tools: vec![],
        };
        assert_eq!(cache.read(&first), 0);
        // The turn goes on: all of the request before is read.
        let mut next = first.clone();
        next.messages.push(said(Role::Assistant, "Done."));
        next.messages.push(said(Role::User, "Thicker."));
        assert_eq!(cache.read(&next), request_tokens(&first));
        // A new conversation shares the instructions only.
        let other = ChatRequest {
            messages: vec![said(Role::User, "A box.")],
            ..first.clone()
        };
        assert_eq!(cache.read(&other), fixed_tokens(&other.system, &[]));
        // Other instructions share nothing.
        let act = ChatRequest {
            system: "Build it.".into(),
            ..first
        };
        assert_eq!(cache.read(&act), 0);
    }

    #[test]
    fn a_reference_answers_pictures_when_they_come() {
        let reply = |text: &str, looks| ReferenceReply {
            text: text.into(),
            calls: Vec::new(),
            looks,
        };
        let play = || {
            Playing::new(&[
                reply("Built.", false),
                reply("It is on the wrong side.", true),
                reply("Moved.", true),
                reply("Thicker.", false),
            ])
        };
        let said = |playing: &Playing, text: &str| {
            let request = ChatRequest {
                system: String::new(),
                messages: vec![Message {
                    role: Role::User,
                    parts: vec![Part::Text(text.into())],
                }],
                max_tokens: 10,
                tools: vec![],
            };
            playing.next(&request).map(|r| r.text)
        };
        let shown = format!("{LOOK} The build also changed a lid.");
        // Pictures bring the repair, and those of the repaired part nothing.
        let with = play();
        let asked = ["go", &shown, "its results", &shown, "thicker", &shown];
        assert_eq!(
            asked.map(|text| said(&with, text).unwrap()),
            [
                "Built.",
                "It is on the wrong side.",
                "Moved.",
                AS_ASKED,
                "Thicker.",
                AS_ASKED
            ]
        );
        assert_eq!(said(&with, "more"), None);
        // Without pictures the mistake stays.
        let without = play();
        assert_eq!(
            ["go", "thicker"].map(|text| said(&without, text).unwrap()),
            ["Built.", "Thicker."]
        );
    }

    #[test]
    fn models_read_from_their_names() {
        assert_eq!(ModelSpec::parse("reference").unwrap(), ModelSpec::Reference);
        assert_eq!(
            ModelSpec::parse("anthropic:claude-sonnet-5-5").unwrap(),
            ModelSpec::Anthropic {
                model: "claude-sonnet-5-5".into()
            }
        );
        let ollama =
            ModelSpec::parse("openai-compatible:qwen3-vl:8b@http://localhost:11434/v1").unwrap();
        assert_eq!(
            ollama,
            ModelSpec::OpenaiCompatible {
                model: "qwen3-vl:8b".into(),
                base_url: "http://localhost:11434/v1".into()
            }
        );
        assert_eq!(ollama.slug(), "openai-compatible-qwen3-vl-8b");
        assert_eq!(ollama.provider(), acw_gateway::openai::PROVIDER);
        for wrong in [
            "",
            "claude",
            "anthropic:",
            "openai-compatible:qwen3",
            "openai-compatible:@http://x",
            "gemini:pro",
        ] {
            assert!(ModelSpec::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_memory_keychain_keeps_one_key_per_account() {
        let keys = MemoryKeys::default();
        assert!(!keys.has("a").unwrap());
        keys.set("a", &Secret::new("one").unwrap()).unwrap();
        keys.set("a", &Secret::new("two").unwrap()).unwrap();
        assert!(keys.has("a").unwrap());
        assert_eq!(keys.keys.lock().unwrap().len(), 1);
        keys.delete("a").unwrap();
        assert!(keys.get("a").unwrap().is_none());
    }
}
