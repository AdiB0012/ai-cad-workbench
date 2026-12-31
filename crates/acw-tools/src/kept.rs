//! The staged changes of a run as the text of a file, while they wait for the
//! user (F-215): what [`CommandPath::staged_calls`] gives, and
//! [`CommandPath::resume`] takes in a later session.
//!
//! The file says which run they are of and on which model they were made, so
//! that they never go onto another one. Each call stands in it as in the
//! action log, with its secrets replaced (NF-13). Its change stands beside it
//! exactly as it was staged, as in the journal.
//!
//! [`CommandPath::staged_calls`]: crate::CommandPath::staged_calls
//! [`CommandPath::resume`]: crate::CommandPath::resume

use acw_core::ProjectState;
use acw_core::rebuild::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::log::{Event, redacted};

/// The version of the file.
pub const KEPT_SCHEMA_VERSION: u32 = 1;

/// What the file holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The run, by its plan's id in the conversation's file.
    pub run: u64,
    /// The [`digest`] of the model the calls were made on.
    pub base: String,
    pub calls: Vec<Event>,
}

/// The SHA-256 of everything `model` holds, in hex.
pub fn digest(model: &ProjectState) -> String {
    let whole = ProjectState::new().diff(model);
    let whole = serde_json::to_value(whole).unwrap_or_default();
    sha256_hex(whole.to_string().as_bytes())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema_version: u32,
    run: u64,
    base: String,
    calls: Vec<Line>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    /// Without its change.
    call: Event,
    change: Value,
}

/// The `change` of a call's result.
fn change_in(call: &mut Event) -> Option<&mut Value> {
    let Event::Call { result, .. } = call else {
        return None;
    };
    result.get_mut("change")
}

/// The text of the file for `calls` of the run `run`, made on the model with
/// the digest `base`.
pub fn text(run: u64, base: &str, calls: &[Event]) -> String {
    let line = |call: &Event| {
        let mut call = call.clone();
        let change = change_in(&mut call).map(Value::take).unwrap_or_default();
        Line {
            call: redacted(&call),
            change,
        }
    };
    let file = File {
        schema_version: KEPT_SCHEMA_VERSION,
        run,
        base: base.to_string(),
        calls: calls.iter().map(line).collect(),
    };
    let mut text = serde_json::to_string(&file).unwrap_or_default();
    text.push('\n');
    text
}

/// Reads what the file holds, or says why it cannot be read.
pub fn read(file: &[u8]) -> Result<Kept, String> {
    /// The version comes first, so a file of a newer app is named as such.
    #[derive(Deserialize)]
    struct Version {
        schema_version: u32,
    }
    let version: Version = serde_json::from_slice(file).map_err(|e| e.to_string())?;
    if version.schema_version != KEPT_SCHEMA_VERSION {
        return Err(format!(
            "schema version {} is not {KEPT_SCHEMA_VERSION}, the version this app reads",
            version.schema_version
        ));
    }
    let file: File = serde_json::from_slice(file).map_err(|e| e.to_string())?;
    let calls = file.calls.into_iter().map(|mut line| {
        let change = change_in(&mut line.call).ok_or("it holds a call without a change")?;
        *change = line.change;
        Ok(line.call)
    });
    Ok(Kept {
        run: file.run,
        base: file.base,
        calls: calls.collect::<Result<_, String>>()?,
    })
}
