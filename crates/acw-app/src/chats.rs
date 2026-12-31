//! The open project's conversations (D-11): each step of the assistant's
//! conversation goes into its file as it happens, opening the project shows
//! the last one again, and the earlier ones are listed in the assistant
//! panel's menu.
//!
//! The files are `acw-store`'s ([`acw_store::chats`]), and what their lines
//! say is `acw-agent`'s ([`acw_agent::saved`]). This module says which one
//! is open, and whether this app wrote it: a project from someone else can
//! hold conversations, and their text counts as outside text (NF-12).
//!
//! A step is written once the window shows it ([`Chats::due`],
//! [`Chats::save_due`]): a write waits for the disk, and what the user sees,
//! such as a stop, must not (NF-05).
//!
//! A file that cannot be written never stops the assistant. The panel says
//! that the conversation is not kept, and the next step tries again with
//! everything the file lacks.
//!
//! What a run of several stages has built waits in the staged workspace for
//! the user, so it goes into a file of its own, apart from the project's
//! ([`acw_store::runs`], F-215). It is written before the step that tells of
//! it, and removed after the one that says what the user decided. When the
//! conversation is opened again on the same model, the run waits as before.

use std::path::{Path, PathBuf};

use acw_agent::saved::{Gone, Origin, Unfinished, head};
use acw_agent::{Conversation, Phase};
use acw_store::{ChatFile, Library, Listed, chats, runs};
use acw_tools::{ActionLog, CommandPath, Context, kept};
use serde::Serialize;

use crate::workbench::Failure;

/// How much of a conversation's first message the list shows.
const FIRST_CHARS: usize = 200;

/// The slice of the project's conversations.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ChatsView {
    /// The conversations in the project's folder, the last used first.
    pub items: Vec<ChatItem>,
    /// The one the panel shows; `None` for a new one without a message.
    pub current: Option<String>,
    /// Why the conversation is not kept, while it is not.
    pub save_error: Option<String>,
    /// The conversation came from a file this app did not write, or cannot
    /// tell: calls that leave the project wait for the user's click
    /// (NF-12).
    pub foreign: bool,
}

/// A conversation in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatItem {
    pub id: String,
    /// When it was last used, as RFC 3339 in UTC; empty when nothing says.
    pub at: String,
    /// The start of its first message.
    pub first: String,
    /// How many images that message carried: it may have no text.
    pub images: usize,
    /// Why it cannot be read.
    pub error: Option<String>,
}

/// The open project's conversations. None while no project is open.
#[derive(Default)]
pub struct Chats {
    /// The project's folder.
    root: Option<PathBuf>,
    items: Vec<ChatItem>,
    /// The file of the conversation the panel shows, once it has one.
    file: Option<ChatFile>,
    /// When the step that waits to be written was made.
    due: Option<String>,
    /// When a step was last to be written, for the try after a failed one.
    tried: Option<String>,
    save_error: Option<String>,
    /// The digest of the conversation's file as it was read, while the
    /// library could not say yet whether this app wrote it.
    unsure: Option<String>,
    /// The file of a run that waits for the user, while there is one.
    run: Option<RunFile>,
}

/// What the file of a run holds.
#[derive(Debug, Clone, Default, PartialEq)]
struct RunFile {
    /// Its conversation.
    chat: String,
    /// The run, by its id there; 0 when the file cannot be read.
    run: u64,
    /// The digest of the model it was built on.
    base: String,
    calls: usize,
}

impl Chats {
    /// The conversations of the project folder `root`.
    pub fn of(root: &Path) -> Self {
        let (items, save_error) = match chats::list(root) {
            Ok(listed) => (listed.into_iter().map(item).collect(), None),
            Err(err) => (Vec::new(), Some(err.to_string())),
        };
        let mut chats = Self {
            root: Some(root.to_path_buf()),
            items,
            save_error,
            ..Self::default()
        };
        chats.sort();
        chats
    }

    /// The last used first. Two of the same second keep the order of their
    /// names, the newer first.
    fn sort(&mut self) {
        self.items
            .sort_by(|a, b| (&b.at, &b.id).cmp(&(&a.at, &a.id)));
    }

    /// The id of the conversation used last.
    pub fn last(&self) -> Option<String> {
        self.items.first().map(|item| item.id.clone())
    }

    /// Whether what a run of the conversation `id` built is kept, so that
    /// opening it needs the staged workspace.
    pub fn keeps_run(&self, id: &str) -> bool {
        let root = self.root.as_ref();
        root.is_some_and(|root| !matches!(runs::read(root, id), Ok(None)))
    }

    /// The conversation the panel shows, by its file.
    pub fn current(&self) -> Option<&str> {
        self.file.as_ref().map(ChatFile::id)
    }

    /// Reads the conversation `id`, with its ids from `next_id` on, and goes
    /// on in its file. One that cannot be read stays in the list with the
    /// reason, and the one shown stays open. What a run of it built is staged
    /// on `path` again, which no turn may hold, `now`.
    pub fn open(
        &mut self,
        id: &str,
        next_id: u64,
        library: Result<&Library, &str>,
        (path, log): (&mut CommandPath, &mut dyn ActionLog),
        now: &str,
    ) -> Result<Conversation, Failure> {
        let unknown = || Failure::new("no_chat", format!("there is no conversation \"{id}\""));
        let root = self.root.as_ref().ok_or_else(unknown)?;
        let at = self
            .items
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(unknown)?;
        let mut run = None;
        let read = ChatFile::open(root, id)
            .map_err(|err| err.to_string())
            .and_then(|(file, text)| {
                let mut unread = None;
                let chat =
                    Conversation::restore_with(&text, next_id, |unfinished| {
                        match runs::read(root, id) {
                            Ok(None) => Err(Gone::Lost),
                            Ok(Some(kept)) => {
                                let (there, staged) =
                                    stage_again(id, &kept, unfinished, path, log, now);
                                run = Some(there);
                                staged
                            }
                            Err(err) => {
                                unread = Some(err.to_string());
                                Err(Gone::Lost)
                            }
                        }
                    });
                // What the run built may be read the next time. Without it the
                // conversation would go on as if it were gone.
                match unread {
                    Some(why) => Err(why),
                    None => Ok((file, chat.map_err(|err| err.to_string())?)),
                }
            });
        let (file, mut chat) = match read {
            Ok(read) => read,
            Err(why) => {
                self.items[at].error = Some(why.clone());
                return Err(Failure::new("chat_unreadable", why));
            }
        };
        self.items[at].error = None;
        if run.is_none() {
            // The app ended before it could remove it.
            let _ = runs::remove(root, id);
        }
        self.leave();
        self.run = run;
        // NF-12: nobody's word counts before the library's.
        if chat.origin() == Origin::Own {
            chat.set_origin(Origin::Unknown);
            self.unsure = Some(file.sha256());
        }
        self.file = Some(file);
        self.ask_whose(library, &mut chat);
        Ok(chat)
    }

    /// The panel shows a new conversation: it gets a file with its first
    /// message.
    pub fn leave(&mut self) {
        self.file = None;
        self.due = None;
        self.tried = None;
        self.save_error = None;
        self.unsure = None;
        self.run = None;
    }

    /// Asks the library whether this app wrote the file the conversation
    /// was read from, until it has an answer: it may open after the
    /// project, or be held by another instance of the app for a moment.
    /// The conversation may have gone on since, so the question is about
    /// the file as it was read (NF-12).
    pub fn ask_whose(&mut self, library: Result<&Library, &str>, chat: &mut Conversation) {
        let (Ok(library), Some(read)) = (library, &self.unsure) else {
            return;
        };
        match library.has_chat_file(read) {
            Ok(true) => {
                // What was written meanwhile came from this app too.
                let now = self.file.as_ref().map(ChatFile::sha256);
                if let Some(now) = now.filter(|now| now != read)
                    && library.add_chat_file(&now).is_ok()
                {
                    let _ = library.remove_chat_file(read);
                }
                chat.set_origin(Origin::Own);
            }
            Ok(false) => chat.set_origin(Origin::Elsewhere),
            Err(_) => return,
        }
        self.unsure = None;
    }

    /// The conversation has a step to write, made `at`.
    pub fn due(&mut self, at: &str) {
        self.due = Some(at.to_string());
    }

    /// Writes the step that waits, if one does, and what a run has built on
    /// `path`. Says whether it tried, since the slice changes with it.
    pub fn save_due(
        &mut self,
        chat: &mut Conversation,
        library: Result<&Library, &str>,
        path: Option<&CommandPath>,
    ) -> bool {
        let Some(at) = self.due.take() else {
            return false;
        };
        self.save(chat, library, path, &at);
        true
    }

    /// Writes what `chat`'s file does not hold yet, `at` the time now. A
    /// file that was removed or changed by another program is left alone,
    /// and the whole conversation goes into a new one.
    fn save(
        &mut self,
        chat: &mut Conversation,
        library: Result<&Library, &str>,
        path: Option<&CommandPath>,
        at: &str,
    ) {
        self.ask_whose(library, chat);
        let unfinished = chat.unfinished().zip(path);
        let Some(root) = self
            .root
            .clone()
            .filter(|_| chat.is_unsaved() || unfinished.is_some())
        else {
            return;
        };
        if self.file.as_mut().is_some_and(|file| !file.is_intact()) {
            self.file = None;
            chat.save_again();
        }
        self.tried = Some(at.to_string());
        // The run first: a step may tell of no stage that nothing holds.
        let mut saved = match unfinished {
            Some((run, path)) => self.save_run(&root, run, path, at),
            None => Ok(()),
        };
        // What the user says goes into the file all the same.
        if let Some(step) = chat.unsaved_step(at) {
            let appended = self.append(&root, &step, library, at);
            if appended.is_ok() {
                chat.step_saved();
                self.used(chat, at);
                if chat.unfinished().is_none() {
                    self.forget_run(&root);
                }
            }
            saved = saved.and(appended);
        }
        self.save_error = saved.err().map(|err| err.to_string());
    }

    /// Writes what the run `now` has built on `path`, unless its file holds
    /// that already.
    fn save_run(
        &mut self,
        root: &Path,
        now: Unfinished,
        path: &CommandPath,
        at: &str,
    ) -> Result<(), acw_store::Error> {
        let chat = self.file(root, at)?.id().to_string();
        let before = self.run.as_ref().filter(|file| file.run == now.run);
        let file = RunFile {
            chat,
            run: now.run,
            // Nothing is committed while a run holds the workspace.
            base: before.map_or_else(
                || kept::digest(path.transactions().state()),
                |file| file.base.clone(),
            ),
            calls: now.calls,
        };
        if self.run.as_ref() == Some(&file) {
            return Ok(());
        }
        let calls = path.staged_calls();
        let calls = &calls[..now.calls.min(calls.len())];
        runs::write(root, &file.chat, &kept::text(now.run, &file.base, calls))?;
        let moved = self.run.replace(file).map(|old| old.chat);
        if let Some(old) = moved.filter(|old| Some(old.as_str()) != self.current()) {
            let _ = runs::remove(root, &old);
        }
        Ok(())
    }

    /// Removes the file of a run that is over. One that stays there is tried
    /// again with the next step, and when its conversation is opened.
    fn forget_run(&mut self, root: &Path) {
        if let Some(file) = &self.run
            && runs::remove(root, &file.chat).is_ok()
        {
            self.run = None;
        }
    }

    /// The conversation's file, a new one if it has none yet.
    fn file(&mut self, root: &Path, at: &str) -> Result<&mut ChatFile, acw_store::Error> {
        Ok(match &mut self.file {
            Some(file) => file,
            none => none.insert(ChatFile::create(root, at)?),
        })
    }

    /// Appends `step` to the conversation's file, and has the library know
    /// the file by its new digest. The digest goes in first and the old one
    /// out last, so a crash in between leaves a file the library knows.
    /// Without a library the step is kept all the same, and the file counts
    /// as one from elsewhere when it is read again. So does one whose
    /// writer is not known yet: its new digest must not vouch for its old
    /// lines (NF-12).
    fn append(
        &mut self,
        root: &Path,
        step: &str,
        library: Result<&Library, &str>,
        at: &str,
    ) -> Result<(), acw_store::Error> {
        let sure = self.unsure.is_none();
        let file = self.file(root, at)?;
        let before = file.sha256();
        let known = sure
            && library.is_ok_and(|library| library.add_chat_file(&file.sha256_with(step)).is_ok());
        file.append(step)?;
        if known && let Ok(library) = library {
            let _ = library.remove_chat_file(&before);
        }
        Ok(())
    }

    /// Writes a step that still waits, or tries once more to write what the
    /// last one could not, before the conversation closes.
    pub fn save_before_leaving(
        &mut self,
        chat: &mut Conversation,
        library: Result<&Library, &str>,
        path: Option<&CommandPath>,
    ) {
        if !self.save_due(chat, library, path)
            && self.save_error.is_some()
            && let Some(at) = self.tried.clone()
        {
            self.save(chat, library, path, &at);
        }
    }

    /// Why `chat` would lose what its file does not hold, if the user left
    /// it now.
    pub fn unsaved<'a>(&'a self, chat: &Conversation) -> Option<&'a str> {
        self.save_error.as_deref().filter(|_| chat.is_unsaved())
    }

    /// The conversation shown was used at `at`: it leads the list.
    fn used(&mut self, chat: &Conversation, at: &str) {
        let Some(id) = self.current().map(str::to_string) else {
            return;
        };
        match self.items.iter_mut().find(|item| item.id == id) {
            Some(item) => item.at = at.to_string(),
            None => {
                let first = chat.entries().first();
                self.items.push(ChatItem {
                    id,
                    at: at.to_string(),
                    first: first.map(|e| start_of(&e.text)).unwrap_or_default(),
                    images: first.map_or(0, |e| e.images.len()),
                    error: None,
                });
            }
        }
        self.sort();
    }

    pub fn view(&self, chat: &Conversation) -> ChatsView {
        ChatsView {
            items: self.items.clone(),
            current: self.current().map(str::to_string),
            save_error: self.save_error.clone(),
            foreign: chat.origin() != Origin::Own,
        }
    }
}

/// Stages what the run `run` of the conversation `id` had built, as its file
/// has it, on `path`, where nothing may be staged. Answers what the file
/// holds, and why the run does not come back, if it does not. It is only for
/// the very model it was built on: on another one its changes could undo what
/// came since.
fn stage_again(
    id: &str,
    kept: &[u8],
    run: Unfinished,
    path: &mut CommandPath,
    log: &mut dyn ActionLog,
    at: &str,
) -> (RunFile, Result<(), Gone>) {
    let mut file = RunFile {
        chat: id.to_string(),
        ..RunFile::default()
    };
    let Ok(kept) = kept::read(kept) else {
        return (file, Err(Gone::Lost));
    };
    file.run = kept.run;
    file.base = kept.base;
    file.calls = kept.calls.len();
    let staged = match kept.calls.get(..run.calls) {
        Some(calls) if file.run == run.run => {
            let tx = path.transactions();
            if file.base == kept::digest(tx.state()) {
                let revision = tx.revision();
                path.resume(&Context::agent(Phase::Act), revision, calls, at, log)
                    .map_err(|_| Gone::Lost)
            } else {
                Err(Gone::Outdated)
            }
        }
        _ => Err(Gone::Lost),
    };
    (file, staged)
}

/// The start of a message, as the list shows it: with its secrets replaced,
/// as in the file (NF-13), and on one line.
fn start_of(text: &str) -> String {
    let text = acw_tools::log::redact_text(text);
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(FIRST_CHARS).collect()
}

fn item(listed: Listed) -> ChatItem {
    let head = listed
        .ends
        .and_then(|(first, last)| head(&first, &last).map_err(|err| err.to_string()));
    match head {
        Ok(head) => ChatItem {
            id: listed.id,
            at: head.at,
            first: start_of(&head.first),
            images: head.images,
            error: None,
        },
        Err(why) => ChatItem {
            at: started(&listed.id),
            id: listed.id,
            first: String::new(),
            images: 0,
            error: Some(why),
        },
    }
}

/// When the conversation `id` started, from its file's name: the time with
/// `-` for `:`. Empty for another name.
fn started(id: &str) -> String {
    let shaped = id.get(..20).filter(|time| {
        time.bytes()
            .zip("0000-00-00T00-00-00Z".bytes())
            .all(|(c, shape)| {
                if shape == b'0' {
                    c.is_ascii_digit()
                } else {
                    c == shape
                }
            })
    });
    shaped
        .map(|time| {
            let (day, clock) = time.split_at(10);
            format!("{day}{}", clock.replace('-', ":"))
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_s_name_says_when_the_conversation_started() {
        assert_eq!(started("2026-12-23T12-00-00Z"), "2026-12-23T12:00:00Z");
        assert_eq!(started("2026-12-23T12-00-00Z-2"), "2026-12-23T12:00:00Z");
        for other in ["", "notes", "2026-12-23", "2026_12_23T12_00_00Z"] {
            assert_eq!(started(other), "", "{other}");
        }
    }

    #[test]
    fn the_list_shows_one_short_line_without_secrets() {
        let key = format!("sk-ant-{}", "a1B2".repeat(8));
        assert_eq!(
            start_of(&format!("Make\n  a mount. Key: {key}.")),
            "Make a mount. Key: [redacted]."
        );
        assert_eq!(start_of(&"ä".repeat(999)).chars().count(), FIRST_CHARS);
    }
}
