//! The model the assistant talks to, as the user picks it in the chat's
//! model menu or the settings (F-300, F-313, UC-08): one of the R1
//! adapters, reached through the egress guard, with its key read from the
//! keychain at the moment of use (F-306). Claude on the user's own plan
//! runs through their Claude Code and takes no key (AD-22).
//!
//! What each model can do comes from detection, kept for the session, and
//! from what the user set by hand in the settings (F-302).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acw_gateway::claude_code::{self, Status};
use acw_gateway::openai::ModelList;
use acw_gateway::{
    Abilities, Anthropic, Capabilities, ClaudeCode, Detection, GatewayError, Keys,
    OpenAiCompatible, Provider, Source,
};
use acw_net::{Keychain, Net};
use serde::{Deserialize, Serialize};

use crate::settings::{CapabilitySettings, ModelSettings, ProviderKind};
use crate::workbench::Failure;

/// The most characters a model's name may have.
const MAX_MODEL_CHARS: usize = 256;

/// The models slice: the adapter in use and what each one reaches, for the
/// model menu and the settings. The chat slice names the connected model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelsView {
    /// `anthropic`, `claude_code`, `openai_compatible`, or `None` until the
    /// user picks one.
    pub provider: Option<&'static str>,
    pub anthropic: AnthropicView,
    pub claude_code: ClaudeCodeView,
    pub openai_compatible: OpenAiView,
    /// The Claude models the menu offers for both Claude adapters.
    pub claude_models: Vec<ModelChoice>,
    /// Why the picked model is not connected, until it is.
    pub error: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AnthropicView {
    pub model: String,
    pub capabilities: Option<CapabilitiesView>,
}

/// The Claude subscription: the model, and what the app knows of the
/// user's Claude Code (F-313).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClaudeCodeView {
    pub model: String,
    pub capabilities: Option<CapabilitiesView>,
    /// Whether the app has looked for Claude Code yet. It looks off the
    /// main thread at start (NF-05).
    pub looked: bool,
    /// Whether Claude Code is on this computer.
    pub found: bool,
    /// The version it said when last asked.
    pub version: Option<String>,
    /// Whether it said it is signed in; `None` until asked, or when it did
    /// not say.
    pub signed_in: Option<bool>,
    /// Why the last question to it failed.
    pub error: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpenAiView {
    pub base_url: String,
    pub model: String,
    /// What the model can do; `None` until the user names a model.
    pub capabilities: Option<CapabilitiesView>,
    /// Whether the server is on this computer, so local-only mode lets
    /// the app reach it (F-304).
    pub local: bool,
    /// The models the servers last asked offered, newest first, one entry
    /// for each address.
    pub found: Vec<FoundView>,
}

/// The models the server at `base_url` offered, or why it did not answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FoundView {
    pub base_url: String,
    /// The first models by name, at most
    /// [`MAX_MODELS`](acw_gateway::openai::MAX_MODELS).
    pub models: Vec<String>,
    /// How many models the server offers in all.
    pub total: usize,
    pub error: Option<Failure>,
}

/// What an adapter's model can do, value by value, for the settings
/// (F-302).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapabilitiesView {
    /// The model the values are for.
    pub model: String,
    /// One entry for each capability, in the order of [`CAPABILITIES`].
    pub values: Vec<CapabilityView>,
    /// Whether detection answered for this model in this session.
    pub detected: bool,
    /// Who detection asked, such as `ollama`; `None` until it answered,
    /// or when nobody knew the model.
    pub source: Option<&'static str>,
    /// Why detection failed.
    pub error: Option<Failure>,
}

/// One capability of a model: what the app goes by, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CapabilityView {
    /// One of [`CAPABILITIES`].
    pub name: &'static str,
    /// What the app goes by; `None` for a token count nobody knows.
    pub value: Option<CapabilityValue>,
    /// `fixed` (the adapter decides it), `set` (by hand), `detected`, or
    /// `assumed` (what the app did before detection).
    pub origin: &'static str,
    /// What detection found, also when a value set by hand covers it.
    pub detected: Option<CapabilityValue>,
}

/// A capability's value: yes or no, or a number of tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CapabilityValue {
    Flag(bool),
    Tokens(u32),
}

/// A capability's value as the window sends it: yes or no, or any
/// number, which the core checks (F-302). A number that is not a whole
/// number of tokens from 1 up becomes 0 tokens, which every capability
/// refuses with the reason.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum CapabilityInput {
    Flag(bool),
    Number(f64),
}

impl CapabilityInput {
    /// The value to check and keep.
    pub fn value(self) -> CapabilityValue {
        match self {
            Self::Flag(flag) => CapabilityValue::Flag(flag),
            Self::Number(n) => CapabilityValue::Tokens(
                u32::try_from(n as i64)
                    .ok()
                    .filter(|t| f64::from(*t) == n)
                    .unwrap_or(0),
            ),
        }
    }
}

/// The capabilities, in the order the settings show them (F-302).
pub const CAPABILITIES: [&str; 7] = [
    "tools",
    "images",
    "structured_output",
    "streaming",
    "thinking",
    "context_tokens",
    "output_tokens",
];

/// The value named `name` in `of`, if it is a capability.
fn value_of(of: &Capabilities, name: &str) -> Option<CapabilityValue> {
    use CapabilityValue::{Flag, Tokens};
    match name {
        "tools" => of.tools.map(Flag),
        "images" => of.images.map(Flag),
        "structured_output" => of.structured_output.map(Flag),
        "streaming" => of.streaming.map(Flag),
        "thinking" => of.thinking.map(Flag),
        "context_tokens" => of.context_tokens.map(Tokens),
        "output_tokens" => of.output_tokens.map(Tokens),
        _ => None,
    }
}

/// The resolved value named `name` in `of`.
fn ability_of(of: &Abilities, name: &str) -> Option<CapabilityValue> {
    use CapabilityValue::{Flag, Tokens};
    match name {
        "tools" => Some(Flag(of.tools)),
        "images" => Some(Flag(of.images)),
        "structured_output" => Some(Flag(of.structured_output)),
        "streaming" => Some(Flag(of.streaming)),
        "thinking" => Some(Flag(of.thinking)),
        "context_tokens" => of.context_tokens.map(Tokens),
        "output_tokens" => of.output_tokens.map(Tokens),
        _ => None,
    }
}

/// A model as detection keeps its answer: the adapter, the server for the
/// OpenAI-compatible one, and the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelKey {
    pub provider: ProviderKind,
    /// The OpenAI-compatible server's address; empty for the others.
    pub base_url: String,
    pub model: String,
}

impl ModelKey {
    /// The model `settings` give `kind`'s adapter.
    pub fn of(settings: &ModelSettings, kind: ProviderKind) -> Self {
        Self {
            provider: kind,
            base_url: match kind {
                ProviderKind::OpenaiCompatible => settings.openai_compatible.base_url.clone(),
                ProviderKind::Anthropic | ProviderKind::ClaudeCode => String::new(),
            },
            model: settings.model(kind).to_string(),
        }
    }
}

/// What detection found for the model `key`, or why it could not.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    pub key: ModelKey,
    pub result: Result<Detection, Failure>,
}

/// Whether detection has answered for the model `settings` give `kind`,
/// with nothing left to ask for. An answer of Ollama or LM Studio without a
/// context window means that the model is not loaded yet, and that the next
/// answer may name it (F-307).
pub fn settled(settings: &ModelSettings, kind: ProviderKind, detected: &[Detected]) -> bool {
    answer(settings, kind, detected).is_some_and(|found| {
        !matches!(found.source, Some(Source::Ollama | Source::LmStudio))
            || capabilities(settings, kind, detected)
                .context_tokens
                .is_some()
    })
}

/// Whether the model in use has to be loaded before its server can say its
/// context window (F-307): one on Ollama whose window neither detection nor
/// the user named.
pub fn loads_first(settings: &ModelSettings, detected: &[Detected]) -> bool {
    let kind = ProviderKind::OpenaiCompatible;
    settings.provider == Some(kind)
        && answer(settings, kind, detected).is_some_and(|d| d.source == Some(Source::Ollama))
        && !settled(settings, kind, detected)
}

/// Whether the context window the app goes by is the answer of a local
/// server, which may run the model with another one since: the user set a
/// larger one and started the server again (F-307).
pub fn window_may_change(settings: &ModelSettings, detected: &[Detected]) -> bool {
    let kind = ProviderKind::OpenaiCompatible;
    settings.provider == Some(kind)
        && set_by_hand(settings, kind).context_tokens.is_none()
        && answer(settings, kind, detected).is_some_and(|found| {
            matches!(
                found.source,
                Some(Source::Ollama | Source::LmStudio | Source::LlamaCpp)
            )
        })
}

/// The values `kind`'s adapter decides itself, which no setting changes:
/// Claude on the plan keeps to no schema (AD-22), and both Claude adapters
/// stream.
pub fn fixed(kind: ProviderKind) -> Capabilities {
    match kind {
        ProviderKind::Anthropic => acw_gateway::anthropic::FIXED,
        ProviderKind::ClaudeCode => claude_code::FIXED,
        ProviderKind::OpenaiCompatible => Capabilities::default(),
    }
}

/// What the user set by hand for the model `settings` give `kind`.
fn set_by_hand(settings: &ModelSettings, kind: ProviderKind) -> Capabilities {
    settings
        .capabilities(kind)
        .get(settings.model(kind))
        .copied()
        .map(Capabilities::from)
        .unwrap_or_default()
}

/// What detection found for the model `settings` give `kind`, if it
/// answered.
fn detection<'a>(
    settings: &ModelSettings,
    kind: ProviderKind,
    detected: &'a [Detected],
) -> Option<&'a Detected> {
    let key = ModelKey::of(settings, kind);
    detected.iter().find(|d| d.key == key)
}

/// What detection found for the model `settings` give `kind`, unless it
/// failed.
fn answer<'a>(
    settings: &ModelSettings,
    kind: ProviderKind,
    detected: &'a [Detected],
) -> Option<&'a Detection> {
    detection(settings, kind, detected).and_then(|d| d.result.as_ref().ok())
}

/// What the model `settings` give `kind` can do: the adapter's fixed
/// values, over what the user set by hand, over what detection found
/// (F-302).
pub fn capabilities(
    settings: &ModelSettings,
    kind: ProviderKind,
    detected: &[Detected],
) -> Capabilities {
    let found = answer(settings, kind, detected)
        .map(|d| d.found)
        .unwrap_or_default();
    fixed(kind).or(set_by_hand(settings, kind)).or(found)
}

/// What the agent goes by for the model in use: what the app assumed
/// before detection while none is picked.
pub fn abilities(settings: &ModelSettings, detected: &[Detected]) -> Abilities {
    settings.provider.map_or_else(Abilities::default, |kind| {
        capabilities(settings, kind, detected).resolve()
    })
}

/// The capabilities of `kind`'s model for the settings; `None` while it
/// has none named.
fn capabilities_view(
    settings: &ModelSettings,
    kind: ProviderKind,
    detected: &[Detected],
) -> Option<CapabilitiesView> {
    let model = settings.model(kind);
    if model.is_empty() {
        return None;
    }
    let fixed = fixed(kind);
    let set = set_by_hand(settings, kind);
    let answer = detection(settings, kind, detected);
    let found = answer
        .and_then(|d| d.result.as_ref().ok())
        .map(|d| d.found)
        .unwrap_or_default();
    let resolved = fixed.or(set).or(found).resolve();
    let values = CAPABILITIES
        .iter()
        .map(|&name| CapabilityView {
            name,
            value: ability_of(&resolved, name),
            origin: if value_of(&fixed, name).is_some() {
                "fixed"
            } else if value_of(&set, name).is_some() {
                "set"
            } else if value_of(&found, name).is_some() {
                "detected"
            } else {
                "assumed"
            },
            detected: value_of(&found, name),
        })
        .collect();
    Some(CapabilitiesView {
        model: model.to_string(),
        values,
        detected: answer.is_some_and(|d| d.result.is_ok()),
        source: answer
            .and_then(|d| d.result.as_ref().ok())
            .and_then(|d| d.source)
            .map(acw_gateway::Source::name),
        error: answer.and_then(|d| d.result.clone().err()),
    })
}

/// `settings` with the capability `name` of `provider`'s model set by hand
/// to `value`, or back to detection with `None` (F-302). A value the
/// adapter decides itself cannot be set.
pub fn set_capability(
    settings: &ModelSettings,
    provider: &str,
    name: &str,
    value: Option<CapabilityValue>,
) -> Result<ModelSettings, Failure> {
    let kind = ProviderKind::named(provider).ok_or_else(|| {
        Failure::new(
            "model_invalid",
            format!("\"{provider}\" is not a provider the app has an adapter for"),
        )
    })?;
    let model = settings.model(kind).to_string();
    if model.is_empty() {
        return Err(Failure::new("model_invalid", "name the model first"));
    }
    if !CAPABILITIES.contains(&name) {
        return Err(Failure::new(
            "model_invalid",
            format!("\"{name}\" is not a capability the app knows"),
        ));
    }
    if value_of(&fixed(kind), name).is_some() {
        return Err(Failure::new(
            "model_invalid",
            format!("the adapter decides \"{name}\" itself"),
        ));
    }
    let mut set = settings
        .capabilities(kind)
        .get(&model)
        .copied()
        .unwrap_or_default();
    let flag = |value: Option<CapabilityValue>| match value {
        None => Ok(None),
        Some(CapabilityValue::Flag(flag)) => Ok(Some(flag)),
        Some(CapabilityValue::Tokens(_)) => Err(Failure::new(
            "model_invalid",
            format!("\"{name}\" is yes or no"),
        )),
    };
    let tokens = |value: Option<CapabilityValue>| match value {
        None => Ok(None),
        Some(CapabilityValue::Tokens(0)) | Some(CapabilityValue::Flag(_)) => Err(Failure::new(
            "model_invalid",
            format!("\"{name}\" is a number of tokens, 1 or more"),
        )),
        Some(CapabilityValue::Tokens(tokens)) => Ok(Some(tokens)),
    };
    match name {
        "tools" => set.tools = flag(value)?,
        "images" => set.images = flag(value)?,
        "structured_output" => set.structured_output = flag(value)?,
        "streaming" => set.streaming = flag(value)?,
        "thinking" => set.thinking = flag(value)?,
        "context_tokens" => set.context_tokens = tokens(value)?,
        _ => set.output_tokens = tokens(value)?,
    }
    let mut chosen = settings.clone();
    let all = chosen.capabilities_mut(kind);
    if set == CapabilitySettings::default() {
        all.remove(&model);
    } else {
        all.insert(model, set);
    }
    Ok(chosen)
}

/// Detects what the model `settings` give `kind` can do: the Anthropic
/// adapter asks the Models API through `net`, with the key from
/// `keychain` where there is one; the OpenAI-compatible adapter asks its
/// server; Claude on the plan goes by the app's list and asks nothing
/// (F-302).
pub async fn detect(
    settings: &ModelSettings,
    kind: ProviderKind,
    net: Option<Arc<Net>>,
    keychain: Option<Keychain>,
) -> Result<Detection, Failure> {
    ask(settings, kind, net, keychain, false).await
}

/// As [`detect`], for a model about to be used: a server that says the
/// context window only of a loaded model loads it first (F-307). That may
/// take as long as a reply.
pub async fn load(
    settings: &ModelSettings,
    kind: ProviderKind,
    net: Option<Arc<Net>>,
    keychain: Option<Keychain>,
) -> Result<Detection, Failure> {
    ask(settings, kind, net, keychain, true).await
}

async fn ask(
    settings: &ModelSettings,
    kind: ProviderKind,
    net: Option<Arc<Net>>,
    keychain: Option<Keychain>,
    load: bool,
) -> Result<Detection, Failure> {
    let failure = |err: GatewayError| Failure::new(err.code(), err.to_string());
    let model = checked_model(settings.model(kind))?;
    if kind == ProviderKind::ClaudeCode {
        return Ok(claude_code::detect(&model));
    }
    let net = net.ok_or_else(|| {
        Failure::new(
            "network_client",
            "nothing can go online in this session, so no model can be asked",
        )
    })?;
    let keys = keychain.map_or_else(
        || Keys::none(kind.name()),
        |keychain| Keys::new(keychain, kind.name()),
    );
    match kind {
        ProviderKind::Anthropic => Anthropic::new(net, keys, &model)
            .detect()
            .await
            .map_err(failure),
        ProviderKind::ClaudeCode | ProviderKind::OpenaiCompatible => {
            let base_url = checked_base_url(&settings.openai_compatible.base_url)?;
            let server = OpenAiCompatible::new(net, keys, &base_url, &model);
            let answer = if load {
                server.load().await
            } else {
                server.detect().await
            };
            answer.map_err(failure)
        }
    }
}

/// A model the menu offers: its id and the name it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ModelChoice {
    pub id: &'static str,
    pub label: &'static str,
    /// Anthropic keeps its requests and replies for 30 days, unless it
    /// approved the organization to use the model without that. The settings
    /// say so.
    pub retained: bool,
}

/// What the app knows of the user's Claude Code (F-313).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClaudeCodeFound {
    /// Whether the app looked for it yet.
    pub looked: bool,
    /// Where it is, once found.
    pub program: Option<PathBuf>,
    /// What it said when last asked, or why asking failed.
    pub status: Option<Result<Status, Failure>>,
}

/// The models the server at `base_url` offered when last asked, or why it
/// did not answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub base_url: String,
    pub models: Result<ModelList, Failure>,
}

/// Where the app looks for Claude Code: [`claude_code::find`], or a test's
/// stand-in.
pub type Finder = Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>;

impl Default for ModelsView {
    fn default() -> Self {
        view(
            &ModelSettings::default(),
            None,
            &ClaudeCodeFound::default(),
            &[],
            &[],
        )
    }
}

/// The slice for `settings`, with why the model is not connected, what the
/// app knows of Claude Code, what the local server offered and what
/// detection found.
pub fn view(
    settings: &ModelSettings,
    error: Option<&Failure>,
    claude_code: &ClaudeCodeFound,
    found: &[Found],
    detected: &[Detected],
) -> ModelsView {
    let (version, signed_in, check_error) = match &claude_code.status {
        Some(Ok(status)) => (Some(status.version.clone()), status.signed_in, None),
        Some(Err(err)) => (None, None, Some(err.clone())),
        None => (None, None, None),
    };
    let base_url = &settings.openai_compatible.base_url;
    ModelsView {
        provider: settings.provider.map(ProviderKind::name),
        anthropic: AnthropicView {
            model: settings.anthropic.model.clone(),
            capabilities: capabilities_view(settings, ProviderKind::Anthropic, detected),
        },
        claude_code: ClaudeCodeView {
            model: settings.claude_code.model.clone(),
            capabilities: capabilities_view(settings, ProviderKind::ClaudeCode, detected),
            looked: claude_code.looked,
            found: claude_code.program.is_some(),
            version,
            signed_in,
            error: check_error,
        },
        openai_compatible: OpenAiView {
            base_url: base_url.clone(),
            model: settings.openai_compatible.model.clone(),
            capabilities: capabilities_view(settings, ProviderKind::OpenaiCompatible, detected),
            local: acw_net::endpoint(base_url).is_ok_and(|e| e.this_computer),
            found: found
                .iter()
                .map(|found| match &found.models {
                    Ok(list) => FoundView {
                        base_url: found.base_url.clone(),
                        models: list.names.clone(),
                        total: list.total,
                        error: None,
                    },
                    Err(err) => FoundView {
                        base_url: found.base_url.clone(),
                        models: Vec::new(),
                        total: 0,
                        error: Some(err.clone()),
                    },
                })
                .collect(),
        },
        claude_models: acw_gateway::anthropic::MODELS
            .iter()
            .map(|&(id, label)| ModelChoice {
                id,
                label,
                retained: acw_gateway::anthropic::retained(id),
            })
            .collect(),
        error: error.cloned(),
    }
}

/// `settings` with `provider` in use, reaching `model`, and `base_url` for
/// the OpenAI-compatible adapter. The other adapter keeps its settings.
pub fn choose(
    settings: &ModelSettings,
    provider: &str,
    model: &str,
    base_url: Option<&str>,
) -> Result<ModelSettings, Failure> {
    let kind = ProviderKind::named(provider).ok_or_else(|| {
        Failure::new(
            "model_invalid",
            format!("\"{provider}\" is not a provider the app has an adapter for"),
        )
    })?;
    let model = checked_model(model)?;
    let mut chosen = settings.clone();
    chosen.provider = Some(kind);
    match kind {
        ProviderKind::Anthropic => chosen.anthropic.model = model,
        ProviderKind::ClaudeCode => chosen.claude_code.model = model,
        ProviderKind::OpenaiCompatible => {
            let base_url = base_url.ok_or_else(|| {
                Failure::new(
                    "model_invalid",
                    "the OpenAI-compatible adapter needs an address",
                )
            })?;
            chosen.openai_compatible.base_url = checked_base_url(base_url)?;
            chosen.openai_compatible.model = model;
        }
    }
    Ok(chosen)
}

/// A model's name: 1 to 256 characters, without spaces or control
/// characters, not starting with a dash, such as `claude-opus-5-5`,
/// `qwen3:8b` or `anthropic/claude-opus-5-5`.
pub(crate) fn checked_model(model: &str) -> Result<String, Failure> {
    let model = model.trim();
    if model.is_empty() {
        return Err(Failure::new("model_invalid", "name the model"));
    }
    // Claude Code takes the name on its command line, where it would read
    // as an option.
    if model.starts_with('-') {
        return Err(Failure::new(
            "model_invalid",
            "a model's name does not start with a dash",
        ));
    }
    if model.chars().count() > MAX_MODEL_CHARS {
        return Err(Failure::new(
            "model_invalid",
            format!("a model's name has {MAX_MODEL_CHARS} characters at most"),
        ));
    }
    if model.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(Failure::new(
            "model_invalid",
            "a model's name has no spaces or control characters",
        ));
    }
    Ok(model.to_string())
}

/// An OpenAI-compatible server's address, such as
/// `http://localhost:11434/v1`.
pub fn checked_base_url(base_url: &str) -> Result<String, Failure> {
    OpenAiCompatible::check_base_url(base_url).map_err(|err| {
        let detail = match err {
            GatewayError::Setup(detail) => detail,
            other => other.to_string(),
        };
        Failure::new("model_invalid", detail)
    })
}

/// Where the app runs the user's Claude Code: the program, once found, and
/// the app's own folder it runs in (F-313).
#[derive(Debug, Clone, Copy)]
pub struct ClaudeCodePlace<'a> {
    /// Whether the app looked for the program yet.
    pub looked: bool,
    pub program: Option<&'a Path>,
    pub workdir: Option<&'a Path>,
}

/// The model `settings` pick, reached through `net` with keys from
/// `keychain`, or through the Claude Code at `place`; `None` while none is
/// picked. An OpenAI-compatible server streams unless its model's
/// capabilities, with what `detected` holds, say it does not (F-302).
pub fn connect(
    settings: &ModelSettings,
    detected: &[Detected],
    net: Option<&Arc<Net>>,
    keychain: &Keychain,
    place: ClaudeCodePlace<'_>,
) -> Result<Option<Arc<dyn Provider>>, Failure> {
    let Some(kind) = settings.provider else {
        return Ok(None);
    };
    let net = net.ok_or_else(|| {
        Failure::new(
            "network_client",
            "nothing can go online in this session, so no model can be reached",
        )
    })?;
    let keys = Keys::new(keychain.clone(), kind.name());
    let provider: Arc<dyn Provider> = match kind {
        ProviderKind::Anthropic => {
            let model = checked_model(&settings.anthropic.model)?;
            Arc::new(Anthropic::new(Arc::clone(net), keys, &model))
        }
        ProviderKind::ClaudeCode => {
            let model = checked_model(&settings.claude_code.model)?;
            let program = place.program.ok_or_else(|| {
                if place.looked {
                    not_found()
                } else {
                    Failure::new(
                        "model_setup",
                        "the app is still looking for Claude Code on this computer",
                    )
                }
            })?;
            let workdir = place.workdir.ok_or_else(|| {
                Failure::new(
                    "model_setup",
                    "the system gives the app no folder to run Claude Code in",
                )
            })?;
            Arc::new(ClaudeCode::new(
                Arc::clone(net),
                program.to_path_buf(),
                workdir.to_path_buf(),
                &model,
            ))
        }
        ProviderKind::OpenaiCompatible => {
            let openai = &settings.openai_compatible;
            let model = checked_model(&openai.model)?;
            let base_url = checked_base_url(&openai.base_url)?;
            let streaming = capabilities(settings, kind, detected).resolve().streaming;
            Arc::new(
                OpenAiCompatible::new(Arc::clone(net), keys, &base_url, &model)
                    .streaming(streaming),
            )
        }
    };
    Ok(Some(provider))
}

/// Why Claude on the user's plan cannot be used: Claude Code is not on
/// this computer.
pub fn not_found() -> Failure {
    Failure::new(
        "model_setup",
        "Claude Code is not on this computer. Install it from claude.com/code, \
         sign in with your Claude account, then check again",
    )
}

/// Looks for the user's Claude Code with `find`, on a blocking thread: a
/// search path entry on a network drive can keep it waiting (NF-05).
pub async fn locate_claude_code(find: Finder) -> Result<ClaudeCodeFound, Failure> {
    let program = tauri::async_runtime::spawn_blocking(move || find())
        .await
        .map_err(|err| Failure::new("io", err.to_string()))?;
    Ok(ClaudeCodeFound {
        looked: true,
        program,
        status: None,
    })
}

/// Looks for the user's Claude Code with `find` and asks it for its
/// version and whether it is signed in, in `workdir` (F-313). Local-only
/// mode leaves it unasked: the app runs no program that could go online
/// then (F-304).
pub async fn check_claude_code(
    local_only: bool,
    workdir: Option<PathBuf>,
    find: Finder,
) -> Result<ClaudeCodeFound, Failure> {
    let ClaudeCodeFound { program, .. } = locate_claude_code(find).await?;
    let status = match (&program, workdir) {
        (None, _) => None,
        (Some(_), _) if local_only => Some(Err(Failure::new(
            "local_only",
            "local-only mode is on, so the app does not ask Claude Code",
        ))),
        (Some(_), None) => Some(Err(Failure::new(
            "model_setup",
            "the system gives the app no folder to run Claude Code in",
        ))),
        (Some(program), Some(workdir)) => Some(
            claude_code::check(program, &workdir)
                .await
                .map_err(|err| Failure::new(err.code(), err.to_string())),
        ),
    };
    Ok(ClaudeCodeFound {
        looked: true,
        program,
        status,
    })
}

/// The models the OpenAI-compatible server at `base_url` offers, asked
/// through `net`. The key saved in `keychain` goes only to the address it
/// was saved with, `saved_base_url`: an address typed but not picked yet,
/// or mistyped, is asked without it (F-306, NF-13).
pub async fn discover(
    base_url: &str,
    saved_base_url: &str,
    net: Option<Arc<Net>>,
    keychain: Option<Keychain>,
) -> Result<ModelList, Failure> {
    let base_url = checked_base_url(base_url)?;
    let net = net.ok_or_else(|| {
        Failure::new(
            "network_client",
            "nothing can go online in this session, so no server can be asked",
        )
    })?;
    let keychain = keychain.ok_or_else(|| {
        Failure::new(
            "keychain_unavailable",
            "the app has not set up the keychain yet",
        )
    })?;
    let provider = ProviderKind::OpenaiCompatible.name();
    let saved = checked_base_url(saved_base_url).ok();
    let keys = if saved.as_deref() == Some(base_url.as_str()) {
        Keys::new(keychain, provider)
    } else {
        Keys::none(provider)
    };
    OpenAiCompatible::new(net, keys, &base_url, "")
        .models()
        .await
        .map_err(|err| Failure::new(err.code(), err.to_string()))
}

#[cfg(test)]
mod tests {
    use acw_net::keychain::testing::MemoryStore;

    use super::*;

    fn keychain() -> Keychain {
        Keychain::with_store(Arc::new(MemoryStore::default()))
    }

    fn net() -> Arc<Net> {
        Arc::new(Net::new(true, String::new).unwrap())
    }

    const NOWHERE: ClaudeCodePlace<'static> = ClaudeCodePlace {
        looked: true,
        program: None,
        workdir: None,
    };

    #[test]
    fn choosing_an_adapter_keeps_the_other_one_s_settings() {
        let start = ModelSettings::default();
        let local = choose(
            &start,
            "openai_compatible",
            " qwen3:8b ",
            Some("http://localhost:11434/v1/"),
        )
        .unwrap();
        assert_eq!(local.provider, Some(ProviderKind::OpenaiCompatible));
        assert_eq!(local.openai_compatible.model, "qwen3:8b");
        assert_eq!(
            local.openai_compatible.base_url,
            "http://localhost:11434/v1"
        );
        let cloud = choose(&local, "anthropic", "claude-opus-5-5", None).unwrap();
        assert_eq!(cloud.provider, Some(ProviderKind::Anthropic));
        assert_eq!(cloud.anthropic.model, "claude-opus-5-5");
        assert_eq!(cloud.openai_compatible, local.openai_compatible);
        assert_eq!(
            view(&cloud, None, &ClaudeCodeFound::default(), &[], &[]).provider,
            Some("anthropic"),
            "the slice names the adapter as the keychain does"
        );
        let plan = choose(&cloud, "claude_code", "claude-haiku-5-5", None).unwrap();
        assert_eq!(plan.provider, Some(ProviderKind::ClaudeCode));
        assert_eq!(plan.claude_code.model, "claude-haiku-5-5");
        assert_eq!(plan.anthropic, cloud.anthropic);
    }

    #[test]
    fn a_choice_that_cannot_work_is_refused_and_changes_nothing() {
        let start = ModelSettings::default();
        for (provider, model, base_url) in [
            ("ollama", "qwen3:8b", None),
            ("anthropic", "", None),
            ("anthropic", "claude opus", None),
            ("claude_code", "--help", None),
            ("openai_compatible", "qwen3:8b", None),
            ("openai_compatible", "qwen3:8b", Some("localhost:11434")),
            (
                "openai_compatible",
                "qwen3:8b",
                Some("https://u:p@example.com/v1"),
            ),
        ] {
            let refused = choose(&start, provider, model, base_url).unwrap_err();
            assert_eq!(
                refused.code, "model_invalid",
                "{provider} {model} {base_url:?}"
            );
        }
        let address = choose(
            &start,
            "openai_compatible",
            "qwen3:8b",
            Some("localhost:11434"),
        );
        assert_eq!(
            address.unwrap_err().detail,
            "localhost:11434 is not an http or https address with a host"
        );
        let long = "m".repeat(MAX_MODEL_CHARS + 1);
        assert!(choose(&start, "anthropic", &long, None).is_err());
    }

    #[test]
    fn the_picked_model_connects_through_the_guard() {
        let keychain = keychain();
        let mut settings = ModelSettings::default();
        assert!(
            connect(&settings, &[], Some(&net()), &keychain, NOWHERE)
                .unwrap()
                .is_none()
        );
        settings.provider = Some(ProviderKind::Anthropic);
        let model = connect(&settings, &[], Some(&net()), &keychain, NOWHERE)
            .unwrap()
            .unwrap();
        assert_eq!(model.model(), "claude-sonnet-5-5");
        // Without the guard nothing can go online.
        assert_eq!(
            connect(&settings, &[], None, &keychain, NOWHERE)
                .err()
                .map(|f| f.code),
            Some("network_client")
        );
        // A local adapter without a model's name is not connected.
        settings.provider = Some(ProviderKind::OpenaiCompatible);
        assert_eq!(
            connect(&settings, &[], Some(&net()), &keychain, NOWHERE)
                .err()
                .map(|f| f.code),
            Some("model_invalid")
        );
        settings.openai_compatible.model = "qwen3:8b".into();
        let local = connect(&settings, &[], Some(&net()), &keychain, NOWHERE)
            .unwrap()
            .unwrap();
        assert_eq!(local.model(), "qwen3:8b");
    }

    #[test]
    fn claude_on_the_plan_connects_once_claude_code_is_found() {
        let keychain = keychain();
        let settings = choose(
            &ModelSettings::default(),
            "claude_code",
            "claude-opus-5-5",
            None,
        )
        .unwrap();
        let missing = connect(&settings, &[], Some(&net()), &keychain, NOWHERE)
            .err()
            .unwrap();
        assert_eq!(missing, not_found());
        let looking = ClaudeCodePlace {
            looked: false,
            ..NOWHERE
        };
        let unknown = connect(&settings, &[], Some(&net()), &keychain, looking)
            .err()
            .unwrap();
        assert_ne!(unknown, not_found(), "not missing before the app looked");
        assert!(unknown.detail.contains("still looking"));
        let program = PathBuf::from("/opt/claude");
        let workdir = PathBuf::from("/settings/claude-code");
        let no_folder = ClaudeCodePlace {
            looked: true,
            program: Some(&program),
            workdir: None,
        };
        assert_eq!(
            connect(&settings, &[], Some(&net()), &keychain, no_folder)
                .err()
                .map(|f| f.code),
            Some("model_setup")
        );
        let place = ClaudeCodePlace {
            looked: true,
            program: Some(&program),
            workdir: Some(&workdir),
        };
        let model = connect(&settings, &[], Some(&net()), &keychain, place)
            .unwrap()
            .unwrap();
        assert_eq!(model.model(), "claude-opus-5-5");
    }

    #[test]
    fn the_slice_says_what_the_app_knows_of_claude_code_and_the_local_server() {
        let settings = ModelSettings::default();
        let fresh = view(&settings, None, &ClaudeCodeFound::default(), &[], &[]);
        assert!(!fresh.claude_code.looked);
        assert!(!fresh.claude_code.found);
        assert_eq!(fresh.claude_code.signed_in, None);
        assert!(fresh.openai_compatible.local);
        assert!(fresh.openai_compatible.found.is_empty());
        assert_eq!(
            fresh.claude_models[0].id,
            acw_gateway::anthropic::DEFAULT_MODEL
        );
        assert_eq!(fresh.claude_models[0].label, "Sonnet 5.5");

        let signed_in = ClaudeCodeFound {
            looked: true,
            program: Some(PathBuf::from("/opt/claude")),
            status: Some(Ok(Status {
                version: "2.1.353 (Claude Code)".into(),
                signed_in: Some(true),
            })),
        };
        let found = Found {
            base_url: "http://localhost:11434/v1".into(),
            models: Ok(ModelList {
                names: vec!["qwen3-vl:8b".into()],
                total: 140,
            }),
        };
        let known = view(
            &settings,
            None,
            &signed_in,
            std::slice::from_ref(&found),
            &[],
        );
        assert!(known.claude_code.looked);
        assert!(known.claude_code.found);
        assert_eq!(
            known.claude_code.version.as_deref(),
            Some("2.1.353 (Claude Code)")
        );
        assert_eq!(known.claude_code.signed_in, Some(true));
        assert_eq!(
            known.openai_compatible.found[0].models,
            vec!["qwen3-vl:8b".to_string()]
        );
        assert_eq!(known.openai_compatible.found[0].total, 140);

        let failed = ClaudeCodeFound {
            looked: true,
            program: Some(PathBuf::from("/opt/claude")),
            status: Some(Err(Failure::new("model_setup", "it broke"))),
        };
        let unanswered = Found {
            base_url: "http://localhost:11434/v1".into(),
            models: Err(Failure::new("model_unreachable", "nothing there")),
        };
        let mut remote = settings.clone();
        remote.openai_compatible.base_url = "https://openrouter.ai/api/v1".into();
        let broken = view(&remote, None, &failed, &[unanswered, found], &[]);
        assert_eq!(broken.claude_code.error.unwrap().detail, "it broke");
        assert!(!broken.openai_compatible.local);
        assert_eq!(broken.openai_compatible.found.len(), 2);
        let found = broken.openai_compatible.found[0].clone();
        assert!(found.models.is_empty());
        assert_eq!(found.error.unwrap().code, "model_unreachable");
    }

    #[test]
    fn each_capability_says_where_its_value_comes_from() {
        use CapabilityValue::{Flag, Tokens};
        use acw_gateway::{Detection, Source};

        let mut settings = ModelSettings::default();
        // No model named: no table.
        let fresh = view(&settings, None, &ClaudeCodeFound::default(), &[], &[]);
        assert!(fresh.openai_compatible.capabilities.is_none());
        // Before detection: what the app assumed, and the adapter's own.
        let plan = fresh.claude_code.capabilities.unwrap();
        assert_eq!(plan.model, "claude-sonnet-5-5");
        assert!(!plan.detected);
        let names: Vec<&str> = plan.values.iter().map(|v| v.name).collect();
        assert_eq!(names, CAPABILITIES);
        let by_name = |view: &CapabilitiesView, name: &str| {
            let value = view.values.iter().find(|v| v.name == name).unwrap();
            (value.value, value.origin, value.detected)
        };
        assert_eq!(by_name(&plan, "tools"), (Some(Flag(true)), "assumed", None));
        assert_eq!(
            by_name(&plan, "structured_output"),
            (Some(Flag(false)), "fixed", None)
        );
        assert_eq!(
            by_name(&plan, "images"),
            (Some(Flag(true)), "assumed", None)
        );
        assert_eq!(by_name(&plan, "context_tokens"), (None, "assumed", None));

        settings.provider = Some(ProviderKind::OpenaiCompatible);
        settings.openai_compatible.model = "qwen3-vl:8b".into();
        let detected = [
            Detected {
                key: ModelKey::of(&settings, ProviderKind::OpenaiCompatible),
                result: Ok(Detection {
                    found: Capabilities {
                        images: Some(true),
                        thinking: Some(true),
                        context_tokens: Some(8_192),
                        ..Capabilities::default()
                    },
                    source: Some(Source::Ollama),
                }),
            },
            Detected {
                key: ModelKey::of(&settings, ProviderKind::Anthropic),
                result: Err(Failure::new("model_refused", "no such model")),
            },
            Detected {
                key: ModelKey::of(&settings, ProviderKind::ClaudeCode),
                result: Ok(claude_code::detect("claude-sonnet-5-5")),
            },
        ];
        let settings = set_capability(
            &settings,
            "openai_compatible",
            "context_tokens",
            Some(Tokens(16_384)),
        )
        .unwrap();
        let seen = view(&settings, None, &ClaudeCodeFound::default(), &[], &detected);
        let local = seen.openai_compatible.capabilities.unwrap();
        assert!(local.detected);
        assert_eq!(local.source, Some("ollama"));
        assert_eq!(
            by_name(&local, "images"),
            (Some(Flag(true)), "detected", Some(Flag(true)))
        );
        assert_eq!(
            by_name(&local, "context_tokens"),
            (Some(Tokens(16_384)), "set", Some(Tokens(8_192)))
        );
        assert_eq!(
            by_name(&local, "tools"),
            (Some(Flag(true)), "assumed", None)
        );
        let cloud = seen.anthropic.capabilities.unwrap();
        assert!(!cloud.detected);
        assert_eq!(cloud.error.unwrap().code, "model_refused");
        let plan = seen.claude_code.capabilities.unwrap();
        assert_eq!(plan.source, Some("claude_list"));
        assert_eq!(
            by_name(&plan, "context_tokens"),
            (Some(Tokens(1_000_000)), "detected", Some(Tokens(1_000_000)))
        );

        // The agent goes by the model in use.
        let abilities = abilities(&settings, &detected);
        assert!(abilities.thinking);
        assert_eq!(abilities.context_tokens, Some(16_384));
        assert_eq!(
            super::abilities(&ModelSettings::default(), &detected),
            Abilities::default()
        );
    }

    #[test]
    fn a_number_from_the_window_is_checked_as_a_number_of_tokens() {
        let mut settings = ModelSettings::default();
        settings.openai_compatible.model = "qwen3:8b".into();
        let sent = |text: &str| -> CapabilityInput { serde_json::from_str(text).unwrap() };
        let set = |name: &str, text: &str| {
            set_capability(
                &settings,
                "openai_compatible",
                name,
                Some(sent(text).value()),
            )
        };
        let refused = |name: &str, text: &str| set(name, text).unwrap_err().detail;
        for wrong in ["0", "1.5", "-3", "4294967296"] {
            assert_eq!(
                refused("context_tokens", wrong),
                "\"context_tokens\" is a number of tokens, 1 or more",
                "{wrong}"
            );
        }
        assert_eq!(refused("tools", "1.5"), "\"tools\" is yes or no");
        assert_eq!(
            refused("output_tokens", "true"),
            "\"output_tokens\" is a number of tokens, 1 or more"
        );
        let kept = set("context_tokens", "8192").unwrap();
        assert_eq!(
            kept.openai_compatible.capabilities["qwen3:8b"].context_tokens,
            Some(8192)
        );
        let kept = set("tools", "false").unwrap();
        assert_eq!(
            kept.openai_compatible.capabilities["qwen3:8b"].tools,
            Some(false)
        );
    }

    #[test]
    fn a_capability_set_by_hand_is_checked_and_can_go_back_to_detection() {
        use CapabilityValue::{Flag, Tokens};

        let mut settings = ModelSettings::default();
        let refused = |settings: &ModelSettings, provider, name, value| {
            set_capability(settings, provider, name, value)
                .unwrap_err()
                .detail
        };
        // No model named yet.
        assert_eq!(
            refused(&settings, "openai_compatible", "images", Some(Flag(false))),
            "name the model first"
        );
        settings.openai_compatible.model = "qwen2.5:7b".into();
        assert!(refused(&settings, "ollama", "images", None).contains("not a provider"));
        assert!(
            refused(&settings, "openai_compatible", "vision", None).contains("not a capability")
        );
        assert!(
            refused(&settings, "openai_compatible", "images", Some(Tokens(1)))
                .contains("yes or no")
        );
        for wrong in [Tokens(0), Flag(true)] {
            assert!(
                refused(
                    &settings,
                    "openai_compatible",
                    "context_tokens",
                    Some(wrong)
                )
                .contains("1 or more")
            );
        }
        // What the adapter decides itself (AD-22).
        assert!(
            refused(
                &settings,
                "claude_code",
                "structured_output",
                Some(Flag(true))
            )
            .contains("decides")
        );
        assert!(
            refused(&settings, "anthropic", "streaming", Some(Flag(false))).contains("decides")
        );

        let set =
            set_capability(&settings, "openai_compatible", "images", Some(Flag(false))).unwrap();
        assert_eq!(
            set.capabilities(ProviderKind::OpenaiCompatible)["qwen2.5:7b"].images,
            Some(false)
        );
        let set =
            set_capability(&set, "anthropic", "context_tokens", Some(Tokens(200_000))).unwrap();
        assert_eq!(
            set.capabilities(ProviderKind::Anthropic)["claude-sonnet-5-5"].context_tokens,
            Some(200_000)
        );
        // Back to detection: nothing set leaves no entry.
        let back = set_capability(&set, "openai_compatible", "images", None).unwrap();
        assert!(back.capabilities(ProviderKind::OpenaiCompatible).is_empty());
        assert_eq!(back.anthropic, set.anthropic);
    }

    #[test]
    fn detection_asks_the_adapter_of_the_model() {
        let mut settings = ModelSettings::default();
        // Claude on the plan goes by the app's list: no program, no
        // network.
        let plan =
            tauri::async_runtime::block_on(detect(&settings, ProviderKind::ClaudeCode, None, None))
                .unwrap();
        assert_eq!(plan.source, Some(acw_gateway::Source::ClaudeList));
        assert_eq!(plan.found.tools, Some(true), "over the app's server");
        // The others need the guard.
        let offline =
            tauri::async_runtime::block_on(detect(&settings, ProviderKind::Anthropic, None, None));
        assert_eq!(offline.unwrap_err().code, "network_client");
        // Without a key, the Anthropic adapter goes by the list too.
        let listed = tauri::async_runtime::block_on(detect(
            &settings,
            ProviderKind::Anthropic,
            Some(net()),
            Some(keychain()),
        ))
        .unwrap();
        assert_eq!(listed.source, Some(acw_gateway::Source::ClaudeList));
        // A server local-only mode keeps out (F-304).
        settings.openai_compatible.base_url = "https://openrouter.ai/api/v1".into();
        settings.openai_compatible.model = "qwen/qwen3-8b".into();
        let remote = tauri::async_runtime::block_on(detect(
            &settings,
            ProviderKind::OpenaiCompatible,
            Some(net()),
            Some(keychain()),
        ));
        assert_eq!(remote.unwrap_err().code, "model_unreachable");
    }

    #[test]
    fn local_only_mode_asks_no_program() {
        let program = PathBuf::from("/opt/claude");
        let here = program.clone();
        let found = tauri::async_runtime::block_on(check_claude_code(
            true,
            Some(PathBuf::from("/nowhere")),
            Arc::new(move || Some(here.clone())),
        ))
        .unwrap();
        assert_eq!(found.program, Some(program));
        assert_eq!(found.status.unwrap().unwrap_err().code, "local_only");
        let nowhere = tauri::async_runtime::block_on(check_claude_code(
            false,
            Some(PathBuf::from("/nowhere")),
            Arc::new(|| None),
        ))
        .unwrap();
        assert!(nowhere.looked);
        assert_eq!((nowhere.program, nowhere.status), (None, None));
    }

    #[test]
    fn a_server_that_cannot_be_asked_says_why() {
        let ask = |base_url: &'static str, net: Option<Arc<Net>>| {
            tauri::async_runtime::block_on(discover(base_url, base_url, net, Some(keychain())))
                .unwrap_err()
        };
        assert_eq!(ask("localhost:11434", Some(net())).code, "model_invalid");
        assert_eq!(
            ask("http://localhost:11434/v1", None).code,
            "network_client"
        );
        // Local-only mode keeps a remote server unasked (F-304).
        assert_eq!(
            ask("https://openrouter.ai/api/v1", Some(net())).code,
            "model_unreachable"
        );
    }
}
