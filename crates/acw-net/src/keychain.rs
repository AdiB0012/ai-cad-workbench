//! API keys in the OS keychain, and nowhere else (F-306, NF-13, AD-21).
//!
//! A key is saved, read and removed through the system's own store:
//! Windows Credential Manager on Windows, and the Secret Service (GNOME
//! Keyring, KWallet) on Linux. macOS follows in R2. There is no fallback
//! to a file: on a system without a keychain, saving a key fails and says
//! why.
//!
//! A key is read at the moment of use (docs/architecture.md, "Security and
//! privacy"); nothing here keeps a copy. A [`Secret`] never prints its
//! value, and no [`NetError`] carries one.
//!
//! Every call may wait on the keychain, which can ask the user to unlock
//! it. Call it from a blocking thread, never from the async runtime.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use zeroize::Zeroizing;

use crate::NetError;

/// The service name the app's keys are filed under in the keychain.
pub const SERVICE: &str = "AI CAD Workbench";

/// The most characters a key may have. Windows Credential Manager holds
/// 2560 bytes of UTF-16, and provider keys are far shorter.
pub const MAX_KEY_CHARS: usize = 1024;

/// The account of the ways into the app's MCP servers ([`Session`]).
const SESSION: &str = "mcp-session";

/// The most ways in it holds: one for each window of the app, and those of
/// a window that crashed, until newer ones push them out.
const MAX_SESSIONS: usize = 4;

/// The most characters a provider's name may have.
const MAX_PROVIDER_CHARS: usize = 64;

/// An API key. Its value never shows in `Debug` output, and this copy is
/// wiped when it is dropped. Copies outside the app's own code, such as
/// the window's request buffer or the keychain library's, are not.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// A key as the user typed or pasted it. Surrounding whitespace, such
    /// as the line break a paste brings, is taken off. A key is 1 to
    /// [`MAX_KEY_CHARS`] visible ASCII characters, without spaces.
    pub fn new(text: &str) -> Result<Self, NetError> {
        let key = text.trim();
        if key.is_empty() {
            return Err(NetError::KeyInvalid("the key is empty".into()));
        }
        if key.chars().count() > MAX_KEY_CHARS {
            return Err(NetError::KeyInvalid(format!(
                "a key has {MAX_KEY_CHARS} characters at most"
            )));
        }
        if !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err(NetError::KeyInvalid(
                "a key holds visible ASCII characters only, without spaces".into(),
            ));
        }
        Ok(Self(Zeroizing::new(key.to_string())))
    }

    /// As [`Secret::new`], and wipes `text` once it is read: for a key
    /// that came in from the window.
    pub fn take(text: String) -> Result<Self, NetError> {
        let text = Zeroizing::new(text);
        Self::new(&text)
    }

    /// The key itself, to put into a request header at the moment of use.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Where keys are kept: the OS keychain, or memory in tests. An account
/// names one key; [`Keychain`] checks it before a store sees it.
pub trait KeyStore: Send + Sync {
    fn set(&self, account: &str, key: &Secret) -> Result<(), NetError>;
    /// The key, or `None` when none is saved.
    fn get(&self, account: &str) -> Result<Option<Secret>, NetError>;
    /// Whether a key is saved, without reading it.
    fn has(&self, account: &str) -> Result<bool, NetError>;
    /// Removes the key. Removing a key that is not there is no error.
    fn delete(&self, account: &str) -> Result<(), NetError>;
}

/// The API keys of the model providers, one per provider (F-306).
#[derive(Clone)]
pub struct Keychain {
    store: Arc<dyn KeyStore>,
}

impl fmt::Debug for Keychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keychain")
    }
}

impl Keychain {
    /// The system's keychain. Nothing is opened until the first call, so
    /// a keychain that starts later in the session still works.
    pub fn system() -> Self {
        Self::with_store(Arc::new(SystemStore::default()))
    }

    /// Keys kept in `store`.
    pub fn with_store(store: Arc<dyn KeyStore>) -> Self {
        Self { store }
    }

    /// Saves `key` as the provider's key, in place of any it had.
    pub fn save(&self, provider: &str, key: &Secret) -> Result<(), NetError> {
        self.store.set(&account(provider)?, key)
    }

    /// The provider's key, read now, or `None` when none is saved.
    pub fn read(&self, provider: &str) -> Result<Option<Secret>, NetError> {
        self.store.get(&account(provider)?)
    }

    /// Whether the provider has a key, without reading it.
    pub fn has(&self, provider: &str) -> Result<bool, NetError> {
        self.store.has(&account(provider)?)
    }

    /// Removes the provider's key, if it has one.
    pub fn remove(&self, provider: &str) -> Result<(), NetError> {
        self.store.delete(&account(provider)?)
    }

    /// Files the way into an MCP server that runs from now on (F-310), in
    /// front of those of the app's other windows.
    pub fn save_session(&self, session: &Session) -> Result<(), NetError> {
        let mut ways = self.sessions()?;
        ways.retain(|way| way.port != session.port);
        ways.insert(0, session.clone());
        ways.truncate(MAX_SESSIONS);
        self.keep_sessions(&ways)
    }

    /// The ways into the app's MCP servers, the newest first. The window of
    /// one that crashed did not take its way out, so nobody may answer there.
    pub fn sessions(&self) -> Result<Vec<Session>, NetError> {
        let Some(text) = self.store.get(SESSION)? else {
            return Ok(Vec::new());
        };
        // Nothing but the app writes here: what has another shape is no way.
        let way = |text: &str| {
            let (port, token) = text.split_once(':')?;
            Some(Session {
                port: port.parse().ok()?,
                token: Secret::new(token).ok()?,
            })
        };
        Ok(text.expose().split(',').filter_map(way).collect())
    }

    /// Takes out the way into the server on `port`, which has ended.
    pub fn forget_session(&self, port: u16) -> Result<(), NetError> {
        let mut ways = self.sessions()?;
        ways.retain(|way| way.port != port);
        if ways.is_empty() {
            self.store.delete(SESSION)
        } else {
            self.keep_sessions(&ways)
        }
    }

    fn keep_sessions(&self, ways: &[Session]) -> Result<(), NetError> {
        let mut text = Zeroizing::new(String::new());
        for way in ways {
            if !text.is_empty() {
                text.push(',');
            }
            text.push_str(&way.port.to_string());
            text.push(':');
            text.push_str(way.token.expose());
        }
        self.store.set(SESSION, &Secret::new(&text)?)
    }
}

/// The way into the app's MCP server while it runs (F-310, NF-15): its port
/// on this computer, and the token it asks for. The app keeps it where only
/// this user's programs read it, so that its own `--mcp` start finds the
/// app's window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub port: u16,
    pub token: Secret,
}

/// The keychain account of a provider's key. A provider's name is 1 to 64
/// characters of a-z, 0-9 and `_`, starting with a letter.
fn account(provider: &str) -> Result<String, NetError> {
    let ok = provider.len() <= MAX_PROVIDER_CHARS
        && provider.starts_with(|c: char| c.is_ascii_lowercase())
        && provider
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(format!("api-key/{provider}"))
    } else {
        Err(NetError::KeyInvalid(format!(
            "\"{provider}\" is not a provider's name"
        )))
    }
}

/// The OS keychain, through keyring-core and the system's store crate.
///
/// The store opens at the first call and is kept: on Linux it is a D-Bus
/// connection and a Secret Service session. A call that fails drops it,
/// so the next call opens it again, as after a keyring daemon restarted.
/// One call runs at a time: Windows Credential Manager does not promise
/// that two threads can use one credential at once.
#[derive(Default)]
struct SystemStore {
    store: Mutex<Option<Arc<keyring_core::CredentialStore>>>,
}

impl SystemStore {
    /// Runs `op` on the entry for `account`, one call at a time.
    fn with_entry<T>(
        &self,
        account: &str,
        op: impl FnOnce(&keyring_core::Entry) -> Result<T, NetError>,
    ) -> Result<T, NetError> {
        let mut open = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let store = match &*open {
            Some(store) => store.clone(),
            None => {
                let store = system_store()?;
                *open = Some(store.clone());
                store
            }
        };
        let answer = entry(&store, account).and_then(|entry| op(&entry));
        if answer.is_err() {
            *open = None;
        }
        answer
    }
}

/// The entry for `account`. On Windows the key stays on this computer:
/// the store's default would let it roam to other computers of a domain.
fn entry(
    store: &Arc<keyring_core::CredentialStore>,
    account: &str,
) -> Result<keyring_core::Entry, NetError> {
    #[cfg(target_os = "windows")]
    let entry = keyring_core::Entry::new_in_store_with_modifiers(
        store,
        SERVICE,
        account,
        &std::collections::HashMap::from([("persistence", "Local")]),
    );
    #[cfg(not(target_os = "windows"))]
    let entry = keyring_core::Entry::new_in_store(store, SERVICE, account);
    entry.map_err(from_keyring)
}

impl KeyStore for SystemStore {
    fn set(&self, account: &str, key: &Secret) -> Result<(), NetError> {
        self.with_entry(account, |entry| {
            entry.set_password(key.expose()).map_err(from_keyring)
        })
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, NetError> {
        self.with_entry(account, |entry| match entry.get_password() {
            Ok(text) => {
                let text = Zeroizing::new(text);
                Secret::new(&text).map(Some).map_err(|_| {
                    NetError::KeychainFailed(
                        "the saved key has the wrong shape; save it again".into(),
                    )
                })
            }
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(err) => Err(from_keyring(err)),
        })
    }

    fn has(&self, account: &str) -> Result<bool, NetError> {
        self.with_entry(account, |entry| match entry.get_credential() {
            Ok(_) => Ok(true),
            Err(keyring_core::Error::NoEntry) => Ok(false),
            Err(err) => Err(from_keyring(err)),
        })
    }

    fn delete(&self, account: &str) -> Result<(), NetError> {
        self.with_entry(account, |entry| match entry.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(err) => Err(from_keyring(err)),
        })
    }
}

#[cfg(target_os = "windows")]
fn system_store() -> Result<Arc<keyring_core::CredentialStore>, NetError> {
    let store: Arc<keyring_core::CredentialStore> =
        windows_native_keyring_store::Store::new().map_err(unavailable)?;
    Ok(store)
}

#[cfg(target_os = "linux")]
fn system_store() -> Result<Arc<keyring_core::CredentialStore>, NetError> {
    let store: Arc<keyring_core::CredentialStore> =
        zbus_secret_service_keyring_store::Store::new().map_err(unavailable)?;
    Ok(store)
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
fn system_store() -> Result<Arc<keyring_core::CredentialStore>, NetError> {
    Err(NetError::KeychainUnavailable(
        "this system's keychain is not supported yet".into(),
    ))
}

/// A store that could not be opened: the system offers no keychain.
#[cfg(any(target_os = "windows", target_os = "linux"))]
fn unavailable(err: keyring_core::Error) -> NetError {
    match from_keyring(err) {
        NetError::KeychainFailed(detail) => NetError::KeychainUnavailable(detail),
        other => other,
    }
}

/// The keychain's error, without the bytes some variants carry: those can
/// be a key.
fn from_keyring(err: keyring_core::Error) -> NetError {
    use keyring_core::Error as E;
    match err {
        E::NoStorageAccess(e) => NetError::KeychainLocked(e.to_string()),
        E::PlatformFailure(e) => NetError::KeychainFailed(e.to_string()),
        E::NoEntry => NetError::KeychainFailed("no key is saved".into()),
        E::BadEncoding(_) | E::BadDataFormat(..) => {
            NetError::KeychainFailed("the saved key cannot be read; save it again".into())
        }
        E::BadStoreFormat(d) => NetError::KeychainFailed(d),
        E::TooLong(name, limit) => NetError::KeyInvalid(format!(
            "the keychain takes at most {limit} characters for the {name}"
        )),
        E::Invalid(name, why) => NetError::KeyInvalid(format!("{name} {why}")),
        E::Ambiguous(_) => NetError::KeychainFailed(
            "the keychain holds more than one key for this provider".into(),
        ),
        E::NoDefaultStore | E::NotSupportedByStore(_) => {
            NetError::KeychainUnavailable("the keychain cannot do this".into())
        }
        _ => NetError::KeychainFailed("the keychain answered with an unknown error".into()),
    }
}

/// Keys in memory, for tests: the same rules as the keychain, without one.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use std::collections::BTreeMap;
    use std::sync::{Mutex, PoisonError};

    use super::{KeyStore, NetError, Secret};

    /// Keys in memory. `fail` makes every call fail with that error.
    #[derive(Default)]
    pub struct MemoryStore {
        keys: Mutex<BTreeMap<String, Secret>>,
        fail: Mutex<Option<NetError>>,
    }

    impl MemoryStore {
        /// Every call from now on fails with `err`, or works again.
        pub fn fail_with(&self, err: Option<NetError>) {
            *self.fail.lock().unwrap_or_else(PoisonError::into_inner) = err;
        }

        fn check(&self) -> Result<(), NetError> {
            match &*self.fail.lock().unwrap_or_else(PoisonError::into_inner) {
                Some(err) => Err(err.clone()),
                None => Ok(()),
            }
        }

        fn keys(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Secret>> {
            self.keys.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    impl KeyStore for MemoryStore {
        fn set(&self, account: &str, key: &Secret) -> Result<(), NetError> {
            self.check()?;
            self.keys().insert(account.into(), key.clone());
            Ok(())
        }

        fn get(&self, account: &str) -> Result<Option<Secret>, NetError> {
            self.check()?;
            Ok(self.keys().get(account).cloned())
        }

        fn has(&self, account: &str) -> Result<bool, NetError> {
            self.check()?;
            Ok(self.keys().contains_key(account))
        }

        fn delete(&self, account: &str) -> Result<(), NetError> {
            self.check()?;
            self.keys().remove(account);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::MemoryStore;
    use super::*;

    const KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";

    #[test]
    fn a_key_is_saved_read_and_removed_per_provider() {
        let keys = Keychain::with_store(Arc::new(MemoryStore::default()));
        assert_eq!(keys.read("anthropic").unwrap(), None);
        assert!(!keys.has("anthropic").unwrap());
        keys.save("anthropic", &Secret::new(KEY).unwrap()).unwrap();
        assert!(keys.has("anthropic").unwrap());
        assert!(!keys.has("openai_compatible").unwrap());
        assert_eq!(keys.read("anthropic").unwrap().unwrap().expose(), KEY);
        keys.save("anthropic", &Secret::new("sk-other").unwrap())
            .unwrap();
        assert_eq!(
            keys.read("anthropic").unwrap().unwrap().expose(),
            "sk-other"
        );
        keys.remove("anthropic").unwrap();
        keys.remove("anthropic").unwrap();
        assert_eq!(keys.read("anthropic").unwrap(), None);
    }

    #[test]
    fn a_pasted_key_loses_its_line_break_and_a_bad_one_is_refused() {
        assert_eq!(Secret::new(&format!("  {KEY}\n")).unwrap().expose(), KEY);
        for bad in [
            "",
            " \n",
            "sk ant",
            "sk-\u{e4}",
            &"k".repeat(MAX_KEY_CHARS + 1),
        ] {
            let err = Secret::new(bad).unwrap_err();
            assert_eq!(err.code(), "key_invalid", "{bad:?}");
        }
        assert!(Secret::new(&"k".repeat(MAX_KEY_CHARS)).is_ok());
    }

    /// Two windows of the app each let programs in: when one closes, the
    /// other's way stays.
    #[test]
    fn the_way_into_a_server_is_kept_until_that_one_ends() {
        let keys = Keychain::with_store(Arc::new(MemoryStore::default()));
        let session = |port: u16| Session {
            port,
            token: Secret::new(&format!("token-of-{port}")).unwrap(),
        };
        let kept = || keys.sessions().unwrap();
        assert_eq!(kept(), []);
        keys.save_session(&session(4100)).unwrap();
        assert_eq!(kept(), [session(4100)]);
        assert!(!format!("{:?}", session(4100)).contains("token-of"));
        keys.save_session(&session(4200)).unwrap();
        assert_eq!(kept(), [session(4200), session(4100)]);
        keys.forget_session(4200).unwrap();
        assert_eq!(kept(), [session(4100)]);
        keys.forget_session(4100).unwrap();
        keys.forget_session(4100).unwrap();
        assert_eq!(kept(), []);
        assert!(!keys.store.has(SESSION).unwrap());
        // Those of windows that crashed go as newer ones come.
        for port in 1..=6 {
            keys.save_session(&session(port)).unwrap();
        }
        assert_eq!(kept(), [6, 5, 4, 3].map(session));
        keys.store
            .set(SESSION, &Secret::new("no-port,4100:token-of-4100").unwrap())
            .unwrap();
        assert_eq!(kept(), [session(4100)]);
        // No provider's key has its place.
        assert!(keys.read(SESSION).is_err());
    }

    #[test]
    fn a_provider_name_has_one_shape() {
        let keys = Keychain::with_store(Arc::new(MemoryStore::default()));
        let key = Secret::new(KEY).unwrap();
        for bad in ["", "Anthropic", "1st", "open-ai", "a/b", &"a".repeat(65)] {
            assert_eq!(
                keys.save(bad, &key).unwrap_err().code(),
                "key_invalid",
                "{bad}"
            );
            assert_eq!(keys.read(bad).unwrap_err().code(), "key_invalid", "{bad}");
        }
        assert!(keys.save(&"a".repeat(64), &key).is_ok());
        assert_eq!(
            account("openai_compatible").unwrap(),
            "api-key/openai_compatible"
        );
    }

    #[test]
    fn no_secret_shows_in_debug_output_or_in_an_error() {
        let key = Secret::new(KEY).unwrap();
        assert_eq!(format!("{key:?}"), "Secret([redacted])");
        assert!(!format!("{:?}", Some(key)).contains(KEY));
        // The keychain's own errors can carry the bytes of a key.
        let errors = [
            keyring_core::Error::BadEncoding(KEY.as_bytes().to_vec()),
            keyring_core::Error::BadDataFormat(
                KEY.as_bytes().to_vec(),
                Box::new(std::io::Error::other("bad")),
            ),
        ];
        for err in errors {
            let err = from_keyring(err);
            assert!(!err.to_string().contains(KEY));
            assert!(!format!("{err:?}").contains(KEY));
        }
        let shape = Secret::new("not ascii \u{e4}").unwrap_err();
        assert!(!shape.to_string().contains("\u{e4}"));
    }

    #[test]
    fn a_locked_or_missing_keychain_says_so() {
        let locked = from_keyring(keyring_core::Error::NoStorageAccess(Box::new(
            std::io::Error::other("locked"),
        )));
        assert_eq!(locked.code(), "keychain_locked");
        let store = Arc::new(MemoryStore::default());
        store.fail_with(Some(NetError::KeychainUnavailable(
            "no Secret Service".into(),
        )));
        let keys = Keychain::with_store(store);
        let err = keys
            .save("anthropic", &Secret::new(KEY).unwrap())
            .unwrap_err();
        assert_eq!(err.code(), "keychain_unavailable");
        assert_eq!(err.to_string(), "no keychain: no Secret Service");
    }
}
