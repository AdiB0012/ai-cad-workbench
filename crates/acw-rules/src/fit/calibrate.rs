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
//!
//! # What the coupon does not show (ACW-230)
//!
//! A precise printer goes from one fit to the next in less than a step, so
//! a fit may show in no hole: the peg does not enter hole 00 and slides in
//! hole 05. Its clearance then lies between the last hole that was tighter
//! and the first that was looser, and the table takes the middle, or even
//! shares for two such fits. That is less than a step off, as a value a hole
//! did show is. It is no rare case: on the FDM printers GrabCAD
//! measured, a pin of 10 to 20 mm went from interference to transition to
//! clearance with 0.10, 0.15 and 0.20 mm of difference in diameter, so
//! 0.025 mm per side from one fit to the next, half a step of this coupon
//! (GrabCAD, "Fits, offsets and 3D printing", 2015,
//! <https://blog.grabcad.com/blog/2015/11/21/fits-offsets-and-3d-printing/>).
//! A fit beyond the first or the last hole has no such limits, and the
//! report is refused.
//!
//! Each row counts by itself, so the steel pin can follow later. What a row
//! would have given stays as it was, or is the default's. One default would
//! contradict the peg: a printed peg comes out at its size or a little
//! thicker, so the room it moves in is more than the hole has shrunk. The
//! hole shrink is therefore no larger than the peg's sliding clearance until
//! the steel pin measures it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{Calibration, FitTable, StandIn};
use crate::hole::FitValue;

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
/// step order, for each row that was tested. At least one row is.
///
/// The coupon's slots are not part of the report. A table holds one
/// clearance per fit, and the round holes give it, since pins, bearings
/// and inserts are round. The wizard may show the slots as a check on
/// straight walls.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CouponReport {
    /// The printed peg in each hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peg: Option<Vec<StepFit>>,
    /// The 6 mm steel pin in each hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel: Option<Vec<StepFit>>,
}

/// Why a coupon report gives no table. The window says each in the user's
/// language, with what to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It has no row, or a row without one fit per hole.
    Incomplete,
    /// A wider hole was reported tighter than the one before it.
    Order,
    /// The printed peg moves in the first hole already.
    PegTooLoose,
    /// The printed peg does not wobble in the last hole.
    PegTooTight,
    /// The steel pin rattles in the first hole already.
    PinTooLoose,
    /// The steel pin slides in no hole up to the last.
    PinTooTight,
}

/// Turn a coupon report into a calibrated table for this printer and
/// material (F-501).
///
/// `default` is the pair's default table, and `kept` the one the user's
/// earlier results gave, if any: a row that is not in the report keeps what
/// they say. A fit no hole showed is taken between its two neighbours, and
/// the table notes every value that was not measured (the module says how).
///
/// The report is refused if a row does not have one fit per step, if a fit
/// gets tighter from one step to a larger one, or if a fit lies beyond the
/// first or the last hole, where the table would have to guess it.
pub fn calibrate(
    printer: &str,
    material: &str,
    coupon: &Coupon,
    report: &CouponReport,
    default: &FitTable,
    kept: Option<&FitTable>,
) -> Result<FitTable, Error> {
    let refuse = |(refusal, message): Refused| Error::Calibration {
        table: format!("{printer} {material}"),
        refusal,
        message,
    };
    if report.peg.is_none() && report.steel.is_none() {
        return Err(refuse((
            Refusal::Incomplete,
            "the report has neither the printed peg's row nor the steel pin's".into(),
        )));
    }
    let base = kept.unwrap_or(default);
    let mut table = FitTable {
        printer: printer.to_string(),
        material: material.to_string(),
        calibration: Calibration::Calibrated,
        not_measured: not_measured(base, default),
        ..base.clone()
    };
    if let Some(fits) = &report.peg {
        let row = Row::new(&PEG, coupon, fits).map_err(refuse)?;
        for (value, fit) in [
            (FitValue::Press, StepFit::Press),
            (FitValue::Sliding, StepFit::Sliding),
            (FitValue::Loose, StepFit::Loose),
        ] {
            table.take(value, row.step(fit).map_err(refuse)?);
        }
    }
    if let Some(fits) = &report.steel {
        let row = Row::new(&PIN, coupon, fits).map_err(refuse)?;
        table.take(
            FitValue::HoleShrink,
            row.step(StepFit::Sliding).map_err(refuse)?,
        );
    } else {
        table.estimate_hole_shrink(default);
    }
    table.validate()?;
    Ok(table)
}

/// The values of `base` the user's printer has not shown, and what stands
/// in for them. In a table corrected from prints, a value that is still the
/// default's was in no report (F-904).
fn not_measured(base: &FitTable, default: &FitTable) -> BTreeMap<FitValue, StandIn> {
    if base.is_calibrated() {
        return base.not_measured.clone();
    }
    FitValue::ALL
        .into_iter()
        .filter(|value| value.mm(base) == value.mm(default))
        .map(|value| (value, StandIn::Default))
        .collect()
}

impl FitTable {
    /// Set the hole shrink of a calibration without the steel pin's row: the
    /// `default` table's, or the room the printed peg moves in where that is
    /// less. A shrink the user's printer has shown stays, and so does the
    /// table while the peg has not been tried.
    pub(crate) fn estimate_hole_shrink(&mut self, default: &FitTable) {
        if self.knows(FitValue::HoleShrink) || !self.knows(FitValue::Sliding) {
            return;
        }
        let (shrink, room) = (default.hole_shrink_mm, self.sliding_mm);
        let estimate = if room < shrink {
            (room, StandIn::PegRoom)
        } else {
            (shrink, StandIn::Default)
        };
        self.take(FitValue::HoleShrink, (estimate.0, Some(estimate.1)));
    }

    /// Take `value` from a row: its size, and what stands in for it when no
    /// hole showed it.
    fn take(&mut self, value: FitValue, (mm, stand_in): (f64, Option<StandIn>)) {
        *value.slot(self) = mm;
        if value == FitValue::HoleShrink {
            // Measured anew, or not shown yet: no print has corrected it.
            self.hole_shrink_even_mm = 0.0;
        }
        match stand_in {
            Some(stand_in) => self.not_measured.insert(value, stand_in),
            None => self.not_measured.remove(&value),
        };
    }
}

/// Why a row is refused, for the window and in words.
type Refused = (Refusal, String);

/// What the user pushes into the holes.
struct Thing {
    /// Its row in the report.
    row: &'static str,
    name: &'static str,
    /// Why the report is refused when the fit asked for lies before the
    /// first hole, or after the last.
    too_loose: Refusal,
    too_tight: Refusal,
}

const PEG: Thing = Thing {
    row: "peg",
    name: "printed peg",
    too_loose: Refusal::PegTooLoose,
    too_tight: Refusal::PegTooTight,
};

const PIN: Thing = Thing {
    row: "steel",
    name: "steel pin",
    too_loose: Refusal::PinTooLoose,
    too_tight: Refusal::PinTooTight,
};

/// One row of the report, checked against the coupon.
struct Row<'a> {
    thing: &'static Thing,
    steps_mm: &'a [f64],
    fits: &'a [StepFit],
}

impl<'a> Row<'a> {
    fn new(
        thing: &'static Thing,
        coupon: &'a Coupon,
        fits: &'a [StepFit],
    ) -> Result<Self, Refused> {
        let steps_mm = coupon.steps_mm;
        if fits.len() != steps_mm.len() {
            return Err((
                Refusal::Incomplete,
                format!(
                    "the {} row has {} fits, and the coupon has {} holes",
                    thing.row,
                    fits.len(),
                    steps_mm.len()
                ),
            ));
        }
        for (i, pair) in fits.windows(2).enumerate() {
            if pair[1] < pair[0] {
                return Err((
                    Refusal::Order,
                    format!(
                        "the {} row is tighter at {} mm ({}) than at {} mm ({}): \
                         test those holes again",
                        thing.row,
                        steps_mm[i + 1],
                        describe(pair[1]),
                        steps_mm[i],
                        describe(pair[0]),
                    ),
                ));
            }
        }
        Ok(Self {
            thing,
            steps_mm,
            fits,
        })
    }

    /// The smallest step where the row gives this fit. When no hole does,
    /// the fit lies between the last tighter hole and the first looser one,
    /// at an even share of the way with the others that are missing there.
    fn step(&self, fit: StepFit) -> Result<(f64, Option<StandIn>), Refused> {
        if let Some(i) = self.fits.iter().position(|f| *f == fit) {
            return Ok((self.steps_mm[i], None));
        }
        let looser = self.fits.iter().position(|f| *f > fit);
        let tighter = looser.map_or(self.fits.len(), |i| i).checked_sub(1);
        let (Some(looser), Some(tighter)) = (looser, tighter) else {
            let (refusal, instead) = match looser {
                None => (self.thing.too_tight, "is still tighter in the last hole"),
                Some(_) => (self.thing.too_loose, "is looser in the first hole already"),
            };
            return Err((
                refusal,
                format!(
                    "no hole gave the {} a {} fit, and it {instead}, so that clearance lies \
                     outside the coupon's steps",
                    self.thing.name,
                    describe(fit)
                ),
            ));
        };
        let from = self.steps_mm[tighter];
        let whole = self.steps_mm[looser] - from;
        // The fits that show in neither hole share the way between them.
        let place = |f: StepFit| f64::from(f as u8) - f64::from(self.fits[tighter] as u8);
        let share = place(fit) / place(self.fits[looser]);
        let mm = ((from + whole * share) * 1000.0).round() / 1000.0;
        Ok((mm, Some(StandIn::BetweenHoles)))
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
