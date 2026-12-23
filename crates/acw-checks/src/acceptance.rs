//! Which warning a user's word covers (F-900; docs/architecture.md, "Checks
//! and targets").
//!
//! The user may accept a warning, such as an overhang they print with
//! supports. That holds for what they saw alone: [`covers`] compares the
//! finding they accepted with the one a check gives now. A new place, a
//! worse value, another limit or a failure is a new question, and the
//! warning is back. A finding that got better stays accepted.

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
/// worse. Whoever asks compares the targets.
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

fn same_limits(accepted: &CheckResult, now: &CheckResult) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= LENGTH_SLACK_MM;
    let usable = |a: &Vec<f64>, b: &Vec<f64>| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(*a, *b))
    };
    both(&accepted.limit_mm, &now.limit_mm, |a, b| near(*a, *b))
        && both(&accepted.limit_deg, &now.limit_deg, |a, b| near(*a, *b))
        && both(&accepted.usable_mm, &now.usable_mm, usable)
}

/// The faces and the zones `now` names are among the accepted ones. A
/// finding that names none, since no feature named its faces, is another
/// than one that named some.
fn no_new_place(accepted: &CheckResult, now: &CheckResult) -> bool {
    let among = |seen: &Vec<String>, now: &Vec<String>| {
        now.is_empty() == seen.is_empty() && now.iter().all(|name| seen.contains(name))
    };
    both(&accepted.faces, &now.faces, among) && both(&accepted.zones, &now.zones, among)
}

fn no_worse(accepted: &CheckResult, now: &CheckResult) -> bool {
    // A wall gets worse as it gets thinner, a hole or a bridge as it gets
    // wider.
    let thin = matches!(now.check, Check::MinWall | Check::SmallestFeature);
    let length = |seen: &f64, now: &f64| {
        if thin {
            *now >= seen - SAME_MM
        } else {
            *now <= seen + SAME_MM
        }
    };
    // A zone of the plate is in the way of the part's outline, whatever its
    // height.
    let outline = |seen: &Vec<f64>, now: &Vec<f64>| {
        seen.len() == now.len()
            && seen
                .iter()
                .zip(now)
                .take(2)
                .all(|(seen, now)| *now <= seen + SAME_MM)
    };
    both(&accepted.value_mm, &now.value_mm, length)
        && both(&accepted.angle_deg, &now.angle_deg, |seen, now| {
            *now <= seen + SAME_DEG
        })
        && both(&accepted.count, &now.count, |seen, now| now <= seen)
        && both(&accepted.size_mm, &now.size_mm, outline)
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

    fn zones(size: [f64; 3], names: &[&str]) -> CheckResult {
        CheckResult {
            size_mm: Some(size.to_vec()),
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
        // Faces no feature named cannot be told from others.
        assert!(!covers(&seen, &overhang(60.0, &[])));
        assert!(!covers(&overhang(60.0, &[]), &seen));
        assert!(covers(&overhang(60.0, &[]), &overhang(60.0, &[])));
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
    fn a_zone_of_the_plate_goes_by_the_outline() {
        let seen = zones([250.0, 250.0, 6.0], &["filament cutter"]);
        // Taller is no nearer to the zone.
        assert!(covers(
            &seen,
            &zones([250.0, 250.0, 60.0], &["filament cutter"])
        ));
        assert!(!covers(
            &seen,
            &zones([252.0, 250.0, 6.0], &["filament cutter"])
        ));
        assert!(!covers(
            &seen,
            &zones([250.0, 250.0, 6.0], &["filament cutter", "wiper"])
        ));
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
