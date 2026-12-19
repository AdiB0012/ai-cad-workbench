//! The model the assistant talks to, as the user picks it in the chat's
//! model menu or the settings (F-300, F-313, UC-08): one of the R1
//! adapters, reached through the egress guard, with its key read from the
//! keychain at the moment of use (F-306). Claude on the user's own plan
//! runs through their Claude Code and takes no key (AD-22).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use acw_gateway::claude_code::{self, Status};
use acw_gateway::openai::ModelList;
use acw_gateway::{Anthropic, ClaudeCode, GatewayError, Keys, OpenAiCompatible, Provider};
use acw_net::{Keychain, Net};
use serde::Serialize;

use crate::settings::{ModelSettings, ProviderKind};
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnthropicView {
    pub model: String,
}

/// The Claude subscription: the model, and what the app knows of the
/// user's Claude Code (F-313).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClaudeCodeView {
    pub model: String,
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

/// A model the menu offers: its id and the name it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ModelChoice {
    pub id: &'static str,
    pub label: &'static str,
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
        )
    }
}

/// The slice for `settings`, with why the model is not connected, what the
/// app knows of Claude Code and what the local server offered.
pub fn view(
    settings: &ModelSettings,
    error: Option<&Failure>,
    claude_code: &ClaudeCodeFound,
    found: &[Found],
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
        },
        claude_code: ClaudeCodeView {
            model: settings.claude_code.model.clone(),
            looked: claude_code.looked,
            found: claude_code.program.is_some(),
            version,
            signed_in,
            error: check_error,
        },
        openai_compatible: OpenAiView {
            base_url: base_url.clone(),
            model: settings.openai_compatible.model.clone(),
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
            .map(|&(id, label)| ModelChoice { id, label })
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
fn checked_model(model: &str) -> Result<String, Failure> {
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
/// picked.
pub fn connect(
    settings: &ModelSettings,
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
            Arc::new(OpenAiCompatible::new(
                Arc::clone(net),
                keys,
                &base_url,
                &model,
            ))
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
        let cloud = choose(&local, "anthropic", "claude-sonnet-5-5", None).unwrap();
        assert_eq!(cloud.provider, Some(ProviderKind::Anthropic));
        assert_eq!(cloud.anthropic.model, "claude-sonnet-5-5");
        assert_eq!(cloud.openai_compatible, local.openai_compatible);
        assert_eq!(
            view(&cloud, None, &ClaudeCodeFound::default(), &[]).provider,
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
            connect(&settings, Some(&net()), &keychain, NOWHERE)
                .unwrap()
                .is_none()
        );
        settings.provider = Some(ProviderKind::Anthropic);
        let model = connect(&settings, Some(&net()), &keychain, NOWHERE)
            .unwrap()
            .unwrap();
        assert_eq!(model.model(), "claude-opus-5-5");
        // Without the guard nothing can go online.
        assert_eq!(
            connect(&settings, None, &keychain, NOWHERE)
                .err()
                .map(|f| f.code),
            Some("network_client")
        );
        // A local adapter without a model's name is not connected.
        settings.provider = Some(ProviderKind::OpenaiCompatible);
        assert_eq!(
            connect(&settings, Some(&net()), &keychain, NOWHERE)
                .err()
                .map(|f| f.code),
            Some("model_invalid")
        );
        settings.openai_compatible.model = "qwen3:8b".into();
        let local = connect(&settings, Some(&net()), &keychain, NOWHERE)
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
            "claude-sonnet-5-5",
            None,
        )
        .unwrap();
        let missing = connect(&settings, Some(&net()), &keychain, NOWHERE)
            .err()
            .unwrap();
        assert_eq!(missing, not_found());
        let looking = ClaudeCodePlace {
            looked: false,
            ..NOWHERE
        };
        let unknown = connect(&settings, Some(&net()), &keychain, looking)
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
            connect(&settings, Some(&net()), &keychain, no_folder)
                .err()
                .map(|f| f.code),
            Some("model_setup")
        );
        let place = ClaudeCodePlace {
            looked: true,
            program: Some(&program),
            workdir: Some(&workdir),
        };
        let model = connect(&settings, Some(&net()), &keychain, place)
            .unwrap()
            .unwrap();
        assert_eq!(model.model(), "claude-sonnet-5-5");
    }

    #[test]
    fn the_slice_says_what_the_app_knows_of_claude_code_and_the_local_server() {
        let settings = ModelSettings::default();
        let fresh = view(&settings, None, &ClaudeCodeFound::default(), &[]);
        assert!(!fresh.claude_code.looked);
        assert!(!fresh.claude_code.found);
        assert_eq!(fresh.claude_code.signed_in, None);
        assert!(fresh.openai_compatible.local);
        assert!(fresh.openai_compatible.found.is_empty());
        assert_eq!(
            fresh.claude_models[0].id,
            acw_gateway::anthropic::DEFAULT_MODEL
        );
        assert_eq!(fresh.claude_models[0].label, "Opus 5.5");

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
        let known = view(&settings, None, &signed_in, std::slice::from_ref(&found));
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
        let broken = view(&remote, None, &failed, &[unanswered, found]);
        assert_eq!(broken.claude_code.error.unwrap().detail, "it broke");
        assert!(!broken.openai_compatible.local);
        assert_eq!(broken.openai_compatible.found.len(), 2);
        let found = broken.openai_compatible.found[0].clone();
        assert!(found.models.is_empty());
        assert_eq!(found.error.unwrap().code, "model_unreachable");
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
