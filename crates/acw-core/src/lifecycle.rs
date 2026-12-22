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
//!   finding holds the part at Modeled and counts as a warning (AD-17). A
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
    /// The rebuild of this version has not come back yet, also because the
    /// worker crashed or ran out of time on it: that says nothing about the
    /// part.
    Building,
    /// The part rebuilds to at least one body.
    Built,
    /// The part does not rebuild: the core refuses its request, or the
    /// worker fails on one of its features.
    Failed,
}

/// What one check found (D-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Warn,
    Fail,
}

impl Outcome {
    /// A warning or a failure: what holds the status (AD-17).
    pub fn is_finding(self) -> bool {
        self != Self::Pass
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
    pub version: &'a str,
    /// The print came out. A failed print stays in the records as history,
    /// but makes no part Printed.
    pub ok: bool,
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
    /// The findings of the checks of this version against the part's
    /// target. Each shows as a warning and holds the part at Modeled
    /// (AD-17).
    pub warnings: usize,
    /// The part has features but does not rebuild, so it is Planned.
    pub failed: bool,
    /// An earlier version of the part was printed and this one was not:
    /// those prints are outdated (F-903).
    pub outdated: bool,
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
    let warnings = results.iter().filter(|c| c.outcome.is_finding()).count();
    let checked = !facts.required.is_empty()
        && warnings == 0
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
        Geometry::Building | Geometry::Built => facts.version.is_none(),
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

    Lifecycle {
        status,
        warnings,
        failed,
        outdated,
    }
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
            version,
            ok: true,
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
                warnings: 0,
                failed: false,
                outdated: false,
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
                warnings: 0,
                failed: false,
                outdated: false,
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
    fn each_finding_holds_it_at_modeled_and_counts_as_a_warning() {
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
                warnings: 2,
                failed: false,
                outdated: false,
            }
        );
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
                warnings: 0,
                failed: false,
                outdated: false,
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
        for geometry in [Geometry::Building, Geometry::Built, Geometry::Failed] {
            let facts = Facts {
                geometry,
                checks: &checks,
                prints: &prints,
                ..modeled()
            };
            let life = derive(&facts);
            assert_eq!(life.status, Status::Printed, "{geometry:?}");
            assert_eq!(life.warnings, 1, "the finding still shows");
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
}
