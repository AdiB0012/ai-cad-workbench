//! What a model can do (F-302): tool calling, image input, structured
//! output, streaming, thinking, and how many tokens it reads and writes.
//!
//! Each adapter detects what it can for its model ([`Detection`]): the
//! Anthropic adapter asks the Models API, the OpenAI-compatible adapter
//! asks the server, and Claude on the user's plan goes by the app's list
//! of Claude models. A value nobody said stays open (`None`). The user can
//! set any value by hand, except one the adapter itself decides
//! ([`Capabilities::or`] puts one over the other), and [`Capabilities::
//! resolve`] fills what is still open with what the app assumed before
//! detection existed ([`ASSUMED`]).

use serde_json::Value;

/// What a model can do, as detection found it or the user set it. Each
/// value is `None` where nobody said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// It calls the tools a request offers (F-202).
    pub tools: Option<bool>,
    /// It reads the images a message carries.
    pub images: Option<bool>,
    /// It can be held to a JSON schema for its answer: the JSON fallback
    /// for models without tool calling uses it (F-308).
    pub structured_output: Option<bool>,
    /// Its server streams the reply piece by piece.
    pub streaming: Option<bool>,
    /// It reasons before it answers. The reasoning counts against the
    /// reply's token limit, even when nobody sees it.
    pub thinking: Option<bool>,
    /// The most tokens it reads: its context window (F-307).
    pub context_tokens: Option<u32>,
    /// The most tokens one reply may take.
    pub output_tokens: Option<u32>,
}

impl Capabilities {
    /// `self`, with each value it leaves open taken from `under`.
    #[must_use]
    pub fn or(self, under: Self) -> Self {
        Self {
            tools: self.tools.or(under.tools),
            images: self.images.or(under.images),
            structured_output: self.structured_output.or(under.structured_output),
            streaming: self.streaming.or(under.streaming),
            thinking: self.thinking.or(under.thinking),
            context_tokens: self.context_tokens.or(under.context_tokens),
            output_tokens: self.output_tokens.or(under.output_tokens),
        }
    }

    /// What the agent goes by: these values, and [`ASSUMED`] where they
    /// leave one open.
    pub fn resolve(self) -> Abilities {
        Abilities {
            tools: self.tools.unwrap_or(ASSUMED.tools),
            images: self.images.unwrap_or(ASSUMED.images),
            structured_output: self.structured_output.unwrap_or(ASSUMED.structured_output),
            streaming: self.streaming.unwrap_or(ASSUMED.streaming),
            thinking: self.thinking.unwrap_or(ASSUMED.thinking),
            context_tokens: self.context_tokens.or(ASSUMED.context_tokens),
            output_tokens: self.output_tokens.or(ASSUMED.output_tokens),
        }
    }
}

/// What the agent goes by for the model in use: a value for each
/// capability. A token count nobody knows stays open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Abilities {
    pub tools: bool,
    pub images: bool,
    pub structured_output: bool,
    pub streaming: bool,
    pub thinking: bool,
    pub context_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
}

impl Default for Abilities {
    fn default() -> Self {
        ASSUMED
    }
}

/// What a model is assumed to do where nobody said: what the app did for
/// every model before detection. It offers tools, sends images and
/// streams; it does not count on structured output or thinking.
pub const ASSUMED: Abilities = Abilities {
    tools: true,
    images: true,
    structured_output: false,
    streaming: true,
    thinking: false,
    context_tokens: None,
    output_tokens: None,
};

/// What detection found for a model, and who said it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Detection {
    pub found: Capabilities,
    /// Where the values come from, or `None` when nothing answered.
    pub source: Option<Source>,
}

/// Who answered a detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Anthropic's Models API (`GET /v1/models/{model}`).
    AnthropicApi,
    /// The app's own list of Claude models: for Claude on the user's plan,
    /// and for the API without a key.
    ClaudeList,
    /// The entry of the model in the server's `GET /models` list, as
    /// OpenRouter, vLLM and llama.cpp server fill it.
    ModelList,
    /// Ollama's `POST /api/show`.
    Ollama,
    /// LM Studio's `GET /api/v1/models`.
    LmStudio,
    /// llama.cpp server's `GET /props`.
    LlamaCpp,
}

impl Source {
    /// The name the window shows the source by.
    pub fn name(self) -> &'static str {
        match self {
            Self::AnthropicApi => "anthropic_api",
            Self::ClaudeList => "claude_list",
            Self::ModelList => "model_list",
            Self::Ollama => "ollama",
            Self::LmStudio => "lm_studio",
            Self::LlamaCpp => "llama_cpp",
        }
    }
}

/// A token count from JSON: a whole number from 1 to `u32::MAX`.
pub(crate) fn tokens(value: &Value) -> Option<u32> {
    value
        .as_u64()
        .filter(|n| *n > 0)
        .and_then(|n| u32::try_from(n).ok())
}

/// Whether the JSON list `list` holds the string `item`; `None` when
/// `list` is no list.
pub(crate) fn lists(list: &Value, item: &str) -> Option<bool> {
    list.as_array()
        .map(|items| items.iter().any(|v| v.as_str() == Some(item)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_value_set_wins_and_what_nobody_said_is_assumed() {
        let detected = Capabilities {
            images: Some(false),
            thinking: Some(true),
            context_tokens: Some(262_144),
            ..Capabilities::default()
        };
        let set = Capabilities {
            images: Some(true),
            output_tokens: Some(8192),
            ..Capabilities::default()
        };
        let both = set.or(detected);
        assert_eq!(both.images, Some(true), "the user's value wins");
        assert_eq!(both.thinking, Some(true));
        assert_eq!(both.context_tokens, Some(262_144));
        assert_eq!(both.output_tokens, Some(8192));
        assert_eq!(both.tools, None);
        let abilities = both.resolve();
        assert!(abilities.tools, "tools are assumed, as before detection");
        assert!(abilities.streaming);
        assert!(!abilities.structured_output);
        assert!(abilities.thinking);
        assert_eq!(Capabilities::default().resolve(), ASSUMED);
        assert_eq!(Abilities::default(), ASSUMED);
    }

    #[test]
    fn token_counts_and_lists_are_read_with_care() {
        assert_eq!(tokens(&json!(131_072)), Some(131_072));
        assert_eq!(tokens(&json!(0)), None);
        assert_eq!(tokens(&json!(-1)), None);
        assert_eq!(tokens(&json!(5_000_000_000_u64)), None);
        assert_eq!(tokens(&json!("4096")), None);
        assert_eq!(lists(&json!(["tools", "vision"]), "vision"), Some(true));
        assert_eq!(lists(&json!(["tools"]), "vision"), Some(false));
        assert_eq!(lists(&json!(null), "vision"), None);
        assert_eq!(Source::LmStudio.name(), "lm_studio");
    }
}
