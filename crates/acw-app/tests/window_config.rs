//! The main window's WebView2 arguments (F-304, AC-06). On Windows the
//! webview's own network service contacts Microsoft's services in the
//! background, even in local-only mode. These arguments turn that off. The
//! window needs none of it: it loads no remote resource (F-810).

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used)]

use serde_json::Value;

/// The arguments the main window must start WebView2 with. The first three
/// are wry's defaults, which an explicit value replaces. They are copied
/// from wry 0.58.2 (`src/webview2/mod.rs`): compare them again when wry is
/// upgraded.
const REQUIRED: [&str; 7] = [
    "msWebOOUI",
    "msPdfOOUI",
    "msSmartScreenProtection",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-domain-reliability",
    "--no-pings",
];

fn config() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tauri.conf.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn the_main_window_turns_off_the_webviews_background_traffic() {
    let config = config();
    let windows = config["app"]["windows"].as_array().unwrap();
    let main = windows.iter().find(|w| w["label"] == "main").unwrap();
    let args = main["additionalBrowserArgs"].as_str().unwrap();
    let words: Vec<&str> = args.split_whitespace().collect();
    // Chromium reads only the last `--disable-features`, so there must be one.
    let lists: Vec<&str> = words
        .iter()
        .filter_map(|w| w.strip_prefix("--disable-features="))
        .collect();
    assert_eq!(lists.len(), 1, "one --disable-features in {args:?}");
    let features: Vec<&str> = lists[0].split(',').collect();
    for wanted in REQUIRED {
        let found = if wanted.starts_with("--") {
            words.contains(&wanted)
        } else {
            features.contains(&wanted)
        };
        assert!(found, "{wanted} is missing from {args:?}");
    }
}

#[test]
fn every_window_starts_webview2_with_the_same_arguments() {
    // WebView2 refuses two windows with different arguments on one data
    // folder, and each window must keep the background traffic off.
    let config = config();
    let windows = config["app"]["windows"].as_array().unwrap();
    let first = &windows[0]["additionalBrowserArgs"];
    for window in windows {
        assert_eq!(
            &window["additionalBrowserArgs"], first,
            "{}",
            window["label"]
        );
    }
}

/// The browser's own keys would reload the page, print it or open the
/// developer tools, and lose what only the window holds. A debug build
/// turns them on again (`src/window.rs`).
#[test]
fn no_window_has_the_browsers_own_keys() {
    let config = config();
    for window in config["app"]["windows"].as_array().unwrap() {
        assert_eq!(
            window["browserAcceleratorKeys"], false,
            "{}",
            window["label"]
        );
    }
}

/// The app opens its window itself, at the place the settings keep. One
/// that Tauri opened from the configuration would come first, at its first
/// size, and `window::open` would then fail on the second of that name.
#[test]
fn the_window_waits_for_the_app_to_open_it() {
    let config = config();
    let windows = config["app"]["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 1, "`window::open` opens one window");
    assert_eq!(windows[0]["create"], false);
}

/// F-810, NF-17: no window opens another one. `window.open` would show a
/// page past `acw-net` and the connection log; Tauri refuses it for a
/// configured window unless `onNewWindow` allows it.
#[test]
fn no_window_opens_another() {
    let config = config();
    for window in config["app"]["windows"].as_array().unwrap() {
        let action = &window["onNewWindow"]["action"];
        assert!(
            window["onNewWindow"].is_null() || action == "deny",
            "{} opens new windows: {action}",
            window["label"]
        );
    }
}

/// NF-16: the app neither updates itself nor reports on its own: no
/// updater, and no plugin that sends anything.
#[test]
fn the_app_has_no_updater() {
    let config = config();
    assert!(
        config["plugins"]["updater"].is_null(),
        "{}",
        config["plugins"]
    );
    assert_ne!(config["bundle"]["createUpdaterArtifacts"], true);
}

/// F-810, NF-17: the app starts with the navigation guard, which refuses
/// every page but its own (`src/navigation.rs`). The mock runtime does not
/// navigate, so the test sees the guard by what it leaves at start, and
/// the page it lets through.
#[test]
fn the_app_starts_with_the_navigation_guard() {
    use std::time::Instant;
    use tauri::Manager;
    use tauri::test::{mock_builder, mock_context, noop_assets};

    let shell = acw_app::Shell::new(
        acw_app::Options::default(),
        acw_app::startup::StartClock::started_at(Instant::now()),
    );
    let app = acw_app::builder(mock_builder(), shell)
        .build(mock_context(noop_assets()))
        .unwrap();
    assert!(app.try_state::<acw_app::navigation::Guarded>().is_some());
    let page = acw_app::navigation::page(app.config());
    let own = format!("{page}/index.html").parse().unwrap();
    assert!(acw_app::navigation::allowed(&own, &page), "{page}");
    let remote = "https://example.com/".parse().unwrap();
    assert!(!acw_app::navigation::allowed(&remote, &page));
}
