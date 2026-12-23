//! What a line of the app's own logs and of a problem report may not hold
//! (NF-13, NF-16): a key, a password, a printer's code, a path with a user's
//! name in it, an address, or what somebody wrote.
//!
//! [`Scrub::text`] takes out what gives a person or an account away and
//! keeps what helps to find a bug: the message, the numbers, the names of
//! parts and tools, and the file and line in the code. It works on any text
//! and goes by the shape of things, so it takes out too much rather than
//! too little. Text that passed once passes again unchanged.
//!
//! [`unquoted`] takes out the sentences an error message quotes: a parser
//! or a model's provider may answer with a piece of the conversation.

use std::path::Path;
use std::sync::LazyLock;

use acw_tools::log::{REDACTED, redact_text};
use regex::{Captures, Match, Regex};

/// Stands for the folders of a path that was taken out.
const PATH: &str = "[path]";
/// Stands for a user's name.
const USER: &str = "[user]";
/// Stands for an e-mail address, or for a computer in a network.
const ADDRESS: &str = "[address]";
/// Stands for a sentence somebody wrote.
const TEXT: &str = "[text]";

/// A constant pattern, compiled on first use.
macro_rules! pattern {
    ($name:ident, $pattern:expr) => {
        // The pattern is a constant, and a test uses each one.
        #[allow(clippy::expect_used)]
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("a constant pattern"));
    };
}

// Keys of common services that the action log's filter does not know. There
// some would look like the id of a part; here that costs a word.
pattern!(
    SERVICE_KEY,
    r"\b(?:rk_live_|gho_|ghu_|ghs_|ghr_|glpat-|xox[abps]-|hf_|npm_|pypi-|AIza|AKIA)[A-Za-z0-9_-]{10,}|\beyJ[\w-]{10,}\.[\w-]{10,}(?:\.[\w-]*)?"
);
pattern!(
    PRIVATE_KEY,
    r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----.*?(?:-----END [A-Z ]*-----|$)"
);
// A header whose whole line is a secret. Its quotes may be escaped, as in
// JSON inside a string: the backslash stays with the quote.
pattern!(
    HEADER,
    r#"(?i)\b((?:proxy-)?authorization|(?:set-)?cookie)((?:\\*["'])?\s*[:=]\s*(?:\\*["'])?)[^"'\r\n]*[^"'\r\n\\]"#
);
pattern!(LOGIN_IN_URL, r#"(://)[^/\s@"']+@"#);
pattern!(QUERY_IN_URL, r#"([?&][\w.-]+=)[^&\s"'<>]+"#);
// A word that names a secret, in English or German, up to four words more,
// and the secret. What stands between them decides how sure this is.
pattern!(
    NAMED_SECRET,
    r#"(?i)\b((?:access|printer(?:'s)?|lan|pairing|zugangs|zugriffs|drucker|kopplungs)[ _-]?(?:access[ _-]?)?code|api[ _-]?(?:key|schl(?:ü|ue)ssel)|password|passwd|passphrase|passwort|kennwort|(?:client[ _-]?)?secret|(?:(?:access|auth|bearer|refresh|session|id)[ _-]?)?token|private[ _-]?key|serial(?:[ _-]?(?:number|no))?|seriennummer)\b((?:\\*["'`])?(?:\s+(?:[\p{L}']{1,12}|\w{1,4})\b){0,4}(?:\\*["'`])?\s*[:=]?\s*(?:\\*["'`])?)([^\s"'`,;(){}\[\]<>]*[^\s"'`,;(){}\[\]<>\\])"#
);

// How an absolute path starts: a drive or a computer in the network, both
// also behind `\\?\`, the root, or `~` for the user's own folder. What stands
// before it is no part of a word, of another path or of an expression.
pattern!(
    PATH_START,
    r#"(^|file://|[\s"'`(=\[,;:|<>{])([\\/]{2,8}[?.][\\/]{1,4}(?:UNC[\\/]+|[A-Za-z]:[\\/]+)?|/?[A-Za-z]:[\\/]+|\\{2,8}|/{1,2}|~[\\/]+)"#
);
// What follows it. A folder's name may hold spaces and apostrophes, but does
// not start or end with a space. The last name ends at a space here; see
// `rest_of_name`.
pattern!(
    FOLDERS,
    r#"^(?:[^\\/:*?"`<>|\s](?:[^\\/:*?"`<>|\r\n]*[^\\/:*?"`<>|\s])?[\\/]+)*[^\\/:*?"`<>|\s,;()]*"#
);
// What follows a `/` that divides: a number, a bracket, or a parameter's
// name with nothing below it.
pattern!(
    DIVISOR,
    r"^(?:\(|(?:\d[\d.]*|\.\d+|[a-z][a-z0-9_]*)(?:/[\d.]+)*(?:[^\w/\\]|$))"
);
/// More bytes than the start of a path has.
const START_LIMIT: usize = 24;
// How an error message goes on after a folder.
pattern!(
    AFTER_FOLDER,
    r"\s(?:is (?:not?|open|already|locked|busy)|has schema|holds no|(?:could|did|does|do) not|cannot|failed|exists|\(os error)\b"
);
// What is left of a home folder, such as in a web address.
pattern!(
    HOME_FOLDER,
    r#"(?i)([\\/](?:home|users|media|documents and settings)[\\/]+)(?:([^\\/\s"`:<>|][^\\/"`:<>|\r\n]{0,60})([\\/])|([^\\/\s"'`:<>|]+))"#
);

pattern!(EMAIL, r"[\w.+-]+@[\w-]+(?:\.[\w-]+)*\.[A-Za-z]{2,}\b");
pattern!(NUMBERS, r"\b\d+(?:\.\d+)+\b");
pattern!(
    COLONS,
    r"(?i)(?:\b[0-9a-f]{1,4}|:)(?::[0-9a-f]{0,4}){3,7}\b"
);
pattern!(HOST, r#"(://)([\w.-]+)"#);

pattern!(DOUBLE_QUOTED, r#""((?:[^"\\]|\\.)*)("|$)"#);
pattern!(TICKED, r"`([^`]*)(`|$)");
pattern!(SINGLE_QUOTED, r"(^|[\s(\[=:,])'([^']*)('|$)");

/// Files whose names say something about a bug and little about a person.
const FILE_ENDINGS: [&str; 30] = [
    "rs", "py", "pyd", "toml", "json", "jsonl", "lock", "log", "txt", "md", "3mf", "stl", "step",
    "stp", "js", "ts", "svelte", "css", "html", "exe", "dll", "so", "dylib", "pdb", "c", "cpp",
    "h", "db", "sqlite", "png",
];

/// Files of a program: their folders are the program's, not the user's.
const CODE_ENDINGS: [&str; 12] = [
    "rs", "py", "pyd", "js", "ts", "svelte", "dll", "so", "dylib", "c", "cpp", "h",
];

/// Folders below which the names are those of a program.
const CODE_FOLDERS: [&str; 7] = [
    "site-packages",
    "acw_geometry",
    "python3.12",
    "lib",
    "registry",
    "rustc",
    "crates",
];

/// Where a system keeps programs; no user's name is below these.
const SYSTEM: [&str; 12] = [
    "/usr/",
    "/lib/",
    "/lib64/",
    "/rustc/",
    "/proc/",
    "/dev/",
    "/v1/",
    "/api/",
    "c:/windows/",
    "c:/program files/",
    "c:/program files (x86)/",
    "/system/",
];

/// Takes out what a log or a report may not hold.
#[derive(Clone, Default)]
pub struct Scrub {
    /// The user's own folder and name, as this computer spells them.
    home: Option<Regex>,
    user: Option<Regex>,
    /// Saved keys, word for word: one without a known shape is found too.
    secrets: Vec<String>,
}

impl std::fmt::Debug for Scrub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scrub").finish_non_exhaustive()
    }
}

impl Scrub {
    /// For the user of this computer.
    pub fn system() -> Self {
        let user = ["USERNAME", "USER", "LOGNAME"]
            .iter()
            .find_map(|name| std::env::var(name).ok());
        Self::of(std::env::home_dir().as_deref(), user.as_deref())
    }

    /// For a user with this home folder and name.
    pub fn of(home: Option<&Path>, user: Option<&str>) -> Self {
        let folder = home.and_then(Path::file_name).map(|n| n.to_string_lossy());
        // Both names go: on Windows the folder's may be an older one.
        let mut names: Vec<String> = user
            .into_iter()
            .map(str::to_owned)
            .chain(folder.map(|n| n.into_owned()))
            .filter(|name| !name.is_empty())
            .map(|name| regex::escape(&name))
            .collect();
        names.dedup();
        Self {
            home: home.and_then(home_pattern),
            user: match names.join("|") {
                // Only next to a separator: a user may be called "max".
                names if !names.is_empty() => {
                    Regex::new(&format!(r"(?i)([\\/])(?:{names})\b|\b(?:{names})([\\/])")).ok()
                }
                _ => None,
            },
            secrets: Vec::new(),
        }
    }

    /// Also takes out `secret`, wherever it stands.
    pub fn add_secret(&mut self, secret: &str) {
        let secret = secret.trim();
        // Something shorter is no key, and would tear words apart.
        if secret.len() >= 6 {
            self.secrets.push(secret.to_owned());
            // The longest first: one may be a part of another.
            self.secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        }
    }

    /// `text` without what gives a person or an account away.
    pub fn text(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for secret in &self.secrets {
            text = text.replace(secret.as_str(), REDACTED);
        }
        let text = PRIVATE_KEY.replace_all(&text, REDACTED);
        let text = HEADER.replace_all(&text, format!("$1$2{REDACTED}"));
        let text = LOGIN_IN_URL.replace_all(&text, format!("$1{REDACTED}@"));
        let text = QUERY_IN_URL.replace_all(&text, format!("$1{REDACTED}"));
        let text = redact_text(&text);
        let text = SERVICE_KEY.replace_all(&text, REDACTED);
        let text = NAMED_SECRET.replace_all(&text, named_secret);
        let text = match &self.home {
            Some(home) => home.replace_all(&text, "${1}~"),
            None => text,
        };
        let text = without_paths(&text);
        let text = HOME_FOLDER.replace_all(&text, |found: &Captures<'_>| {
            let name = found.get(2).or(found.get(4)).map_or("", |m| m.as_str());
            match name {
                "Public" | "Shared" => found[0].to_owned(),
                _ => {
                    let end = found.get(3).map_or("", |m| m.as_str());
                    format!("{}{USER}{end}", &found[1])
                }
            }
        });
        let text = match &self.user {
            Some(user) => user.replace_all(&text, format!("${{1}}{USER}${{2}}")),
            None => text,
        };
        let text = EMAIL.replace_all(&text, ADDRESS);
        let text = NUMBERS.replace_all(&text, |found: &Captures<'_>| {
            if is_foreign_ipv4(&found[0]) {
                ADDRESS.to_owned()
            } else {
                found[0].to_owned()
            }
        });
        let text = COLONS.replace_all(&text, |found: &Captures<'_>| {
            let digits = found[0].bytes().any(|b| b.is_ascii_digit());
            if digits && &found[0] != "::1" {
                ADDRESS.to_owned()
            } else {
                found[0].to_owned()
            }
        });
        HOST.replace_all(&text, |found: &Captures<'_>| {
            if is_local_name(&found[2]) {
                format!("{}{ADDRESS}", &found[1])
            } else {
                found[0].to_owned()
            }
        })
        .into_owned()
    }
}

/// `text` without the sentences it quotes. A quoted id, number or path
/// stays: [`Scrub::text`] sees to the paths.
pub fn unquoted(text: &str) -> String {
    let text = DOUBLE_QUOTED.replace_all(text, |found: &Captures<'_>| {
        format!("\"{}{}", quoted(&found[1]), &found[2])
    });
    let text = TICKED.replace_all(&text, |found: &Captures<'_>| {
        format!("`{}{}", quoted(&found[1]), &found[2])
    });
    SINGLE_QUOTED
        .replace_all(&text, |found: &Captures<'_>| {
            format!("{}'{}{}", &found[1], quoted(&found[2]), &found[3])
        })
        .into_owned()
}

/// What stays of a quoted text: all of it when it is one plain word or a
/// path.
fn quoted(inner: &str) -> &str {
    let word = inner.len() <= 64
        && inner.is_ascii()
        && !inner.contains(char::is_whitespace)
        && !inner.contains('\\');
    let path = !inner.contains('\n')
        && PATH_START.captures(inner).is_some_and(|found| {
            let (before, start) = (found.get(1), found.get(2));
            before
                .zip(start)
                .is_some_and(|(before, start)| start.start() == 0 && is_path(inner, before, start))
        });
    if word || path { inner } else { TEXT }
}

/// Finds the home folder in any spelling: with either separator, one or
/// two of them, as in a quoted text, and in any case.
fn home_pattern(home: &Path) -> Option<Regex> {
    let home = home.to_string_lossy();
    let folders: Vec<String> = home
        .split(['\\', '/'])
        .filter(|part| !part.is_empty() && *part != "?")
        .map(regex::escape)
        .collect();
    // "/root" is a home; "/" is not, and neither is a bare drive.
    let last = home.trim_end_matches(['\\', '/']);
    if folders.is_empty() || last.ends_with(':') {
        return None;
    }
    let start = if home.starts_with(['\\', '/']) {
        r"(^|\W)[\\/]+"
    } else {
        r"(^|\W)(?:[\\/]{2,4}[?.][\\/]{1,2})?"
    };
    let end = match last.chars().next_back() {
        Some(c) if c.is_alphanumeric() || c == '_' => r"\b",
        _ => "",
    };
    Regex::new(&format!("(?i){start}{}{end}", folders.join(r"[\\/]+"))).ok()
}

/// Whether what follows the name of a secret is one: always behind a colon
/// or an equals sign right after the name, otherwise when it looks like it.
fn named_secret(found: &Captures<'_>) -> String {
    let (name, between, value) = (&found[1], &found[2], &found[3]);
    let assigned = between.contains([':', '=']) && !between.contains(char::is_alphabetic);
    let looks_secret =
        value.len() >= 20 || value.len() >= 6 && value.bytes().any(|b| b.is_ascii_digit());
    if value != REDACTED && (assigned || looks_secret) {
        format!("{name}{between}{REDACTED}")
    } else {
        found[0].to_owned()
    }
}

/// `text` with each absolute path cut down to what names nobody.
fn without_paths(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut done, mut at) = (0, 0);
    while let Some(found) = PATH_START.captures_at(text, at) {
        let (Some(before), Some(start)) = (found.get(1), found.get(2)) else {
            break;
        };
        if !is_path(text, before, start) {
            at = start.end();
            continue;
        }
        let end = path_end(text, before, start);
        out.push_str(&text[done..start.start()]);
        out.push_str(&match end {
            End::Sure(end) => shortened(&text[start.start()..end]),
            End::Guessed(_) => PATH.to_owned(),
        });
        done = end.at();
        at = done;
    }
    out.push_str(&text[done..]);
    out
}

/// Where a path ends in a text.
#[derive(Clone, Copy)]
enum End {
    /// At a quote, a sign no name holds, or after a file's name.
    Sure(usize),
    /// Somewhere before this: a name with spaces runs on into the sentence.
    Guessed(usize),
}

impl End {
    fn at(self) -> usize {
        match self {
            Self::Sure(at) | Self::Guessed(at) => at,
        }
    }
}

/// Whether a path begins with `start`, and not a division or the `//` of a
/// web address.
fn is_path(text: &str, before: Match<'_>, start: Match<'_>) -> bool {
    let after = &text[start.end()..];
    let named = after
        .chars()
        .next()
        .is_some_and(|c| !c.is_whitespace() && !"\\/:*?\"'`<>|,;)".contains(c));
    named
        && match start.as_str() {
            "/" => !DIVISOR.is_match(after),
            "//" if before.as_str() == ":" => {
                text[..before.start()].ends_with("file") && !after.starts_with(PATH)
            }
            _ => true,
        }
}

/// Where the path ends that begins with `start`.
fn path_end(text: &str, before: Match<'_>, start: Match<'_>) -> End {
    let after = &text[start.end()..];
    let end = start.end() + FOLDERS.find(after).map_or(0, |found| found.end());
    let path = &text[start.start()..end];
    if is_system(path) {
        return End::Sure(end);
    }
    if let Some(end) = closing_quote(text, before, start.end()) {
        return End::Sure(end);
    }
    let last = path.rsplit(['\\', '/']).next().unwrap_or_default();
    match rest_of_name(&text[end..]) {
        more if more > 0 && !is_file(last) => End::Guessed(end + more),
        _ => End::Sure(end),
    }
}

/// Where the quote closes that opens right before a path. An apostrophe can
/// be part of a folder's name: it closes nothing when a letter follows it,
/// or more of the path up to the next one.
fn closing_quote(text: &str, before: Match<'_>, from: usize) -> Option<usize> {
    let quote = before
        .as_str()
        .chars()
        .next()
        .filter(|c| "\"'`".contains(*c))?;
    let line = text[from..].lines().next()?;
    let mut ends = line.match_indices(quote).map(|(at, _)| at).peekable();
    while let Some(at) = ends.next() {
        let next = &line[at + 1..];
        let inside = quote == '\''
            && (next.starts_with(char::is_alphanumeric)
                || ends
                    .peek()
                    .is_some_and(|end| line[at + 1..*end].contains(['\\', '/'])));
        if !inside {
            // In JSON inside a string both quotes have a backslash.
            let escapes = |text: &str| text.len() - text.trim_end_matches('\\').len();
            let own = escapes(&text[..before.start()]).min(escapes(&line[..at]));
            return Some(from + at - own);
        }
    }
    None
}

/// How much of `rest` may still belong to the name of a folder, which can
/// hold spaces: everything up to a sign no name holds, another path, or the
/// way an error message goes on. That takes a few words too many rather than
/// leaving half a name.
fn rest_of_name(rest: &str) -> usize {
    let line = rest.lines().next().unwrap_or_default();
    let mut end = line
        .find([':', '*', '?', '"', '`', '<', '>', '|'])
        .unwrap_or(line.len());
    // Another path may begin before that sign, or with it, as in `D:`.
    let near = &line[..line.floor_char_boundary(end + START_LIMIT)];
    let mut at = 0;
    while let Some(found) = PATH_START.captures_at(near, at) {
        let (Some(before), Some(start)) = (found.get(1), found.get(2)) else {
            break;
        };
        if start.start() <= end && is_path(line, before, start) {
            // The word between two paths, such as "to", belongs to neither.
            let words = line[..start.start()].trim_end();
            let word = words.rfind(' ').unwrap_or(0);
            let joins = [
                "to", "and", "in", "into", "from", "or", "as", "at", "on", "with",
            ];
            let joined = joins.contains(&words[word..].trim_start());
            end = if joined { word } else { words.len() };
            break;
        }
        at = start.end();
    }
    let mut name = &line[..end];
    if let Some(found) = AFTER_FOLDER.find(name) {
        name = &name[..found.start()];
    }
    // A file's name ends it too.
    let mut seen = 0;
    for word in name.split_inclusive(' ') {
        seen += word.len();
        if is_file(word.trim_end_matches([' ', ',', ';', ')', '.'])) {
            name = &name[..seen];
            break;
        }
    }
    name.trim_end().len()
}

/// Whether `path` is one of the system's own.
fn is_system(path: &str) -> bool {
    let plain = path.replace('\\', "/").to_lowercase();
    let mut from_root = plain.trim_start_matches("//?/").to_owned();
    while from_root.contains("//") {
        from_root = from_root.replace("//", "/");
    }
    from_root == "~" || SYSTEM.iter().any(|s| from_root.starts_with(s))
}

/// Whether one of the endings of the file `name` is in `endings`. A place in
/// it may follow: "blends.py:41" and "libocct.so.7.8" are files too.
fn ends_in(name: &str, endings: &[&str]) -> bool {
    let name = name.split(':').next().unwrap_or(name);
    name.split('.')
        .skip(1)
        .any(|ending| endings.contains(&ending.to_lowercase().as_str()))
}

fn is_file(name: &str) -> bool {
    ends_in(name, &FILE_ENDINGS)
}

/// An absolute path without the folders that may name a user: the file's
/// name when its ending is a known one, and the folders of a program.
fn shortened(path: &str) -> String {
    if is_system(path) {
        return path.to_owned();
    }
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let Some((last, folders)) = parts.split_last() else {
        return path.to_owned();
    };
    if !is_file(last) {
        return PATH.to_owned();
    }
    let program = folders
        .iter()
        .rposition(|f| CODE_FOLDERS.contains(&f.to_lowercase().as_str()))
        .filter(|_| ends_in(last, &CODE_ENDINGS));
    let kept = match program {
        Some(at) => folders[at..].join("/") + "/",
        None => String::new(),
    };
    format!("{PATH}/{kept}{last}")
}

/// An IPv4 address of another computer. A version can look like one, such
/// as 10.0.1.2: it goes too.
fn is_foreign_ipv4(numbers: &str) -> bool {
    let parts: Vec<&str> = numbers.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| p.parse::<u8>().is_ok())
        && parts[0] != "127"
        && numbers != "0.0.0.0"
}

/// The name of a computer in somebody's own network.
fn is_local_name(host: &str) -> bool {
    let host = host.to_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host == "ipc" {
        return false;
    }
    let ending = host.rsplit('.').next().unwrap_or_default();
    let numbers = host.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    !numbers
        && (!host.contains('.')
            || [
                "local", "lan", "home", "internal", "box", "arpa", "intranet",
            ]
            .contains(&ending))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows() -> Scrub {
        Scrub::of(Some(Path::new(r"C:\Users\Max Müller")), Some("maxmu"))
    }

    fn linux() -> Scrub {
        Scrub::of(Some(Path::new("/home/dana")), Some("dana"))
    }

    /// Each text, and what stays of it. What stays passes again unchanged.
    fn check(scrub: &Scrub, cases: &[(&str, &str)]) {
        for (text, clean) in cases {
            let got = scrub.text(text);
            assert_eq!(got, *clean, "from {text:?}");
            assert_eq!(scrub.text(&got), got, "a second time");
        }
    }

    #[test]
    fn keys_and_codes_go_by_their_shape_and_by_their_name() {
        check(
            &linux(),
            &[
                (
                    "Incorrect API key provided: sk-test-0123456789abcdef.",
                    "Incorrect API key provided: [redacted].",
                ),
                (
                    "Incorrect API key provided: qwertzuiop9876543210mnbvcxylkjhg",
                    "Incorrect API key provided: [redacted]",
                ),
                (
                    "access code 12345678 refused",
                    "access code [redacted] refused",
                ),
                ("accessCode=12345678", "accessCode=[redacted]"),
                (
                    r#"{"access_code": "12345678", "wall": 2}"#,
                    r#"{"access_code": "[redacted]", "wall": 2}"#,
                ),
                (
                    "the printer's access code for the P1S is 0a1b2c3d",
                    "the printer's access code for the P1S is [redacted]",
                ),
                ("password: hunter2", "password: [redacted]"),
                ("Serial number 01S00C123456789", "Serial number [redacted]"),
                (
                    "authorization: Basic dXNlcjpwYXNz",
                    "authorization: [redacted]",
                ),
                (
                    r#"{"Cookie":"a=1; b=2","ok":true}"#,
                    r#"{"Cookie":"[redacted]","ok":true}"#,
                ),
                (
                    "GET https://max:geheim@example.com/a?key=abc&x=1 failed",
                    "GET https://[redacted]@example.com/a?key=[redacted]&x=[redacted] failed",
                ),
                // As the printer and the slicer call it in German.
                ("Zugangscode: 48151623", "Zugangscode: [redacted]"),
                (
                    "Der Zugriffscode für den Drucker ist 48151623.",
                    "Der Zugriffscode für den Drucker ist [redacted]",
                ),
                ("Kennwort=geheim", "Kennwort=[redacted]"),
                // JSON inside a string, whose quotes stay whole.
                (
                    r#""{\"access_code\": \"48151623\", \"cookie\": \"a=1\"}""#,
                    r#""{\"access_code\": \"[redacted]\", \"cookie\": \"[redacted]\"}""#,
                ),
                // Words that only name a secret stay.
                (
                    "no API key is saved for this provider",
                    "no API key is saved for this provider",
                ),
                ("unexpected token at line 12", "unexpected token at line 12"),
                (
                    "128000 input tokens: 4 tools",
                    "128000 input tokens: 4 tools",
                ),
            ],
        );
        let shaped = format!("{}{}", "ghs_", "a1".repeat(18));
        assert_eq!(linux().text(&format!("<{shaped}>")), "<[redacted]>");
        let pem = [
            "-----BEGIN",
            "PRIVATE",
            "KEY-----\nMIIE\nabc\n-----END PRIVATE KEY-----",
        ]
        .join(" ");
        assert_eq!(linux().text(&format!("a {pem} b")), "a [redacted] b");
    }

    #[test]
    fn a_saved_key_without_a_shape_goes_word_for_word() {
        let mut scrub = linux();
        scrub.add_secret("correct-horse");
        scrub.add_secret("correct-horse-battery");
        scrub.add_secret("ab");
        assert_eq!(
            scrub.text("sent correct-horse-battery, not correct-horse or ab"),
            "sent [redacted], not [redacted] or ab"
        );
    }

    #[test]
    fn a_path_keeps_its_file_and_loses_its_folders() {
        check(
            &windows(),
            &[
                (
                    r"C:\Users\Max Müller\Documents\My parts\plate.toml: access denied",
                    "[path]/plate.toml: access denied",
                ),
                (
                    r#"cannot read "C:\\Users\\Max Müller\\F1 für Tom\\project.toml""#,
                    r#"cannot read "[path]/project.toml""#,
                ),
                (r"cannot open C:\Users\Max Müller", "cannot open ~"),
                (r"\\?\C:\Users\MAXMUL~1\AppData\Local\Temp\x", "[path]"),
                (
                    r"copy \\nas\max\parts\a.stl to D:\Tom\b.stl",
                    "copy [path]/a.stl to [path]/b.stl",
                ),
                ("file:///C:/Users/Tom/plate.3mf", "file://[path]/plate.3mf"),
                (
                    "'C:/Users/Eva Lang/Meine Teile' is no folder",
                    "'[path]' is no folder",
                ),
                (
                    r"C:\Program Files\Bambu Studio\bambu-studio.exe did not start",
                    r"C:\Program Files\Bambu Studio\bambu-studio.exe did not start",
                ),
                (r"maxmu\parts is locked", r"[user]\parts is locked"),
            ],
        );
        check(
            &linux(),
            &[
                (
                    "/home/dana/parts/plate.json: not found",
                    "[path]/plate.json: not found",
                ),
                (
                    "copied /home/dana/a.stl to /media/dana/stick/b.stl",
                    "copied [path]/a.stl to [path]/b.stl",
                ),
                ("in /home/other user/x/secret-plan", "in [path]"),
                (
                    "https://example.com/home/dana/x",
                    "https://example.com/home/[user]/x",
                ),
                // Not paths.
                (
                    "240 mm/s and/or 1/2, he called / then 3 / 4",
                    "240 mm/s and/or 1/2, he called / then 3 / 4",
                ),
                (
                    "POST http://127.0.0.1:11434/v1/chat/completions: 404",
                    "POST http://127.0.0.1:11434/v1/chat/completions: 404",
                ),
            ],
        );
    }

    /// The app's own messages go on after a folder, and the folder's name
    /// may hold spaces.
    #[test]
    fn a_folder_goes_whole_and_the_message_after_it_stays() {
        check(
            &windows(),
            &[
                (
                    r"D:\Users\Dana Müller is not a project: it has no project.toml",
                    "[path] is not a project: it has no project.toml",
                ),
                (
                    r"D:\Teile\Geschenk für Anna is not empty, so a new project would mix",
                    "[path] is not empty, so a new project would mix",
                ),
                (
                    r"D:\Müller, Anna\Teile (neu) is open in another window of the app; close it",
                    "[path] is open in another window of the app; close it",
                ),
                (r"E:\Anna Maria holds no project", "[path] holds no project"),
                (r"E:\Anna Maria (os error 5)", "[path] (os error 5)"),
                (
                    r"moved D:\Anna Maria to E:\Eva Lang\alt and \\nas\Tom Berg",
                    "moved [path] to [path] and [path]",
                ),
                // Without a sign of where the name ends, too much goes.
                (r"opened D:\Anna Maria after 3 s", "opened [path]"),
                (
                    r"D:\Teile\Geschenk für Anna.stl with 3 faces",
                    "[path] with 3 faces",
                ),
            ],
        );
    }

    #[test]
    fn a_path_in_the_network_or_with_an_apostrophe_goes_too() {
        check(
            &windows(),
            &[
                (r"\\?\UNC\server\share\Anna\a.stl", "[path]/a.stl"),
                (r"\\?\UNC\server\share\Anna Maria: denied", "[path]: denied"),
                (r#""\\\\?\\UNC\\nas\\Anna""#, r#""[path]""#),
                ("//server/share/Anna/a.stl", "[path]/a.stl"),
                ("file://server/share/Anna/a.stl", "file:[path]/a.stl"),
                (
                    r"cannot open D:\Tom's parts\secretclient\a.stl",
                    "cannot open [path]/a.stl",
                ),
                (
                    r"cannot open 'D:\Jens' Teile\Anna's\a.stl' or 'D:\b c'.",
                    "cannot open '[path]/a.stl' or '[path]'.",
                ),
                (
                    r"D:\Jens' Teile is not a project",
                    "[path] is not a project",
                ),
                (
                    r#"{"note": "in \"D:\Anna\Teile\" now"}"#,
                    r#"{"note": "in \"[path]\" now"}"#,
                ),
                (
                    "<C:/Users/Eva Lang/a b>, {/home/eva lang/x}",
                    "<[path]>, {[path]",
                ),
                (
                    "see http://example.com/Users/Eva Lang/x",
                    "see http://example.com/Users/[user]/x",
                ),
            ],
        );
        // A path of the system does not hide one behind it.
        check(
            &linux(),
            &[(
                r#"error "/usr/bin/open failed for /media/eva/x y""#,
                r#"error "/usr/bin/open failed for [path]""#,
            )],
        );
    }

    /// A project comes along to be opened: its sizes stay as they are.
    #[test]
    fn a_division_is_no_path() {
        for text in [
            "width /2",
            "(length - 2 mm) /4",
            "width /2 - depth/3",
            "a /wall_t + b /(c + 1) /2.5",
            r#"{"value": "wheelbase /n/2", "x": "240 mm /s"}"#,
            "<b>bold</b> </p>",
        ] {
            assert_eq!(linux().text(text), text);
        }
    }

    /// The report is there to find the place in the code.
    #[test]
    fn the_place_in_the_code_stays() {
        check(
            &linux(),
            &[
                (
                    "thread 'main' panicked at crates/acw-app/src/lib.rs:12:5:\nno plate",
                    "thread 'main' panicked at crates/acw-app/src/lib.rs:12:5:\nno plate",
                ),
                (
                    "  at /home/dana/code/acw/crates/acw-app/src/turn.rs:88:9",
                    "  at [path]/crates/acw-app/src/turn.rs:88:9",
                ),
                (
                    "  at /home/dana/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.54.2/src/task.rs:9:1",
                    "  at [path]/registry/src/index.crates.io-1949cf8c6b5b557f/tokio-1.54.2/src/task.rs:9:1",
                ),
                (
                    "  at /rustc/8bab26f4f68e0e26f0bb7960be334d5b520ea452/library/std/src/panicking.rs:689:5",
                    "  at /rustc/8bab26f4f68e0e26f0bb7960be334d5b520ea452/library/std/src/panicking.rs:689:5",
                ),
            ],
        );
        check(
            &windows(),
            &[(
                r#"  File "C:\Users\Max Müller\AppData\Local\AI CAD Workbench\python\Lib\site-packages\acw_geometry\blends.py", line 41 in fillet"#,
                r#"  File "[path]/acw_geometry/blends.py", line 41 in fillet"#,
            )],
        );
    }

    #[test]
    fn addresses_go_and_versions_stay() {
        check(
            &linux(),
            &[
                (
                    "no answer from http://192.168.178.40:11434/v1",
                    "no answer from http://[address]:11434/v1",
                ),
                (
                    "http://gpu-box:11434 is off",
                    "http://[address]:11434 is off",
                ),
                ("http://nas.local/x", "http://[address]/x"),
                ("mail to dana.k@example.com", "mail to [address]"),
                ("peer fe80::1ff:fe23:4567:890a", "peer [address]"),
                (
                    "https://api.anthropic.com, tauri://localhost, http://ipc.localhost",
                    "https://api.anthropic.com, tauri://localhost, http://ipc.localhost",
                ),
                (
                    "WebView2 143.0.3650.96, OCP 8.0.1.1.0, add_hole@1, 2025-12-23T18:46:18Z",
                    "WebView2 143.0.3650.96, OCP 8.0.1.1.0, add_hole@1, 2025-12-23T18:46:18Z",
                ),
                ("acw_core::add::bad::Feature", "acw_core::add::bad::Feature"),
            ],
        );
    }

    #[test]
    fn a_name_that_is_a_word_stays_where_it_is_one() {
        let scrub = Scrub::of(Some(Path::new("/home/max")), Some("max"));
        assert_eq!(scrub.text("max 20 mm"), "max 20 mm");
        assert_eq!(scrub.text("projects/max/plate"), "projects/[user]/plate");
        assert_eq!(Scrub::default().text("as it is"), "as it is");
        // A home that is the root says nothing about anybody.
        let root = Scrub::of(Some(Path::new("/")), None);
        assert_eq!(root.text("a / b"), "a / b");
    }

    #[test]
    fn a_quoted_sentence_goes_and_a_quoted_id_stays() {
        for (text, clean) in [
            (
                "byte index 5 is not a char boundary; it is inside 'ü' (bytes 4..6) of `Make me a prüfstück`",
                "byte index 5 is not a char boundary; it is inside '[text]' (bytes 4..6) of `[text]`",
            ),
            (
                r#"invalid type: string "a wing, like \"this\" one", expected a number"#,
                r#"invalid type: string "[text]", expected a number"#,
            ),
            (
                r#"there is no part "wheel_front""#,
                r#"there is no part "wheel_front""#,
            ),
            (r#"cut off: "and then it"#, r#"cut off: "[text]"#),
            ("the part's name isn't set", "the part's name isn't set"),
            (r#"it said "/ and then I""#, r#"it said "[text]""#),
            (
                r#"cannot open "/home/dana/My parts/a.json""#,
                r#"cannot open "/home/dana/My parts/a.json""#,
            ),
        ] {
            assert_eq!(unquoted(text), clean);
            assert_eq!(unquoted(clean), clean);
        }
    }
}
