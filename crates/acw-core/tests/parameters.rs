//! ACW-25 (F-102): the motor-mount change from the UI mockup, end to end.
//!
//! "Make the base 3 mm thicker": Base thickness goes from 4.00 to 7.00 mm. The
//! motor axis is defined from it, so it moves 3.00 mm up, and exactly the
//! features that use either value are marked for rebuild.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helper below, which is not itself a #[test].
#![allow(clippy::unwrap_used)]

use acw_core::{Dimension, Error, FeatureUses, ParameterSet};

fn motor_mount() -> (ParameterSet, FeatureUses) {
    let mut params = ParameterSet::new();
    params.set("base_t", "4 mm").unwrap();
    params.set("plate_h", "50 mm").unwrap();
    params.set("bolt_spacing", "25 mm").unwrap();
    params.set("slot_travel", "6 mm").unwrap();
    params.set("axis_h", "base_t + plate_h / 2").unwrap();

    let mut uses = FeatureUses::new();
    uses.record("base", ["base_t"]).unwrap();
    uses.record("motor_plate", ["plate_h", "4 mm"]).unwrap();
    uses.record("motor_bore", ["axis_h", "13 mm"]).unwrap();
    uses.record("motor_holes", ["bolt_spacing", "axis_h"])
        .unwrap();
    uses.record("mesh_slots", ["slot_travel"]).unwrap();
    uses.record("gussets", ["2 mm"]).unwrap();
    (params, uses)
}

#[test]
fn a_thicker_base_moves_the_motor_axis_and_rebuilds_only_what_uses_it() {
    let (mut params, uses) = motor_mount();
    let before = params.evaluate();
    assert_eq!(before.value("base_t").unwrap().display(), "4.00 mm");
    assert_eq!(before.value("axis_h").unwrap().display(), "29.00 mm");

    let rebuild: Vec<String> = uses.affected(&params, "base_t").into_iter().collect();
    assert_eq!(rebuild, ["base", "motor_bore", "motor_holes"]);

    params.set("base_t", "7 mm").unwrap();
    let after = params.evaluate();
    assert!(after.is_ok());
    assert_eq!(after.value("base_t").unwrap().display(), "7.00 mm");
    let moved = after.value("axis_h").unwrap().value - before.value("axis_h").unwrap().value;
    assert_eq!(format!("{moved:.2}"), "3.00");
}

#[test]
fn a_change_with_the_wrong_unit_is_refused_before_anything_rebuilds() {
    let (mut params, _) = motor_mount();
    params.set("base_t", "7 deg").unwrap();
    let evaluation = params.evaluate();
    assert!(matches!(
        evaluation.errors.get("axis_h"),
        Some(Error::UnitMismatch { op: "+", .. })
    ));
    // A feature input that needs a length reports the problem at the base.
    assert_eq!(
        evaluation.resolve("base_t", Dimension::LENGTH),
        Err(Error::WrongDimension {
            expected: Dimension::LENGTH,
            found: Dimension::ANGLE
        })
    );
}

#[test]
fn errors_read_as_plain_sentences() {
    let mut params = ParameterSet::new();
    params.set("a", "b").unwrap();
    params.set("b", "a").unwrap();
    let evaluation = params.evaluate();
    let message = evaluation.errors.get("a").unwrap().to_string();
    assert_eq!(message, "parameters depend on each other: a → b → a");
    let message = Error::UnitMismatch {
        op: "+",
        left: Dimension::LENGTH,
        right: Dimension::ANGLE,
    }
    .to_string();
    assert_eq!(
        message,
        "+ needs the same units on both sides, not a length and an angle"
    );
}
