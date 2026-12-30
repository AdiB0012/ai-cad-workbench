//! Who set a value, and when (F-208): read from the action logs that the
//! timeline reads (F-213), so nothing keeps a second record of it.
//!
//! Each call in a log carries the part graph it left and the parameters it
//! wrote. A field's value was set by the first of the newest calls that hold
//! it as it is now: the one before holds another value, or does not have the
//! feature yet. Entries that were undone or lost do not count. A call that
//! gave a parameter another name set nothing, so the search goes on before
//! it.
//!
//! The answer is never a guess. A project can be edited outside the app
//! between two sessions, and logs can be gone. So nobody is named when the
//! newest call holds another value than the model, and the first call of a
//! session that wrote the part is named only when its own input gives the
//! value.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use acw_core::{Source, expr};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::edit::{position, value_at};
use crate::fit_feedback::FIT_CORRECTION;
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
                let field = Field {
                    part,
                    feature,
                    path,
                };
                let (entry, call) = self.field(&mut logs, field, now)?;
                let reason = call.reason(|_, about| {
                    about.part.as_deref() == Some(part) && about.feature.as_deref() == Some(feature)
                });
                Some(entry.set_by(&call, reason))
            }
            Asked::Parameter { name, now } => self.parameter(&mut logs, name, now),
        }
    }

    /// The call since which `field` holds `now`, but for the names of
    /// parameters, and its entry.
    fn field(&self, logs: &mut Logs, field: Field<'_>, now: &Value) -> Option<(&Made, Call)> {
        let mut now = now.clone();
        let mut entries = self.entries.iter().peekable();
        // What the newest entry left has to be what the model holds.
        let newest = entries.peek()?.wrote.parts.get(field.part)?.last()?;
        if logs.call(newest)?.value(field).as_ref() != Some(&now) {
            return None;
        }
        while let Some(entry) = entries.next() {
            let calls = entry.wrote.parts.get(field.part)?;
            // What the entry before left, and where that is logged.
            let before = match entries.peek() {
                Some(older) => {
                    let last = older.wrote.parts.get(field.part)?.last()?;
                    Some((last, logs.call(last)?.value(field)))
                }
                None => None,
            };
            if matches!(&before, Some((_, Some(then))) if *then == now) {
                continue;
            }
            // The entry changed it, or came upon it: the calls from the last
            // to the first.
            let mut later: Option<Call> = None;
            for place in calls.iter().rev() {
                let call = logs.call(place)?;
                let then = call.value(field);
                if then.as_ref() != Some(&now) {
                    let set = later?;
                    if !set.renames() {
                        return Some((entry, set));
                    }
                    now = then?;
                }
                later = Some(call);
            }
            let first = later?;
            match before {
                // Only names were other ones.
                Some((_, Some(then))) if then == now || first.renames() => now = then,
                // Nothing comes between two calls of one session.
                Some((last, _)) if last.log == calls.first()?.log => {
                    return Some((entry, first));
                }
                _ => return first.gives(field, &now).then_some((entry, first)),
            }
        }
        None
    }

    fn parameter(&self, logs: &mut Logs, name: &str, now: &str) -> Option<SetBy> {
        let mut name = name.to_owned();
        let mut newest = true;
        for entry in &self.entries {
            // The calls of the entry from the last to the first, under the
            // name the parameter had then.
            let mut until = u64::MAX;
            let last = |name: &str, until: u64| {
                let places = entry.wrote.parameters.get(name)?;
                places.iter().rev().find(|place| place.at < until)
            };
            while let Some(place) = last(&name, until) {
                let call = logs.call(place)?;
                let text = call.parameters().get(&name)?.as_deref()?;
                if newest && text != now {
                    return None;
                }
                newest = false;
                if !call.renames() {
                    let record = intent_record(&name);
                    let reason = call.reason(|id, _| *id == record);
                    return Some(entry.set_by(&call, reason));
                }
                // It got its name here, or a parameter it uses did.
                if call.given("to") == Some(&name) {
                    call.given("name")?.clone_into(&mut name);
                }
                until = place.at;
            }
        }
        None
    }
}

/// A field of a feature, by its path in the feature's inputs.
#[derive(Clone, Copy)]
struct Field<'a> {
    part: &'a str,
    feature: &'a str,
    path: &'a str,
}

impl Made {
    fn set_by(&self, call: &Call, reason: Option<String>) -> SetBy {
        SetBy {
            by: self.by.into(),
            at: self.at.clone(),
            made_parameter: call.name() == "make_parameter",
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
    #[serde(default)]
    measure: Value,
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

    /// The tool, without its version.
    fn name(&self) -> &str {
        self.tool.split('@').next().unwrap_or_default()
    }

    /// Whether it only gave a parameter another name.
    fn renames(&self) -> bool {
        self.name() == "rename_parameter"
    }

    fn given(&self, key: &str) -> Option<&str> {
        self.input.get(key)?.as_str()
    }

    /// The value of `field` after the call.
    fn value(&self, field: Field<'_>) -> Option<Value> {
        let graph = self.result.change.parts.get(field.part)?;
        let features = graph.get("features")?.as_array()?;
        let feature = features.get(position(features, field.feature)?)?;
        value_at(feature, field.path)
    }

    /// Whether the call's own input gives `field` its value `now`. A call
    /// that does not only came upon it.
    fn gives(&self, field: Field<'_>, now: &Value) -> bool {
        let Field {
            part,
            feature,
            path,
        } = field;
        match self.name() {
            "add_joint" => self.made("added", part, feature),
            // The teeth of both gears become parameters (F-410).
            "gear_mesh" => {
                path == "teeth"
                    && ["pinion", "gear"].iter().any(|key| {
                        self.input
                            .get(key)
                            .is_some_and(|at| at["part"] == part && at["id"] == feature)
                    })
            }
            "add_ready_part" => self.made("parts", part, feature),
            // Its sketches and its shell are named after the body.
            "add_body_over" | "add_traced_body" => self.wrote(part, feature),
            "propose_fit_correction" => self.given("part") == Some(part) && path == FIT_CORRECTION,
            _ if self.given("part") != Some(part) || self.given("id") != Some(feature) => false,
            "set_feature" => {
                let key = path.split(['.', '[']).next().unwrap_or(path);
                let set = self.input.get("set");
                set.is_some_and(|set| set.get(key).is_some())
            }
            "edit_sketch" => {
                let entity = path.strip_prefix("entities[");
                let entity = entity.and_then(|rest| rest.split(']').next());
                let upsert = self.input.get("upsert").and_then(Value::as_array);
                upsert.into_iter().flatten().any(|given| {
                    given.get("id").and_then(Value::as_str) == entity && entity.is_some()
                })
            }
            // It stands in the number, and in those in line with it.
            "make_parameter" => {
                let text = now.get("expr").and_then(Value::as_str);
                let names = text.and_then(|text| expr::parse(text).ok());
                self.given("name")
                    .is_some_and(|name| names.is_some_and(|e| e.names().contains(name)))
            }
            tool => tool.starts_with("add_"),
        }
    }

    /// Whether the call measured under `key` that it made `feature` in
    /// `part`.
    fn made(&self, key: &str, part: &str, feature: &str) -> bool {
        let made = self.result.measure.get(key).and_then(Value::as_array);
        made.into_iter().flatten().any(|made| {
            let features = made.get("features").and_then(Value::as_array);
            made.get("part").and_then(Value::as_str) == Some(part)
                && features.is_some_and(|ids| ids.iter().any(|id| id == feature))
        })
    }

    /// Whether the call wrote a reason for `feature` in `part`.
    fn wrote(&self, part: &str, feature: &str) -> bool {
        let is = |id: &Option<String>, name: &str| id.as_deref() == Some(name);
        self.reason(|_, about| is(&about.part, part) && is(&about.feature, feature))
            .is_some()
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
