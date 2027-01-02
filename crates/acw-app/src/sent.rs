//! What the window was sent last, and the selection (F-110, NF-05).
//!
//! A command can hold the workbench for minutes, such as the assistant's
//! Verify of a whole car. What the window holds is kept apart from it here,
//! so a snapshot never waits for a command, and neither does a click: it
//! means the meshes the window holds, and it changes nothing of the model.
//!
//! One lock numbers every patch and sends it, so the window gets them in
//! their order. Whoever holds the workbench may take it, never the other way
//! round.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value, json};

use crate::selection::{Selected, Target, refreshed, resolve};
use crate::workbench::{Failure, Patch, Slices, Snapshot, diff, no_project, recovery_waiting};

/// What the window holds. Its clones are one.
#[derive(Clone, Default)]
pub struct Sent(Arc<Mutex<Snapshot>>);

impl Sent {
    fn lock(&self) -> MutexGuard<'_, Snapshot> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything the window holds.
    pub fn snapshot(&self) -> Snapshot {
        self.lock().clone()
    }

    pub fn revision(&self) -> u64 {
        self.lock().revision
    }

    /// Reads what the window holds.
    pub fn look<T>(&self, read: impl FnOnce(&Slices) -> T) -> T {
        read(&self.lock().slices)
    }

    /// What the user selected. It belongs to the open project.
    pub fn selection(&self) -> Vec<Selected> {
        self.look(|slices| slices.selection.clone())
    }

    /// The window is to hold `now`: hands the patch to `send`, if anything
    /// changed. The selection is the one here, which the user may have
    /// changed since `now` was put together. It lasts while the model has
    /// its names (F-106), and not when its project was let go of.
    pub fn update(&self, mut now: Slices, let_go: bool, send: impl FnOnce(&Patch)) {
        let mut sent = self.lock();
        let selection = if let_go {
            Vec::new()
        } else {
            sent.slices.selection.clone()
        };
        now.selection = selection
            .into_iter()
            .filter_map(|selected| refreshed(selected, &now.meshes))
            .collect();
        if let Some(set) = diff(&sent.slices, &now) {
            sent.slices = now;
            advance(&mut sent, set, send);
        }
    }

    /// Selects what `target` names, in place of the selection, or, with
    /// `add`, as well: what is selected already is then taken out. Answers
    /// the revision the window is at then.
    pub fn select(
        &self,
        target: &Target,
        add: bool,
        send: impl FnOnce(&Patch),
    ) -> Result<u64, Failure> {
        let mut sent = self.lock();
        if sent.slices.recovery.is_some() {
            return Err(recovery_waiting());
        }
        if sent.slices.project.is_none() {
            return Err(no_project());
        }
        let named = resolve(target, &sent.slices.meshes)?;
        let mut selection = if add {
            sent.slices.selection.clone()
        } else {
            Vec::new()
        };
        if named.iter().all(|s| selection.contains(s)) {
            selection.retain(|s| !named.contains(s));
        } else {
            for one in named {
                if !selection.contains(&one) {
                    selection.push(one);
                }
            }
        }
        Ok(reselect(&mut sent, selection, send))
    }

    /// Selects nothing.
    pub fn select_nothing(&self, send: impl FnOnce(&Patch)) -> u64 {
        reselect(&mut self.lock(), Vec::new(), send)
    }
}

fn reselect(sent: &mut Snapshot, selection: Vec<Selected>, send: impl FnOnce(&Patch)) -> u64 {
    if sent.slices.selection != selection {
        let set = Map::from_iter([("selection".to_string(), json!(selection))]);
        sent.slices.selection = selection;
        advance(sent, set, send);
    }
    sent.revision
}

fn advance(sent: &mut Snapshot, set: Map<String, Value>, send: impl FnOnce(&Patch)) {
    let base = sent.revision;
    sent.revision += 1;
    send(&Patch {
        base,
        revision: sent.revision,
        set,
    });
}
