//! Which warning a user's word covers (F-900; docs/architecture.md, "Checks
//! and targets").
//!
//! The user may accept a warning, such as an overhang they print with
//! supports. That holds for what they saw alone: [`covers`] compares the
//! finding they accepted with the one a check gives now. A new place, a
//! worse value, another limit or a failure is a new question, and the
//! warning is back. A finding that got better stays accepted.
//!
//! A fix the app offers is measured the same way (F-505): [`is_new`] says
//! whether a check finds something after it that it did not before, and
//! [`helps`] whether the finding it is for goes, or some of its places do.

use crate::{Check, CheckResult, LENGTH_SLACK_MM, Status};

/// How much worse a length may measure and still be the one the user saw:
/// the last digit the window shows, in mm.
pub const SAME_MM: f64 = 0.01;

/// The same for an angle, in degrees.
pub const SAME_DEG: f64 = 0.1;

/// Whether `now` is a finding a user may accept. A failure does not print,
/// and a note or a pass holds nothing.
pub fn acceptable(now: &CheckResult) -> bool {
    now.status == Status::Warn
}

/// Whether the finding `accepted` covers `now`: a warning of the same
/// check, against the same limits, at no place the user did not see, and no
/// worse. Whoever asks compares the targets, and for a check of the box
/// alone ([`Check::reads_the_box`]) the parts too: this cannot tell a square
/// from a disc of the same size.
///
/// A check gives its worst value, not one for each place, so a place that
/// got worse and is still better than the worst stays covered.
pub fn covers(accepted: &CheckResult, now: &CheckResult) -> bool {
    acceptable(now)
        && now.check == accepted.check
        && same_limits(accepted, now)
        && no_new_place(accepted, now)
        && no_worse(accepted, now)
}

/// Whether `now` finds something that `before`, the same check on the part
/// as it was, did not: another place, a worse value, or a finding where there
/// was none. A note counts too.
pub fn is_new(before: Option<&CheckResult>, now: &CheckResult) -> bool {
    let known = |before: &CheckResult| {
        now.status <= before.status
            && same_limits(before, now)
            && no_new_place(before, now)
            && no_worse(before, now)
            && no_larger(before, now)
    };
    now.status != Status::Pass && !before.is_some_and(known)
}

/// Whether the finding `before` is gone in `now`, or holds less: a milder
/// one, or the same at fewer places.
pub fn helps(before: &CheckResult, now: &CheckResult) -> bool {
    let places = |r: &CheckResult| {
        let listed = |names: &Option<Vec<String>>| names.as_ref().map_or(0, Vec::len);
        listed(&r.faces) + listed(&r.zones) + r.unnamed_count.unwrap_or(0) as usize
    };
    now.status < before.status || (!is_new(Some(before), now) && places(now) < places(before))
}

/// The part reaches no further past the usable volume than it did.
fn no_larger(before: &CheckResult, now: &CheckResult) -> bool {
    let within = |a: &Vec<f64>, b: &Vec<f64>| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| *b <= a + SAME_MM)
    };
    both(&before.excess_mm, &now.excess_mm, within)
}

fn same_limits(accepted: &CheckResult, now: &CheckResult) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= LENGTH_SLACK_MM;
    let usable = |a: &Vec<f64>, b: &Vec<f64>| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(*a, *b))
    };
    both(&accepted.limit_mm, &now.limit_mm, |a, b| near(*a, *b))
        && both(&accepted.limit_deg, &now.limit_deg, |a, b| near(*a, *b))
        && both(&accepted.usable_mm, &now.usable_mm, usable)
}

/// The faces and the zones `now` names are among the accepted ones, and no
/// more faces go without a name. Which of those is which nothing can tell
/// (F-106).
fn no_new_place(accepted: &CheckResult, now: &CheckResult) -> bool {
    let among = |seen: &Vec<String>, now: &Vec<String>| now.iter().all(|name| seen.contains(name));
    both(&accepted.faces, &now.faces, among)
        && both(&accepted.zones, &now.zones, among)
        && now.unnamed_count.unwrap_or(0) <= accepted.unnamed_count.unwrap_or(0)
}

fn no_worse(accepted: &CheckResult, now: &CheckResult) -> bool {
    // A wall gets worse as it gets thinner, a text as it gets smaller and
    // teeth as they get finer, a hole or a bridge as it gets wider.
    let thin = matches!(
        now.check,
        Check::MinWall | Check::SmallestFeature | Check::TextSize | Check::ToothSize
    );
    let length = |seen: &f64, now: &f64| {
        if thin {
            *now >= seen - SAME_MM
        } else {
            *now <= seen + SAME_MM
        }
    };
    both(&accepted.value_mm, &now.value_mm, length)
        && both(&accepted.angle_deg, &now.angle_deg, |seen, now| {
            *now <= seen + SAME_DEG
        })
        && both(&accepted.count, &now.count, |seen, now| now <= seen)
}

/// Whether two measured fields agree: `ask` when both are there, and
/// neither there is as good. One without the other does not compare.
fn both<T>(accepted: &Option<T>, now: &Option<T>, ask: impl Fn(&T, &T) -> bool) -> bool {
    match (accepted, now) {
        (Some(accepted), Some(now)) => ask(accepted, now),
        (None, None) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(names: &[&str]) -> Option<Vec<String>> {
        Some(names.iter().map(|n| n.to_string()).collect())
    }

    fn overhang(angle: f64, names: &[&str]) -> CheckResult {
        CheckResult {
            angle_deg: Some(angle),
            limit_deg: Some(45.0),
            faces: faces(names),
            ..CheckResult::new(Check::Overhang, Status::Warn)
        }
    }

    fn wall(thinnest: f64) -> CheckResult {
        CheckResult {
            value_mm: Some(thinnest),
            limit_mm: Some(0.84),
            faces: faces(&["rib.side[a]", "rib.side[c]"]),
            ..CheckResult::new(Check::MinWall, Status::Warn)
        }
    }

    fn zones(names: &[&str]) -> CheckResult {
        CheckResult {
            size_mm: Some(vec![250.0, 250.0, 6.0]),
            usable_mm: Some(vec![256.0, 256.0, 250.0]),
            zones: faces(names),
            ..CheckResult::new(Check::BuildVolume, Status::Warn)
        }
    }

    #[test]
    fn the_same_finding_is_covered() {
        let seen = overhang(60.0, &["ledge.start", "nose.start"]);
        assert!(covers(&seen, &seen));
        // Noise the window does not show is no worse value.
        assert!(covers(
            &seen,
            &overhang(60.05, &["ledge.start", "nose.start"])
        ));
        // Better, or at fewer places, is still what the user saw.
        assert!(covers(&seen, &overhang(50.0, &["ledge.start"])));
    }

    #[test]
    fn a_worse_value_is_not() {
        let seen = overhang(60.0, &["ledge.start"]);
        assert!(!covers(&seen, &overhang(60.2, &["ledge.start"])));

        // A wall gets worse as it gets thinner.
        assert!(covers(&wall(0.6), &wall(0.7)));
        assert!(!covers(&wall(0.6), &wall(0.55)));

        // And a text as it gets smaller. One that needs another height is
        // another question.
        let text = |height: f64, needed: f64| CheckResult {
            value_mm: Some(height),
            limit_mm: Some(needed),
            count: Some(1),
            faces: faces(&["label.floor", "label.wall"]),
            ..CheckResult::new(Check::TextSize, Status::Warn)
        };
        assert!(covers(&text(3.0, 3.78), &text(3.5, 3.78)));
        assert!(!covers(&text(3.0, 3.78), &text(2.5, 3.78)));
        assert!(!covers(&text(3.0, 3.78), &text(3.0, 5.04)));

        // A bridge gets worse as it gets longer, hollows as they get more.
        let bridge = |mm: f64| CheckResult {
            value_mm: Some(mm),
            limit_mm: Some(10.0),
            faces: faces(&["slot.end"]),
            ..CheckResult::new(Check::Bridge, Status::Warn)
        };
        assert!(covers(&bridge(20.0), &bridge(15.0)));
        assert!(!covers(&bridge(20.0), &bridge(21.0)));
        let hollows = |count: u32| CheckResult {
            count: Some(count),
            faces: faces(&["hollow.end"]),
            ..CheckResult::new(Check::TrappedVolume, Status::Warn)
        };
        assert!(covers(&hollows(2), &hollows(1)));
        assert!(!covers(&hollows(1), &hollows(2)));
    }

    #[test]
    fn a_new_place_is_not() {
        let seen = overhang(60.0, &["ledge.start"]);
        assert!(!covers(
            &seen,
            &overhang(60.0, &["ledge.start", "nose.start"])
        ));
        assert!(!covers(&seen, &overhang(60.0, &["nose.start"])));
    }

    /// A face no feature named is counted: one more is a new place, whether
    /// or not others have a name.
    #[test]
    fn a_new_place_without_a_name_is_not() {
        let and = |names: &[&str], more: u32| CheckResult {
            unnamed_count: Some(more).filter(|n| *n > 0),
            ..overhang(60.0, names)
        };
        let seen = and(&["ledge.start"], 1);
        assert!(covers(&seen, &seen));
        assert!(covers(&seen, &and(&["ledge.start"], 0)));
        assert!(!covers(&seen, &and(&["ledge.start"], 2)));
        assert!(!covers(&and(&["ledge.start"], 0), &seen));
        assert!(covers(&and(&[], 1), &and(&[], 1)));
        // The face the user saw had a name.
        assert!(!covers(&and(&["ledge.start"], 0), &and(&[], 1)));
        assert!(!covers(&and(&[], 1), &and(&["ledge.start"], 0)));
    }

    #[test]
    fn another_limit_is_a_new_question() {
        let seen = wall(0.6);
        let thicker = CheckResult {
            limit_mm: Some(1.26),
            ..wall(0.6)
        };
        assert!(!covers(&seen, &thicker));
        let unlimited = CheckResult {
            limit_mm: None,
            ..wall(0.6)
        };
        assert!(!covers(&seen, &unlimited));
    }

    #[test]
    fn another_zone_or_plate_is_a_new_question() {
        let seen = zones(&["filament cutter"]);
        assert!(covers(&seen, &seen));
        assert!(!covers(&seen, &zones(&["filament cutter", "wiper"])));
        let other = CheckResult {
            usable_mm: Some(vec![254.0, 256.0, 250.0]),
            ..seen.clone()
        };
        assert!(!covers(&seen, &other));
    }

    /// Whatever was accepted, a failure, a note and a pass are not covered,
    /// and neither is another check.
    #[test]
    fn only_a_warning_of_the_same_check_is_covered() {
        let seen = overhang(60.0, &["ledge.start"]);
        for status in [Status::Pass, Status::Note, Status::Fail] {
            let now = CheckResult {
                status,
                ..seen.clone()
            };
            assert!(!acceptable(&now) && !covers(&seen, &now), "{status:?}");
        }
        let hole = CheckResult {
            check: Check::HorizontalHole,
            ..seen.clone()
        };
        assert!(!covers(&seen, &hole));
    }

    /// F-505: a fix is offered when it helps and nothing new comes up.
    #[test]
    fn a_finding_is_new_when_it_was_not_there_before() {
        let pass = CheckResult {
            faces: faces(&[]),
            ..overhang(30.0, &[])
        };
        let pass = CheckResult {
            status: Status::Pass,
            ..pass
        };
        let one = overhang(60.0, &["ledge.start"]);
        let two = overhang(60.0, &["ledge.start", "nose.start"]);
        assert!(!is_new(None, &pass) && !is_new(Some(&one), &pass));
        assert!(is_new(None, &one) && is_new(Some(&pass), &one));
        assert!(!is_new(Some(&two), &one) && is_new(Some(&one), &two));
        assert!(is_new(Some(&one), &overhang(70.0, &["ledge.start"])));
        // A note is a finding too, and a warning that fails is a new one.
        let as_status = |status| CheckResult {
            status,
            ..one.clone()
        };
        assert!(is_new(Some(&pass), &as_status(Status::Note)));
        assert!(!is_new(Some(&one), &as_status(Status::Note)));
        assert!(is_new(Some(&one), &as_status(Status::Fail)));
        // A part that is too big may not get bigger along another axis.
        let big = |excess: [f64; 3]| CheckResult {
            excess_mm: Some(excess.to_vec()),
            ..CheckResult::new(Check::BuildVolume, Status::Fail)
        };
        assert!(!is_new(
            Some(&big([54.0, 0.0, 0.0])),
            &big([10.0, 0.0, 0.0])
        ));
        assert!(is_new(Some(&big([54.0, 0.0, 0.0])), &big([0.0, 54.0, 0.0])));
    }

    #[test]
    fn a_fix_helps_when_the_finding_goes_or_loses_a_place() {
        let two = overhang(60.0, &["ledge.start", "nose.start"]);
        let gone = CheckResult {
            status: Status::Pass,
            faces: faces(&[]),
            ..two.clone()
        };
        assert!(helps(&two, &gone));
        assert!(helps(&two, &overhang(60.0, &["ledge.start"])));
        assert!(!helps(&two, &two));
        // Milder at the same places is no fix, nor is another place.
        assert!(!helps(
            &two,
            &overhang(50.0, &["ledge.start", "nose.start"])
        ));
        assert!(!helps(&two, &overhang(60.0, &["wing.start"])));
        assert!(!helps(&two, &overhang(80.0, &["ledge.start"])));
        // A face no feature named is a place as well.
        let and = |more: u32| CheckResult {
            unnamed_count: Some(more).filter(|n| *n > 0),
            ..overhang(60.0, &["ledge.start"])
        };
        assert!(helps(&and(1), &and(0)));
    }

    #[test]
    fn only_what_support_holds_needs_it() {
        let needing: Vec<Check> = Check::ALL
            .into_iter()
            .filter(|c| c.needs_support())
            .collect();
        assert_eq!(
            needing,
            [Check::Overhang, Check::HorizontalHole, Check::Bridge]
        );
    }
}
