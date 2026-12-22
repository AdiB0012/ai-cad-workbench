//! The window shows only the app's own page (F-810, NF-17).
//!
//! A remote page in the window would load past `acw-net`, so local-only
//! mode would not stop it and the connection log would not list it
//! (AD-08). The UI holds no link and opens no page, and its content
//! security policy blocks remote scripts; this guard refuses a navigation
//! all the same, whatever starts it. A new window is refused by Tauri's
//! default for a configured window (`onNewWindow` is `deny`), which
//! `tests/window_config.rs` holds.

use tauri::plugin::TauriPlugin;
use tauri::{Config, Manager, Runtime, Url};

/// What the guard leaves in the app's state when the app starts with it,
/// so a test can see that the app was built with the guard.
#[derive(Debug, Clone, Copy)]
pub struct Guarded;

/// The plugin that asks [`allowed`] before each navigation of a webview.
pub fn guard<R: Runtime>() -> TauriPlugin<R> {
    tauri::plugin::Builder::new("navigation-guard")
        .setup(|app, _| {
            app.manage(Guarded);
            Ok(())
        })
        .on_navigation(|webview, url| {
            let allowed = allowed(url, &page(webview.config()));
            if !allowed {
                // The scheme and host only: a path or query may hold anything.
                crate::report!(
                    "the window did not open {}://{}: it shows only the app's own page",
                    url.scheme(),
                    url.host_str().unwrap_or_default()
                );
            }
            allowed
        })
        .build()
}

/// The origin of the app's own page under `config`, as Tauri serves it
/// (see [`crate::mesh::page_origin`]).
pub fn page(config: &Config) -> String {
    let dev = config
        .build
        .dev_url
        .as_ref()
        .map(|url| url.origin().ascii_serialization());
    let https = config
        .app
        .windows
        .first()
        .is_some_and(|w| w.use_https_scheme);
    crate::mesh::page_origin(dev.as_deref(), https, tauri::is_dev())
}

/// Whether the window may show `url`: a page of the app's own origin
/// `page` (see [`crate::mesh::page_origin`]), or the empty page a webview
/// starts on.
pub fn allowed(url: &Url, page: &str) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    // `tauri://localhost` has an opaque origin, so compare its parts.
    Url::parse(page).is_ok_and(|page| {
        url.scheme() == page.scheme()
            && url.host_str() == page.host_str()
            && url.port_or_known_default() == page.port_or_known_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        Url::parse(text).unwrap()
    }

    #[test]
    fn the_app_s_own_page_shows() {
        for (page, at) in [
            ("tauri://localhost", "tauri://localhost/"),
            ("tauri://localhost", "tauri://localhost/index.html#settings"),
            ("http://tauri.localhost", "http://tauri.localhost/"),
            (
                "https://tauri.localhost",
                "https://tauri.localhost/assets/x.js",
            ),
            ("http://localhost:5173", "http://localhost:5173/"),
        ] {
            assert!(allowed(&url(at), page), "{at} on {page}");
        }
        assert!(allowed(&url("about:blank"), "tauri://localhost"));
    }

    #[test]
    fn any_other_page_is_refused() {
        for (page, at) in [
            ("tauri://localhost", "https://example.com/"),
            ("tauri://localhost", "tauri://example.com/"),
            ("tauri://localhost", "file:///etc/passwd"),
            ("tauri://localhost", "data:text/html,<p>hi</p>"),
            ("tauri://localhost", "javascript:alert(1)"),
            ("http://tauri.localhost", "https://tauri.localhost/"),
            (
                "http://tauri.localhost",
                "http://tauri.localhost.example.com/",
            ),
            ("http://tauri.localhost", "http://user@evil.example/"),
            ("http://localhost:5173", "http://localhost:5174/"),
            ("http://localhost:5173", "http://127.0.0.1:5173/"),
        ] {
            assert!(!allowed(&url(at), page), "{at} on {page}");
        }
    }
}
