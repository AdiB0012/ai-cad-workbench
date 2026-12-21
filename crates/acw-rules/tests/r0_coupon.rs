//! The calibration reads reports from the R0 fit-test coupon (ACW-16,
//! `spike/fit-coupon/coupon.py`), which the owner prints until the
//! calibration wizard prints its own. If the two coupons ever differ in
//! their steps or their peg, every report would be read against the wrong
//! holes, so this test holds them together.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helper below, which is not itself a #[test] function.
#![allow(clippy::unwrap_used)]

use acw_rules::fit::COUPON;

const SPIKE: &str = include_str!("../../../spike/fit-coupon/coupon.py");

/// The right-hand side of the spike's `name = value` line, without its
/// comment.
fn assignment(name: &str) -> &'static str {
    let prefix = format!("{name} = ");
    let line = SPIKE
        .lines()
        .find(|l| l.starts_with(&prefix))
        .unwrap_or_else(|| panic!("coupon.py has no line starting {prefix:?}"));
    line[prefix.len()..].split('#').next().unwrap().trim()
}

#[test]
fn the_coupon_steps_are_the_r0_coupons() {
    let steps: Vec<f64> = assignment("STEPS_MM")
        .trim_start_matches('(')
        .trim_end_matches(')')
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    assert_eq!(steps, COUPON.steps_mm);
}

#[test]
fn the_coupon_peg_is_the_r0_coupons() {
    let peg: f64 = assignment("PEG_D_MM").parse().unwrap();
    assert_eq!(peg, COUPON.peg_mm);
}
