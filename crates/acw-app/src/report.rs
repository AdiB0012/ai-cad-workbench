//! What the app writes to its standard streams (NF-13).
//!
//! Every line passes the redaction filter of the action log
//! ([`acw_tools::log::redact_text`]), so a credential-shaped word in an
//! error message never reaches a terminal or a captured log. A provider's
//! own key is already replaced in the gateway's errors. Clippy refuses the
//! standard print macros in this crate (`crates/acw-app/clippy.toml`), so
//! no line goes past the filter; [`report!`](crate::report!) takes their
//! place.

use std::backtrace::{Backtrace, BacktraceStatus};
use std::io::Write;
use std::panic::PanicHookInfo;

use acw_tools::log::redact_text;

/// Writes `text` to standard error as one redacted line. The release app on
/// Windows may have no standard error, so a failed write is ignored.
pub fn line(text: &str) {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", redact_text(text));
}

/// Writes `text` to standard output as one redacted line: the answer of a
/// command-line check, such as `--check-geometry`.
pub fn say(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{}", redact_text(text));
    let _ = out.flush();
}

/// Replaces the standard panic hook, which prints a panic's message as it
/// is, with one that prints it redacted, with the thread, the place and,
/// when `RUST_BACKTRACE` asks for one, the backtrace.
pub fn redact_panics() {
    std::panic::set_hook(Box::new(|info| line(&panic_text(info))));
}

/// What [`redact_panics`] prints for `info`, before redaction.
fn panic_text(info: &PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let message = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "Box<dyn Any>".to_string());
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("<unnamed>");
    let place = info
        .location()
        .map(|l| format!(" at {}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_default();
    let mut text = format!("thread '{name}' panicked{place}:\n{message}");
    let backtrace = Backtrace::capture();
    if backtrace.status() == BacktraceStatus::Captured {
        text.push_str(&format!("\nstack backtrace:\n{backtrace}"));
    }
    text
}

/// Formats its arguments as `eprintln!` does and writes them with
/// [`line`], redacted.
#[macro_export]
macro_rules! report {
    ($($arg:tt)*) => {
        $crate::report::line(&::std::format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const KEY: &str = "sk-ant-api03-Zq8xT4mK2pL9vR7nW3yB6cD1fG5hJ0sA";

    /// The panic hook is one for the whole process: one test swaps it at a
    /// time.
    static HOOK: Mutex<()> = Mutex::new(());

    /// Runs `f` on a thread named `name` and gives back what [`line`] would
    /// print for its panic. Other threads' panics go to the hook as it was.
    fn printed(name: &'static str, f: impl FnOnce() + Send + 'static) -> String {
        let _one = HOOK.lock().unwrap_or_else(|e| e.into_inner());
        let seen = Arc::new(Mutex::new(String::new()));
        let sink = Arc::clone(&seen);
        let before: Arc<dyn Fn(&PanicHookInfo<'_>) + Send + Sync> =
            Arc::from(std::panic::take_hook());
        let others = Arc::clone(&before);
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().name() == Some(name) {
                *sink.lock().unwrap() = redact_text(&panic_text(info));
            } else {
                others(info);
            }
        }));
        let caught = std::thread::Builder::new()
            .name(name.into())
            .spawn(f)
            .unwrap()
            .join();
        std::panic::set_hook(Box::new(move |info| before(info)));
        assert!(caught.is_err());
        seen.lock().unwrap().clone()
    }

    /// A panic whose message quotes a key prints the message without it.
    #[test]
    fn a_panic_message_is_redacted() {
        let text = printed("keys", || panic!("the provider refused {KEY}"));
        assert!(!text.contains(KEY), "{text}");
        assert!(text.starts_with("thread 'keys' panicked at "), "{text}");
        assert!(
            text.contains(":\nthe provider refused [redacted]"),
            "{text}"
        );
    }

    #[test]
    fn a_string_payload_is_its_message() {
        let text = printed("plate", || std::panic::panic_any(String::from("no plate")));
        assert!(text.contains(":\nno plate"), "{text}");
    }
}
