//! What the app writes to its standard streams (NF-13).
//!
//! Every line passes the redaction filter of the action log
//! ([`acw_tools::log::redact_text`]), so a credential-shaped word in an
//! error message never reaches a terminal or a captured log. A provider's
//! own key is already replaced in the gateway's errors. Clippy refuses the
//! standard print macros in this crate (`crates/acw-app/clippy.toml`), so
//! no line goes past the filter; [`report!`](crate::report!) takes their
//! place.
//!
//! The release app on Windows has no standard error to read, so once
//! [`keep`] has been called each line and each panic also goes to the app's
//! error log, for a problem report (NF-16).

use std::backtrace::{Backtrace, BacktraceStatus};
use std::io::Write;
use std::panic::PanicHookInfo;
use std::sync::{PoisonError, RwLock};

use acw_tools::log::redact_text;

use crate::problems::Problems;
use crate::scrub::unquoted;

/// The error log of the running app. A command-line check, a test and the
/// evaluation runner have none.
static KEPT: RwLock<Option<Problems>> = RwLock::new(None);

/// From here on, what the app reports goes to `problems` too.
pub fn keep(problems: Problems) {
    *KEPT.write().unwrap_or_else(PoisonError::into_inner) = Some(problems);
}

/// Hands the app's error log to `tell`. It never waits: a panic may come
/// while [`keep`] runs.
fn kept(tell: impl FnOnce(&Problems)) {
    if let Ok(kept) = KEPT.try_read()
        && let Some(problems) = kept.as_ref()
    {
        tell(problems);
    }
}

/// Writes `text` to standard error as one redacted line, and to the app's
/// error log. The release app on Windows may have no standard error, so a
/// failed write is ignored.
pub fn line(text: &str) {
    print(text);
    kept(|problems| problems.error(&unquoted(text)));
}

fn print(text: &str) {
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
/// when `RUST_BACKTRACE` asks for one, the backtrace. The app's error log
/// always gets the backtrace.
pub fn redact_panics() {
    std::panic::set_hook(Box::new(|info| {
        let (place, message) = panicked(info);
        let mut text = format!("{place}\n{message}");
        let backtrace = Backtrace::capture();
        if backtrace.status() == BacktraceStatus::Captured {
            text.push_str(&format!("\nstack backtrace:\n{backtrace}"));
        }
        print(&text);
        kept(|problems| {
            let frames = own_frames(&Backtrace::force_capture().to_string());
            problems.crash(&format!("{place}\n{}\n{frames}", unquoted(&message)));
        });
    }));
}

/// Where the panic of `info` happened, as the standard hook writes it, and
/// its message, before redaction.
fn panicked(info: &PanicHookInfo<'_>) -> (String, String) {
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
    (format!("thread '{name}' panicked{place}:"), message)
}

/// The frames of a panic's backtrace that belong to the program: without
/// those that raise the panic and those that start the thread.
fn own_frames(backtrace: &str) -> String {
    let lines: Vec<&str> = backtrace.lines().collect();
    // A frame is a line with its function, and with debug information one
    // more with its place: "at crates/...".
    let is_place = |line: &str| line.trim_start().starts_with("at ");
    let mut start = lines
        .iter()
        .rposition(|line| line.contains("core::panicking::") || line.contains("begin_unwind"))
        .map_or(0, |last| last + 1);
    while lines.get(start).is_some_and(|line| is_place(line)) {
        start += 1;
    }
    let end = lines[start..]
        .iter()
        .position(|line| line.contains("__rust_begin_short_backtrace"))
        .map_or(lines.len(), |frames| start + frames);
    lines[start..end].join("\n")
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
                let (place, message) = panicked(info);
                *sink.lock().unwrap() = redact_text(&format!("{place}\n{message}"));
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

    #[test]
    fn a_backtrace_keeps_the_program_s_frames() {
        let frames = [
            "   3: __rustc::rust_begin_unwind",
            "             at /rustc/abc/library/std/src/panicking.rs:689:5",
            "   4: core::panicking::panic_fmt",
            "             at /rustc/abc/library/core/src/panicking.rs:80:14",
            "   5: acw_app::turn::settle",
            "             at ./crates/acw-app/src/turn.rs:88:9",
            "   6: acw_app::commands::chat_send",
            "   7: std::sys::backtrace::__rust_begin_short_backtrace",
            "   8: std::thread::spawn",
        ];
        assert_eq!(own_frames(&frames.join("\n")), frames[4..7].join("\n"));
        assert_eq!(own_frames("disabled backtrace"), "disabled backtrace");
        // The real thing names this test.
        let here = own_frames(&Backtrace::force_capture().to_string());
        assert!(here.contains("a_backtrace_keeps"), "{here}");
    }
}
