//! Calibration (F-501): the fit-test coupon and the table its report
//! gives.
//!
//! The coupon has a row of round holes, one per clearance step, and a
//! 6 mm peg printed with it. The user pushes the printed peg into every
//! hole, then a 6 mm steel pin, such as a drill shank or a dowel, and says
//! for each step whether it does not go in, presses in and holds, slides
//! with no play, or rattles. The steps are the test's design, not fit
//! data: they come from the R0 coupon (ACW-16, `spike/fit-coupon/`).
//!
//! The peg row gives press, sliding and loose: the smallest step where
//! the peg gives that fit. The steel row gives the hole shrink: the
//! smallest step where the steel pin slides with no play, which is how
//! much the hole's design must grow for a true 6 mm part to fit. Bambu
//! Lab calibrates its hole compensation the same way: print holes in
//! steps, find the one a metal screw fits snugly with no wobble, and take
//! its step (Bambu Lab Wiki, "XY Hole / Contour compensation",
//! <https://wiki.bambulab.com/en/software/bambu-studio/xy-hole-contour-compensation>).
//! Like every value here, it is read to the coupon's step: the true value
//! lies at most one step below.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{Calibration, FitTable};

/// The fit-test coupon's design.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coupon {
    /// The clearance of each hole, in mm per side, smallest first. A
    /// hole's diameter is the peg's plus twice its step.
    pub steps_mm: &'static [f64],
    /// The diameter of the printed peg and of the steel pin.
    pub peg_mm: f64,
}

/// The coupon the calibration wizard prints: steps of 0.05 mm per side up
/// to 0.3 mm, then 0.4 mm, around a 6 mm peg (ACW-16).
pub const COUPON: Coupon = Coupon {
    steps_mm: &[0.0, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.40],
    peg_mm: 6.0,
};

impl Coupon {
    /// The designed diameter of each hole, in mm, in step order.
    pub fn hole_diameters_mm(&self) -> Vec<f64> {
        self.steps_mm
            .iter()
            .map(|step| self.peg_mm + 2.0 * step)
            .collect()
    }
}

/// How a peg or pin fit one hole of the coupon, tightest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepFit {
    /// It does not go in.
    NoFit,
    /// It goes in with force and holds.
    Press,
    /// It moves by hand with no play.
    Sliding,
    /// It drops in and rattles.
    Loose,
}

/// What the user reports after testing the coupon: one fit per hole, in
/// step order, for each row.
///
/// The coupon's slots are not part of the report. A table holds one
/// clearance per fit, and the round holes give it, since pins, bearings
/// and inserts are round. The wizard may show the slots as a check on
/// straight walls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CouponReport {
    /// The printed peg in each hole.
    pub peg: Vec<StepFit>,
    /// The 6 mm steel pin in each hole.
    pub steel: Vec<StepFit>,
}

/// Turn a coupon report into a calibrated table for this printer and
/// material (F-501).
///
/// The report is refused if a row does not have one fit per step, if a
/// fit gets tighter from one step to a larger one, or if the peg row
/// leaves out press, sliding or loose, or the steel row leaves out
/// sliding. A missing fit means the right clearance lies outside the
/// coupon's steps, and the table would have to guess it.
pub fn calibrate(
    printer: &str,
    material: &str,
    coupon: &Coupon,
    report: &CouponReport,
) -> Result<FitTable, Error> {
    let refuse = |message: String| Error::Calibration {
        table: format!("{printer} {material}"),
        message,
    };
    let peg = Row::new("peg", "printed peg", coupon, &report.peg).map_err(refuse)?;
    let steel = Row::new("steel", "steel pin", coupon, &report.steel).map_err(refuse)?;
    let table = FitTable {
        printer: printer.to_string(),
        material: material.to_string(),
        calibration: Calibration::Calibrated,
        press_mm: peg.first(StepFit::Press).map_err(refuse)?,
        sliding_mm: peg.first(StepFit::Sliding).map_err(refuse)?,
        loose_mm: peg.first(StepFit::Loose).map_err(refuse)?,
        hole_shrink_mm: steel.first(StepFit::Sliding).map_err(refuse)?,
    };
    table.validate()?;
    Ok(table)
}

/// One row of the report, checked against the coupon.
struct Row<'a> {
    /// What the user pushed into the holes.
    thing: &'static str,
    steps_mm: &'a [f64],
    fits: &'a [StepFit],
}

impl<'a> Row<'a> {
    fn new(
        name: &'static str,
        thing: &'static str,
        coupon: &'a Coupon,
        fits: &'a [StepFit],
    ) -> Result<Self, String> {
        let steps_mm = coupon.steps_mm;
        if fits.len() != steps_mm.len() {
            return Err(format!(
                "the {name} row has {} fits, and the coupon has {} holes",
                fits.len(),
                steps_mm.len()
            ));
        }
        for (i, pair) in fits.windows(2).enumerate() {
            if pair[1] < pair[0] {
                return Err(format!(
                    "the {name} row is tighter at {} mm ({}) than at {} mm ({}): \
                     test those holes again",
                    steps_mm[i + 1],
                    describe(pair[1]),
                    steps_mm[i],
                    describe(pair[0]),
                ));
            }
        }
        Ok(Self {
            thing,
            steps_mm,
            fits,
        })
    }

    /// The smallest step where the row gives this fit.
    fn first(&self, fit: StepFit) -> Result<f64, String> {
        self.fits
            .iter()
            .position(|f| *f == fit)
            .map(|i| self.steps_mm[i])
            .ok_or_else(|| {
                format!(
                    "no hole gave the {} a {} fit, so that clearance lies outside \
                     the coupon's steps",
                    self.thing,
                    describe(fit)
                )
            })
    }
}

fn describe(fit: StepFit) -> &'static str {
    match fit {
        StepFit::NoFit => "no fit",
        StepFit::Press => "press",
        StepFit::Sliding => "sliding",
        StepFit::Loose => "loose",
    }
}
