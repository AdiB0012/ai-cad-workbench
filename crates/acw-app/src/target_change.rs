//! What a change of target did (F-805; architecture, "Checks and
//! targets"): the parts it touched, each with its lifecycle status before
//! and after, the checks that came out otherwise, the sizes that moved, and
//! the way it prints best when that is another one now (F-506).
//!
//! Every way a target changes ends in a commit: the target picker, an
//! accepted build, a calibration, an undo. So the list comes from the
//! committed models themselves. [`TargetChanges::notice`] compares the
//! model the window shows with the one it is about to show. The checks of
//! the parts that changed then run in the background (AD-16), and
//! [`TargetChanges::follow`] fills in how each part came out, once.
//!
//! The list is a record of that one change, for the window alone: the
//! status itself is still derived for every patch and stored nowhere
//! (AD-14). It stays until the user closes it, the target changes again or
//! the project closes, and it is in no project file.

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::orientation::Way;
use acw_checks::{Check, CheckResult, Status};
use acw_core::ProjectState;
use acw_core::fits::moved_sizes;
use acw_core::lifecycle::{self, Lifecycle};
use acw_core::rebuild::part_version;
use acw_tools::target::pinned;
use acw_tools::tools::apply_calibration::SizeMeasure;
use serde::Serialize;
use serde_json::Value;

use crate::checks::{ChecksState, PartChecksView};
use crate::target::{MadeFor, of_part};
use crate::workbench::{Failure, MeshState, Slices};

/// The last change of target, as the window lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetChangeView {
    /// The model's revision that made it, which tells one list from the
    /// next.
    pub revision: u64,
    /// The parts by what they were and are made for: a change of the
    /// project's target takes every part that follows it along.
    pub groups: Vec<TargetGroup>,
}

/// The parts that moved from one target to another.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TargetGroup {
    pub kind: ChangeKind,
    /// What the parts were made for; `None` when it was nothing yet.
    pub was: Option<MadeFor>,
    pub now: Option<MadeFor>,
    /// Where the fit tables came from, as a tool's `fit_source` names it.
    /// Only for [`ChangeKind::FitTable`].
    pub fits: Option<FitSources>,
    pub parts: Vec<RetargetedPart>,
}

/// The sources of two fit tables, such as `default:bambu-lab-p1s/pla` and
/// `corrected:bambu-lab-p1s/pla` (F-501, F-904).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FitSources {
    pub was: String,
    pub now: String,
}

/// What differs between the two targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Another printer, nozzle, plate or material.
    Target,
    /// The same choices on another fit table, such as after a calibration
    /// (F-501) or a correction from a print (F-904).
    FitTable,
    /// The same choices with other values, such as an edited material that
    /// `refresh` took from the library.
    Values,
}

/// What the change did to one part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RetargetedPart {
    pub part: String,
    /// Its status before the change. `None` when its checks had not ended
    /// then, so nobody saw one.
    pub before: Option<Standing>,
    /// Its status once its checks ended; `None` while they run.
    pub after: Option<Standing>,
    /// Both are known and differ.
    pub status_changed: bool,
    /// The checks that came out otherwise than before, in the order of the
    /// check list.
    pub checks: Vec<CheckChange>,
    /// Why a check has no result now, as the checks slice says it. `None`
    /// also for one that had none before for the same reason, unless the
    /// new target had it tried again.
    pub error: Option<Failure>,
    /// Its geometry changed too, in the same step or before its checks
    /// ended, so its status and its checks are not the target's doing alone.
    pub edited: bool,
    /// The sizes the new target moved, in the order of the features.
    pub sizes: Vec<SizeMeasure>,
    /// The way the part prints best, when the new target makes it another
    /// one (F-506). How the part lies is the user's choice and stays.
    pub best: Option<BestChange>,
}

/// The way a part prints best on each of two targets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BestChange {
    /// As the old target scored it.
    pub was: Way,
    pub now: Way,
}

/// A part's lifecycle status with its notes, as the project tree words it
/// (F-900).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Standing {
    pub status: lifecycle::Status,
    pub failures: usize,
    pub warnings: usize,
    pub accepted: usize,
    pub failed: bool,
    pub outdated: bool,
}

impl From<&Lifecycle> for Standing {
    fn from(life: &Lifecycle) -> Self {
        Self {
            status: life.status,
            failures: life.failures,
            warnings: life.warnings,
            accepted: life.accepted,
            failed: life.failed,
            outdated: life.outdated,
        }
    }
}

/// A check that came out otherwise for the new target.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CheckChange {
    pub check: Check,
    /// `None` when it had no result before.
    pub was: Option<Status>,
    /// `None` when the new target lacks what it measures against.
    pub now: Option<CheckResult>,
}

/// How a part stood with its target once its checks had ended. The ways to
/// lay it down may still be scored: they come after the checks (F-506).
#[derive(Debug, Clone)]
struct Stand {
    standing: Standing,
    results: Vec<CheckResult>,
    not_checked: Vec<Check>,
    error: Option<Failure>,
    /// The ways to lay it on the plate, the best first; none while they wait
    /// or could not be measured.
    ways: Vec<Way>,
    /// Whether they wait.
    scoring: bool,
}

/// What the list compares with: the model before the change, and how each
/// of its parts stood.
struct Baseline {
    model: ProjectState,
    stands: BTreeMap<String, Stand>,
}

/// Follows the committed model from one patch to the next, and keeps the
/// list of the last change of target.
#[derive(Default)]
pub struct TargetChanges {
    /// The model the window shows, with its revision.
    shown: Option<(u64, ProjectState)>,
    /// What the list compares with, while a part of it is still checked.
    baseline: Option<Baseline>,
    list: Option<TargetChangeView>,
}

impl TargetChanges {
    /// Compares the committed `model` with the one the window shows, whose
    /// slices are `shown`, and starts the list when a part both have is
    /// made for something else now. Answers those parts: their checks run
    /// again.
    ///
    /// A change that comes while the last one's checks still run joins it:
    /// the list keeps what the parts were before the first, since nobody
    /// saw what they were in between.
    pub fn notice(&mut self, revision: u64, model: &ProjectState, shown: &Slices) -> Vec<String> {
        if self
            .shown
            .as_ref()
            .is_some_and(|(seen, _)| *seen == revision)
        {
            return Vec::new();
        }
        let Some((_, before)) = self.shown.replace((revision, model.clone())) else {
            return Vec::new();
        };
        let changed = retargeted(&before, model);
        if changed.is_empty() {
            self.note_edits(model);
            return Vec::new();
        }
        let baseline = self.baseline.take().unwrap_or_else(|| Baseline {
            model: before,
            stands: stands(shown),
        });
        self.list = list(revision, &baseline, model);
        self.baseline = self.list.is_some().then_some(baseline);
        changed
    }

    /// Marks the parts still checked whose geometry `model` changed: their
    /// checks end on the edited part.
    fn note_edits(&mut self, model: &ProjectState) {
        let (Some(baseline), Some(list)) = (&self.baseline, &mut self.list) else {
            return;
        };
        let edited = edited(&baseline.model, model);
        for change in list.groups.iter_mut().flat_map(|group| &mut group.parts) {
            if change.after.is_none() {
                change.edited = edited.contains(&change.part);
            }
        }
    }

    /// Fills in how each part came out, once its checks have ended in
    /// `now`, the slices the window is about to show. What is filled in
    /// stands: a later edit is no part of the change. A part that goes
    /// before its checks ended leaves the list.
    pub fn follow(&mut self, now: &Slices) {
        let (Some(baseline), Some(list)) = (&self.baseline, &mut self.list) else {
            return;
        };
        let stands = stands(now);
        for group in &mut list.groups {
            group.parts.retain(|change| {
                change.after.is_some() || now.parts.iter().any(|p| p.id == change.part)
            });
            for change in group.parts.iter_mut().filter(|c| c.after.is_none()) {
                // A new target scores the ways anew, so the list waits for them.
                if let Some(stand) = stands.get(&change.part).filter(|s| !s.scoring) {
                    change.settle(baseline.stands.get(&change.part), stand);
                }
            }
        }
        list.groups.retain(|group| !group.parts.is_empty());
        let waits = list
            .groups
            .iter()
            .flat_map(|group| &group.parts)
            .any(|change| change.after.is_none());
        if !waits {
            self.baseline = None;
        }
        if list.groups.is_empty() {
            self.list = None;
        }
    }

    pub fn list(&self) -> Option<&TargetChangeView> {
        self.list.as_ref()
    }

    /// The user has read the list. Checks still running go on.
    pub fn dismiss(&mut self) {
        self.list = None;
        self.baseline = None;
    }
}

/// The failures a new target has tried again. That it failed again is news,
/// while a part with no body to check is as it was.
const TRIED_AGAIN: [&str; 2] = ["worker_failed", "rebuild_stopped"];

impl RetargetedPart {
    fn settle(&mut self, was: Option<&Stand>, now: &Stand) {
        self.before = was.map(|s| s.standing.clone());
        self.status_changed = was.is_some_and(|s| s.standing != now.standing);
        self.checks = check_changes(was, now);
        self.best = was.and_then(|s| best_change(&s.ways, &now.ways));
        let known = was.and_then(|s| s.error.as_ref());
        self.error = now
            .error
            .clone()
            .filter(|e| known != Some(e) || TRIED_AGAIN.contains(&e.code));
        self.after = Some(now.standing.clone());
    }
}

/// The checks whose status differs. A check that passes now, or only notes,
/// and had no result before is no news, and one without a result now is news only when
/// the target cannot measure it: `error` speaks for the others.
fn check_changes(was: Option<&Stand>, now: &Stand) -> Vec<CheckChange> {
    let result = |stand: &Stand, check| stand.results.iter().find(|r| r.check == check).cloned();
    Check::ALL
        .into_iter()
        .filter_map(|check| {
            let before = was.and_then(|s| result(s, check)).map(|r| r.status);
            let after = result(now, check);
            let differs = match (before, after.as_ref().map(|r| r.status)) {
                (None, Some(status)) => status > Status::Note,
                (Some(_), None) => now.not_checked.contains(&check),
                (before, after) => before != after,
            };
            differs.then_some(CheckChange {
                check,
                was: before,
                now: after,
            })
        })
        .collect()
}

/// Whether another way than before is the best to print. One that leads by
/// less than [`Way::beats`] asks for is not: between two ends of a wing
/// nothing changed for the user.
fn best_change(was: &[Way], now: &[Way]) -> Option<BestChange> {
    let (was, best) = (was.first()?, now.first()?);
    let changed = match now.iter().find(|way| way.same(was)) {
        Some(before) => best.beats(before),
        // It fell out of the best few.
        None => true,
    };
    changed.then(|| BestChange {
        was: was.clone(),
        now: best.clone(),
    })
}

/// How each part of `slices` stands, but those whose rebuild or checks still
/// run.
fn stands(slices: &Slices) -> BTreeMap<String, Stand> {
    let ended = |part: &str| -> Option<&PartChecksView> {
        let mesh = slices.meshes.iter().find(|m| m.part == part)?;
        let checks = slices.checks.iter().find(|c| c.part == part)?;
        let runs = checks.state == ChecksState::Checking;
        (mesh.state != MeshState::Building && !runs).then_some(checks)
    };
    slices
        .parts
        .iter()
        .filter_map(|part| {
            let checks = ended(&part.id)?;
            let stand = Stand {
                standing: Standing::from(&part.lifecycle),
                results: checks.results.clone(),
                not_checked: checks.not_checked.iter().map(|n| n.check).collect(),
                error: checks.error.clone(),
                ways: checks.orientation.ways.clone(),
                scoring: checks.orientation.scoring,
            };
            Some((part.id.clone(), stand))
        })
        .collect()
}

/// The values `part` is made for in `model`. The name alone says nothing:
/// a target keeps it when its values change, and a renamed one builds the
/// same part.
fn values<'m>(model: &'m ProjectState, part: &str) -> Option<&'m Value> {
    model.target(model.target_of(part)?)
}

/// The parts both models have whose target holds other values, in the order
/// of `after`. What it is made for says nothing of a part that is bought.
fn retargeted(before: &ProjectState, after: &ProjectState) -> Vec<String> {
    after
        .part_ids()
        .filter(|id| before.part(id).is_some() && !after.is_bought(id))
        .filter(|id| values(before, id) != values(after, id))
        .map(str::to_string)
        .collect()
}

/// The parts [`retargeted`] names whose geometry differs too: sized for the
/// same target, `after` holds another version of them (AD-14).
fn edited(before: &ProjectState, after: &ProjectState) -> BTreeSet<String> {
    let unmoved = after.with_targets_of(before);
    let (was, now) = (before.params().evaluate(), unmoved.params().evaluate());
    retargeted(before, after)
        .into_iter()
        .filter(|part| {
            let old = part_version(before, part, &was).ok().flatten();
            old != part_version(&unmoved, part, &now).ok().flatten()
        })
        .collect()
}

/// The list of what `model` changed since `baseline`, with no part's status
/// yet; `None` when each part is made for the same again.
fn list(revision: u64, baseline: &Baseline, model: &ProjectState) -> Option<TargetChangeView> {
    let before = &baseline.model;
    let sizes = SizeMeasure::of(&moved_sizes(before, model));
    let edited = edited(before, model);
    let mut groups: Vec<(Option<&Value>, Option<&Value>, TargetGroup)> = Vec::new();
    for part in retargeted(before, model) {
        let (was, now) = (values(before, &part), values(model, &part));
        let change = RetargetedPart {
            before: baseline.stands.get(&part).map(|s| s.standing.clone()),
            after: None,
            status_changed: false,
            checks: Vec::new(),
            error: None,
            edited: edited.contains(&part),
            sizes: sizes.iter().filter(|s| s.part == part).cloned().collect(),
            best: None,
            part,
        };
        match groups.iter_mut().find(|(w, n, _)| (*w, *n) == (was, now)) {
            Some((_, _, group)) => group.parts.push(change),
            None => {
                let (kind, fits) = kind(before, model, &change.part);
                let group = TargetGroup {
                    kind,
                    fits,
                    was: of_part(before, &change.part),
                    now: of_part(model, &change.part),
                    parts: vec![change],
                };
                groups.push((was, now, group));
            }
        }
    }
    (!groups.is_empty()).then(|| TargetChangeView {
        revision,
        groups: groups.into_iter().map(|(_, _, group)| group).collect(),
    })
}

/// What differs between what `part` is made for in the two models, and the
/// two fit tables when only they do.
fn kind(
    before: &ProjectState,
    after: &ProjectState,
    part: &str,
) -> (ChangeKind, Option<FitSources>) {
    let read = |model: &ProjectState| pinned(model, model.target_of(part)?).ok();
    let (Some(was), Some(now)) = (read(before), read(after)) else {
        return (ChangeKind::Target, None);
    };
    if was.selection() != now.selection() {
        (ChangeKind::Target, None)
    } else if (acw_print::Target {
        fit_table: was.fit_table.clone(),
        ..now.clone()
    }) == was
    {
        let fits = FitSources {
            was: was.fit_table.fit_source(),
            now: now.fit_table.fit_source(),
        };
        (ChangeKind::FitTable, Some(fits))
    } else {
        (ChangeKind::Values, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stand(results: &[(Check, Status)], not_checked: &[Check]) -> Stand {
        Stand {
            standing: Standing {
                status: lifecycle::Status::Modeled,
                failures: 0,
                warnings: 0,
                accepted: 0,
                failed: false,
                outdated: false,
            },
            results: results
                .iter()
                .map(|&(check, status)| CheckResult::new(check, status))
                .collect(),
            not_checked: not_checked.to_vec(),
            error: None,
            ways: Vec::new(),
            scoring: false,
        }
    }

    fn changes(was: Option<&Stand>, now: &Stand) -> Vec<(Check, Option<Status>, Option<Status>)> {
        check_changes(was, now)
            .into_iter()
            .map(|c| (c.check, c.was, c.now.map(|r| r.status)))
            .collect()
    }

    /// F-506, F-805: another way is listed as the best only when it leads
    /// by enough to turn the part, or the old one does not print any more.
    #[test]
    fn only_a_way_that_is_clearly_better_now_is_listed() {
        let way = |face: &str, score: f64, fits: bool| -> Way {
            serde_json::from_value(serde_json::json!({
                "face": face, "score": score, "support_score": score,
                "strength_score": score, "surface_score": score, "bed_score": score,
                "overhang_deg": 0.0, "support_mm3": 0.0,
                "contact_mm2": 10.0, "holds": true, "size_mm": [10.0, 10.0, 10.0], "fits": fits,
                "chosen": false,
            }))
            .unwrap()
        };
        let was = [way("wing.end", 80.0, true), way("wing.start", 79.8, true)];
        let faces = |now: &[Way]| {
            best_change(&was, now).map(|c| (c.was.face.unwrap(), c.now.face.unwrap()))
        };
        assert_eq!(faces(&was), None);
        let close = [way("wing.start", 80.4, true), way("wing.end", 80.0, true)];
        assert_eq!(faces(&close), None);
        let ahead = [way("wing.start", 81.0, true), way("wing.end", 80.0, true)];
        let turned = Some(("wing.end".to_string(), "wing.start".to_string()));
        assert_eq!(faces(&ahead), turned);
        // On a smaller printer the old best does not fit.
        let small = [way("wing.start", 40.0, true), way("wing.end", 80.0, false)];
        assert_eq!(faces(&small), turned);
        // One that is no longer among the best few, and nothing to compare.
        assert_eq!(faces(&[way("wing.start", 80.0, true)]), turned);
        assert_eq!(faces(&[]), None);
        assert_eq!(best_change(&[], &ahead), None);
    }

    /// F-805: the list names a check only when it says something new.
    #[test]
    fn only_a_check_that_came_out_otherwise_is_listed() {
        use Check::{BuildVolume, MinWall, Overhang, SmallestFeature};
        use Status::{Fail, Pass, Warn};
        let was = stand(
            &[(Overhang, Pass), (MinWall, Warn), (BuildVolume, Pass)],
            &[],
        );
        let now = stand(
            &[(Overhang, Warn), (MinWall, Warn), (BuildVolume, Fail)],
            &[],
        );
        // In the order of the check list, and the one that stayed is out.
        assert_eq!(
            changes(Some(&was), &now),
            [
                (Overhang, Some(Pass), Some(Warn)),
                (BuildVolume, Some(Pass), Some(Fail)),
            ]
        );
        // A target without line widths leaves the wall unmeasured.
        let without = stand(&[(Overhang, Pass), (BuildVolume, Pass)], &[MinWall]);
        assert_eq!(changes(Some(&was), &without), [(MinWall, Some(Warn), None)]);
        // A check the worker's trouble stopped is the error's to tell.
        let stopped = stand(&[(BuildVolume, Pass)], &[]);
        assert_eq!(changes(Some(&was), &stopped), []);
        // With nothing known from before, a finding is news and a pass not.
        let first = stand(&[(Overhang, Pass), (SmallestFeature, Fail)], &[MinWall]);
        assert_eq!(changes(None, &first), [(SmallestFeature, None, Some(Fail))]);
    }
}
