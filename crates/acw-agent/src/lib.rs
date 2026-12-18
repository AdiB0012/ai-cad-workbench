//! The assistant (docs/architecture.md, "AI agent and model gateway").
//!
//! This version holds the conversation of the assistant panel (F-200): the
//! user's messages with their images and selection, the model's replies,
//! and the request each new message sends through the gateway. The agent
//! phases, the context builder and the turn guardrails build on it
//! (F-203 to F-205, F-209, F-307).

use std::collections::BTreeSet;
use std::fmt;

use acw_gateway::{ChatRequest, GatewayError, Image, MediaType, Message, Part, Reply, Role, Stop};
use serde_json::Value;

/// The largest image a message takes: the smallest limit of the R1
/// providers (F-300).
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// The most images one message takes.
pub const MAX_IMAGES: usize = 4;

/// The image bytes one request carries at most. Older images beyond it
/// are left out of the request, newest first kept, so a long conversation
/// stays within what providers accept. One message's images always fit.
pub const IMAGE_BUDGET: usize = MAX_IMAGES * MAX_IMAGE_BYTES;

/// The most tokens a reply may take, until capability detection gives
/// each model its own (F-302).
pub const MAX_TOKENS: u32 = 4096;

/// The instructions before every conversation.
pub const SYSTEM: &str = "You are the assistant in AI CAD Workbench, a desktop app for \
parametric CAD models that are 3D printed. Lengths are in millimetres. When the user has \
selected faces, edges or parts, the message lists them as named references, the way the \
modelling tools take them. In this version you have no tools: you can explain and advise, \
but you cannot read or change the model. Say so when the user asks for a change. Answer in \
the user's language, in plain text without markup.";

/// What the user selected when sending a message, as tools take it
/// (F-110, Appendix B, 5).
#[derive(Debug, Clone, PartialEq)]
pub struct Selected {
    pub part: String,
    /// `face`, `edge` or `part`.
    pub kind: String,
    /// The named reference; a whole part has none.
    pub reference: Option<Value>,
}

/// An image the user attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub id: u64,
    /// The file's name, for the window. The model is not told it.
    pub name: String,
    pub image: Image,
}

/// Where a message stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Written in full.
    Done,
    /// The reply under way.
    Streaming,
    /// The reply reached its token limit.
    CutOff,
    /// The user stopped the reply (F-309).
    Stopped,
    /// The model failed; the entry's error says why.
    Failed,
}

/// One message of the conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub role: Role,
    pub text: String,
    pub images: Vec<Attached>,
    pub selection: Vec<Selected>,
    pub state: State,
    /// Why a reply failed.
    pub error: Option<GatewayError>,
}

/// How a reply ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Ended(Reply),
    Stopped,
    Failed(GatewayError),
}

/// Why the conversation refused a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    /// A reply is under way; it ends or is stopped first.
    TurnRunning,
    /// A message needs text or an image.
    EmptyMessage,
    ImageTooLarge {
        bytes: usize,
    },
    NotAnImage,
    TooManyImages,
    NoSuchImage(u64),
}

impl AgentError {
    /// The code the window names the refusal by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::TurnRunning => "turn_running",
            Self::EmptyMessage => "empty_message",
            Self::ImageTooLarge { .. } => "image_too_large",
            Self::NotAnImage => "not_an_image",
            Self::TooManyImages => "too_many_images",
            Self::NoSuchImage(_) => "no_image",
        }
    }
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TurnRunning => write!(f, "the assistant is still answering"),
            Self::EmptyMessage => write!(f, "the message has no text and no image"),
            Self::ImageTooLarge { bytes } => write!(
                f,
                "the image has {bytes} bytes; an image may have {MAX_IMAGE_BYTES} at most"
            ),
            Self::NotAnImage => write!(f, "the file is not a PNG, JPEG, GIF or WebP image"),
            Self::TooManyImages => write!(f, "a message takes {MAX_IMAGES} images at most"),
            Self::NoSuchImage(id) => write!(f, "no image {id} is attached"),
        }
    }
}

impl std::error::Error for AgentError {}

/// The assistant panel's conversation (F-200).
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    entries: Vec<Entry>,
    /// Images attached to the next message.
    draft: Vec<Attached>,
    next_id: u64,
    /// The reply under way.
    turn: Option<u64>,
}

impl Conversation {
    /// An empty conversation whose ids start at `next_id`. A conversation
    /// that follows another starts where it ended, so a reply that ends
    /// late never names an entry of the new one.
    pub fn starting_at(next_id: u64) -> Self {
        Self {
            entries: Vec::new(),
            draft: Vec::new(),
            next_id,
            turn: None,
        }
    }

    /// The id the next entry or image gets.
    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The images attached to the next message.
    pub fn draft(&self) -> &[Attached] {
        &self.draft
    }

    /// The reply under way: its entry's id.
    pub fn turn(&self) -> Option<u64> {
        self.turn
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Attaches an image to the next message. Its bytes decide whether it
    /// is an image, not its name.
    pub fn attach(&mut self, name: &str, bytes: Vec<u8>) -> Result<u64, AgentError> {
        if self.draft.len() >= MAX_IMAGES {
            return Err(AgentError::TooManyImages);
        }
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(AgentError::ImageTooLarge { bytes: bytes.len() });
        }
        let media_type = MediaType::sniff(&bytes).ok_or(AgentError::NotAnImage)?;
        let id = self.take_id();
        self.draft.push(Attached {
            id,
            name: name.to_string(),
            image: Image {
                media_type,
                bytes: bytes.into(),
            },
        });
        Ok(id)
    }

    /// Takes an image off the next message.
    pub fn detach(&mut self, id: u64) -> Result<(), AgentError> {
        let at = self
            .draft
            .iter()
            .position(|a| a.id == id)
            .ok_or(AgentError::NoSuchImage(id))?;
        self.draft.remove(at);
        Ok(())
    }

    /// Adds the user's message, with the attached images and `selection`,
    /// and a reply that streams. Answers the reply's id, the turn, and the
    /// request to send for it.
    pub fn send(
        &mut self,
        text: &str,
        selection: Vec<Selected>,
    ) -> Result<(u64, ChatRequest), AgentError> {
        if self.turn.is_some() {
            return Err(AgentError::TurnRunning);
        }
        let text = text.trim();
        if text.is_empty() && self.draft.is_empty() {
            return Err(AgentError::EmptyMessage);
        }
        let id = self.take_id();
        let images = std::mem::take(&mut self.draft);
        self.entries.push(Entry {
            id,
            role: Role::User,
            text: text.to_string(),
            images,
            selection,
            state: State::Done,
            error: None,
        });
        let request = self.request();
        let turn = self.take_id();
        self.entries.push(Entry {
            id: turn,
            role: Role::Assistant,
            text: String::new(),
            images: Vec::new(),
            selection: Vec::new(),
            state: State::Streaming,
            error: None,
        });
        self.turn = Some(turn);
        Ok((turn, request))
    }

    /// Ends the reply `turn` with its `text`. Answers whether it was the
    /// reply under way; one that was stopped already, or belongs to an
    /// earlier conversation, changes nothing.
    pub fn finish(&mut self, turn: u64, text: String, outcome: Outcome) -> bool {
        if self.turn != Some(turn) {
            return false;
        }
        self.turn = None;
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == turn) else {
            return false;
        };
        entry.text = text;
        match outcome {
            Outcome::Ended(reply) => {
                entry.state = match reply.stop {
                    Stop::End => State::Done,
                    Stop::MaxTokens => State::CutOff,
                };
            }
            Outcome::Stopped => entry.state = State::Stopped,
            Outcome::Failed(error) => {
                entry.state = State::Failed;
                entry.error = Some(error);
            }
        }
        true
    }

    /// The request for the conversation as it stands: every message but a
    /// reply under way. A reply that failed before it said anything is left
    /// out, and messages of one role in a row become one, so the roles take
    /// turns as providers ask.
    fn request(&self) -> ChatRequest {
        let kept = self.images_within_budget();
        let mut messages: Vec<Message> = Vec::new();
        for entry in &self.entries {
            let parts = match entry.role {
                _ if entry.state == State::Streaming => continue,
                Role::Assistant if entry.text.is_empty() => continue,
                Role::Assistant => vec![Part::Text(entry.text.clone())],
                Role::User => user_parts(entry, &kept),
            };
            match messages.last_mut() {
                Some(last) if last.role == entry.role => last.parts.extend(parts),
                _ => messages.push(Message {
                    role: entry.role,
                    parts,
                }),
            }
        }
        ChatRequest {
            system: SYSTEM.to_string(),
            messages,
            max_tokens: MAX_TOKENS,
        }
    }

    /// The images the request carries: the newest first, while they fit
    /// in [`IMAGE_BUDGET`].
    fn images_within_budget(&self) -> BTreeSet<u64> {
        let mut left = IMAGE_BUDGET;
        let mut kept = BTreeSet::new();
        for entry in self.entries.iter().rev() {
            for attached in entry.images.iter().rev() {
                let bytes = attached.image.bytes.len();
                if bytes <= left {
                    left -= bytes;
                    kept.insert(attached.id);
                } else {
                    left = 0;
                }
            }
        }
        kept
    }
}

/// A user's message as the model gets it: the selection, the images, then
/// the text.
fn user_parts(entry: &Entry, kept: &BTreeSet<u64>) -> Vec<Part> {
    let mut parts = Vec::new();
    if !entry.selection.is_empty() {
        parts.push(Part::Text(selection_text(&entry.selection)));
    }
    let mut left_out = 0;
    for attached in &entry.images {
        if kept.contains(&attached.id) {
            parts.push(Part::Image(attached.image.clone()));
        } else {
            left_out += 1;
        }
    }
    if left_out > 0 {
        parts.push(Part::Text(format!(
            "[{left_out} image(s) the user attached here are left out to keep the request small.]"
        )));
    }
    if !entry.text.is_empty() {
        parts.push(Part::Text(entry.text.clone()));
    }
    parts
}

/// The selection as the model reads it (F-110).
fn selection_text(selection: &[Selected]) -> String {
    let mut text =
        String::from("The user selected these in the model, named as the tools take them:");
    for selected in selection {
        match &selected.reference {
            Some(reference) => {
                text.push_str(&format!(
                    "\n- {} of part {}: {reference}",
                    selected.kind, selected.part
                ));
            }
            None => text.push_str(&format!("\n- the whole part {}", selected.part)),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use acw_gateway::Usage;
    use serde_json::json;

    use super::*;

    fn png(bytes: usize) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
        data.resize(bytes.max(8), 0);
        data
    }

    fn ended(stop: Stop) -> Outcome {
        Outcome::Ended(Reply {
            stop,
            usage: Usage::default(),
        })
    }

    fn texts(message: &Message) -> Vec<String> {
        message
            .parts
            .iter()
            .map(|p| match p {
                Part::Text(text) => text.clone(),
                Part::Image(image) => format!("<{} bytes>", image.bytes.len()),
            })
            .collect()
    }

    #[test]
    fn a_message_carries_its_selection_images_and_text_and_the_turns_alternate() {
        let mut chat = Conversation::starting_at(1);
        let sketch = chat.attach("sketch.png", png(100)).unwrap();
        let face = Selected {
            part: "base_plate".into(),
            kind: "face".into(),
            reference: Some(json!({"face": "plate.end"})),
        };
        let part = Selected {
            part: "upright".into(),
            kind: "part".into(),
            reference: None,
        };
        let (turn, request) = chat
            .send("  Make this 3 mm thicker.\n", vec![face, part])
            .unwrap();
        assert!(chat.draft().is_empty(), "the images went with the message");
        assert_eq!(request.system, SYSTEM);
        assert_eq!(request.max_tokens, MAX_TOKENS);
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.messages[0].role, Role::User);
        assert_eq!(
            texts(&request.messages[0]),
            [
                "The user selected these in the model, named as the tools take them:\n\
                 - face of part base_plate: {\"face\":\"plate.end\"}\n\
                 - the whole part upright",
                "<100 bytes>",
                "Make this 3 mm thicker.",
            ]
        );
        assert_eq!(chat.entries()[0].images[0].id, sketch);
        assert_eq!(chat.entries()[0].images[0].name, "sketch.png");
        assert_eq!(chat.turn(), Some(turn));
        assert_eq!(chat.entries()[1].state, State::Streaming);

        // A second message waits for the reply.
        assert_eq!(chat.send("more", vec![]), Err(AgentError::TurnRunning));
        assert!(chat.finish(turn, "The plate is 4 mm thick.".into(), ended(Stop::End)));
        assert_eq!(chat.entries()[1].state, State::Done);
        assert!(!chat.finish(turn, "again".into(), ended(Stop::End)));

        let (_, request) = chat.send("Why?", vec![]).unwrap();
        let roles: Vec<Role> = request.messages.iter().map(|m| m.role).collect();
        assert_eq!(roles, [Role::User, Role::Assistant, Role::User]);
        assert_eq!(texts(&request.messages[1]), ["The plate is 4 mm thick."]);
        assert_eq!(texts(&request.messages[2]), ["Why?"]);
    }

    #[test]
    fn a_reply_ends_stopped_cut_off_or_failed_with_what_it_said() {
        let mut chat = Conversation::starting_at(1);
        let (turn, _) = chat.send("one", vec![]).unwrap();
        assert!(chat.finish(turn, "Par".into(), Outcome::Stopped));
        assert_eq!(chat.entries()[1].state, State::Stopped);
        assert_eq!(chat.entries()[1].text, "Par");

        let (turn, _) = chat.send("two", vec![]).unwrap();
        assert!(chat.finish(turn, "Long".into(), ended(Stop::MaxTokens)));
        assert_eq!(chat.entries()[3].state, State::CutOff);

        let (turn, _) = chat.send("three", vec![]).unwrap();
        let failed = GatewayError::Network("no connection".into());
        assert!(chat.finish(turn, String::new(), Outcome::Failed(failed)));
        let entry = &chat.entries()[5];
        assert_eq!(entry.state, State::Failed);
        assert_eq!(
            entry.error,
            Some(GatewayError::Network("no connection".into()))
        );

        // The failed reply said nothing, so the two user messages around it
        // go as one; the stopped and cut-off replies go as they ended.
        let (_, request) = chat.send("four", vec![]).unwrap();
        let sent: Vec<(Role, Vec<String>)> = request
            .messages
            .iter()
            .map(|m| (m.role, texts(m)))
            .collect();
        assert_eq!(
            sent,
            [
                (Role::User, vec!["one".to_string()]),
                (Role::Assistant, vec!["Par".to_string()]),
                (Role::User, vec!["two".to_string()]),
                (Role::Assistant, vec!["Long".to_string()]),
                (Role::User, vec!["three".to_string(), "four".to_string()]),
            ]
        );
    }

    #[test]
    fn images_are_checked_by_their_bytes_size_and_number() {
        let mut chat = Conversation::starting_at(1);
        assert_eq!(chat.send("   ", vec![]), Err(AgentError::EmptyMessage));
        assert_eq!(
            chat.attach("notes.txt", b"just text".to_vec()),
            Err(AgentError::NotAnImage)
        );
        assert_eq!(
            chat.attach("huge.png", png(MAX_IMAGE_BYTES + 1)),
            Err(AgentError::ImageTooLarge {
                bytes: MAX_IMAGE_BYTES + 1
            })
        );
        let ids: Vec<u64> = (0..MAX_IMAGES)
            .map(|i| chat.attach(&format!("{i}.png"), png(10)).unwrap())
            .collect();
        assert_eq!(
            chat.attach("one more.png", png(10)),
            Err(AgentError::TooManyImages)
        );
        chat.detach(ids[1]).unwrap();
        assert_eq!(chat.detach(ids[1]), Err(AgentError::NoSuchImage(ids[1])));
        assert_eq!(chat.draft().len(), MAX_IMAGES - 1);

        // An image alone is a message.
        let (_, request) = chat.send("", vec![]).unwrap();
        assert_eq!(texts(&request.messages[0]).len(), MAX_IMAGES - 1);
        assert_eq!(AgentError::TooManyImages.code(), "too_many_images");
        assert_eq!(
            AgentError::NotAnImage.to_string(),
            "the file is not a PNG, JPEG, GIF or WebP image"
        );
    }

    #[test]
    fn older_images_are_left_out_once_the_request_is_full() {
        let mut chat = Conversation::starting_at(1);
        // Two messages with a full set of the largest images: only the
        // newest message's images fit.
        for round in 0..2 {
            for i in 0..MAX_IMAGES {
                chat.attach(&format!("{round}-{i}.png"), png(MAX_IMAGE_BYTES))
                    .unwrap();
            }
            let (turn, _) = chat.send(&format!("round {round}"), vec![]).unwrap();
            chat.finish(turn, "ok".into(), ended(Stop::End));
        }
        let (_, request) = chat.send("and now?", vec![]).unwrap();
        let first = texts(&request.messages[0]);
        assert_eq!(
            first,
            [
                "[4 image(s) the user attached here are left out to keep the request small.]",
                "round 0"
            ]
        );
        let images = request.messages[2]
            .parts
            .iter()
            .filter(|p| matches!(p, Part::Image(_)))
            .count();
        assert_eq!(images, MAX_IMAGES);
    }

    #[test]
    fn a_new_conversation_never_reuses_the_ids_of_the_one_before() {
        let mut chat = Conversation::starting_at(1);
        let (turn, _) = chat.send("one", vec![]).unwrap();
        let mut next = Conversation::starting_at(chat.next_id());
        let (other, _) = next.send("two", vec![]).unwrap();
        assert!(other > turn);
        // The late end of the old reply does not touch the new one.
        assert!(!next.finish(turn, "late".into(), Outcome::Stopped));
        assert_eq!(next.turn(), Some(other));
    }
}
