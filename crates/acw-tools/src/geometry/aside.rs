//! Questions for the worker that need the model only at their start and end
//! (NF-05; architecture, "Checks and targets").
//!
//! On a large part the print checks, or the ways to lay it on the plate,
//! take the worker a minute. Whoever holds the model for that long keeps
//! every other command waiting, a chat message too. So the gate writes the
//! question down with all it takes to answer it, the caller lets go of the
//! model and asks through [`Aside`], and gives the gate the answer
//! afterwards. The gate keeps an answer by the part's version, how the part
//! lies and the limits, as those of its own calls, so one for an older
//! version is never shown for a newer.

use acw_checks::orientation::request as ways_request;
use acw_checks::{Check, Kept, Limits};
use acw_core::rebuild::{Build, as_modeled};
use acw_core::{ProjectState, Resolution};
use serde_json::Value;

use super::Gate;
use super::apart::ApartQuestion;
use super::checks::{Failed, check_error, core_error};
use super::collisions::PairsQuestion;
use super::orientation::{self, ways_key};
use super::passing::WaysQuestion;
use crate::error::{ErrorCode, ToolError};
use crate::resolution::worker_field;
use crate::test_piece::Asked;

/// Asks the geometry worker beside the model: on another worker than the
/// one that rebuilds, so neither waits for the other.
pub trait Aside: Send + Sync {
    /// The worker's answer to `question`. `needed` is asked again and again
    /// while the worker is at it; once it says no, the worker is stopped and
    /// there is no answer.
    fn ask(
        &self,
        question: &Question,
        needed: &dyn Fn() -> bool,
    ) -> Option<Result<Value, ToolError>>;
}

/// The worker's method a [`Question`] goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// As [`super::Geometry::check`].
    Check,
    /// As [`super::Geometry::query`].
    Query,
    /// As [`super::Geometry::collide`].
    Collide,
    /// As [`super::Geometry::apart`].
    Apart,
    /// As [`super::Geometry::motion`].
    Motion,
    /// As [`super::Geometry::export_for_slicer`], but the file stays in the
    /// project's cache.
    Export,
    /// As [`super::Geometry::export_plate`], with its file in the cache too.
    ExportPlate,
}

/// What the worker is asked about one part, or about pairs of them, with the
/// parts as they are then.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    part: String,
    about: About,
    call: Value,
}

#[derive(Debug, Clone, PartialEq)]
enum About {
    /// These print checks of the part, against these limits (F-504).
    Checks {
        version: String,
        lies: String,
        limits: Limits,
        checks: Vec<Check>,
    },
    /// The ways to lay the part on the plate, or the one on `face`, kept
    /// under `key` (F-506).
    Ways { key: String, face: Option<String> },
    /// What these pairs of placed parts come to (F-112).
    Collisions(PairsQuestion),
    /// What stands in the way when placed parts are taken apart (F-112).
    Apart(ApartQuestion),
    /// How far a part that leans reaches, kept under this key (F-411).
    Leaning(String),
    /// What placed parts meet while a joint moves (F-113).
    Motion(WaysQuestion),
    /// The 3MF a slicer works the part's print time out from, kept under
    /// this key (F-510).
    SlicerFile(String),
    /// The same for the build plate with this number (F-511).
    PlateFile { plate: u32, key: String },
    /// The same for a test piece (F-513).
    TestPieceFile { asked: Asked, key: String },
}

impl Question {
    /// `checks` of the part `build` makes. `None` when the worker has
    /// none of them to run.
    pub(super) fn checks(
        part: &str,
        build: &Build,
        limits: &Limits,
        checks: &[Check],
    ) -> Option<Self> {
        let spec = acw_checks::worker_request(limits, checks)?;
        let mut call = build.request.clone();
        if let Some(fields) = call.as_object_mut() {
            fields.insert("checks".into(), spec);
        }
        Some(Self {
            part: part.to_string(),
            about: About::Checks {
                version: build.version().to_owned(),
                lies: build.lies(),
                limits: limits.clone(),
                checks: checks.to_vec(),
            },
            call,
        })
    }

    /// The ways to lay the part of `build` down, or the one way on `face`.
    pub(super) fn ways(part: &str, build: &Build, limits: &Limits, face: Option<&str>) -> Self {
        let mut call = as_modeled(&build.request);
        if let Some(fields) = call.as_object_mut() {
            fields.insert("measure".into(), ways_request(limits, face));
        }
        Self {
            part: part.to_string(),
            about: About::Ways {
                key: ways_key(build, limits, face),
                face: face.map(str::to_string),
            },
            call,
        }
    }

    /// What `call` asks about some pairs, of which `part` is in the first.
    pub(super) fn collisions(part: &str, pairs: PairsQuestion, call: Value) -> Self {
        Self {
            part: part.to_string(),
            about: About::Collisions(pairs),
            call,
        }
    }

    /// What `call` asks about how some parts come apart, of which `part` is
    /// the first.
    pub(super) fn apart(part: &str, asks: ApartQuestion, call: Value) -> Self {
        Self {
            part: part.to_string(),
            about: About::Apart(asks),
            call,
        }
    }

    /// What `call` asks about how far `part` reaches as it leans, kept under
    /// `key`.
    pub(super) fn leaning(part: &str, key: &str, call: Value) -> Self {
        Self {
            part: part.to_string(),
            about: About::Leaning(key.to_string()),
            call,
        }
    }

    /// What `call` asks about how some parts go past each other, of which
    /// `part` is one.
    pub(super) fn ways_past(part: &str, ways: WaysQuestion, call: Value) -> Self {
        Self {
            part: part.to_string(),
            about: About::Motion(ways),
            call,
        }
    }

    /// The file of the part of `request` for a slicer at `resolution`, with
    /// the worker's `print` field `layout`, kept under `key`.
    pub(super) fn slicer_file(
        part: &str,
        request: &Value,
        layout: &Value,
        resolution: Resolution,
        key: &str,
    ) -> Self {
        let mut call = request.clone();
        if let Some(fields) = call.as_object_mut() {
            fields.insert("print".into(), layout.clone());
            if let Some(resolution) = worker_field(resolution) {
                fields.insert("resolution".into(), resolution);
            }
        }
        Self {
            part: part.to_string(),
            about: About::SlicerFile(key.to_string()),
            call,
        }
    }

    /// The file of the build plate `plate` for a slicer, as `call` tells the
    /// worker to write it, kept under `key`.
    pub(super) fn plate_file(plate: u32, call: Value, key: &str) -> Self {
        Self {
            part: super::plates::file_stem(plate),
            about: About::PlateFile {
                plate,
                key: key.to_string(),
            },
            call,
        }
    }

    /// The file of the test piece `asked` for, as [`Question::plate_file`].
    pub(super) fn test_piece_file(asked: Asked, call: Value, key: &str) -> Self {
        Self {
            part: format!("test-{}", asked.side.part),
            about: About::TestPieceFile {
                asked,
                key: key.to_string(),
            },
            call,
        }
    }

    /// The part it is about; for a plate or a test piece, what its file is named after.
    pub fn part(&self) -> &str {
        &self.part
    }

    pub fn method(&self) -> Method {
        match self.about {
            About::Checks { .. } => Method::Check,
            About::Ways { .. } | About::Leaning(_) => Method::Query,
            About::Collisions(_) => Method::Collide,
            About::Apart(_) => Method::Apart,
            About::Motion(_) => Method::Motion,
            About::SlicerFile(_) => Method::Export,
            About::PlateFile { .. } | About::TestPieceFile { .. } => Method::ExportPlate,
        }
    }

    /// The request the worker gets.
    pub fn call(&self) -> &Value {
        &self.call
    }
}

impl Gate {
    /// Who answers a [`Question`] while the model is let go of. `None` when
    /// the gate's geometry has nobody for it.
    pub fn aside(&self) -> Option<std::sync::Arc<dyn Aside>> {
        self.geometry.aside()
    }

    /// Whether `state` would ask `question` now: its part is as it was then,
    /// is made for the same limits, and nobody has the answer yet.
    pub fn still_asked(&mut self, state: &ProjectState, question: &Question) -> bool {
        if let About::Collisions(pairs) = &question.about {
            return self.still_asks_pairs(state, pairs);
        }
        if let About::Apart(asks) = &question.about {
            return self.still_asks_apart(asks);
        }
        if let About::Leaning(key) = &question.about {
            return self.still_leans(state, key);
        }
        if let About::Motion(ways) = &question.about {
            return self.still_asks_ways(state, ways);
        }
        if let About::SlicerFile(key) = &question.about {
            return self
                .to_slice(state, &question.part)
                .is_some_and(|now| now.key == *key && now.file.is_none());
        }
        if let About::PlateFile { plate, key } = &question.about {
            return self
                .plate_to_slice(state, *plate)
                .is_some_and(|now| now.plate.key == *key && now.plate.file.is_none());
        }
        if let About::TestPieceFile { asked, key } = &question.about {
            return self
                .test_piece_to_slice(state, asked)
                .is_some_and(|(now, _)| now.key == *key && now.file.is_none());
        }
        let part = question.part.as_str();
        let (Ok(request), Ok(limits)) = (self.wanted(state, part), Self::limits_now(state, part))
        else {
            return false;
        };
        match &question.about {
            About::Checks {
                version: asked,
                lies: lay,
                limits: then,
                checks,
            } => {
                let (version, lies) = (request.version(), request.lies());
                let mut open = false;
                for &check in checks {
                    let key = Kept::key(version, &lies, check, &limits);
                    if key != Kept::key(asked, lay, check, then) {
                        return false;
                    }
                    open |= !matches!(self.checks.get(&key), Some(Ok(_)));
                }
                open
            }
            About::Ways { key, face } => {
                let lies_there =
                    face.is_none() || orientation::face_of(&request.request) == face.as_deref();
                lies_there
                    && ways_key(&request, &limits, face.as_deref()) == *key
                    && !matches!(self.ways.get(key), Some(Ok(_)))
            }
            // Answered above: neither asks for the part's limits.
            About::Collisions(_)
            | About::Apart(_)
            | About::Leaning(_)
            | About::Motion(_)
            | About::SlicerFile(_)
            | About::PlateFile { .. }
            | About::TestPieceFile { .. } => false,
        }
    }

    /// Keeps what the worker answered to `question`, or why it could not,
    /// which it returns. A failure never takes the place of a result.
    pub fn answered(
        &mut self,
        question: &Question,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        if let About::Collisions(pairs) = &question.about {
            return self.pairs_answered(pairs, answer);
        }
        if let About::Apart(asks) = &question.about {
            return self.apart_answered(asks, answer);
        }
        if let About::Leaning(key) = &question.about {
            return self.leaning_answered(key, answer);
        }
        if let About::Motion(ways) = &question.about {
            return self.ways_answered(ways, answer);
        }
        if let About::PlateFile { key, .. } | About::TestPieceFile { key, .. } = &question.about {
            return self.file_answered(key, answer, |err| err);
        }
        let part = question.part.as_str();
        let answer = answer.map_err(|err| check_error(part, err));
        match &question.about {
            About::Checks {
                version,
                lies,
                limits,
                checks,
            } => {
                let room = acw_checks::WORKER.len() * self.room;
                let key = |check: Check| Kept::key(version, lies, check, limits);
                let results = answer.and_then(|answer| {
                    acw_checks::read_answer(limits, checks, &answer).map_err(|err| {
                        ToolError::new(ErrorCode::CheckFailed, err.to_string()).in_part(part)
                    })
                });
                match results {
                    Ok(results) => {
                        for result in results {
                            self.checks.put(key(result.check), Ok(result), room);
                        }
                        Ok(())
                    }
                    Err(err) => {
                        for &check in checks {
                            let key = key(check);
                            if !matches!(self.checks.get(&key), Some(Ok(_))) {
                                self.checks.put(key, Err(Failed::of(err.clone())), room);
                            }
                        }
                        Err(err)
                    }
                }
            }
            About::Ways { key, .. } => {
                let ways = answer.and_then(|answer| {
                    acw_checks::orientation::read(&answer).map_err(|err| core_error(part, &err))
                });
                let failed = ways.as_ref().err().cloned();
                if failed.is_none() || !matches!(self.ways.get(key), Some(Ok(_))) {
                    self.ways
                        .put(key.clone(), ways.map_err(Failed::of), self.room);
                }
                failed.map_or(Ok(()), Err)
            }
            About::SlicerFile(key) => self.file_answered(key, answer, |err| err.in_part(part)),
            About::Collisions(_)
            | About::Apart(_)
            | About::Leaning(_)
            | About::Motion(_)
            | About::PlateFile { .. }
            | About::TestPieceFile { .. } => Ok(()),
        }
    }

    /// Keeps the file the worker's `answer` names, or why there is none, under
    /// `key`. `about` says whose it is in an error of the answer itself.
    fn file_answered(
        &mut self,
        key: &str,
        answer: Result<Value, ToolError>,
        about: impl Fn(ToolError) -> ToolError,
    ) -> Result<(), ToolError> {
        let file = answer.and_then(|answer| {
            super::slicing::file_name(&answer).ok_or_else(|| {
                about(ToolError::new(
                    ErrorCode::WorkerCrashed,
                    "its answer names no file",
                ))
            })
        });
        let failed = file.as_ref().err().cloned();
        self.files
            .put(key.to_owned(), file.map_err(Failed::of), self.room);
        failed.map_or(Ok(()), Err)
    }
}
