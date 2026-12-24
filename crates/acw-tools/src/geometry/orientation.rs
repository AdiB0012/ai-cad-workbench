//! How a part lies on the plate, on the gate (F-506; architecture, "Checks
//! and targets").
//!
//! The worker measures the ways to lay a part down and the rules engine
//! scores them (AD-04). What the worker measured holds for the part
//! however it lies now, and for every target with the same limits on what
//! prints without support, so it is kept by the part's version and those
//! limits: laying the part down, or giving it another material, only scores
//! again.

use acw_checks::Limits;
use acw_checks::orientation::{Lost, Way, Ways, lost, request as ways_request, scored};
use acw_core::ProjectState;
use acw_core::rebuild::{as_modeled, request_key, version};
use serde_json::{Value, json};

use super::aside::Question;
use super::checks::{Failed, not_built, rules};
use super::{Gate, Run};
use crate::envelope::{Outcome as Envelope, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::orientation as laid_down;
use crate::tools::check_printability::Orientation;
use crate::tools::score_orientations::{ScoreOrientationsInput, ScoredOrientations, few};

/// How a part lies on the plate, and the ways it could.
#[derive(Debug, Clone, PartialEq)]
pub struct PartOrientations {
    /// The target whose printer and material the scores hold for.
    pub target: String,
    pub version: String,
    /// Every way that was measured, the best first. `None` while the
    /// rebuild or the worker's answer waits, as the caller asked.
    pub ways: Option<Vec<Way>>,
    /// Why the part cannot lie on the face it was laid on.
    pub lost: Option<Lost>,
    /// Why the worker could not measure the ways, with `ways` `None`.
    pub failed: Option<ToolError>,
}

impl PartOrientations {
    /// Every way, or why there is none.
    pub(crate) fn ways(self) -> Result<Vec<Way>, ToolError> {
        match self.failed {
            Some(err) => Err(err),
            None => Ok(self.ways.unwrap_or_default()),
        }
    }
}

/// What the gate has of the ways to lay a part down.
enum Found {
    Ways(Ways),
    /// Nothing yet: this is what the worker is to be asked.
    Waits(Question),
}

impl Gate {
    /// The ways to lay `part` of `state` on the plate, scored for the
    /// target the part is made for. With `run`, a rebuild or a measurement
    /// that is not kept is made now; without, it waits. The error is that
    /// of a part that cannot be scored at all. How the part lies is said
    /// also when the ways could not be measured.
    pub fn part_orientations(
        &mut self,
        state: &ProjectState,
        part: &str,
        run: bool,
    ) -> Result<PartOrientations, ToolError> {
        let run = if run { Run::All } else { Run::Kept };
        let (found, _) = self.orientations(state, part, run)?;
        Ok(found)
    }

    /// What the worker is to be asked for the ways to lay `part` down, for a
    /// caller that lets go of the model meanwhile: see
    /// [`Gate::checks_question`].
    pub fn ways_question(&mut self, state: &ProjectState, part: &str) -> Option<Question> {
        self.orientations(state, part, Run::Rebuild).ok()?.1
    }

    /// [`Gate::part_orientations`], with the question to the worker for the
    /// ways that wait for it.
    fn orientations(
        &mut self,
        state: &ProjectState,
        part: &str,
        run: Run,
    ) -> Result<(PartOrientations, Option<Question>), ToolError> {
        let request = self.wanted(state, part)?;
        let (target_name, target) = Self::target_of(state, part)?;
        let rules = rules(part)?;
        let load = laid_down::of(state, part).and_then(|o| o.load);
        let limits = Limits::of(&target, load, rules);
        let mut out = PartOrientations {
            target: target_name,
            version: version(&request),
            ways: None,
            lost: None,
            failed: None,
        };
        let key = ways_key(&request, &limits, None);
        let rebuilt = if run == Run::Kept {
            match self.kept(&request_key(&request)) {
                Some(rebuilt) => rebuilt,
                None => {
                    return match self.ways.get(&key) {
                        Some(Err(failed)) => Err(failed.err),
                        _ => Ok((out, None)),
                    };
                }
            }
        } else {
            let rebuilt = self.rebuild(&request);
            // As for a check: a crash is kept here, so a call that does not
            // run reports it rather than waiting for ever.
            if let Err(err) = &rebuilt {
                let failed = Failed::of(not_built(part, err.clone()));
                self.ways.put(key, Err(failed), self.room);
            }
            rebuilt
        }
        .map_err(|err| not_built(part, err))?;
        out.lost = lost(&rebuilt);
        let mut ways = match self.ways(part, &request, &limits, None, run) {
            Ok(Found::Ways(ways)) => ways,
            Ok(Found::Waits(question)) => return Ok((out, Some(question))),
            Err(err) => {
                out.failed = Some(err);
                return Ok((out, None));
            }
        };
        // The worker measures the largest faces. A part that lies on another
        // one has that way measured too, so it can be compared.
        let on = face_of(&request).filter(|_| out.lost.is_none() && !ways.hold(&rebuilt));
        if let Some(face) = on {
            match self.ways(part, &request, &limits, Some(face), run) {
                Ok(Found::Ways(more)) => ways = ways.with(more),
                Ok(Found::Waits(question)) => return Ok((out, Some(question))),
                Err(err) => {
                    out.failed = Some(err);
                    return Ok((out, None));
                }
            }
        }
        out.ways = Some(scored(&ways, &rebuilt, &target, load, rules));
        Ok((out, None))
    }

    /// What the worker measures of the ways to lay the part of `request`
    /// down, or of the one way on `face`: kept, or asked for now when `run`
    /// says so.
    fn ways(
        &mut self,
        part: &str,
        request: &Value,
        limits: &Limits,
        face: Option<&str>,
        run: Run,
    ) -> Result<Found, ToolError> {
        let key = ways_key(request, limits, face);
        match self.ways.get(&key) {
            Some(Ok(ways)) => return Ok(Found::Ways(ways)),
            Some(Err(failed)) if failed.lasting || run != Run::All => return Err(failed.err),
            Some(Err(_)) | None => {}
        }
        let question = Question::ways(part, request, limits, face);
        if run != Run::All {
            return Ok(Found::Waits(question));
        }
        let answer = self.geometry.query(question.call());
        self.answered(&question, answer)?;
        match self.ways.get(&key) {
            Some(Ok(ways)) => Ok(Found::Ways(ways)),
            Some(Err(failed)) => Err(failed.err),
            None => Ok(Found::Waits(question)),
        }
    }

    /// The request for `part` of `state` as a call wants it on the plate.
    /// `as_modeled` is the part as modeled. Left out, it is the part as it
    /// was laid down, and `best` is that too: the user's pick is the best.
    /// Only while nobody has picked does `best` take the way that scores
    /// highest.
    ///
    /// The error says why the part cannot lie that way, such as a face that
    /// an edit took away: no other way is taken in its place (F-106).
    pub(super) fn laid(
        &mut self,
        state: &ProjectState,
        part: &str,
        request: Value,
        wanted: Option<Orientation>,
    ) -> Result<Value, ToolError> {
        let mut request = request;
        match wanted {
            Some(Orientation::AsModeled) => return Ok(as_modeled(&request)),
            Some(Orientation::Best) if !laid_down::is_chosen(state, part) => {
                let ways = self.part_orientations(state, part, true)?.ways()?;
                request = match ways.first() {
                    Some(way) if !way.as_modeled() => {
                        let mut laid = as_modeled(&request);
                        laid["orientation"] = match (&way.face, &way.up) {
                            (Some(face), _) => json!({ "face": face }),
                            (None, up) => json!({ "up": up }),
                        };
                        laid
                    }
                    _ => request,
                };
            }
            Some(Orientation::Best) | None => {}
        }
        // The rebuild is kept, so this asks the worker nothing new. One that
        // fails is reported by what the caller asks of the part next.
        if let Ok(rebuilt) = self.rebuild(&request)
            && let Some(lost) = lost(&rebuilt)
        {
            return Err(lost_error(part, &lost));
        }
        Ok(request)
    }

    /// Refuse to lay `part` of `state` on a face it cannot lie on, also when
    /// it was laid there before and an edit took the face away since: then
    /// the call changes nothing, and [`Gate::check`] has nothing to compare.
    /// It reads the rebuild the gate kept.
    pub(crate) fn lies_as_laid(
        &mut self,
        state: &ProjectState,
        part: &str,
    ) -> Result<(), ToolError> {
        match self.rebuilt(state, part) {
            Ok(Some(rebuilt)) => lost_now(part, true, None, &rebuilt).map(|_| ()),
            // The gate has said what it makes of a part that does not rebuild.
            Ok(None) | Err(_) => Ok(()),
        }
    }

    /// `score_orientations@1` on the worker and the rules, on `input`'s part
    /// of `state` (F-506).
    pub fn score_orientations(
        &mut self,
        state: &ProjectState,
        input: &ScoreOrientationsInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        let found = self.part_orientations(state, part, true)?;
        let target = found.target.clone();
        let lost = found.lost.as_ref().map(ToString::to_string);
        let mut outcome = Envelope::measured(&ScoredOrientations {
            target: target.clone(),
            version: found.version.clone(),
            load: laid_down::of(state, part)
                .and_then(|o| o.load)
                .map(|axis| axis.name().to_string()),
            ways: few(found.ways()?),
            lost,
        });
        outcome.affected = vec![part.to_string()];
        // NF-12: an imported printer's target is named after its id, as for
        // check_printability.
        outcome.quotes_outside_text = crate::target::imported_printer(state, &target);
        Ok(outcome)
    }
}

/// The face the part of `request` lies on, if it was laid on one.
pub(super) fn face_of(request: &Value) -> Option<&str> {
    request.pointer("/orientation/face").and_then(Value::as_str)
}

/// What the ways of the part of `request` are kept under, or the one way
/// that lays it on `face`.
pub(super) fn ways_key(request: &Value, limits: &Limits, face: Option<&str>) -> String {
    format!("{} {}", version(request), ways_request(limits, face))
}

/// Why `part` is neither checked nor written: it cannot lie as it was laid.
pub(super) fn lost_error(part: &str, lost: &Lost) -> ToolError {
    ToolError::invalid(
        "orientation",
        format!("{lost}; lay it down again with set_orientation"),
    )
    .in_part(part)
    .at_reference(&lost.face)
}

/// What a change means for how `part` lies on the plate: a warning when the
/// part can no longer lie on its face, which it did in `before`. When the
/// change itself `laid` the part on that face, it is refused instead.
pub(super) fn lost_now(
    part: &str,
    laid: bool,
    before: Option<&Value>,
    now: &Value,
) -> Result<Option<Warning>, ToolError> {
    let Some(lost) = lost(now) else {
        return Ok(None);
    };
    if laid {
        let gone = now
            .pointer("/orientation/lost/code")
            .and_then(Value::as_str)
            .is_some_and(|code| code == ErrorCode::RefNotFound.as_str());
        let code = if gone {
            ErrorCode::RefNotFound
        } else {
            ErrorCode::InvalidInput
        };
        let mut err = ToolError::new(code, lost.to_string())
            .in_part(part)
            .at_reference(&lost.face);
        err.field = Some("face".into());
        return Err(err);
    }
    if before.is_some_and(|before| acw_checks::orientation::lost(before).is_some()) {
        return Ok(None);
    }
    Ok(Some(
        Warning::new("ORIENTATION_LOST")
            .in_part(part)
            .at_reference(&lost.face)
            .saying(format!("{lost}; lay it down again with set_orientation")),
    ))
}
