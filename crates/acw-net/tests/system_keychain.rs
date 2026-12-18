//! The real OS keychain (F-306). These tests change the keychain of the
//! user who runs them, so they run only when asked:
//!
//! ```text
//! cargo test -p acw-net --test system_keychain -- --ignored
//! ```
//!
//! On Linux they need a running Secret Service, for example GNOME Keyring
//! under `dbus-run-session`.

use acw_net::{Keychain, Secret};

/// A provider's name no real provider has, so the test never touches a
/// real key.
const PROVIDER: &str = "acw_keychain_test";

#[test]
#[ignore = "changes the OS keychain of the user who runs it"]
fn a_key_goes_into_the_os_keychain_and_comes_back() {
    let keys = Keychain::system();
    keys.remove(PROVIDER).unwrap();
    assert!(!keys.has(PROVIDER).unwrap());
    assert_eq!(keys.read(PROVIDER).unwrap(), None);

    let key = Secret::new("sk-test-0123456789abcdefghijklmnopqrstuvwxyz").unwrap();
    keys.save(PROVIDER, &key).unwrap();
    assert!(keys.has(PROVIDER).unwrap());
    // A second keychain reads what the first saved: the key is in the
    // system's store, not in this process.
    assert_eq!(Keychain::system().read(PROVIDER).unwrap(), Some(key));

    let other = Secret::new("sk-test-replaced-0123456789").unwrap();
    keys.save(PROVIDER, &other).unwrap();
    assert_eq!(keys.read(PROVIDER).unwrap(), Some(other));

    keys.remove(PROVIDER).unwrap();
    assert!(!keys.has(PROVIDER).unwrap());
    keys.remove(PROVIDER).unwrap();
}

/// The app calls the keychain from the async runtime's blocking threads.
#[test]
#[ignore = "changes the OS keychain of the user who runs it"]
fn the_keychain_answers_on_a_blocking_thread_of_the_runtime() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let provider = "acw_keychain_test_runtime";
    let found = runtime.block_on(async move {
        tokio::task::spawn_blocking(move || {
            let keys = Keychain::system();
            let key = Secret::new("sk-test-runtime-0123456789abcdef").unwrap();
            keys.save(provider, &key).unwrap();
            let found = keys.read(provider).unwrap();
            keys.remove(provider).unwrap();
            found == Some(key)
        })
        .await
        .unwrap()
    });
    assert!(found);
}
