//! Calls that are refused for the same reason again and again (F-201,
//! F-209).
//!
//! A refusal says what is right, and a model that reads it goes on. A small
//! one may still send the same call again: on 2026-12-25 a local one did up
//! to 46 times in a row, until the turn's limit. So the third refusal for
//! one reason says so in plain words, and the fifth ends the turn.
//!
//! What counts is replies, not calls: a reply that makes the same mistake in
//! five calls has read no refusal yet. A call that works clears its tool's
//! refusals, since the model found the way.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{Called, Entry, Ran, change_key, tool_name};

/// The replies refused for one reason from which on the refusal says so.
pub(crate) const HINT_AT: u32 = 3;

/// The replies refused for one reason after which the turn stops.
pub(crate) const STOP_AT: u32 = 5;

/// Why a call was refused, the same for two calls that made the same
/// mistake; `None` for a call that worked or did not run.
fn reason(called: &Called) -> Option<String> {
    let Ran::Answered(envelope) = &called.ran else {
        return None;
    };
    let error = envelope.get("error").filter(|e| e.is_object())?;
    let text = |field: &str| error[field].as_str().unwrap_or_default();
    let (code, message) = (text("code"), text("message"));
    let tool = tool_name(&called.call.name);
    Some(match code {
        // One tool after the other that the phase does not have is one
        // mistake.
        "DENIED" => format!("DENIED {}", message.replace(tool, "")),
        // The message says what is wrong with the input, so a call that is
        // wrong in another way gives another one.
        "INVALID_INPUT" | "REF_NOT_FOUND" | "REF_AMBIGUOUS" => {
            format!("{tool} {code} {} {message}", text("field"))
        }
        // The kernel's messages do not say which sizes failed. A model that
        // looks for a radius that works sends another input each time.
        _ => format!("{tool} {code} {}", change_key(tool, &called.call.input)),
    })
}

/// How often a turn was refused for the reasons its last reply was.
#[derive(Debug, Default)]
pub(crate) struct Times {
    /// For each call of the last reply, in how many replies the turn was
    /// refused for the same reason, this one included: 0 for a call that was
    /// not refused.
    pub calls: Vec<u32>,
    /// The most of them for a mistake that still stands at the end of the
    /// reply: a later call of it may have got the tool right.
    pub standing: u32,
}

/// Counts the refusals of a turn up to its last reply. `entries` starts with
/// the turn and ends with that reply.
pub(crate) fn times(entries: &[Entry]) -> Times {
    // By reason: the tool, the last reply it came in, and in how many.
    let mut seen: BTreeMap<String, (String, u64, u32)> = BTreeMap::new();
    let mut calls = Vec::new();
    for entry in entries {
        calls.clear();
        for called in &entry.calls {
            let tool = tool_name(&called.call.name);
            if called.ok() {
                seen.retain(|_, (of, ..)| of != tool);
            }
            let Some(reason) = reason(called) else {
                calls.push(0);
                continue;
            };
            let (_, reply, count) = seen
                .entry(reason)
                .or_insert_with(|| (tool.to_string(), entry.id, 1));
            if *reply != entry.id {
                (*reply, *count) = (entry.id, *count + 1);
            }
            calls.push(*count);
        }
    }
    let last = entries.last().map(|entry| entry.id);
    let standing = seen
        .values()
        .filter(|(_, reply, _)| Some(*reply) == last)
        .map(|(.., count)| *count)
        .max()
        .unwrap_or(0);
    Times { calls, standing }
}

/// The refusal that came again most often and still stood at the end of a
/// turn: the tool, and its message. `entries` as for [`times`].
pub(crate) fn last(entries: &[Entry]) -> Option<(&str, &str)> {
    let counts = times(entries).calls;
    let calls = entries.last()?.calls.iter().zip(counts);
    let refused = calls.filter(|(_, times)| *times > 0);
    let (called, _) = refused.max_by_key(|(_, times)| *times)?;
    let Ran::Answered(envelope) = &called.ran else {
        return None;
    };
    Some((
        tool_name(&called.call.name),
        envelope["error"]["message"].as_str()?,
    ))
}

/// What a model reads after a refusal that came `times` times.
pub(crate) fn hint(called: &Called, times: u32) -> Option<String> {
    if times < HINT_AT {
        return None;
    }
    let shown = match &called.ran {
        Ran::Answered(Value::Object(envelope)) => envelope["error"].get("example").is_some(),
        _ => false,
    };
    let how = if shown {
        "Do what `message` says: `example` shows how, so copy it, with your own names and sizes"
    } else {
        "Do what `message` says, or take another way"
    };
    Some(format!(
        "Your calls were refused {times} times for this same reason. The same call always gets \
         the same answer. {how}. After {STOP_AT} times your turn stops."
    ))
}
