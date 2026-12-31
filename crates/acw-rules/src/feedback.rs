//! Fit corrections from a print (F-904): the user says how a hole, a seat
//! or a joint of a printed part fits, and this module says how much its
//! fit value must change, and what the fit table would hold then.
//!
//! What decides a fit is one value of the fit table, in mm per side: a
//! clearance between two printed parts, or the hole shrink for a hole that
//! holds a metal part ([`FitBasis`]). A report moves that value:
//!
//! - too tight makes it larger, too loose smaller;
//! - without a measured size by one step of the fit-test coupon, 0.05 mm
//!   per side ([`FIT_STEP_MM`]), the smallest change the coupon tells
//!   apart;
//! - with a measured size by what the print lost beyond what the value
//!   assumes, when that goes the way the report says and is more than one
//!   step. Otherwise the report decides, by one step: how the parts fit
//!   counts for more than what a caliper reads in a small hole.
//!
//! What a hole lost is half the difference between the size drawn and the
//! size measured. A hole for a metal part must print at that part's size,
//! so its hole shrink becomes what the hole lost. A clearance was found on
//! the coupon, whose holes lost the table's hole shrink; a hole that lost
//! more needs that much more clearance.
//!
//! The same value can go into one feature ([`FitTable::with_value`], a
//! correction of its part alone) or into the table for every part
//! ([`correct_table`]). The rules engine works both out; no number comes
//! from a language model (AD-04).

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{
    COUPON, Calibration, FitTable, MAX_CLEARANCE_MM, MAX_HOLE_SHRINK_MM, hole_compensation_mm,
};
use crate::gear::BoreSize;
use crate::hole::{FitValue, HoleKind, HoleSize};
use crate::joint::{DovetailSize, PinSize};
use crate::snap::CatchSize;
use crate::split::{Shape, SplitSize};

/// The change of a fit value a report makes without a measured size, in mm
/// per side: one step of the fit-test coupon ([`COUPON`]).
pub const FIT_STEP_MM: f64 = 0.05;

/// Values are kept to the micrometre, as every size is.
const STEPS_PER_MM: f64 = 1e3;

fn step(mm: f64) -> f64 {
    (mm * STEPS_PER_MM).round() / STEPS_PER_MM
}

/// How a hole, a seat or a joint fits, in the user's words (F-904).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Fits,
    TooTight,
    TooLoose,
}

impl Verdict {
    /// Which way the fit value has to go, or None when it fits: more room
    /// for a tight fit, less for a loose one.
    fn way(self) -> Option<f64> {
        match self {
            Self::Fits => None,
            Self::TooTight => Some(1.0),
            Self::TooLoose => Some(-1.0),
        }
    }
}

/// What the fit of one feature rests on, as it was drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitBasis {
    /// The value of the fit table that decides the fit. For a plain hole
    /// it is the hole shrink its own correction makes up for.
    pub value: FitValue,
    /// Whether the feature takes `value` from the fit table. A plain hole
    /// does not: the design gives its diameter.
    pub from_table: bool,
    /// The size the hole shrink is taken at: the metal part's own size, or
    /// a plain hole's diameter. A clearance is the same at every size.
    pub at_mm: f64,
    /// How much of `value` the feature has, in mm per side at its size.
    pub per_side_mm: f64,
    /// How much a hole loses per side when it prints as `per_side_mm`
    /// assumes.
    pub loss_mm: f64,
    /// The size the user can measure, as drawn: a hole's or a seat's
    /// diameter, a nut pocket's width across flats, a slot's width at its
    /// face, or the width of a snap fit's catch.
    pub drawn_mm: f64,
    /// `drawn_mm` runs from wall to wall of a space. A step has one wall
    /// only, so its measured size does not say what the space lost.
    pub two_walls: bool,
}

impl FitBasis {
    /// What a hole by kind rests on, sized from `table`. A captive nut
    /// rests on its pocket, which holds the nut; the screw's hole has
    /// room.
    pub fn hole(size: &HoleSize, table: &FitTable) -> Self {
        let drawn_mm = size.nut.map_or(size.diameter_mm, |nut| nut.flats_mm);
        match size.kind {
            HoleKind::Clearance => Self::clearance(FitValue::Loose, drawn_mm, table),
            HoleKind::HeatInsert
            | HoleKind::Tapped
            | HoleKind::CaptiveNut
            | HoleKind::BearingSeat => {
                let shrink = step(table.hole_shrink_at_mm(size.held_mm));
                Self {
                    value: FitValue::HoleShrink,
                    from_table: true,
                    at_mm: size.held_mm,
                    per_side_mm: shrink,
                    loss_mm: shrink,
                    drawn_mm,
                    two_walls: true,
                }
            }
        }
    }

    /// What the bore of a gear for a metal shaft rests on (F-410).
    pub fn bore(size: &BoreSize, table: &FitTable) -> Self {
        let shrink = step(table.hole_shrink_at_mm(size.shaft_mm));
        Self {
            value: FitValue::HoleShrink,
            from_table: true,
            at_mm: size.shaft_mm,
            per_side_mm: shrink,
            loss_mm: shrink,
            drawn_mm: size.diameter_mm,
            two_walls: true,
        }
    }

    /// What a pin's hole rests on.
    pub fn pin(size: &PinSize, table: &FitTable) -> Self {
        Self::clearance(size.fit.into(), size.diameter_mm, table)
    }

    /// What a dovetail's slot rests on.
    pub fn dovetail(size: &DovetailSize, table: &FitTable) -> Self {
        Self::clearance(size.fit.into(), size.neck_mm, table)
    }

    /// What a snap fit's catch rests on, measured across its arm.
    pub fn catch(size: &CatchSize, table: &FitTable) -> Self {
        Self::clearance(size.fit.into(), size.width_mm, table)
    }

    /// What the socket of a split part's joint rests on, measured across
    /// its mouth. A lap's and a scarf's are open to one side.
    pub fn split(size: &SplitSize, table: &FitTable) -> Self {
        Self {
            two_walls: !matches!(size.shape, Shape::Lap | Shape::Scarf),
            ..Self::clearance(size.fit.into(), size.width_mm, table)
        }
    }

    /// What a plain hole designed `diameter_mm` wide rests on, with
    /// `per_side_mm` of its own correction: it should print at the
    /// diameter the design gives.
    pub fn plain(diameter_mm: f64, per_side_mm: f64) -> Self {
        Self {
            value: FitValue::HoleShrink,
            from_table: false,
            at_mm: diameter_mm,
            per_side_mm,
            loss_mm: per_side_mm,
            drawn_mm: step(diameter_mm + 2.0 * per_side_mm),
            two_walls: true,
        }
    }

    /// A fit between two printed parts, by `value` of `table`.
    pub fn clearance(value: FitValue, drawn_mm: f64, table: &FitTable) -> Self {
        Self {
            value,
            from_table: true,
            at_mm: COUPON.peg_mm,
            per_side_mm: value.mm(table),
            loss_mm: table.hole_shrink_mm,
            drawn_mm,
            two_walls: true,
        }
    }

    /// The value of `value` that makes the feature fit, in mm per side at
    /// its size, or None when it fits as it is.
    ///
    /// A measured size more than [`MAX_HOLE_SHRINK_MM`] per side off the
    /// drawn one is a slip of the caliper or of the unit, and is refused.
    /// So is a report the value cannot follow, since it is at its limit.
    pub fn corrected(
        &self,
        verdict: Verdict,
        measured_mm: Option<f64>,
    ) -> Result<Option<f64>, Error> {
        let refuse = |message: String| Err(Error::Feedback { message });
        let measured = self.measured_change(verdict, measured_mm)?;
        let Some(way) = verdict.way() else {
            return Ok(None);
        };
        let by = measured.unwrap_or(0.0).max(FIT_STEP_MM);
        let (least, most) = self.limits();
        let now = self.per_side_mm;
        let next = step((now + way * by).clamp(least, most));
        if (next - now).abs() < 1.0 / STEPS_PER_MM {
            return refuse(if way > 0.0 {
                format!("it already has {now} mm per side, the most a fit may have")
            } else {
                format!("it already has {now} mm per side, the least a fit may have")
            });
        }
        Ok(Some(next))
    }

    /// How much more, or less for a loose fit, the hole lost per side than
    /// the value assumes, by the size the user measured. None without a
    /// measured size, and when the size speaks against the report.
    fn measured_change(
        &self,
        verdict: Verdict,
        measured_mm: Option<f64>,
    ) -> Result<Option<f64>, Error> {
        let Some(mm) = measured_mm else {
            return Ok(None);
        };
        let lost = self.lost_mm(mm)?;
        let by = verdict.way().map(|way| way * (lost - self.loss_mm));
        Ok(by.filter(|by| *by > 0.0))
    }

    /// How much the hole lost per side, from the size the user measured.
    pub fn lost_mm(&self, measured_mm: f64) -> Result<f64, Error> {
        if !self.two_walls {
            return Err(Error::Feedback {
                message: "a lap's or a scarf's socket has one wall only, so its size does not \
                          say how it fits; report it without a measured size"
                    .into(),
            });
        }
        let lost = (self.drawn_mm - measured_mm) / 2.0;
        if !measured_mm.is_finite() || lost.abs() > MAX_HOLE_SHRINK_MM + 1e-9 {
            return Err(Error::Feedback {
                message: format!(
                    "a measured size of {measured_mm} mm is more than {} mm off the {} mm it was \
                     drawn with; measure again, in mm",
                    2.0 * MAX_HOLE_SHRINK_MM,
                    self.drawn_mm
                ),
            });
        }
        Ok(lost)
    }

    /// The least and the most the value may be: the fit table's limits,
    /// and for a plain hole, whose correction may also be below zero, the
    /// hole shrink's both ways.
    pub fn limits(&self) -> (f64, f64) {
        match self.value {
            FitValue::HoleShrink if !self.from_table => (-MAX_HOLE_SHRINK_MM, MAX_HOLE_SHRINK_MM),
            FitValue::HoleShrink => (0.0, MAX_HOLE_SHRINK_MM),
            FitValue::Press | FitValue::Sliding | FitValue::Loose => (0.0, MAX_CLEARANCE_MM),
        }
    }
}

/// A report on one feature, with what its fit rests on.
#[derive(Debug, Clone, PartialEq)]
pub struct Reported {
    /// The feature's id.
    pub feature: String,
    pub basis: FitBasis,
    pub verdict: Verdict,
    /// The size the user measured on the print, in mm.
    pub measured_mm: Option<f64>,
    /// The feature has a correction of its own, so the table does not
    /// decide its fit any more.
    pub own: bool,
}

/// A fit table corrected from a print, for every part that uses it.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCorrection {
    pub table: FitTable,
    /// The values that changed, in the table's order.
    pub values: Vec<FitValue>,
    /// The reported features the table corrects, in the report's order.
    pub corrects: Vec<String>,
    /// The features that do not fit and the table does not correct, each
    /// with why.
    pub leaves: Vec<(String, String)>,
}

impl TableCorrection {
    /// Whether the table is the better place for the correction: two or
    /// more features show the same, and none is left out. One feature
    /// alone may be off for a reason of its own, such as a seam.
    pub fn is_recommended(&self) -> bool {
        self.corrects.len() > 1 && self.leaves.is_empty()
    }

    /// Until the steel pin is tried, the hole shrink rests on the room the
    /// printed peg moves in ([`crate::fit::StandIn::PegRoom`]), so it
    /// follows a sliding clearance the print corrected. `default` is the
    /// default table of the printer and material.
    pub fn estimate_hole_shrink(&mut self, default: &FitTable) {
        let was = self.table.hole_shrink_mm;
        self.table.estimate_hole_shrink(default);
        // The last in the table's order.
        if self.table.hole_shrink_mm != was {
            self.values.push(FitValue::HoleShrink);
        }
    }

    fn leave(&mut self, wrong: &[&Reported], why: String) {
        let left = wrong.iter().map(|r| (r.feature.clone(), why.clone()));
        self.leaves.extend(left);
    }
}

/// A value of the table the reports move, and the features it is moved for.
struct Move<'a> {
    value: FitValue,
    next: f64,
    wrong: Vec<&'a Reported>,
}

impl Move<'_> {
    fn applied(&self, table: &FitTable) -> FitTable {
        let mut moved = table.clone();
        if self.value == FitValue::HoleShrink {
            moved.hole_shrink_even_mm =
                step(table.hole_shrink_even_mm + self.next - table.hole_shrink_mm);
        }
        *self.value.slot(&mut moved) = self.next;
        // The user's own print shows the value now (F-904).
        moved.not_measured.remove(&self.value);
        moved
    }
}

/// The table corrected from what `reports` say of one print, or why it
/// cannot be.
///
/// A value of the table is in many features, so it moves only when the
/// features reported on it agree: one that fits, or that is off the other
/// way, keeps it where it is. It moves by one step of the coupon, or by
/// what the measured features lost beyond what the table assumes, their
/// mean, when that is more. The hole shrink moves as much at every size
/// ([`FitTable::hole_shrink_even_mm`]), so the features reported on get what
/// a correction of their part would give them, and the other holes no more
/// than that. That is how a slicer corrects holes from a tolerance test: "holes
/// in objects will expand or contract in the XY plane by the configured
/// value" (OrcaSlicer, "X-Y hole compensation",
/// <https://www.orcaslicer.com/wiki/print_settings/quality/quality_settings_precision>,
/// read 2026-12-31). A print of one hole says nothing about the curve. A corrected default table is
/// [`Calibration::Corrected`]: one print measures one of its values, not
/// the whole table. A corrected calibration stays calibrated.
pub fn correct_table(table: &FitTable, reports: &[Reported]) -> Result<TableCorrection, Error> {
    let mut out = TableCorrection {
        table: table.clone(),
        values: Vec::new(),
        corrects: Vec::new(),
        leaves: Vec::new(),
    };
    let off = |r: &&Reported| r.verdict != Verdict::Fits;
    for report in reports.iter().filter(off) {
        if !report.basis.from_table {
            out.leaves.push((
                report.feature.clone(),
                "it is a plain hole, whose diameter comes from the design".into(),
            ));
        } else if report.own {
            out.leaves.push((
                report.feature.clone(),
                "it has a correction of its own from an earlier print".into(),
            ));
        }
    }
    let mut moves: Vec<Move<'_>> = Vec::new();
    for value in FitValue::ALL {
        let on: Vec<&Reported> = reports
            .iter()
            .filter(|r| r.basis.value == value && r.basis.from_table && !r.own)
            .collect();
        let wrong: Vec<&Reported> = on.iter().copied().filter(|r| off(r)).collect();
        let Some(first) = wrong.first() else {
            continue;
        };
        if let Some(other) = on.iter().find(|r| r.verdict != first.verdict) {
            let how = match other.verdict {
                Verdict::Fits => "fits",
                Verdict::TooTight => "is too tight",
                Verdict::TooLoose => "is too loose",
            };
            out.leave(
                &wrong,
                format!(
                    "{} takes the same value from the table and {how}",
                    other.feature
                ),
            );
            continue;
        }
        let Some(way) = first.verdict.way() else {
            continue;
        };
        let mut measured = Vec::new();
        for report in &wrong {
            let by = report
                .basis
                .measured_change(report.verdict, report.measured_mm)
                .map_err(|e| at(&report.feature, e))?;
            measured.extend(by);
        }
        let mean = measured.iter().sum::<f64>() / measured.len().max(1) as f64;
        let (least, most) = first.basis.limits();
        let now = value.mm(table);
        let next = step((now + way * mean.max(FIT_STEP_MM)).clamp(least, most));
        if (next - now).abs() < 1.0 / STEPS_PER_MM {
            let end = if way > 0.0 { "most" } else { "least" };
            out.leave(
                &wrong,
                format!("the table has {now} mm per side already, the {end} a fit may have"),
            );
            continue;
        }
        moves.push(Move { value, next, wrong });
    }
    // The clearances keep their order, so one may have to wait until its
    // neighbour has moved out of its way: press can follow only once
    // sliding has.
    while !moves.is_empty() {
        let fits = |m: &Move<'_>| m.applied(&out.table).validate().is_ok();
        let Some(ready) = moves.iter().position(fits) else {
            break;
        };
        let made = moves.remove(ready);
        out.table = made.applied(&out.table);
        out.values.push(made.value);
        let corrected = made.wrong.iter().map(|r| r.feature.clone());
        out.corrects.extend(corrected);
    }
    for stuck in moves {
        let why = match stuck.applied(&out.table).validate() {
            Err(Error::FitTable { message, .. }) => message,
            Err(other) => other.to_string(),
            Ok(()) => continue,
        };
        out.leave(
            &stuck.wrong,
            format!("the table cannot follow: {why}; print the fit-test coupon instead"),
        );
    }
    out.values
        .sort_by_key(|value| FitValue::ALL.iter().position(|v| v == value));
    if out.values.is_empty() {
        let why: Vec<String> = out
            .leaves
            .iter()
            .map(|(feature, why)| format!("{feature}: {why}"))
            .collect();
        return Err(Error::Feedback {
            message: format!("the fit table stays as it is. {}", why.join("; ")),
        });
    }
    if out.table.calibration == Calibration::Uncalibrated {
        out.table.calibration = Calibration::Corrected;
    }
    // The report's order, whichever value corrected each.
    let place = |feature: &String| reports.iter().position(|r| r.feature == *feature);
    out.corrects.sort_by_key(place);
    out.leaves.sort_by_key(|(feature, _)| place(feature));
    Ok(out)
}

/// `err` with the feature it is about.
fn at(feature: &str, err: Error) -> Error {
    match err {
        Error::Feedback { message } => Error::Feedback {
            message: format!("{feature}: {message}"),
        },
        other => other,
    }
}

impl FitTable {
    /// The table as one corrected feature reads it: `value` gives a
    /// feature of size `at_mm` exactly `per_side_mm`. Only that feature is
    /// sized from it, so the order of the clearances does not matter, and
    /// it is never kept.
    pub fn with_value(&self, value: FitValue, at_mm: f64, per_side_mm: f64) -> Self {
        let mut table = self.clone();
        *value.slot(&mut table) = match value {
            // The table keeps the shrink of the coupon's 6 mm hole, and
            // other sizes follow [`FitTable::hole_shrink_at_mm`].
            FitValue::HoleShrink => {
                table.hole_shrink_even_mm = 0.0;
                per_side_mm * hole_compensation_mm(COUPON.peg_mm) / hole_compensation_mm(at_mm)
            }
            FitValue::Press | FitValue::Sliding | FitValue::Loose => per_side_mm,
        };
        table.not_measured.remove(&value);
        table
    }
}

#[cfg(test)]
mod tests;
