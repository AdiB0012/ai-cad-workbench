//! What the command line starts the runner with: the worker's Python, the
//! folder of the run, and the model with its key from the environment.

use std::path::PathBuf;
use std::sync::Arc;

use acw_app::clock;
use acw_app::evaluation::harness::{self, Harness, Subject, Window};
use acw_app::models::choose;
use acw_app::settings::ModelSettings;
use acw_app::turn::Halt;
use acw_net::{Keychain, Net, Secret};

use crate::Error;
use crate::models::{ANTHROPIC_KEY_VAR, MemoryKeys, ModelSpec, OPENAI_KEY_VAR, PromptCache, play};

/// Where the runner finds keys and folders.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The worker's Python, as `ACW_PYTHON` names it for a debug build.
    pub python: PathBuf,
    /// The run's folder: the projects, transcripts and app folders go in
    /// it.
    pub out: PathBuf,
    pub model: ModelSpec,
    pub window: Window,
    /// Whether the model gets pictures of what it built, as the switch in
    /// the app's Settings says (F-206).
    pub pictures: bool,
    /// The Anthropic key, for `anthropic:` models.
    pub anthropic_key: Option<String>,
    /// A key for an OpenAI-compatible server that takes one.
    pub openai_key: Option<String>,
}

impl Setup {
    /// Starts the worker and the app's workbench in `out`, and connects the
    /// model.
    pub fn start(&self) -> Result<Harness, Error> {
        let net = Net::new(false, clock::now)
            .map_err(|e| Error::Setup(format!("the network client did not start: {e}")))?;
        Harness::start(harness::Setup {
            python: self.python.clone(),
            hidden_env: [ANTHROPIC_KEY_VAR, OPENAI_KEY_VAR]
                .map(str::to_string)
                .to_vec(),
            out: self.out.clone(),
            subject: self.subject()?,
            net: Arc::new(net),
            window: self.window,
            pictures: self.pictures,
            halt: Halt::default(),
            on_reply: None,
        })
    }

    /// The model as the app's settings would name it.
    fn subject(&self) -> Result<Subject, Error> {
        if self.model == ModelSpec::Reference {
            return Ok(Subject::Played(play(&Arc::<PromptCache>::default())));
        }
        let keychain = Keychain::with_store(Arc::new(MemoryKeys::default()));
        let (key, base_url) = match &self.model {
            ModelSpec::Anthropic { .. } if self.anthropic_key.is_none() => {
                return Err(Error::Setup(format!(
                    "no key for {}: set {ANTHROPIC_KEY_VAR}",
                    self.model.provider()
                )));
            }
            ModelSpec::Anthropic { .. } => (&self.anthropic_key, None),
            ModelSpec::OpenaiCompatible { base_url, .. } => {
                (&self.openai_key, Some(base_url.as_str()))
            }
            ModelSpec::ClaudeCode { .. } | ModelSpec::Reference => (&None, None),
        };
        let provider = self.model.provider();
        if let Some(key) = key {
            Secret::new(key)
                .and_then(|secret| keychain.save(provider, &secret))
                .map_err(|e| Error::Setup(format!("the {provider} key: {e}")))?;
        }
        let models = choose(
            &ModelSettings::default(),
            provider,
            self.model.model(),
            base_url,
        )
        .map_err(|f| Error::Setup(format!("the model did not connect: {}", f.detail)))?;
        Ok(Subject::Model {
            models: Box::new(models),
            keychain,
        })
    }
}
