//! Who set a value, and when (F-208): read from the action logs that the
//! timeline reads (F-213), so nothing keeps a second record of it.
//!
//! Each call in a log carries the part graph it left and the parameters it
//! wrote. A field's value was set by the first of the newest entries that
//! hold it as it is now: the one before holds another value, or does not have
//! the feature yet. Entries that were undone or lost do not count. An entry
//! that only gave a parameter another name set nothing, so the search goes on
//! to the entry before it.
//!
//! The answer is never a guess. When the newest entry holds another value
//! than the model, the project was edited outside the app or its logs are
//! gone, and nobody is named.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use acw_core::Source;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::edit::{field_at, position, to_input};
use crate::parameter::intent_record;
use crate::timeline::{Made, Place, Timeline};

/// Who set a value, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetBy {
    pub by: By,
    /// RFC 3339, in UTC.
    pub at: String,
    /// The step made a number that was there into a parameter.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made_parameter: bool,
    /// The reason given for the step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

// Whose step it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum By {
    User,
    Ai,
    Script,
    /// Another program, through the MCP server.
    Program,
}

impl From<Source> for By {
    fn from(source: Source) -> Self {
        match source {
            // The user picks the fix.
            Source::Hand | Source::Recovery => Self::User,
            Source::AiTurn => Self::Ai,
            Source::Script => Self::Script,
            Source::McpClient => Self::Program,
        }
    }
}

/// The value somebody asks about, as the model holds it now.
#[derive(Debug, Clone, Copy)]
pub enum Asked<'a> {
    /// A field of a feature, by its path in the feature's inputs, see
    /// [`field_at`].
    Field {
        part: &'a str,
        feature: &'a str,
        path: &'a str,
        now: &'a Value,
    },
    /// A parameter, by its expression as written.
    Parameter { name: &'a str, now: &'a str },
}

/// The history of the open project, for the tools that say who set a value.
///
/// The app gives the command path its timeline
/// ([`CommandPath::with_story`](crate::CommandPath::with_story)). Without
/// one, as in a replay, a trial of a fix or a test, nobody is named.
pub trait Story {
    fn set_by(&self, asked: &Asked<'_>) -> Option<SetBy>;
}

/// No history: nobody is named.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoStory;

impl Story for NoStory {
    fn set_by(&self, _: &Asked<'_>) -> Option<SetBy> {
        None
    }
}

/// Where the logs hold the answer: what [`Trace::find`] reads.
#[derive(Debug, Clone, Default)]
pub struct Trace {
    /// The newest first.
    entries: Vec<Made>,
}

impl Timeline {
    /// The entries that can have set what `asked` names. It reads no file, so
    /// a timeline that others wait for is free again at once. Empty while the
    /// earlier sessions are still being read: the value may be older than the
    /// entries known so far.
    pub fn trace(&self, asked: &Asked<'_>) -> Trace {
        if self.is_reading() {
            return Trace::default();
        }
        Trace {
            entries: match asked {
                Asked::Field { part, .. } => {
                    self.that_wrote(|wrote| wrote.parts.contains_key(*part))
                }
                // A parameter had other names before.
                Asked::Parameter { .. } => self.that_wrote(|wrote| !wrote.parameters.is_empty()),
            },
        }
    }
}

impl Trace {
    /// Looks the answer up in the log files.
    pub fn find(&self, asked: &Asked<'_>) -> Option<SetBy> {
        let mut logs = Logs::default();
        match *asked {
            Asked::Field {
                part,
                feature,
                path,
                now,
            } => {
                let value = |call: &Call| call.field(part, feature, path);
                let (entry, now) = self.field(&mut logs, part, now, &value)?;
                // The call of the entry that did it, for its reason.
                let mut by = None;
                for place in entry.wrote.parts.get(part)?.iter().rev() {
                    let call = logs.call(place)?;
                    if value(&call).as_ref() != Some(&now) {
                        break;
                    }
                    by = Some(call);
                }
                let by = by?;
                let reason = by.reason(|_, about| {
                    about.part.as_deref() == Some(part) && about.feature.as_deref() == Some(feature)
                });
                Some(entry.set_by(&by, reason))
            }
            Asked::Parameter { name, now } => self.parameter(&mut logs, name, now),
        }
    }

    /// The entry since which a field holds `now`, and what it held then: the
    /// same, but for the names of parameters.
    fn field(
        &self,
        logs: &mut Logs,
        part: &str,
        now: &Value,
        value: &impl Fn(&Call) -> Option<Value>,
    ) -> Option<(&Made, Value)> {
        let mut now = now.clone();
        let mut since: Option<&Made> = None;
        for entry in &self.entries {
            let last = entry.wrote.parts.get(part)?.last()?;
            let Some(then) = value(&logs.call(last)?) else {
                break;
            };
            if then != now {
                if !since.is_some_and(|entry| entry.wrote.renames) {
                    break;
                }
                now = then;
            }
            since = Some(entry);
        }
        Some((since?, now))
    }

    fn parameter(&self, logs: &mut Logs, name: &str, now: &str) -> Option<SetBy> {
        let mut name = name.to_owned();
        let mut set = None;
        for entry in &self.entries {
            let Some(places) = entry.wrote.parameters.get(&name) else {
                continue;
            };
            let call = logs.call(places.last()?)?;
            let Some(Some(text)) = call.parameters().get(&name) else {
                break;
            };
            if set.is_none() && text != now {
                return None;
            }
            let record = intent_record(&name);
            let reason = call.reason(|id, _| *id == record);
            set = Some(entry.set_by(&call, reason));
            if !entry.wrote.renames {
                break;
            }
            let named = |key: &str| call.input.get(key).and_then(Value::as_str);
            if named("to") == Some(&name)
                && let Some(before) = named("name")
            {
                name = before.to_owned();
            }
        }
        set
    }
}

impl Made {
    fn set_by(&self, call: &Call, reason: Option<String>) -> SetBy {
        SetBy {
            by: self.by.into(),
            at: self.at.clone(),
            made_parameter: call.tool.split('@').next() == Some("make_parameter"),
            reason,
        }
    }
}

/// The logs that are open for reading.
#[derive(Default)]
struct Logs(BTreeMap<Arc<Path>, BufReader<File>>);

impl Logs {
    /// The call logged at `place`. `None` for a line that cannot be read, or
    /// is not where it was.
    fn call(&mut self, place: &Place) -> Option<Call> {
        let log = match self.0.entry(Arc::clone(&place.log)) {
            Entry::Occupied(open) => open.into_mut(),
            Entry::Vacant(new) => new.insert(BufReader::new(File::open(&place.log).ok()?)),
        };
        log.seek(SeekFrom::Start(place.at)).ok()?;
        let mut line = Vec::new();
        log.read_until(b'\n', &mut line).ok()?;
        serde_json::from_slice(&line).ok()
    }
}

/// The fields of a logged call that say what it set.
#[derive(Deserialize)]
struct Call {
    tool: String,
    #[serde(default)]
    input: Value,
    result: Answer,
}

#[derive(Deserialize)]
struct Answer {
    change: Change,
}

#[derive(Deserialize)]
struct Change {
    #[serde(default)]
    parts: BTreeMap<String, Value>,
    #[serde(default)]
    parameters: BTreeMap<String, Option<String>>,
    #[serde(default)]
    intents: BTreeMap<String, Option<About>>,
}

/// A reason, and what it is about.
#[derive(Deserialize)]
struct About {
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    feature: Option<String>,
    text: String,
}

impl Call {
    fn parameters(&self) -> &BTreeMap<String, Option<String>> {
        &self.result.change.parameters
    }

    /// The field at `path` of a feature, as its add tool takes it, after the
    /// call.
    fn field(&self, part: &str, feature: &str, path: &str) -> Option<Value> {
        let graph = self.result.change.parts.get(part)?;
        let features = graph.get("features")?.as_array()?;
        let feature = features.get(position(features, feature)?)?;
        field_at(&to_input(feature), path).cloned()
    }

    /// The reason the call wrote for what `wanted` picks.
    fn reason(&self, wanted: impl Fn(&String, &About) -> bool) -> Option<String> {
        let mut intents = self.result.change.intents.iter();
        intents.find_map(|(id, about)| {
            let about = about.as_ref().filter(|about| wanted(id, about))?;
            Some(about.text.clone())
        })
    }
}
