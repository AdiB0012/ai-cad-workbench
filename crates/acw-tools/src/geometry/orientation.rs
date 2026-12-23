//! How a part lies on the plate, on the gate (F-506; architecture, "Checks
//! and targets").
//!
//! The worker measures the ways to lay a part down and the rules engine
//! scores them (AD-04). What the worker measured holds for the part
//! whatever it is made for and however it lies now, so it is kept by the
//! part's version: laying the part down, or giving it another target, only
//! scores again.

use acw_checks::orientation::{Lost, Way, Ways, lost, read, request as ways_request, scored};
use acw_core::ProjectState;
use acw_core::rebuild::{as_modeled, request_key, version};
use acw_rules::printability::Printability;
use serde_json::{Value, json};

use super::Gate;
use super::checks::{Failed, check_error, core_error, not_built, rules};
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
}

impl Gate {
    /// The ways to lay `part` of `state` on the plate, scored for the
    /// target the part is made for. With `run`, a rebuild or a measurement
    /// that is not kept is made now; without, it waits.
    pub fn part_orientations(
        &mut self,
        state: &ProjectState,
        part: &str,
        run: bool,
    ) -> Result<PartOrientations, ToolError> {
        let request = self.wanted(state, part)?;
        let (target_name, target) = Self::target_of(state, part)?;
        let rules = rules(part)?;
        let key = key(&request, rules);
        let mut out = PartOrientations {
            target: target_name,
            version: version(&request),
            ways: None,
            lost: None,
        };
        let rebuilt = if run {
            let rebuilt = self.rebuild(&request);
            // As for a check: a crash is kept here, so a call that does not
            // run reports it rather than waiting for ever.
            if let Err(err) = &rebuilt {
                let failed = Failed::of(not_built(part, err.clone()));
                self.ways.put(key.clone(), Err(failed), self.room);
            }
            rebuilt
        } else {
            match self.kept(&request_key(&request)) {
                Some(rebuilt) => rebuilt,
                None => {
                    return match self.ways.get(&key) {
                        Some(Err(failed)) => Err(failed.err),
                        _ => Ok(out),
                    };
                }
            }
        }
        .map_err(|err| not_built(part, err))?;
        out.lost = lost(&rebuilt);
        let Some(ways) = self.ways(part, &request, key, rules, run)? else {
            return Ok(out);
        };
        let load = laid_down::of(state, part).and_then(|o| o.load);
        out.ways = Some(scored(&ways, &rebuilt, &target, load, rules));
        Ok(out)
    }

    /// What the worker measures of the ways to lay the part of `request`
    /// down: kept, or with `run` asked for now. `None` when it waits.
    fn ways(
        &mut self,
        part: &str,
        request: &Value,
        key: String,
        rules: &Printability,
        run: bool,
    ) -> Result<Option<Ways>, ToolError> {
        match self.ways.get(&key) {
            Some(Ok(ways)) => return Ok(Some(ways)),
            Some(Err(failed)) if failed.lasting || !run => return Err(failed.err),
            Some(Err(_)) => {}
            None if !run => return Ok(None),
            None => {}
        }
        let mut call = as_modeled(request);
        if let Some(fields) = call.as_object_mut() {
            fields.insert("measure".into(), ways_request(rules));
        }
        let outcome = self
            .geometry
            .query(&call)
            .map_err(|err| check_error(part, err))
            .and_then(|answer| read(&answer).map_err(|err| core_error(part, &err)));
        let room = self.room;
        self.ways
            .put(key, outcome.clone().map_err(Failed::of), room);
        outcome.map(Some)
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
                let ways = self.part_orientations(state, part, true)?.ways;
                let best = ways.as_ref().and_then(|ways| ways.first());
                request = match best {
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

    /// `score_orientations@1` on the worker and the rules, on `input`'s part
    /// of `state` (F-506).
    pub fn score_orientations(
        &mut self,
        state: &ProjectState,
        input: &ScoreOrientationsInput,
    ) -> Result<Envelope, ToolError> {
        let part = input.part.as_str();
        let found = self.part_orientations(state, part, true)?;
        let mut outcome = Envelope::measured(&ScoredOrientations {
            target: found.target.clone(),
            version: found.version,
            load: laid_down::of(state, part)
                .and_then(|o| o.load)
                .map(|axis| axis.name().to_string()),
            ways: few(found.ways.unwrap_or_default()),
            lost: found.lost.map(|lost| lost.to_string()),
        });
        outcome.affected = vec![part.to_string()];
        // NF-12: an imported printer's target is named after its id, as for
        // check_printability.
        outcome.quotes_outside_text = crate::target::imported_printer(state, &found.target);
        Ok(outcome)
    }
}

/// What the ways of the part of `request` are kept under.
fn key(request: &Value, rules: &Printability) -> String {
    format!("{} {}", version(request), ways_request(rules))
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
