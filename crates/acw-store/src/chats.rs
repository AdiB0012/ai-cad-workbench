//! The assistant's conversations as files (D-11; architecture,
//! "Conversation"): one JSON Lines file each, in `logs/agent/chats/`,
//! named after the time the conversation started.
//!
//! A step of the conversation is appended as one line and synced, as the
//! journal does it. A crash in the middle of an append leaves a torn last
//! line, which is no part of the conversation and is cut off before the
//! next append (NF-08).
//!
//! What a line says is `acw-agent`'s business. This module only knows that
//! a file is lines, and which bytes of it the app has seen: a file that
//! changed under the app is never written to again
//! ([`ChatFile::is_intact`]).

use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::error::{Error, io};
use crate::layout;

const EXTENSION: &str = "jsonl";

/// The longest id. It is a file name, as a part id is.
const MAX_ID_LEN: usize = 64;

/// The largest file the app reads: far more text than a conversation
/// holds, and little enough for memory.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// How much of a file's end is read first to find its last line; each
/// further step reads twice as much.
const TAIL: u64 = 64 * 1024;

/// A conversation's file, open to go on with.
#[derive(Debug, Clone)]
pub struct ChatFile {
    id: String,
    path: PathBuf,
    /// The bytes of the file's complete lines.
    len: u64,
    /// The digest of those lines, to go on with ([`plain`]).
    digest: Sha256,
    /// The file may hold more: a line an append did not finish.
    torn: bool,
    /// When the file was last written, as the app last saw it.
    written: Option<SystemTime>,
}

/// A conversation in the project's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// Its first and its last complete line, or why it cannot be read.
    pub ends: Result<(String, String), String>,
}

/// Whether `id` can name a conversation: letters, digits, `-` and `_`, so
/// it never leaves the folder.
pub(crate) fn is_id(id: &str) -> bool {
    (1..=MAX_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The conversations' folder, if there is one. A link in its place, or in
/// the place of a folder above it, could lead out of the project, so it is
/// refused.
fn folder(root: &Path) -> Result<Option<PathBuf>, Error> {
    let mut dir = root.to_path_buf();
    for name in Path::new(layout::CHATS) {
        dir.push(name);
        match fs::symlink_metadata(&dir) {
            Ok(found) if found.is_dir() => {}
            Ok(_) => {
                return Err(Error::Invalid {
                    path: dir,
                    message: "it is not a folder".into(),
                });
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io(dir)(e)),
        }
    }
    Ok(Some(dir))
}

/// `text` with the line ends the app writes. Git on Windows may turn them
/// into CR LF when it checks a project out; a JSON line holds no other CR.
fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// When the file at `path` was last written, where the system says so.
fn written(path: &Path) -> Option<SystemTime> {
    fs::symlink_metadata(path).ok()?.modified().ok()
}

/// The size of the file at `path`; an error when it is a link, a folder or
/// too large to read.
fn regular(path: &Path) -> Result<u64, Error> {
    let found = fs::symlink_metadata(path).map_err(io(path))?;
    let bad = |message: &str| {
        Err(Error::Invalid {
            path: path.to_path_buf(),
            message: message.into(),
        })
    };
    if !found.is_file() {
        return bad("it is not a file");
    }
    if found.len() > MAX_BYTES {
        return bad("it is too large to read");
    }
    Ok(found.len())
}

/// Every conversation in the project folder `root`, by id, with the first
/// and the last line of each. Links and other files are left out.
pub fn list(root: &Path) -> Result<Vec<Listed>, Error> {
    let Some(dir) = folder(root)? else {
        return Ok(Vec::new());
    };
    let mut listed = Vec::new();
    for entry in fs::read_dir(&dir).map_err(io(&dir))? {
        let path = entry.map_err(io(&dir))?.path();
        let id = path.file_stem().and_then(|s| s.to_str());
        let named = path.extension().is_some_and(|e| e == EXTENSION);
        let is_file = fs::symlink_metadata(&path).is_ok_and(|m| m.is_file());
        if let Some(id) = id.filter(|id| named && is_file && is_id(id)) {
            listed.push(Listed {
                id: id.to_string(),
                ends: ends(&path).map_err(|e| e.to_string()),
            });
        }
    }
    listed.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(listed)
}

/// The first and the last complete line of the file at `path`.
fn ends(path: &Path) -> Result<(String, String), Error> {
    let len = regular(path)?;
    let mut file = File::open(path).map_err(io(path))?;
    let text = |bytes: Vec<u8>| {
        String::from_utf8(bytes).map_err(|_| Error::Invalid {
            path: path.to_path_buf(),
            message: "it is not text".into(),
        })
    };
    let mut first = Vec::new();
    BufReader::new(&mut file)
        .take(MAX_BYTES)
        .read_until(b'\n', &mut first)
        .map_err(io(path))?;
    if first.pop() != Some(b'\n') {
        return Err(Error::Invalid {
            path: path.to_path_buf(),
            message: "it holds no complete line".into(),
        });
    }
    // Read back from the end until the last complete line is whole: from
    // the newline before it, or the file's start, to the one that ends it.
    let (mut at, mut step) = (len, TAIL);
    let mut end = Vec::new();
    loop {
        let from = at.saturating_sub(step);
        step *= 2;
        let mut chunk = Vec::new();
        file.seek(SeekFrom::Start(from)).map_err(io(path))?;
        Read::by_ref(&mut file)
            .take(at - from)
            .read_to_end(&mut chunk)
            .map_err(io(path))?;
        chunk.append(&mut end);
        end = chunk;
        at = from;
        let Some(stop) = end.iter().rposition(|b| *b == b'\n') else {
            if at == 0 {
                break;
            }
            continue;
        };
        let start = end[..stop].iter().rposition(|b| *b == b'\n');
        if start.is_some() || at == 0 {
            end.truncate(stop);
            end.drain(..start.map_or(0, |newline| newline + 1));
            break;
        }
    }
    Ok((text(first)?, text(end)?))
}

impl ChatFile {
    /// A new, empty file for a conversation that starts at `started`, an
    /// RFC 3339 time in UTC. When the name is taken, `-2`, `-3` and so on
    /// are added.
    pub fn create(root: &Path, started: &str) -> Result<Self, Error> {
        let dir = root.join(layout::CHATS);
        if folder(root)?.is_none() {
            fs::create_dir_all(&dir).map_err(io(&dir))?;
        }
        // Windows takes no `:` in a file name.
        let base: String = started
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(MAX_ID_LEN - 8)
            .collect();
        let mut n = 1;
        loop {
            let id = match n {
                1 => base.clone(),
                n => format!("{base}-{n}"),
            };
            let path = dir.join(format!("{id}.{EXTENSION}"));
            match File::create_new(&path) {
                Ok(_) => {
                    return Ok(Self {
                        id,
                        written: written(&path),
                        path,
                        len: 0,
                        digest: Sha256::new(),
                        torn: false,
                    });
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(io(path)(e)),
            }
        }
    }

    /// The conversation `id` of the project folder `root`, and its
    /// complete lines. A torn last line is left out.
    pub fn open(root: &Path, id: &str) -> Result<(Self, String), Error> {
        let dir = root.join(layout::CHATS);
        if !is_id(id) || folder(root)?.is_none() {
            return Err(Error::Invalid {
                path: dir,
                message: format!("there is no conversation \"{id}\""),
            });
        }
        let path = dir.join(format!("{id}.{EXTENSION}"));
        regular(&path)?;
        let written = written(&path);
        let mut bytes = fs::read(&path).map_err(io(&path))?;
        // The torn line goes first: it may end inside a character.
        let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |n| n + 1);
        let torn = complete < bytes.len();
        bytes.truncate(complete);
        let text = String::from_utf8(bytes).map_err(|_| Error::Invalid {
            path: path.clone(),
            message: "it is not text".into(),
        })?;
        let text = plain(&text);
        let file = Self {
            id: id.to_string(),
            path,
            len: complete as u64,
            digest: Sha256::new_with_prefix(&text),
            torn,
            written,
        };
        Ok((file, text))
    }

    /// The name of the conversation in its folder.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The SHA-256 of the file's complete lines.
    pub fn sha256(&self) -> String {
        hex(self.digest.clone())
    }

    /// The SHA-256 the file has once `line` is appended.
    pub fn sha256_with(&self, line: &str) -> String {
        hex(self.digest.clone().chain_update(line))
    }

    /// Whether the file is still as the app left it. One that was removed
    /// or changed by another program is not written to: the conversation
    /// goes on in a new file. The lines are read again only when the file
    /// was written since the app last saw it.
    pub fn is_intact(&mut self) -> bool {
        let Ok(found) = fs::symlink_metadata(&self.path) else {
            return false;
        };
        let long = found.len() == self.len || (self.torn && found.len() > self.len);
        if !found.is_file() || !long {
            return false;
        }
        let now = found.modified().ok();
        if now.is_some() && now == self.written {
            return true;
        }
        let same = self.holds_its_lines();
        if same {
            self.written = now;
        }
        same
    }

    /// Whether the file's first bytes are the lines the app knows.
    fn holds_its_lines(&self) -> bool {
        let mut bytes = Vec::new();
        let read =
            File::open(&self.path).and_then(|file| file.take(self.len).read_to_end(&mut bytes));
        let digest = |text: &str| hex(Sha256::new_with_prefix(plain(text)));
        read.is_ok() && std::str::from_utf8(&bytes).is_ok_and(|text| digest(text) == self.sha256())
    }

    /// Appends `line`, which ends in a newline, and syncs it. A line that
    /// an earlier append left torn is cut off first. A failed append leaves
    /// the lines before it as they were.
    pub fn append(&mut self, line: &str) -> Result<(), Error> {
        let path = self.path.clone();
        let mut file = OpenOptions::new()
            .write(true)
            .open(&path)
            .map_err(io(&path))?;
        if self.torn {
            file.set_len(self.len).map_err(io(&path))?;
        }
        self.torn = true;
        file.seek(SeekFrom::Start(self.len)).map_err(io(&path))?;
        file.write_all(line.as_bytes()).map_err(io(&path))?;
        file.sync_all().map_err(io(&path))?;
        drop(file);
        self.written = written(&path);
        self.torn = false;
        self.len += line.len() as u64;
        self.digest.update(line);
        Ok(())
    }
}

pub(crate) fn hex(digest: Sha256) -> String {
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-12-23T12:00:00Z";

    #[test]
    fn a_conversation_is_appended_to_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list(dir.path()).unwrap().is_empty());
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        assert_eq!(file.id(), "2026-12-23T12-00-00Z");
        let expected = file.sha256_with("{\"a\":1}\n");
        file.append("{\"a\":1}\n").unwrap();
        assert_eq!(file.sha256(), expected);
        file.append("{\"b\":2}\n").unwrap();
        assert!(file.is_intact());

        let (mut again, text) = ChatFile::open(dir.path(), file.id()).unwrap();
        assert_eq!(text, "{\"a\":1}\n{\"b\":2}\n");
        assert_eq!(again.sha256(), file.sha256());
        again.append("{\"c\":3}\n").unwrap();
        // The other handle sees that its file moved on.
        assert!(!file.is_intact());

        // A second conversation in the same second gets its own file.
        let second = ChatFile::create(dir.path(), AT).unwrap();
        assert_eq!(second.id(), "2026-12-23T12-00-00Z-2");
    }

    #[test]
    fn a_torn_last_line_is_left_out_and_cut_off() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        file.append("whole\n").unwrap();
        fs::write(file.path(), "whole\nhalf a li").unwrap();
        assert!(!file.is_intact(), "the app did not tear this line itself");
        let (mut again, text) = ChatFile::open(dir.path(), file.id()).unwrap();
        assert_eq!(text, "whole\n");
        assert_eq!(again.sha256(), file.sha256());
        assert!(again.is_intact());
        again.append("next\n").unwrap();
        assert_eq!(fs::read_to_string(file.path()).unwrap(), "whole\nnext\n");

        // Torn inside a character: the lines before it are still text.
        let umlaut = "whole\nhalf a fl\u{fc}gel".as_bytes();
        fs::write(file.path(), &umlaut[..umlaut.len() - 4]).unwrap();
        assert!(std::str::from_utf8(&fs::read(file.path()).unwrap()).is_err());
        let (mut again, text) = ChatFile::open(dir.path(), file.id()).unwrap();
        assert_eq!(text, "whole\n");
        again.append("next\n").unwrap();
        assert_eq!(fs::read_to_string(file.path()).unwrap(), "whole\nnext\n");
    }

    #[test]
    fn a_file_another_program_changed_is_seen_by_its_lines() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        file.append("one\n").unwrap();
        file.append("two\n").unwrap();
        // Written again as it was, as a sync tool does.
        let later = SystemTime::now() + std::time::Duration::from_secs(60);
        let touch = |text: &str| {
            fs::write(file.path(), text).unwrap();
            let open = OpenOptions::new().write(true).open(file.path()).unwrap();
            open.set_modified(later).unwrap();
        };
        touch("one\ntwo\n");
        assert!(file.clone().is_intact());
        // Changed, and as long as before.
        touch("one\n2wo\n");
        assert!(!file.is_intact());
    }

    /// Git on Windows may check a project out with other line ends.
    #[test]
    fn line_ends_do_not_change_whose_file_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        file.append("one\n").unwrap();
        fs::write(file.path(), "one\r\n").unwrap();
        let (mut again, text) = ChatFile::open(dir.path(), file.id()).unwrap();
        assert_eq!(text, "one\n");
        assert_eq!(again.sha256(), file.sha256());
        assert!(again.is_intact());
        again.append("two\n").unwrap();
        let (last, text) = ChatFile::open(dir.path(), file.id()).unwrap();
        assert_eq!(text, "one\ntwo\n");
        assert_eq!(last.sha256(), again.sha256());
    }

    #[test]
    fn a_list_reads_only_the_first_and_the_last_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        file.append("only\n").unwrap();
        let ends_of = |n: usize| list(dir.path()).unwrap().remove(n).ends;
        assert_eq!(ends_of(0).unwrap(), ("only".into(), "only".into()));
        // Lines longer than what is read at a time, and a torn one.
        let long = "x".repeat(5 * TAIL as usize + 17);
        file.append(&format!("{long}\n")).unwrap();
        assert_eq!(ends_of(0).unwrap(), ("only".into(), long.clone()));
        file.append("last\n").unwrap();
        fs::write(
            file.path(),
            format!("only\n{long}\nlast\n{}", "y".repeat(TAIL as usize + 5)),
        )
        .unwrap();
        assert_eq!(ends_of(0).unwrap(), ("only".into(), "last".into()));

        // What cannot be read is listed with the reason.
        let chats = dir.path().join(layout::CHATS);
        fs::write(chats.join("empty.jsonl"), "").unwrap();
        fs::write(chats.join("latin.jsonl"), b"\xff\xfe\n").unwrap();
        assert!(ends_of(1).unwrap_err().contains("no complete line"));
        assert!(ends_of(2).unwrap_err().contains("not text"));
        // Other files are not conversations.
        fs::write(chats.join("notes.txt"), "x\n").unwrap();
        fs::write(chats.join("a b.jsonl"), "x\n").unwrap();
        fs::create_dir(chats.join("folder.jsonl")).unwrap();
        assert_eq!(list(dir.path()).unwrap().len(), 3);
    }

    #[test]
    fn an_id_never_leaves_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        ChatFile::create(dir.path(), AT).unwrap();
        fs::write(dir.path().join("logs/agent/other.jsonl"), "x\n").unwrap();
        for id in ["../other", "", "a/b", "C:x", "missing", "..\\other"] {
            assert!(ChatFile::open(dir.path(), id).is_err(), "{id}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("private.jsonl"), "x\n").unwrap();
        let mut file = ChatFile::create(dir.path(), AT).unwrap();
        let link = dir.path().join(layout::CHATS).join("link.jsonl");
        symlink(outside.path().join("private.jsonl"), link).unwrap();
        assert_eq!(list(dir.path()).unwrap().len(), 1);
        assert!(ChatFile::open(dir.path(), "link").is_err());
        fs::remove_file(file.path()).unwrap();
        assert!(!file.is_intact());

        // Nor is one in the place of the folder, or of a folder above it.
        fs::create_dir_all(outside.path().join("agent/chats")).unwrap();
        fs::create_dir_all(outside.path().join("chats")).unwrap();
        for at in ["logs", layout::AGENT_LOGS, layout::CHATS] {
            let other = tempfile::tempdir().unwrap();
            let link = other.path().join(at);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            symlink(outside.path(), link).unwrap();
            assert!(list(other.path()).is_err(), "{at}");
            assert!(ChatFile::create(other.path(), AT).is_err(), "{at}");
            assert!(ChatFile::open(other.path(), "private").is_err(), "{at}");
        }
    }
}
