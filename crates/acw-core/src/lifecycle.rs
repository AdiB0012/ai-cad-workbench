//! The part lifecycle (F-900, spec section 4.9): every part carries one
//! status, from Planned to Fit confirmed. The status is derived each time
//! from the model, the checks and the print records, and never stored
//! (AD-14), so undo, redo and a reload cannot leave a stale one behind.
//!
//! [`derive`] turns the [`Facts`] of one part into its [`Lifecycle`]. The
//! facts are plain values: the part's version, how its rebuild went, the
//! check results, the slicer files and the print records, each tagged with
//! the version it belongs to. So the rules live here, with their tests,
//! and the check runner and the print records stay where they are.
//!
//! The rules, from the lowest step up:
//!
//! - **Planned:** no feature builds a body yet, or the part does not
//!   rebuild. A part that fails has no geometry the app can build on.
//! - **Modeled:** the part builds a body, or its rebuild has not come back
//!   yet: its version is known before that (AD-14). A rebuild that fails
//!   makes it Planned.
//! - **Checked:** every check the app runs has a result for this version
//!   and the target the part is made for now, and none has a finding. A
//!   finding holds the part at Modeled (AD-17), and failures, warnings and
//!   warnings the user accepted, which hold nothing, are counted apart. A
//!   check that has not run, or ran on another version or target, keeps the
//!   part from counting as Checked.
//! - **Print-ready:** Checked, and a slicer 3MF holds this version: print
//!   prep in R1 is that file (F-509).
//! - **Printed** and **Fit confirmed:** the user set them, by recording a
//!   print of this exact version and confirming that it fits (F-903,
//!   F-904). They stand whatever the checks say and while the part
//!   rebuilds, since the print is real.
//!
//! An edit that changes the geometry changes the version, so no check, file
//! or print of the old version counts any more: the part is back at
//! Modeled, and its prints are outdated. An edit elsewhere keeps the
//! version, and with it the status. Undoing back to a printed version makes
//! its print count again.
//!
//! The same facts give the part's next step: the status after the one it
//! has, and what blocks it, each blocker with the cause the window jumps to
//! (F-906). See [`NextStep`].

use serde::Serialize;

/// The steps of the lifecycle, in order (spec section 4.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// No geometry yet. From R2 the project plan names parts before they
    /// have a file (F-901).
    Planned,
    /// The geometry exists and rebuilds without errors.
    Modeled,
    /// The checks pass for the part's target.
    Checked,
    /// Oriented and placed in a slicer 3MF.
    PrintReady,
    /// A print of this exact version is recorded.
    Printed,
    /// The user confirmed that the printed part fits.
    FitConfirmed,
}

/// Where the part's rebuild stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Geometry {
    /// No feature builds a body: an empty part, one with sketches alone,
    /// or one whose features are all suppressed.
    None,
    /// The rebuild of this version has not come back yet.
    Building,
    /// The rebuild of this version stopped without a result: the worker
    /// crashed, ran out of time or could not start. That says nothing about
    /// the part, but the app tries again only once the part or its target
    /// changes.
    Stopped,
    /// The part rebuilds to at least one body.
    Built,
    /// The part does not rebuild: the core refuses its request, or the
    /// worker fails on one of its features.
    Failed,
}

/// What one check found (D-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    /// A warning the user accepted, such as an overhang to print with
    /// supports. It holds nothing.
    Accepted,
    Warn,
    Fail,
}

impl Outcome {
    /// A warning or a failure: what holds the status (AD-17). One the user
    /// accepted holds it no more.
    pub fn is_finding(self) -> bool {
        matches!(self, Self::Warn | Self::Fail)
    }
}

/// One check result, with the part version and the target it ran on (D-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check<'a> {
    pub version: &'a str,
    /// The target's key, as the check results record it.
    pub target: &'a str,
    /// Which check, such as `overhang`.
    pub check: &'a str,
    pub outcome: Outcome,
}

/// One print the user recorded (D-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Print<'a> {
    /// The record's id: a later record has a larger one (F-903).
    pub id: u64,
    pub version: &'a str,
    /// The print came out. A failed print stays in the records as history,
    /// but makes no part Printed.
    pub ok: bool,
    /// It was made on the printer and in the material the part is made for
    /// now, so the user can report its fit (F-904).
    pub on_target: bool,
    /// The user confirmed that the printed part fits (F-904).
    pub fit_confirmed: bool,
}

/// What one part's status is derived from.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    /// The part's version (AD-14). `None` when the core cannot work it
    /// out, because the feature graph does not read: the part then does
    /// not rebuild either.
    pub version: Option<&'a str>,
    /// The key of the target the part is made for now, as the check
    /// results record it. `None` while it has no target: no check can
    /// pass without one.
    pub target: Option<&'a str>,
    pub geometry: Geometry,
    /// The checks a part must pass to count as Checked: every check the
    /// app runs (F-504, F-802). With none, nothing makes a part Checked.
    pub required: &'a [&'a str],
    /// The part's check results, of any version and target.
    pub checks: &'a [Check<'a>],
    /// The versions the part's slicer 3MFs hold, as their file names carry
    /// them: the first digits of each version (F-509).
    pub prepared: &'a [&'a str],
    /// The part's print records, of any version.
    pub prints: &'a [Print<'a>],
}

/// A part's place in the lifecycle, and what the project tree says beside
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lifecycle {
    pub status: Status,
    /// The checks of this version that failed against the part's target.
    /// Each holds the part at Modeled (AD-17). Only supports answer one: of a
    /// place that starts in mid-air, on a part printed with them.
    pub failures: usize,
    /// The warnings of this version against the part's target that nobody
    /// accepted. Each holds the part at Modeled too (AD-17).
    pub warnings: usize,
    /// The findings of this version the user answered for: the warnings they
    /// accepted for the part's target, and what supports hold on a part they
    /// print with them (F-900). They hold nothing back.
    pub accepted: usize,
    /// The part has features but does not rebuild, so it is Planned.
    pub failed: bool,
    /// An earlier version of the part was printed and this one was not:
    /// those prints are outdated (F-903).
    pub outdated: bool,
    /// The step after the status, and what blocks it (F-906).
    pub next: NextStep,
}

/// A part's next step in the lifecycle, and what blocks it (F-906).
///
/// The step is the status after the one the part has. A blocker is
/// something the part must get past first, such as a check's finding;
/// each names its cause, so the window can jump to it. A step without a
/// blocker waits only for the user to take it, such as an export for the
/// slicer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NextStep {
    /// The status the part reaches next. `None` once its fit is
    /// confirmed: the lifecycle ends there.
    pub step: Option<Status>,
    /// What keeps the part from the step now, in the order the window
    /// lists them.
    pub blockers: Vec<Blocker>,
}

/// What keeps a part from its next step, by its cause (F-906).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Blocker {
    /// The part does not rebuild. Its fixes are the way on (F-214).
    DoesNotRebuild,
    /// The rebuild of this version has not come back yet, and the checks
    /// that have no result wait for it.
    Building,
    /// The rebuild of this version stopped without a result, and the app
    /// tries again only once the part or its target changes. The part's
    /// checks say why.
    RebuildStopped,
    /// The part has no target the checks can use (F-800).
    NoTarget,
    /// A check found something on this version (AD-17).
    Finding { check: String, outcome: Outcome },
    /// A check has no result for this version and target yet: it waits,
    /// or it could not measure.
    Unchecked { check: String },
    /// The newest print of this version failed, and none came out
    /// (F-903).
    PrintFailed { print: u64 },
    /// This version's print came out, and its fit is not confirmed yet
    /// (F-904).
    FitUnconfirmed { print: u64 },
    /// A piece of the part is not as far as that (F-803).
    Piece { part: String },
}

/// The lifecycle of a part that is printed as `pieces` and not as itself
/// (F-803): as far as the least of them, which is what its next step waits
/// for. `own` is what the part's own version says, and speaks for a part that
/// does not rebuild, since its pieces cannot either.
pub fn of_pieces<'p>(own: Lifecycle, pieces: &[(&'p str, &'p Lifecycle)]) -> Lifecycle {
    let Some(status) = pieces.iter().map(|(_, piece)| piece.status).min() else {
        return own;
    };
    if own.failed || own.status == Status::Planned {
        return own;
    }
    let sum = |of: fn(&Lifecycle) -> usize| pieces.iter().map(|(_, piece)| of(piece)).sum();
    let last: Vec<_> = (pieces.iter())
        .filter(|(_, piece)| piece.status == status)
        .collect();
    let step = last.first().and_then(|(_, piece)| piece.next.step);
    let blockers = match last.iter().find(|(_, piece)| !piece.is_busy()) {
        _ if step.is_none() => Vec::new(),
        // Only the app holds them up.
        None => last[0].1.next.blockers.clone(),
        Some(_) => (last.iter())
            .map(|(part, _)| Blocker::Piece {
                part: (*part).to_string(),
            })
            .collect(),
    };
    Lifecycle {
        status,
        failures: sum(|piece| piece.failures),
        warnings: sum(|piece| piece.warnings),
        accepted: sum(|piece| piece.accepted),
        failed: false,
        outdated: pieces.iter().any(|(_, piece)| piece.outdated),
        next: NextStep { step, blockers },
    }
}

impl Lifecycle {
    /// Whether only the app holds the part up: it rebuilds, or a check has no
    /// result yet. The user has nothing to do on it until then.
    pub fn is_busy(&self) -> bool {
        let blockers = &self.next.blockers;
        let app = |b: &Blocker| matches!(b, Blocker::Building | Blocker::Unchecked { .. });
        !blockers.is_empty() && blockers.iter().all(app)
    }
}

/// The lifecycle of the part the facts describe (F-900).
pub fn derive(facts: &Facts<'_>) -> Lifecycle {
    let current = |version: &str| facts.version == Some(version);

    let printed: Vec<&Print<'_>> = facts
        .prints
        .iter()
        .filter(|p| p.ok && current(p.version))
        .collect();
    let outdated = printed.is_empty() && facts.prints.iter().any(|p| p.ok && !current(p.version));

    // The results that count: this version, against the target the part
    // is made for now.
    let results: Vec<&Check<'_>> = match facts.target {
        Some(target) => facts
            .checks
            .iter()
            .filter(|c| current(c.version) && c.target == target)
            .collect(),
        None => Vec::new(),
    };
    let count = |outcome: Outcome| results.iter().filter(|c| c.outcome == outcome).count();
    let failures = count(Outcome::Fail);
    let warnings = count(Outcome::Warn);
    let accepted = count(Outcome::Accepted);
    let checked = !facts.required.is_empty()
        && failures + warnings == 0
        && facts
            .required
            .iter()
            .all(|name| results.iter().any(|c| c.check == *name));

    let prepared = facts.version.is_some_and(|version| {
        facts
            .prepared
            .iter()
            .any(|digits| !digits.is_empty() && version.starts_with(digits))
    });

    let failed = match facts.geometry {
        Geometry::Failed => true,
        Geometry::Building | Geometry::Stopped | Geometry::Built => facts.version.is_none(),
        Geometry::None => false,
    };

    let status = if printed.iter().any(|p| p.fit_confirmed) {
        Status::FitConfirmed
    } else if !printed.is_empty() {
        Status::Printed
    } else if failed || facts.geometry == Geometry::None {
        Status::Planned
    } else if !checked {
        Status::Modeled
    } else if prepared {
        Status::PrintReady
    } else {
        Status::Checked
    };

    let next = next_step(facts, status, failed, &results, &printed);
    Lifecycle {
        status,
        failures,
        warnings,
        accepted,
        failed,
        outdated,
        next,
    }
}

/// The step after `status`, and what blocks it (F-906). `results` are the
/// check results that count, and `printed` this version's prints that
/// came out.
fn next_step(
    facts: &Facts<'_>,
    status: Status,
    failed: bool,
    results: &[&Check<'_>],
    printed: &[&Print<'_>],
) -> NextStep {
    let current = |version: &str| facts.version == Some(version);
    let mut blockers = Vec::new();
    let step = match status {
        Status::Planned => {
            if failed {
                blockers.push(Blocker::DoesNotRebuild);
            }
            Some(Status::Modeled)
        }
        Status::Modeled => {
            match facts.geometry {
                Geometry::Building => blockers.push(Blocker::Building),
                Geometry::Stopped => blockers.push(Blocker::RebuildStopped),
                Geometry::None | Geometry::Built | Geometry::Failed => {}
            }
            if facts.target.is_none() {
                blockers.push(Blocker::NoTarget);
            }
            // Each finding, in the order the checks report them.
            blockers.extend(results.iter().filter(|c| c.outcome.is_finding()).map(|c| {
                Blocker::Finding {
                    check: c.check.to_string(),
                    outcome: c.outcome,
                }
            }));
            // A check without a result waits for the rebuild: while it runs,
            // and after one that stopped, until the part or its target
            // changes.
            if facts.geometry == Geometry::Built && facts.target.is_some() {
                blockers.extend(
                    facts
                        .required
                        .iter()
                        .filter(|name| !results.iter().any(|c| c.check == **name))
                        .map(|name| Blocker::Unchecked {
                            check: name.to_string(),
                        }),
                );
            }
            Some(Status::Checked)
        }
        Status::Checked => Some(Status::PrintReady),
        Status::PrintReady => {
            // A print of this version that failed is why it is not Printed.
            let newest = facts
                .prints
                .iter()
                .filter(|p| !p.ok && current(p.version))
                .map(|p| p.id)
                .max();
            if let Some(print) = newest {
                blockers.push(Blocker::PrintFailed { print });
            }
            Some(Status::Printed)
        }
        Status::Printed => {
            // The fit is reported on the newest print that came out, one on
            // the part's own printer and material before any other.
            if let Some(print) = printed.iter().max_by_key(|p| (p.on_target, p.id)) {
                blockers.push(Blocker::FitUnconfirmed { print: print.id });
            }
            Some(Status::FitConfirmed)
        }
        Status::FitConfirmed => None,
    };
    NextStep { step, blockers }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const V2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
    const PLA: &str = "p1s-0.4-textured-pei-pla";
    const PETG: &str = "p1s-0.4-textured-pei-petg";
    const REQUIRED: &[&str] = &["overhang", "min_wall", "smallest_feature", "build_volume"];

    fn passing(version: &'static str, target: &'static str) -> Vec<Check<'static>> {
        REQUIRED
            .iter()
            .map(|check| Check {
                version,
                target,
                check,
                outcome: Outcome::Pass,
            })
            .collect()
    }

    fn print(version: &'static str) -> Print<'static> {
        Print {
            id: 1,
            version,
            ok: true,
            on_target: true,
            fit_confirmed: false,
        }
    }

    /// The facts of a part at version 1, made for PLA, that rebuilds and
    /// has nothing else yet.
    fn modeled() -> Facts<'static> {
        Facts {
            version: Some(V1),
            target: Some(PLA),
            geometry: Geometry::Built,
            required: REQUIRED,
            checks: &[],
            prepared: &[],
            prints: &[],
        }
    }

    fn status(facts: &Facts<'_>) -> Status {
        derive(facts).status
    }

    #[test]
    fn the_steps_are_in_order() {
        use Status::*;
        let steps = [Planned, Modeled, Checked, PrintReady, Printed, FitConfirmed];
        assert!(steps.windows(2).all(|w| w[0] < w[1]));
    }

    /// F-803: a part that is printed in pieces is as far as the least of
    /// them, and waits for that one.
    #[test]
    fn a_split_part_is_as_far_as_its_last_piece() {
        let checks = passing(V1, PLA);
        let checked = Facts {
            checks: &checks,
            ..modeled()
        };
        let printed = Facts {
            prepared: &[V1],
            prints: &[print(V1)],
            ..checked
        };
        let (own, one, two) = (derive(&modeled()), derive(&checked), derive(&printed));
        let whole = of_pieces(own.clone(), &[("deck_1", &two), ("deck_2", &one)]);
        assert_eq!(whole.status, Status::Checked);
        assert_eq!(whole.next.step, Some(Status::PrintReady));
        let waits = Blocker::Piece {
            part: "deck_2".into(),
        };
        assert_eq!(whole.next.blockers, [waits]);
        // While a check of the last one runs, there is nothing to do.
        let whole = of_pieces(own.clone(), &[("deck_1", &two), ("deck_2", &own)]);
        assert_eq!(whole.status, Status::Modeled);
        assert!(whole.is_busy(), "{:?}", whole.next);
        // One that does not rebuild says so itself.
        let broken = derive(&Facts {
            geometry: Geometry::Failed,
            ..modeled()
        });
        assert_eq!(of_pieces(broken.clone(), &[("deck_1", &two)]), broken);
        assert_eq!(of_pieces(own.clone(), &[]), own);
    }

    #[test]
    fn a_part_without_a_body_is_planned() {
        let facts = Facts {
            geometry: Geometry::None,
            ..modeled()
        };
        assert_eq!(
            derive(&facts),
            Lifecycle {
                status: Status::Planned,
                failures: 0,
                warnings: 0,
                accepted: 0,
                failed: false,
                outdated: false,
                next: NextStep {
                    step: Some(Status::Modeled),
                    blockers: Vec::new(),
                },
            }
        );
    }

    #[test]
    fn a_part_that_does_not_rebuild_is_planned_and_says_so() {
        let failed = Facts {
            geometry: Geometry::Failed,
            ..modeled()
        };
        let life = derive(&failed);
        assert_eq!(life.status, Status::Planned);
        assert!(life.failed);

        // A graph the core cannot read has no version, and fails too.
        let unreadable = Facts {
            version: None,
            ..modeled()
        };
        let life = derive(&unreadable);
        assert_eq!(life.status, Status::Planned);
        assert!(life.failed);
    }

    #[test]
    fn a_part_that_rebuilds_is_modeled() {
        assert_eq!(status(&modeled()), Status::Modeled);
        // Its version is known before the rebuild comes back.
        let building = Facts {
            geometry: Geometry::Building,
            ..modeled()
        };
        assert_eq!(status(&building), Status::Modeled);
    }

    #[test]
    fn every_check_passing_for_this_version_and_target_makes_it_checked() {
        let checks = passing(V1, PLA);
        let facts = Facts {
            checks: &checks,
            ..modeled()
        };
        assert_eq!(
            derive(&facts),
            Lifecycle {
                status: Status::Checked,
                failures: 0,
                warnings: 0,
                accepted: 0,
                failed: false,
                outdated: false,
                next: NextStep {
                    step: Some(Status::PrintReady),
                    blockers: Vec::new(),
                },
            }
        );
    }

    #[test]
    fn a_check_still_to_run_keeps_it_modeled() {
        let mut checks = passing(V1, PLA);
        checks.retain(|c| c.check != "build_volume");
        let facts = Facts {
            checks: &checks,
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Modeled);
        assert_eq!(life.warnings, 0, "a missing check is no warning");
    }

    #[test]
    fn with_no_checks_to_run_nothing_is_checked() {
        let facts = Facts {
            required: &[],
            ..modeled()
        };
        assert_eq!(status(&facts), Status::Modeled);
    }

    #[test]
    fn each_finding_holds_it_at_modeled_and_a_failure_counts_apart() {
        let mut checks = passing(V1, PLA);
        checks[0].outcome = Outcome::Warn;
        checks.push(Check {
            version: V1,
            target: PLA,
            check: "overhang",
            outcome: Outcome::Fail,
        });
        let facts = Facts {
            checks: &checks,
            ..modeled()
        };
        assert_eq!(
            derive(&facts),
            Lifecycle {
                status: Status::Modeled,
                failures: 1,
                warnings: 1,
                accepted: 0,
                failed: false,
                outdated: false,
                next: NextStep {
                    step: Some(Status::Checked),
                    blockers: vec![
                        Blocker::Finding {
                            check: "overhang".into(),
                            outcome: Outcome::Warn,
                        },
                        Blocker::Finding {
                            check: "overhang".into(),
                            outcome: Outcome::Fail,
                        },
                    ],
                },
            }
        );
    }

    /// F-900: a warning the user accepted holds nothing, and a failure
    /// beside it still does.
    #[test]
    fn an_accepted_warning_lets_the_part_become_checked() {
        let mut checks = passing(V1, PLA);
        checks[0].outcome = Outcome::Accepted;
        let facts = Facts {
            checks: &checks,
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Checked);
        assert_eq!((life.warnings, life.accepted), (0, 1));
        assert!(life.next.blockers.is_empty());

        // With the slicer's file of this version, it is Print-ready.
        let prepared = Facts {
            prepared: &["11111111"],
            ..facts
        };
        let life = derive(&prepared);
        assert_eq!((life.status, life.accepted), (Status::PrintReady, 1));

        // Another check's warning still holds it, and is the only blocker.
        let mut more = checks.clone();
        more[1].outcome = Outcome::Warn;
        let life = derive(&Facts {
            checks: &more,
            ..facts
        });
        assert_eq!(life.status, Status::Modeled);
        assert_eq!((life.warnings, life.accepted), (1, 1));
        assert_eq!(
            life.next.blockers,
            [Blocker::Finding {
                check: "min_wall".into(),
                outcome: Outcome::Warn,
            }]
        );

        // One accepted for another target is not counted.
        let petg = Facts {
            target: Some(PETG),
            ..facts
        };
        assert_eq!(derive(&petg).accepted, 0);
    }

    #[test]
    fn checks_of_another_target_do_not_count() {
        let checks = passing(V1, PLA);
        let petg = Facts {
            target: Some(PETG),
            checks: &checks,
            ..modeled()
        };
        assert_eq!(status(&petg), Status::Modeled);

        let none = Facts {
            target: None,
            checks: &checks,
            ..modeled()
        };
        assert_eq!(status(&none), Status::Modeled);

        // A finding against the old target is no warning for the new one.
        let mut old = passing(V1, PLA);
        old[0].outcome = Outcome::Warn;
        let facts = Facts {
            target: Some(PETG),
            checks: &old,
            ..modeled()
        };
        assert_eq!(derive(&facts).warnings, 0);
    }

    #[test]
    fn a_slicer_3mf_of_this_version_makes_a_checked_part_print_ready() {
        let checks = passing(V1, PLA);
        let facts = Facts {
            checks: &checks,
            prepared: &["11111111"],
            ..modeled()
        };
        assert_eq!(status(&facts), Status::PrintReady);

        // Of another version, it does not count.
        let other = Facts {
            prepared: &["22222222"],
            ..facts
        };
        assert_eq!(status(&other), Status::Checked);

        // An empty name part matches nothing.
        let empty = Facts {
            prepared: &[""],
            ..facts
        };
        assert_eq!(status(&empty), Status::Checked);
    }

    #[test]
    fn a_finding_holds_a_part_with_a_slicer_3mf_at_modeled() {
        let mut checks = passing(V1, PLA);
        checks[1].outcome = Outcome::Warn;
        let facts = Facts {
            checks: &checks,
            prepared: &["11111111"],
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Modeled);
        assert_eq!(life.warnings, 1);
    }

    #[test]
    fn a_print_of_this_version_makes_it_printed() {
        let prints = [print(V1)];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        assert_eq!(
            derive(&facts),
            Lifecycle {
                status: Status::Printed,
                failures: 0,
                warnings: 0,
                accepted: 0,
                failed: false,
                outdated: false,
                next: NextStep {
                    step: Some(Status::FitConfirmed),
                    blockers: vec![Blocker::FitUnconfirmed { print: 1 }],
                },
            }
        );
    }

    #[test]
    fn a_failed_print_makes_nothing_printed() {
        let prints = [Print {
            ok: false,
            ..print(V1)
        }];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Modeled);
        assert!(!life.outdated);
    }

    #[test]
    fn a_confirmed_fit_makes_it_fit_confirmed() {
        let prints = [
            print(V1),
            Print {
                fit_confirmed: true,
                ..print(V1)
            },
        ];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        assert_eq!(status(&facts), Status::FitConfirmed);

        // A confirmed fit on a failed print does not count.
        let failed = [Print {
            ok: false,
            fit_confirmed: true,
            ..print(V1)
        }];
        let facts = Facts {
            prints: &failed,
            ..modeled()
        };
        assert_eq!(status(&facts), Status::Modeled);
    }

    #[test]
    fn what_the_user_set_stands_over_findings_and_a_rebuild() {
        let mut checks = passing(V1, PLA);
        checks[0].outcome = Outcome::Fail;
        let prints = [print(V1)];
        for geometry in [
            Geometry::Building,
            Geometry::Stopped,
            Geometry::Built,
            Geometry::Failed,
        ] {
            let facts = Facts {
                geometry,
                checks: &checks,
                prints: &prints,
                ..modeled()
            };
            let life = derive(&facts);
            assert_eq!(life.status, Status::Printed, "{geometry:?}");
            assert_eq!(life.failures, 1, "the finding still shows");
        }
    }

    /// The rule of spec section 4.9: a geometry edit returns the part to
    /// Modeled and makes its earlier prints outdated, from every step.
    #[test]
    fn a_geometry_change_returns_the_part_to_modeled_and_outdates_its_prints() {
        let checks = passing(V1, PLA);
        let confirmed = [Print {
            fit_confirmed: true,
            ..print(V1)
        }];
        let printed = [print(V1)];
        let before = [
            (
                Status::Checked,
                Facts {
                    checks: &checks,
                    ..modeled()
                },
            ),
            (
                Status::PrintReady,
                Facts {
                    checks: &checks,
                    prepared: &["11111111"],
                    ..modeled()
                },
            ),
            (
                Status::Printed,
                Facts {
                    checks: &checks,
                    prepared: &["11111111"],
                    prints: &printed,
                    ..modeled()
                },
            ),
            (
                Status::FitConfirmed,
                Facts {
                    checks: &checks,
                    prepared: &["11111111"],
                    prints: &confirmed,
                    ..modeled()
                },
            ),
        ];
        for (was, facts) in before {
            assert_eq!(status(&facts), was);
            // The edit gives the part version 2; nothing else changes.
            let edited = Facts {
                version: Some(V2),
                geometry: Geometry::Building,
                ..facts
            };
            let life = derive(&edited);
            assert_eq!(life.status, Status::Modeled, "from {was:?}");
            assert_eq!(life.warnings, 0, "from {was:?}");
            assert_eq!(life.outdated, !facts.prints.is_empty(), "from {was:?}");
            // Once rebuilt, it is still Modeled until the checks come back.
            let rebuilt = Facts {
                geometry: Geometry::Built,
                ..edited
            };
            assert_eq!(status(&rebuilt), Status::Modeled, "from {was:?}");
        }
    }

    #[test]
    fn an_edit_elsewhere_leaves_the_status_alone() {
        // Renaming an alias or rewording an intent, or editing another
        // part, keeps the part's version: every step it had stands.
        let checks = passing(V1, PLA);
        let prints = [print(V1)];
        let facts = Facts {
            checks: &checks,
            prints: &prints,
            ..modeled()
        };
        let same = Facts {
            version: Some(V1),
            ..facts
        };
        assert_eq!(derive(&same), derive(&facts));
        assert_eq!(status(&same), Status::Printed);
    }

    #[test]
    fn undoing_back_to_a_printed_version_makes_its_print_count_again() {
        let prints = [print(V1)];
        let edited = Facts {
            version: Some(V2),
            prints: &prints,
            ..modeled()
        };
        assert!(derive(&edited).outdated);
        let undone = Facts {
            version: Some(V1),
            ..edited
        };
        let life = derive(&undone);
        assert_eq!(life.status, Status::Printed);
        assert!(!life.outdated);
    }

    #[test]
    fn a_print_of_this_version_clears_the_outdated_mark() {
        let prints = [print(V1), print(V2)];
        let facts = Facts {
            version: Some(V2),
            prints: &prints,
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Printed);
        assert!(!life.outdated);
    }

    #[test]
    fn checks_of_an_earlier_version_count_for_nothing() {
        let mut checks = passing(V1, PLA);
        checks[0].outcome = Outcome::Warn;
        let facts = Facts {
            version: Some(V2),
            checks: &checks,
            ..modeled()
        };
        let life = derive(&facts);
        assert_eq!(life.status, Status::Modeled);
        assert_eq!(life.warnings, 0);
    }

    #[test]
    fn the_status_reads_as_the_window_names_it() {
        let names: Vec<String> = [
            Status::Planned,
            Status::Modeled,
            Status::Checked,
            Status::PrintReady,
            Status::Printed,
            Status::FitConfirmed,
        ]
        .iter()
        .map(|s| serde_json::to_string(s).unwrap_or_default())
        .collect();
        assert_eq!(
            names,
            [
                "\"planned\"",
                "\"modeled\"",
                "\"checked\"",
                "\"print_ready\"",
                "\"printed\"",
                "\"fit_confirmed\""
            ]
        );
    }

    fn next(facts: &Facts<'_>) -> NextStep {
        derive(facts).next
    }

    fn step(to: Status, blockers: Vec<Blocker>) -> NextStep {
        NextStep {
            step: Some(to),
            blockers,
        }
    }

    fn unchecked(check: &str) -> Blocker {
        Blocker::Unchecked {
            check: check.into(),
        }
    }

    #[test]
    fn a_planned_part_is_to_be_modeled_and_a_broken_one_needs_its_fixes() {
        let empty = Facts {
            geometry: Geometry::None,
            ..modeled()
        };
        assert_eq!(next(&empty), step(Status::Modeled, Vec::new()));

        let broken = Facts {
            geometry: Geometry::Failed,
            ..modeled()
        };
        assert_eq!(
            next(&broken),
            step(Status::Modeled, vec![Blocker::DoesNotRebuild])
        );
    }

    #[test]
    fn a_modeled_part_is_blocked_by_its_findings_then_by_the_checks_still_to_run() {
        let mut checks = passing(V1, PLA);
        checks.retain(|c| c.check != "min_wall" && c.check != "build_volume");
        checks[1].outcome = Outcome::Fail;
        let facts = Facts {
            checks: &checks,
            ..modeled()
        };
        assert_eq!(
            next(&facts),
            step(
                Status::Checked,
                vec![
                    Blocker::Finding {
                        check: "smallest_feature".into(),
                        outcome: Outcome::Fail,
                    },
                    unchecked("min_wall"),
                    unchecked("build_volume"),
                ]
            )
        );

        // With no results at all, every check is still to run.
        assert_eq!(
            next(&modeled()),
            step(
                Status::Checked,
                REQUIRED.iter().map(|c| unchecked(c)).collect()
            )
        );
    }

    #[test]
    fn checks_wait_for_the_rebuild_and_need_a_target() {
        // While the rebuild runs, the checks without a result wait for it.
        let building = Facts {
            geometry: Geometry::Building,
            ..modeled()
        };
        assert_eq!(
            next(&building),
            step(Status::Checked, vec![Blocker::Building])
        );

        // A finding kept for this version shows while it rebuilds.
        let mut checks = passing(V1, PLA);
        checks.retain(|c| c.check == "overhang");
        checks[0].outcome = Outcome::Warn;
        let kept = Facts {
            checks: &checks,
            ..building
        };
        assert_eq!(
            next(&kept),
            step(
                Status::Checked,
                vec![
                    Blocker::Building,
                    Blocker::Finding {
                        check: "overhang".into(),
                        outcome: Outcome::Warn,
                    },
                ]
            )
        );

        // A rebuild that stopped runs again only once the part or its
        // target changes: it is named, and the checks without a result
        // wait for it too.
        let stopped = Facts {
            geometry: Geometry::Stopped,
            ..modeled()
        };
        assert_eq!(status(&stopped), Status::Modeled);
        assert!(!derive(&stopped).failed);
        assert_eq!(
            next(&stopped),
            step(Status::Checked, vec![Blocker::RebuildStopped])
        );

        // Without a target no check can run, so it names the target alone.
        let all = passing(V1, PLA);
        let aimless = Facts {
            target: None,
            checks: &all,
            ..modeled()
        };
        assert_eq!(
            next(&aimless),
            step(Status::Checked, vec![Blocker::NoTarget])
        );
    }

    #[test]
    fn a_checked_part_is_to_be_prepared_and_then_printed() {
        let checks = passing(V1, PLA);
        let checked = Facts {
            checks: &checks,
            ..modeled()
        };
        assert_eq!(next(&checked), step(Status::PrintReady, Vec::new()));

        let ready = Facts {
            prepared: &["11111111"],
            ..checked
        };
        assert_eq!(next(&ready), step(Status::Printed, Vec::new()));
    }

    #[test]
    fn a_failed_print_of_this_version_blocks_printed() {
        let checks = passing(V1, PLA);
        let prints = [
            Print {
                id: 3,
                ok: false,
                ..print(V1)
            },
            Print {
                id: 7,
                ok: false,
                ..print(V1)
            },
            // A failed print of another version says nothing of this one.
            Print {
                id: 9,
                ok: false,
                ..print(V2)
            },
        ];
        let facts = Facts {
            checks: &checks,
            prepared: &["11111111"],
            prints: &prints,
            ..modeled()
        };
        assert_eq!(status(&facts), Status::PrintReady);
        assert_eq!(
            next(&facts),
            step(Status::Printed, vec![Blocker::PrintFailed { print: 7 }])
        );
    }

    #[test]
    fn a_printed_part_waits_for_its_fit_on_the_newest_print() {
        let prints = [
            Print { id: 2, ..print(V1) },
            Print { id: 5, ..print(V1) },
            Print {
                id: 6,
                ok: false,
                ..print(V1)
            },
            Print { id: 8, ..print(V2) },
        ];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        assert_eq!(
            next(&facts),
            step(
                Status::FitConfirmed,
                vec![Blocker::FitUnconfirmed { print: 5 }]
            )
        );
        // A newer print in another material cannot be reported on.
        let prints = [
            print(V1),
            Print {
                id: 3,
                on_target: false,
                ..print(V1)
            },
        ];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        assert_eq!(
            next(&facts).blockers,
            [Blocker::FitUnconfirmed { print: 1 }]
        );
    }

    #[test]
    fn a_confirmed_fit_ends_the_lifecycle() {
        let prints = [Print {
            fit_confirmed: true,
            ..print(V1)
        }];
        let facts = Facts {
            prints: &prints,
            ..modeled()
        };
        assert_eq!(
            next(&facts),
            NextStep {
                step: None,
                blockers: Vec::new(),
            }
        );
    }

    #[test]
    fn a_geometry_change_brings_back_the_checks_as_the_next_step() {
        let checks = passing(V1, PLA);
        let prints = [print(V1)];
        let printed = Facts {
            checks: &checks,
            prints: &prints,
            ..modeled()
        };
        assert_eq!(next(&printed).step, Some(Status::FitConfirmed));
        let edited = Facts {
            version: Some(V2),
            geometry: Geometry::Building,
            ..printed
        };
        assert_eq!(
            next(&edited),
            step(Status::Checked, vec![Blocker::Building])
        );
    }

    #[test]
    fn the_next_step_reads_as_the_window_takes_it() {
        let json = |next: &NextStep| serde_json::to_value(next).unwrap_or_default();
        assert_eq!(
            json(&step(
                Status::Checked,
                vec![
                    Blocker::Finding {
                        check: "overhang".into(),
                        outcome: Outcome::Warn,
                    },
                    unchecked("min_wall"),
                    Blocker::NoTarget,
                ]
            )),
            serde_json::json!({
                "step": "checked",
                "blockers": [
                    { "kind": "finding", "check": "overhang", "outcome": "warn" },
                    { "kind": "unchecked", "check": "min_wall" },
                    { "kind": "no_target" },
                ],
            })
        );
        assert_eq!(
            json(&step(
                Status::FitConfirmed,
                vec![
                    Blocker::DoesNotRebuild,
                    Blocker::Building,
                    Blocker::RebuildStopped,
                    Blocker::PrintFailed { print: 4 },
                    Blocker::FitUnconfirmed { print: 9 },
                ]
            )),
            serde_json::json!({
                "step": "fit_confirmed",
                "blockers": [
                    { "kind": "does_not_rebuild" },
                    { "kind": "building" },
                    { "kind": "rebuild_stopped" },
                    { "kind": "print_failed", "print": 4 },
                    { "kind": "fit_unconfirmed", "print": 9 },
                ],
            })
        );
        assert_eq!(
            json(&NextStep {
                step: None,
                blockers: Vec::new(),
            }),
            serde_json::json!({ "step": null, "blockers": [] })
        );
    }
}
