//! The timeline of a project: every change, print and export in the order
//! they happened, read from the action logs of all its sessions (F-213,
//! AC-05; architecture, "Timeline").
//!
//! The log holds more than a reader wants: each call of a build, each
//! refused try, each reply's tokens. An entry is one step as the undo
//! history counts it, one print or one export. Undo and redo are no entries
//! of their own: they mark the step they took back.
//!
//! A line is read for the few fields an entry needs, so the part graphs in
//! it cost little. A line that cannot be read is left out and counted: a
//! timeline with a gap says more than none.
//!
//! An entry also keeps where in the logs its calls are, so that who set a
//! value can be looked up without a second record of it ([`crate::story`]).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acw_core::Source;
use acw_core::prints::{PrintRecord, PrintResult};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::log::{AcceptedStage, LOG_SCHEMA_VERSION, folder};
use crate::tools::export::VERSION_DIGITS;

/// The tools whose calls write or open a file outside the model. A test
/// holds them against the registry.
const EXPORTS: [&str; 7] = [
    "export",
    "export_plate",
    "export_shopping_list",
    "export_slicer_3mf",
    "export_test_piece",
    "open_in_slicer",
    "start_print",
];

/// Where the ids of the open session's entries start. The earlier sessions
/// are read later and count from 0, so an id never changes and a higher one
/// is always later. A window's number holds it exactly.
const OPEN_SESSION: u64 = 1 << 40;

/// One entry of the timeline.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    /// Higher is later. It holds while the project is open.
    pub id: u64,
    /// When, as RFC 3339 in UTC.
    pub at: String,
    pub by: Source,
    #[serde(flatten)]
    pub what: What,
    /// What the step was called when it was made, in the language of then;
    /// empty for an export of the assistant.
    pub label: String,
    /// The parts it changed, in the order it changed them.
    pub parts: Vec<Touched>,
    /// The parameters it set, renamed or deleted.
    pub parameters: Vec<String>,
    /// Whether undo or redo can still reach it.
    pub step: Option<Reach>,
    /// When it was undone, while it is.
    pub undone: Option<String>,
    /// The project does not hold it: the app ended before it was saved, and
    /// the user kept the files (F-115).
    pub lost: bool,
    /// The conversation an assistant's entry came from, by its id (D-11).
    pub chat: Option<String>,
    /// The revision that made it.
    #[serde(skip)]
    revision: Option<u64>,
    /// Each undo and redo of it: the revision it made, and when it was if
    /// it was an undo.
    #[serde(skip)]
    turns: Vec<(u64, Option<String>)>,
    /// The timeline's stamp when the entry last changed.
    #[serde(skip)]
    stamp: u64,
    /// Where the logs hold what it made of parts and parameters.
    #[serde(skip)]
    wrote: Arc<Wrote>,
}

/// A line of a log: the file, and where in it the line starts.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    pub log: Arc<Path>,
    pub at: u64,
}

/// The calls of an entry that wrote part graphs and parameters, in order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Wrote {
    pub parts: BTreeMap<String, Vec<Place>>,
    pub parameters: BTreeMap<String, Vec<Place>>,
}

/// An entry the project holds, as far as who set a value goes.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    pub at: String,
    pub by: Source,
    pub wrote: Arc<Wrote>,
}

/// What kind of entry it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum What {
    /// A change of the model: a hand edit, an accepted build or fix.
    Change,
    /// The user's word on a print (F-903).
    Print {
        result: PrintResult,
        note: Option<String>,
        /// The first digits of the part's version.
        version: String,
        /// How many pieces of it, where the user said so.
        pieces: Option<u32>,
    },
    /// The user's word on a whole build plate (F-511).
    Plate {
        plate: u32,
        prints: Vec<PlatePrint>,
        note: Option<String>,
    },
    /// The user's word that a test piece was printed (F-513).
    TestPiece { note: Option<String> },
    /// A file written, opened in the slicer or sent to print (F-700, F-509,
    /// F-807).
    Export {
        tool: String,
        format: Option<String>,
        /// Its path in the project folder.
        file: Option<String>,
        /// The slicer it was opened in, or the program that sends it to the
        /// printer.
        slicer: Option<String>,
    },
    /// A version the user kept (F-114). No log tells of it: its file does.
    Version {
        /// Its id.
        version: String,
        /// What it was called when the timeline was read or it was kept.
        name: String,
    },
}

/// A version the user kept, as the timeline shows it (F-114).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptVersion {
    pub id: String,
    /// When, as RFC 3339 in UTC.
    pub at: String,
    pub name: String,
}

impl KeptVersion {
    fn what(self) -> (String, What) {
        let Self { id, at, name } = self;
        (at, What::Version { version: id, name })
    }
}

/// What came of a part on a build plate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatePrint {
    pub part: String,
    pub result: PrintResult,
    #[serde(rename(deserialize = "piece_count"))]
    pub pieces: u32,
    pub version: String,
}

/// A part an entry changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Touched {
    pub part: String,
    /// The features it added, changed or deleted; none when it was about
    /// the part as a whole, such as its target.
    pub features: Vec<String>,
}

/// How the undo history reaches a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    Undo,
    Redo,
}

/// What a call changed, collected over the calls of a workspace.
#[derive(Debug, Clone, Default)]
struct Changed {
    parts: Vec<Touched>,
    /// The parts it made: those count as a whole.
    made: Vec<String>,
    parameters: Vec<String>,
    wrote: Wrote,
}

impl Changed {
    fn part(&mut self, part: &str) -> &mut Vec<String> {
        let at = self.parts.iter().position(|t| t.part == part);
        let at = at.unwrap_or_else(|| {
            self.parts.push(Touched {
                part: part.to_owned(),
                features: Vec::new(),
            });
            self.parts.len() - 1
        });
        &mut self.parts[at].features
    }

    fn feature(&mut self, part: &str, feature: &str) {
        let features = self.part(part);
        if !features.iter().any(|f| f == feature) {
            features.push(feature.to_owned());
        }
    }

    /// What the call `tool` with `input` changed, by its `answer`.
    fn of(tool: &str, input: &Value, answer: &Answer) -> Self {
        let mut changed = Self::default();
        let text = |value: &Value, key: &str| value.get(key)?.as_str().map(str::to_owned);
        if let Some(part) = text(input, "part") {
            match text(input, "id") {
                Some(id) => changed.feature(&part, &id),
                None => {
                    changed.part(&part);
                }
            }
        }
        // A joint makes features in both parts.
        let added = Vec::<Touched>::deserialize(&answer.measure.added);
        for touched in added.into_iter().flatten() {
            for feature in &touched.features {
                changed.feature(&touched.part, feature);
            }
        }
        let change = answer.change.as_ref();
        for at in change.iter().flat_map(|c| c.intents.values()).flatten() {
            match (&at.part, &at.feature) {
                (Some(part), Some(feature)) => changed.feature(part, feature),
                (Some(part), None) => {
                    changed.part(part);
                }
                (None, _) => {}
            }
        }
        let parts = change.iter().flat_map(|c| c.parts.keys());
        let moved = answer.moves.iter().map(|moved| &moved.part);
        for part in parts.chain(&answer.affected).chain(moved) {
            changed.part(part);
        }
        // F-102: the features a parameter is a size of.
        let used_by = Vec::<String>::deserialize(&answer.measure.used_by);
        for user in used_by.into_iter().flatten() {
            if let Some((part, feature)) = user.split_once('/')
                && changed.parts.iter().any(|t| t.part == part)
            {
                changed.feature(part, feature);
            }
        }
        // F-904: what a report on a print is about, and what a correction
        // changed.
        let fits = input.get("fits").and_then(Value::as_array);
        let corrected = answer.measure.this_part.as_array();
        if let Some(part) = answer.affected.first() {
            for fit in fits.into_iter().chain(corrected).flatten() {
                if let Some(feature) = text(fit, "feature") {
                    changed.feature(part, &feature);
                }
            }
        }
        if matches!(tool, "create_part" | "add_ready_part") {
            changed.made = changed.parts.iter().map(|t| t.part.clone()).collect();
        }
        changed.parameters = change
            .iter()
            .flat_map(|c| c.parameters.keys().cloned())
            .collect();
        changed
    }

    /// The call that `change` comes from is logged at `place`.
    fn at(&mut self, place: &Place, change: Option<&Change>) {
        for part in change.iter().flat_map(|c| c.parts.keys()) {
            let places = self.wrote.parts.entry(part.clone()).or_default();
            places.push(place.clone());
        }
        for name in change.iter().flat_map(|c| c.parameters.keys()) {
            let places = self.wrote.parameters.entry(name.clone()).or_default();
            places.push(place.clone());
        }
    }

    fn add(&mut self, other: Self) {
        for touched in other.parts {
            self.part(&touched.part);
            for feature in touched.features {
                self.feature(&touched.part, &feature);
            }
        }
        self.made.extend(other.made);
        for (part, places) in other.wrote.parts {
            self.wrote.parts.entry(part).or_default().extend(places);
        }
        for (name, places) in other.wrote.parameters {
            let all = self.wrote.parameters.entry(name).or_default();
            all.extend(places);
        }
        for name in other.parameters {
            if !self.parameters.contains(&name) {
                self.parameters.push(name);
            }
        }
    }

    fn into_parts(mut self) -> (Vec<Touched>, Vec<String>, Wrote) {
        for touched in &mut self.parts {
            if self.made.contains(&touched.part) {
                touched.features.clear();
            }
        }
        (self.parts, self.parameters, self.wrote)
    }
}

/// The fields of a log line that an entry is made from.
#[derive(Deserialize)]
struct Line {
    schema_version: u32,
    event: String,
    #[serde(default)]
    at: String,
    #[serde(default)]
    chat: Option<String>,
    #[serde(default)]
    source: Option<Source>,
    #[serde(default)]
    tool: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    result: Option<Answer>,
    #[serde(default)]
    revision: Option<u64>,
    #[serde(default)]
    after: Option<u64>,
    #[serde(default)]
    stages: Vec<AcceptedStage>,
}

/// The fields of a call's envelope that an entry is made from.
#[derive(Default, Deserialize)]
struct Answer {
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    change: Option<Change>,
    #[serde(default)]
    measure: Measured,
    #[serde(default)]
    affected: Vec<String>,
    #[serde(default)]
    moves: Vec<MovedPart>,
}

#[derive(Default, Deserialize)]
struct Change {
    #[serde(default)]
    parameters: BTreeMap<String, IgnoredAny>,
    #[serde(default)]
    parts: BTreeMap<String, IgnoredAny>,
    #[serde(default)]
    intents: BTreeMap<String, Option<About>>,
}

/// What a reason is about.
#[derive(Deserialize)]
struct About {
    #[serde(default)]
    part: Option<String>,
    #[serde(default)]
    feature: Option<String>,
}

#[derive(Deserialize)]
struct MovedPart {
    part: String,
}

/// What each tool measures is its own, so a field of one name can hold
/// anything.
#[derive(Default, Deserialize)]
struct Measured {
    #[serde(default)]
    file: Value,
    /// The program that has the file now: the slicer, or the one that sends
    /// it to the printer.
    #[serde(default, alias = "sent_to")]
    slicer: Value,
    #[serde(default)]
    version: Value,
    #[serde(default)]
    added: Value,
    #[serde(default)]
    this_part: Value,
    #[serde(default)]
    used_by: Value,
    #[serde(default)]
    prints: Value,
}

/// The staged workspace, as the log tells of it.
struct Workspace {
    by: Source,
    /// What each call that staged a change did: a step back drops the last.
    calls: Vec<Changed>,
    /// Where its exports are in the entries.
    exports: Vec<usize>,
}

/// Entries read line by line, with the undo history of the session the
/// lines come from.
#[derive(Default)]
struct Reader {
    entries: Vec<Entry>,
    /// The id of the first entry.
    first: u64,
    /// Where the entries of the session start, and those of the one before.
    session: usize,
    before: usize,
    /// The revision after which the project does not hold what the session
    /// before did, when that session was not read here.
    dropped: Option<u64>,
    workspace: Option<Workspace>,
    /// Where the steps undo and redo reach are in the entries, the next one
    /// last.
    undo: Vec<usize>,
    redo: Vec<usize>,
    stamp: u64,
    /// The lines that could not be read.
    broken: usize,
    /// The log the lines come from, where the line being read starts in it,
    /// and where the next one does.
    log: Option<Arc<Path>>,
    here: u64,
    next: u64,
}

impl Reader {
    /// The lines that follow are of the next session, in the log `path`: undo
    /// reaches none of the steps before it.
    fn next_session(&mut self, path: &Path) {
        self.log = Some(Arc::from(path));
        self.next = 0;
        self.let_go();
        self.workspace = None;
        self.before = self.session;
        self.session = self.entries.len();
    }

    /// The session is over, and its undo history with it.
    fn let_go(&mut self) {
        let undo = std::mem::take(&mut self.undo);
        for at in undo.into_iter().chain(std::mem::take(&mut self.redo)) {
            self.entries[at].step = None;
        }
    }

    /// Adds an entry and answers where it is.
    fn push(&mut self, at: String, by: Source, what: What, label: String) -> usize {
        self.stamp += 1;
        self.entries.push(Entry {
            id: self.first + self.entries.len() as u64,
            at,
            by,
            what,
            label,
            parts: Vec::new(),
            parameters: Vec::new(),
            step: None,
            undone: None,
            lost: false,
            chat: None,
            revision: None,
            turns: Vec::new(),
            stamp: self.stamp,
            wrote: Arc::default(),
        });
        self.entries.len() - 1
    }

    /// Adds an entry no log tells of where its time belongs. No undo history
    /// may be open: it knows the entries by where they are.
    fn push_at_its_time(&mut self, at: String, what: What, parts: Vec<Touched>) {
        let last = self.push(at, Source::Hand, what, String::new());
        self.entries[last].parts = parts;
        // Times are of one length and in UTC, so they compare as text.
        let (earlier, new) = self.entries.split_at(last);
        let to = earlier.iter().rposition(|e| e.at <= new[0].at);
        let to = to.map_or(0, |i| i + 1);
        self.entries[to..].rotate_right(1);
        self.session += usize::from(to < self.session);
    }

    /// The entry at `at`, which changes now.
    fn touch(&mut self, at: usize) -> &mut Entry {
        self.stamp += 1;
        let entry = &mut self.entries[at];
        entry.stamp = self.stamp;
        entry
    }

    /// The entry at `at` is a new step of the undo history.
    fn step(&mut self, at: usize, revision: u64, changed: Changed) {
        for gone in std::mem::take(&mut self.redo) {
            self.touch(gone).step = None;
        }
        let (parts, parameters, wrote) = changed.into_parts();
        let entry = &mut self.entries[at];
        entry.parts = parts;
        entry.parameters = parameters;
        entry.wrote = Arc::new(wrote);
        entry.revision = Some(revision);
        entry.step = Some(Reach::Undo);
        self.undo.push(at);
    }

    /// Undo or redo moved the next step from one side to the other.
    fn turn(&mut self, to: Reach, at: String, revision: Option<u64>) {
        let (from, onto) = match to {
            Reach::Redo => (&mut self.undo, &mut self.redo),
            Reach::Undo => (&mut self.redo, &mut self.undo),
        };
        let Some(step) = from.pop() else { return };
        onto.push(step);
        let undone = (to == Reach::Redo).then_some(at);
        let entry = self.touch(step);
        entry.step = Some(to);
        entry.undone.clone_from(&undone);
        entry.turns.push((revision.unwrap_or_default(), undone));
    }

    /// The project does not hold what the session with the entries `at` did
    /// after `revision`: its steps are lost, and its undos did not happen.
    fn lose(&mut self, at: Range<usize>, revision: u64) {
        self.stamp += 1;
        for entry in &mut self.entries[at] {
            let Some(made) = entry.revision else { continue };
            let turns = entry.turns.len();
            entry.turns.retain(|(turn, _)| *turn <= revision);
            if made <= revision && entry.turns.len() == turns {
                continue;
            }
            entry.lost = made > revision;
            entry.undone = entry.turns.last().and_then(|(_, at)| at.clone());
            entry.stamp = self.stamp;
        }
    }

    /// The next line of the log is `bytes` long, its end included.
    fn step_over(&mut self, bytes: usize) {
        self.here = self.next;
        self.next += bytes as u64;
    }

    /// Reads one line of a log.
    fn line(&mut self, line: &str) {
        self.step_over(line.len());
        if line.trim().is_empty() {
            return;
        }
        match serde_json::from_str::<Line>(line) {
            Ok(line) if line.schema_version == LOG_SCHEMA_VERSION => self.event(line),
            _ => self.broken += 1,
        }
    }

    fn event(&mut self, line: Line) {
        match line.event.as_str() {
            "edit" | "call" => self.call(line),
            "begin" => {
                self.workspace = Some(Workspace {
                    by: line.source.unwrap_or(Source::Hand),
                    calls: Vec::new(),
                    exports: Vec::new(),
                });
            }
            "step_back" => {
                if let Some(workspace) = &mut self.workspace {
                    workspace.calls.pop();
                }
            }
            "accept" | "accept_stages" | "reject" => {
                let Some(workspace) = self.workspace.take() else {
                    return;
                };
                if line.chat.is_some() {
                    for at in workspace.exports {
                        self.touch(at).chat.clone_from(&line.chat);
                    }
                }
                // One step for the whole workspace, or one for each stage of
                // a run and none for the calls of a stage left out (F-215).
                let stages = match line.event.as_str() {
                    "accept" => vec![AcceptedStage {
                        label: line.label,
                        from: 0,
                        to: workspace.calls.len(),
                        answers: Vec::new(),
                        revision: line.revision,
                    }],
                    _ => line.stages,
                };
                let mut calls: Vec<Option<Changed>> =
                    workspace.calls.into_iter().map(Some).collect();
                for stage in stages {
                    // One that changed nothing is no step.
                    let Some(revision) = stage.revision else {
                        continue;
                    };
                    let mut all = Changed::default();
                    let its = calls.get_mut(stage.from..stage.to).into_iter().flatten();
                    its.filter_map(Option::take).for_each(|call| all.add(call));
                    let at = self.push(line.at.clone(), workspace.by, What::Change, stage.label);
                    self.entries[at].chat.clone_from(&line.chat);
                    self.step(at, revision, all);
                }
            }
            "undo" => self.turn(Reach::Redo, line.at, line.revision),
            "redo" => self.turn(Reach::Undo, line.at, line.revision),
            // It is about the session before, the one that ended in a crash.
            "dropped" => match line.after {
                Some(after) if self.session > 0 => self.lose(self.before..self.session, after),
                after => self.dropped = after,
            },
            // What only read, what a reply cost, and what a later version
            // of the app may add.
            _ => {}
        }
    }

    /// Reads a hand edit, or a call inside the workspace.
    fn call(&mut self, line: Line) {
        let answer = line.result.unwrap_or_default();
        if !answer.ok {
            return;
        }
        let tool = line.tool.split('@').next().unwrap_or_default();
        let mut changed = Changed::of(tool, &line.input, &answer);
        if let Some(log) = &self.log {
            let place = Place {
                log: Arc::clone(log),
                at: self.here,
            };
            changed.at(&place, answer.change.as_ref());
        }
        let hand = line.event == "edit";
        let by = match &self.workspace {
            Some(workspace) if !hand => workspace.by,
            _ => Source::Hand,
        };
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let field = |key: &str| line.input.get(key).and_then(text);
        if EXPORTS.contains(&tool) {
            let what = What::Export {
                tool: tool.to_owned(),
                format: field("format"),
                file: text(&answer.measure.file),
                slicer: text(&answer.measure.slicer),
            };
            let at = self.push(line.at, by, what, line.label);
            self.entries[at].parts = changed.into_parts().0;
            if let Some(workspace) = self.workspace.as_mut().filter(|_| !hand) {
                workspace.exports.push(at);
            }
            return;
        }
        if !hand {
            if let Some(workspace) = self.workspace.as_mut()
                && answer.change.is_some()
            {
                workspace.calls.push(changed);
            }
            return;
        }
        // An edit that changed nothing made no revision.
        let Some(revision) = line.revision else {
            return;
        };
        let number = |key: &str| {
            let n = line.input.get(key)?.as_u64()?;
            u32::try_from(n).ok()
        };
        let what = match tool {
            "record_print" => {
                let result = line.input.get("result");
                result
                    .and_then(|result| PrintResult::deserialize(result).ok())
                    .map(|result| What::Print {
                        result,
                        note: field("note"),
                        version: text(&answer.measure.version).unwrap_or_default(),
                        pieces: number("piece_count"),
                    })
            }
            "record_plate" => {
                let prints = Vec::deserialize(&answer.measure.prints).ok();
                prints
                    .zip(number("plate"))
                    .map(|(prints, plate)| What::Plate {
                        plate,
                        prints,
                        note: field("note"),
                    })
            }
            "record_test_piece" => Some(What::TestPiece {
                note: field("note"),
            }),
            _ => None,
        };
        let what = what.unwrap_or(What::Change);
        let at = self.push(line.at, by, what, line.label);
        self.step(at, revision, changed);
    }
}

/// What the earlier sessions of a project did, read off the app's queue: a
/// long log takes its time.
#[derive(Default)]
pub struct Past(Reader);

impl Past {
    /// Whether the project folder `project` holds a log of an earlier session
    /// than the one that writes `open`.
    pub fn is_there(project: &Path, open: &Path) -> bool {
        sessions(project).iter().any(|path| path != open)
    }

    /// Reads the logs in the project folder `project`, without `open`, the
    /// open session's. `prints` are the records the project held when it was
    /// opened: one that no log tells of, since its log is gone, gets an entry
    /// at its time. So does each version the user kept.
    pub fn read(
        project: &Path,
        open: &Path,
        prints: &[PrintRecord],
        versions: Vec<KeptVersion>,
    ) -> Self {
        let mut reader = Reader::default();
        for path in sessions(project) {
            if path == open {
                continue;
            }
            reader.next_session(&path);
            match File::open(&path) {
                Ok(file) => read_lines(BufReader::new(file), &mut reader),
                Err(_) => reader.broken += 1,
            }
        }
        reader.let_go();
        Self(reader).with_prints(prints).with_versions(versions)
    }

    fn with_versions(mut self, versions: Vec<KeptVersion>) -> Self {
        for version in versions {
            let (at, what) = version.what();
            self.0.push_at_its_time(at, what, Vec::new());
        }
        self
    }

    fn with_prints(mut self, prints: &[PrintRecord]) -> Self {
        let reader = &mut self.0;
        for print in prints {
            let known = reader.entries.iter().any(|entry| {
                let of_a_print = matches!(
                    entry.what,
                    What::Print { .. } | What::Plate { .. } | What::TestPiece { .. }
                );
                of_a_print
                    && entry.at == print.at
                    && entry.parts.iter().any(|t| t.part == print.part)
            });
            if known {
                continue;
            }
            let what = if print.test_piece {
                What::TestPiece {
                    note: print.note.clone(),
                }
            } else {
                What::Print {
                    result: print.result,
                    note: print.note.clone(),
                    version: print.version.chars().take(VERSION_DIGITS).collect(),
                    pieces: print.pieces,
                }
            };
            let part = Touched {
                part: print.part.clone(),
                features: Vec::new(),
            };
            reader.push_at_its_time(print.at.clone(), what, vec![part]);
        }
        self
    }
}

/// The logs of the project's sessions, the oldest first. A log is named
/// after the time its session started; a second one of that second ends in
/// `-2`.
fn sessions(project: &Path) -> Vec<PathBuf> {
    let Ok(files) = std::fs::read_dir(folder(project)) else {
        return Vec::new();
    };
    let mut logs: Vec<PathBuf> = files
        .flatten()
        .map(|file| file.path())
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl") && path.is_file())
        .collect();
    logs.sort_by_cached_key(|path| {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let again = name.rsplit_once("Z-").and_then(|(start, n)| {
            let n: u32 = n.parse().ok()?;
            Some((format!("{start}Z"), n))
        });
        again.unwrap_or_else(|| (name.into_owned(), 1))
    });
    logs
}

/// Reads a log's lines. A last line without an end is one a crash cut off:
/// its call was not logged, so it is no gap.
fn read_lines(mut log: impl BufRead, reader: &mut Reader) {
    let mut line = Vec::new();
    loop {
        line.clear();
        match log.read_until(b'\n', &mut line) {
            Ok(_) if line.ends_with(b"\n") => match std::str::from_utf8(&line) {
                Ok(line) => reader.line(line),
                Err(_) => {
                    reader.step_over(line.len());
                    reader.broken += 1;
                }
            },
            Ok(_) => return,
            Err(_) => {
                reader.broken += 1;
                return;
            }
        }
    }
}

/// The timeline of the open project.
pub struct Timeline {
    /// The stamp it started with.
    from: u64,
    past: Vec<Entry>,
    /// The lines of the earlier sessions that could not be read.
    past_broken: usize,
    /// The earlier sessions are not in it yet.
    reading: bool,
    /// The open session.
    open: Reader,
}

/// The entries that changed since the window last asked, the oldest first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Page {
    /// The answer is the whole timeline: what the window holds is of another
    /// project, or nothing.
    pub whole: bool,
    /// What to ask from the next time.
    pub stamp: u64,
    /// The earlier sessions are still being read.
    pub reading: bool,
    /// How many lines of the logs could not be read.
    pub broken: usize,
    pub entries: Vec<Entry>,
}

impl Default for Timeline {
    /// The timeline of no project.
    fn default() -> Self {
        Self {
            reading: false,
            ..Self::new(0)
        }
    }
}

impl Timeline {
    /// The timeline of a project just opened: its earlier sessions follow
    /// with [`Timeline::add_past`]. `from` is where its stamps start, above
    /// those of every timeline before, so a page asked for with another
    /// project's stamp comes whole.
    pub fn new(from: u64) -> Self {
        Self {
            from,
            past: Vec::new(),
            past_broken: 0,
            reading: true,
            open: Reader {
                first: OPEN_SESSION,
                stamp: from,
                ..Reader::default()
            },
        }
    }

    /// The open session writes its log to `path`, which is a new file.
    #[must_use]
    pub fn in_log(mut self, path: &Path) -> Self {
        self.open.log = Some(Arc::from(path));
        self
    }

    /// The entries the project holds that wrote what `wanted` asks for, the
    /// newest first: without those that were undone or lost.
    pub(crate) fn that_wrote(&self, wanted: impl Fn(&Wrote) -> bool) -> Vec<Made> {
        let entries = self.past.iter().chain(&self.open.entries).rev();
        entries
            .filter(|entry| entry.undone.is_none() && !entry.lost && wanted(&entry.wrote))
            .map(|entry| Made {
                at: entry.at.clone(),
                by: entry.by,
                wrote: Arc::clone(&entry.wrote),
            })
            .collect()
    }

    /// Takes in a line of the open session's log, as the file gets it.
    pub fn line(&mut self, line: &str) {
        self.open.line(line);
    }

    /// The user kept a version just now (F-114).
    pub fn kept(&mut self, version: KeptVersion) {
        let (at, what) = version.what();
        self.open.push(at, Source::Hand, what, String::new());
    }

    /// The earlier sessions are read.
    pub fn add_past(&mut self, past: Past) {
        let Past(mut past) = past;
        if let Some(after) = self.open.dropped {
            past.lose(past.session..past.entries.len(), after);
        }
        self.open.stamp += 1;
        for (id, entry) in (0..).zip(&mut past.entries) {
            entry.id = id;
            entry.stamp = self.open.stamp;
        }
        self.past = past.entries;
        self.past_broken = past.broken;
        self.reading = false;
    }

    /// It changes with every entry that comes or changes.
    pub fn stamp(&self) -> u64 {
        self.open.stamp
    }

    /// Where the timeline's stamps start: which project's it is.
    pub fn from(&self) -> u64 {
        self.from
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    /// What changed since the stamp `since` of an earlier page.
    pub fn page(&self, since: Option<u64>) -> Page {
        let since = since.filter(|since| (self.from..=self.stamp()).contains(since));
        let entries = self.past.iter().chain(&self.open.entries);
        Page {
            whole: since.is_none(),
            stamp: self.stamp(),
            reading: self.reading,
            broken: self.past_broken + self.open.broken,
            entries: entries
                .filter(|entry| since.is_none_or(|since| entry.stamp > since))
                .cloned()
                .collect(),
        }
    }

    /// How many undos take the model back to before the entry `id`, if undo
    /// still reaches it.
    pub fn undos_to(&self, id: u64) -> Option<usize> {
        self.steps_to(&self.open.undo, id)
    }

    /// How many redos make the undone entry `id` again, if redo still
    /// reaches it.
    pub fn redos_to(&self, id: u64) -> Option<usize> {
        self.steps_to(&self.open.redo, id)
    }

    fn steps_to(&self, stack: &[usize], id: u64) -> Option<usize> {
        let at = usize::try_from(id.checked_sub(self.open.first)?).ok()?;
        let below = stack.iter().rev().position(|step| *step == at)?;
        Some(below + 1)
    }
}
