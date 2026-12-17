//! The action log: every call and every transaction step, from every
//! source, in one log (F-213, AC-05).
//!
//! Each event is enough to replay the session: a call keeps the input it
//! was given and the envelope it got, a turn keeps its begin and its end,
//! and undo and redo keep who asked for them. The file log in `logs/agent/`
//! and replay build on these events.

use acw_core::Source;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::policy::Actor;

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// A hand edit: one call committed at once (F-107, F-902).
    Edit {
        at: String,
        tool: String,
        input: Value,
        result: Value,
        /// The revision the edit made; none when it was refused or changed
        /// nothing.
        revision: Option<u64>,
    },
    /// An AI turn, a script or an MCP session opened its workspace.
    Begin {
        at: String,
        source: Source,
        based_on: u64,
    },
    /// A call inside the open workspace.
    Call {
        at: String,
        actor: Actor,
        tool: String,
        input: Value,
        result: Value,
    },
    /// Recovery stepped back over the last call (F-214).
    StepBack { at: String, by: Actor },
    /// The user accepted the workspace as one undo step.
    Accept {
        at: String,
        by: Actor,
        label: String,
        revision: Option<u64>,
    },
    /// The workspace was dropped.
    Reject { at: String, by: Actor },
    Undo {
        at: String,
        by: Source,
        revision: u64,
    },
    Redo {
        at: String,
        by: Source,
        revision: u64,
    },
}

/// Where events go. Writing the log never blocks an edit: the journal
/// keeps the edits (NF-08), the action log keeps their story.
pub trait ActionLog {
    fn record(&mut self, event: &Event);
}

/// An action log in memory, for tests and headless runs.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MemoryLog {
    pub events: Vec<Event>,
}

impl ActionLog for MemoryLog {
    fn record(&mut self, event: &Event) {
        self.events.push(event.clone());
    }
}
