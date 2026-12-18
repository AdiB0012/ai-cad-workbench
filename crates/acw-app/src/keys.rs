//! The providers' API keys as the window shows them (F-306). The keys
//! themselves live in the OS keychain, reached through `acw-net`; the
//! window learns only whether a provider has one, never the key.

use std::collections::BTreeMap;

use acw_net::{Keychain, NetError};
use serde::Serialize;

use crate::workbench::Failure;

/// The providers that take a key: the two R1 adapters (F-300).
pub const PROVIDERS: [&str; 2] = ["anthropic", "openai_compatible"];

/// The keys slice.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeysView {
    /// Each provider that takes a key, in [`PROVIDERS`] order.
    pub providers: Vec<KeyView>,
    /// Why the keychain did not answer the last time it was asked, until
    /// it does.
    pub error: Option<Failure>,
}

impl Default for KeysView {
    fn default() -> Self {
        view(&KeyStatus::default())
    }
}

/// One provider's key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyView {
    pub provider: String,
    /// Whether the keychain holds a key for it; `None` while that is not
    /// known, such as when the keychain did not answer.
    pub saved: Option<bool>,
}

/// What the app knows about the keys: never a key, only whether each
/// provider has one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeyStatus {
    pub saved: BTreeMap<String, bool>,
    pub error: Option<Failure>,
}

impl KeyStatus {
    /// Asks `keychain` which providers have a key, without reading one.
    /// Call it off the async runtime: the keychain may wait on the user.
    pub fn read(keychain: &Keychain) -> Self {
        let mut status = Self::default();
        for provider in PROVIDERS {
            match keychain.has(provider) {
                Ok(has) => {
                    status.saved.insert(provider.into(), has);
                }
                Err(err) => status.error = Some(failure(&err)),
            }
        }
        status
    }

    /// Takes in the answer to a save or a removal of `provider`'s key:
    /// `Ok(saved)` says whether the keychain now holds one.
    pub fn answered(&mut self, provider: &str, answer: &Result<bool, Failure>) {
        match answer {
            Ok(saved) => {
                self.saved.insert(provider.into(), *saved);
                self.error = None;
            }
            Err(err) => self.error = Some(err.clone()),
        }
    }
}

/// The slice for `status`.
pub fn view(status: &KeyStatus) -> KeysView {
    KeysView {
        providers: PROVIDERS
            .iter()
            .map(|p| KeyView {
                provider: (*p).into(),
                saved: status.saved.get(*p).copied(),
            })
            .collect(),
        error: status.error.clone(),
    }
}

/// Checks that `provider` takes a key.
pub fn known(provider: &str) -> Result<(), Failure> {
    if PROVIDERS.contains(&provider) {
        Ok(())
    } else {
        Err(Failure::new(
            "key_invalid",
            format!("\"{provider}\" is not a provider that takes a key"),
        ))
    }
}

/// The keychain's failure as the window names it. It never holds a key.
pub fn failure(err: &NetError) -> Failure {
    Failure::new(err.code(), err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slice_lists_each_provider_and_what_is_known_of_its_key() {
        let mut status = KeyStatus::default();
        assert_eq!(
            view(&status).providers,
            vec![
                KeyView {
                    provider: "anthropic".into(),
                    saved: None
                },
                KeyView {
                    provider: "openai_compatible".into(),
                    saved: None
                },
            ]
        );
        status.answered("anthropic", &Ok(true));
        assert_eq!(view(&status).providers[0].saved, Some(true));
        let locked = Failure::new("keychain_locked", "the keychain is locked: no");
        status.answered("anthropic", &Err(locked.clone()));
        assert_eq!(view(&status).error, Some(locked));
        // A failure keeps what was known.
        assert_eq!(view(&status).providers[0].saved, Some(true));
        status.answered("anthropic", &Ok(false));
        assert_eq!(view(&status).error, None);
        assert_eq!(view(&status).providers[0].saved, Some(false));
    }

    #[test]
    fn only_a_known_provider_takes_a_key() {
        assert!(known("anthropic").is_ok());
        assert_eq!(known("ollama").unwrap_err().code, "key_invalid");
    }
}
