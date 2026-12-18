//! The model the assistant talks to, as the user picks it in the settings
//! (F-300, UC-08): one of the R1 adapters, reached through the egress guard,
//! with its key read from the keychain at the moment of use (F-306).

use std::sync::Arc;

use acw_gateway::{Anthropic, GatewayError, Keys, OpenAiCompatible, Provider};
use acw_net::{Keychain, Net};
use serde::Serialize;

use crate::settings::{ModelSettings, ProviderKind};
use crate::workbench::Failure;

/// The most characters a model's name may have.
const MAX_MODEL_CHARS: usize = 256;

/// The models slice: the adapter in use and what each one reaches, for the
/// settings. The chat slice names the connected model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelsView {
    /// `anthropic`, `openai_compatible`, or `None` until the user picks one.
    pub provider: Option<&'static str>,
    pub anthropic: AnthropicView,
    pub openai_compatible: OpenAiView,
    /// Why the picked model is not connected, until it is.
    pub error: Option<Failure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnthropicView {
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenAiView {
    pub base_url: String,
    pub model: String,
}

impl Default for ModelsView {
    fn default() -> Self {
        view(&ModelSettings::default(), None)
    }
}

/// The slice for `settings`, with why the model is not connected.
pub fn view(settings: &ModelSettings, error: Option<&Failure>) -> ModelsView {
    ModelsView {
        provider: settings.provider.map(ProviderKind::name),
        anthropic: AnthropicView {
            model: settings.anthropic.model.clone(),
        },
        openai_compatible: OpenAiView {
            base_url: settings.openai_compatible.base_url.clone(),
            model: settings.openai_compatible.model.clone(),
        },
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
/// characters, such as `claude-opus-5-5`, `qwen3:8b` or
/// `anthropic/claude-opus-5-5`.
fn checked_model(model: &str) -> Result<String, Failure> {
    let model = model.trim();
    if model.is_empty() {
        return Err(Failure::new("model_invalid", "name the model"));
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
fn checked_base_url(base_url: &str) -> Result<String, Failure> {
    OpenAiCompatible::check_base_url(base_url).map_err(|err| {
        let detail = match err {
            GatewayError::Setup(detail) => detail,
            other => other.to_string(),
        };
        Failure::new("model_invalid", detail)
    })
}

/// The model `settings` pick, reached through `net` with keys from
/// `keychain`; `None` while none is picked.
pub fn connect(
    settings: &ModelSettings,
    net: Option<&Arc<Net>>,
    keychain: &Keychain,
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
            view(&cloud, None).provider,
            Some("anthropic"),
            "the slice names the adapter as the keychain does"
        );
    }

    #[test]
    fn a_choice_that_cannot_work_is_refused_and_changes_nothing() {
        let start = ModelSettings::default();
        for (provider, model, base_url) in [
            ("ollama", "qwen3:8b", None),
            ("anthropic", "", None),
            ("anthropic", "claude opus", None),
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
            connect(&settings, Some(&net()), &keychain)
                .unwrap()
                .is_none()
        );
        settings.provider = Some(ProviderKind::Anthropic);
        let model = connect(&settings, Some(&net()), &keychain)
            .unwrap()
            .unwrap();
        assert_eq!(model.model(), "claude-opus-5-5");
        // Without the guard nothing can go online.
        assert_eq!(
            connect(&settings, None, &keychain).err().map(|f| f.code),
            Some("network_client")
        );
        // A local adapter without a model's name is not connected.
        settings.provider = Some(ProviderKind::OpenaiCompatible);
        assert_eq!(
            connect(&settings, Some(&net()), &keychain)
                .err()
                .map(|f| f.code),
            Some("model_invalid")
        );
        settings.openai_compatible.model = "qwen3:8b".into();
        let local = connect(&settings, Some(&net()), &keychain)
            .unwrap()
            .unwrap();
        assert_eq!(local.model(), "qwen3:8b");
    }
}
