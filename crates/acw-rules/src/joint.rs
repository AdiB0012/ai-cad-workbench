//! Pins, alignment pins and dovetails (F-503): from a fit class and the
//! call's own layout to the numbers a joint is built with.
//!
//! A joint has two ends, one on each part, and each end is a feature of
//! its own: a pin and the hole it goes into, or a dovetail's tail and the
//! slot it slides into. The call gives the layout, such as a pin's
//! diameter and length, and the fit class. The male end is built to that
//! layout. The female end grows by the fit table's clearance for the class
//! (AD-04), as the coupon measures it: between a printed peg of nominal
//! size and a printed hole (F-501). So both ends take the same layout and
//! the same fit class, and the female end needs the part's fit table.
//!
//! | End | Numbers |
//! | --- | --- |
//! | pin | the diameter and length the call gives; an alignment pin is chamfered at its tip |
//! | pin's hole | diameter + 2 x fit, length + fit; an alignment pin's hole is chamfered at its mouth |
//! | tail | the width at the face, widening along 60 degree flanks over its depth |
//! | slot | the tail grown by the fit on its flanks and floor, and by the fit past each end |
//!
//! Every value of a fit table is in mm per side. These are agent choices
//! from published practice, made before the first prints (ACW-56,
//! Appendix A, open point 2); the owner can change them.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{FitClass, FitTable};
use crate::hole::FitValue;
use crate::slope::Sloped;

/// What a pin is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinKind {
    /// A pin joint: a printed pin in a printed hole, held, turning or
    /// loose by its fit class, as a hinge's pin is.
    Joint,
    /// An alignment pin: it lines two parts up as they are put together.
    /// It is sized like a dowel pin and chamfered at its tip and its
    /// hole's mouth, so it finds its way in.
    Alignment,
}

/// Which end of a pin joint a feature builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PinEnd {
    /// The pin, standing out of the face.
    Pin,
    /// The hole the pin goes into.
    Hole,
}

/// Which end of a dovetail a feature builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DovetailEnd {
    /// The tail, a rail standing on the face, widest at its top.
    Tail,
    /// The slot the tail slides into, cut into the face.
    Slot,
}

/// The numbers of one end of a pin joint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinSize {
    pub kind: PinKind,
    pub end: PinEnd,
    pub fit: FitClass,
    /// The pin's diameter, or its hole's.
    pub diameter_mm: f64,
    /// How far the pin stands out of its face, or how deep its hole goes.
    pub length_mm: f64,
    /// An alignment pin's chamfer, at 45 degrees, at the pin's tip or the
    /// hole's mouth.
    pub chamfer_mm: Option<f64>,
    /// The values of the fit table the numbers use: none for a pin.
    pub uses: Vec<FitValue>,
}

/// The numbers of one end of a dovetail. Its cross-section is a
/// trapezoid, narrow at the face and wide at the far side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DovetailSize {
    pub end: DovetailEnd,
    pub fit: FitClass,
    /// The width where the tail stands on its face, or where the slot
    /// meets its face.
    pub neck_mm: f64,
    /// The width at the tail's top, or at the slot's floor.
    pub wide_mm: f64,
    /// The tail's height, or the slot's depth.
    pub depth_mm: f64,
    /// How far the slot runs past each end of the tail; 0 for a tail.
    pub extend_mm: f64,
    /// The values of the fit table the numbers use: none for a tail.
    pub uses: Vec<FitValue>,
}

impl DovetailSize {
    /// How an end of the run slopes where the feature asks for it, so that a
    /// slot that stops inside its piece, and its tail, print whichever way
    /// up they lie.
    pub fn sloped(&self) -> Sloped {
        Sloped::dovetail(self.extend_mm)
    }
}

/// The angle between a dovetail's flank and its face, in degrees. The cut
/// tools of PrusaSlicer and Bambu Studio start a dovetail with flaps at 60
/// degrees (`m_groove.flaps_angle = PI / 3`). A tail standing on the
/// face then overhangs 30 degrees from the vertical, which prints without
/// support (printability rules, 45 degrees):
///
/// - PrusaSlicer 2.9.8, `src/slic3r/GUI/Gizmos/GLGizmoCut.cpp`
///   (<https://github.com/prusa3d/PrusaSlicer/blob/9d6d12461f0ac466fa3f923a266a6ba818ef464a/src/slic3r/GUI/Gizmos/GLGizmoCut.cpp>,
///   read 2026-12-22);
/// - Bambu Studio, `src/slic3r/GUI/Gizmos/GLGizmoAdvancedCut.cpp`
///   (<https://github.com/bambulab/BambuStudio/blob/9d78c04efd9d0bb9354c1b7ee547a291c5d9f50e/src/slic3r/GUI/Gizmos/GLGizmoAdvancedCut.cpp>,
///   read 2026-12-22).
pub const DOVETAIL_FLANK_DEG: f64 = 60.0;

/// A dovetail's width at the face, as a multiple of its depth, when the
/// call gives none: the same cut tools start the groove 4 times as wide as
/// it is deep (`m_groove.width = 4.0f * m_groove.depth`).
pub const DOVETAIL_WIDTH_PER_DEPTH: f64 = 4.0;

/// The dowel pin sizes an alignment pin takes, with the chamfer each has
/// at its end, in mm: ISO 8734, parallel pins of hardened steel (Engineers
/// Edge, "ISO Metric Dowel Pins ISO 8734",
/// <https://engineersedge.com/hardware/iso_metric_dowel_pins_13805.htm>,
/// read 2026-12-22). The standard's 1 and 1.5 mm sizes are left out: a
/// printed pin that thin is about two lines of a 0.4 mm nozzle across.
pub const ALIGNMENT_PINS: [(f64, f64); 11] = [
    (2.0, 0.35),
    (2.5, 0.4),
    (3.0, 0.5),
    (4.0, 0.63),
    (5.0, 0.8),
    (6.0, 1.2),
    (8.0, 1.6),
    (10.0, 2.0),
    (12.0, 2.5),
    (16.0, 3.0),
    (20.0, 3.5),
];

impl From<FitClass> for FitValue {
    fn from(class: FitClass) -> Self {
        match class {
            FitClass::Press => Self::Press,
            FitClass::Sliding => Self::Sliding,
            FitClass::Loose => Self::Loose,
        }
    }
}

/// One end of a pin joint of `kind`, `diameter_mm` wide and standing
/// `length_mm` out of its face, with the fit `fit`. A pin is built as the
/// call gives it. Its hole is wider by twice the fit's clearance and deeper
/// by the clearance, so the pin never bottoms out: the cut tools of
/// PrusaSlicer and Bambu Studio make a connector's hole deeper by a depth
/// tolerance the same way. A hole needs `table`; a pin does not.
///
/// An alignment pin takes one of the [`ALIGNMENT_PINS`] diameters, never
/// the nearest one, and the chamfer of that size; it must be longer than
/// its chamfer.
pub fn pin(
    kind: PinKind,
    end: PinEnd,
    diameter_mm: f64,
    length_mm: f64,
    fit: FitClass,
    table: Option<&FitTable>,
) -> Result<PinSize, Error> {
    let chamfer_mm = match kind {
        PinKind::Joint => None,
        PinKind::Alignment => Some(alignment_chamfer(diameter_mm)?),
    };
    if let Some(chamfer) = chamfer_mm
        && length_mm <= chamfer
    {
        return Err(Error::Joint {
            message: format!(
                "an alignment pin {} mm wide is chamfered {chamfer} mm at its tip, so it must be \
                 longer than that, not {} mm",
                step(diameter_mm),
                step(length_mm)
            ),
        });
    }
    Ok(match end {
        PinEnd::Pin => PinSize {
            kind,
            end,
            fit,
            diameter_mm: step(diameter_mm),
            length_mm: step(length_mm),
            chamfer_mm,
            uses: Vec::new(),
        },
        PinEnd::Hole => {
            let clearance = needs(table, "a pin's hole")?.clearance_mm(fit);
            PinSize {
                kind,
                end,
                fit,
                diameter_mm: step(diameter_mm + 2.0 * clearance),
                length_mm: step(length_mm + clearance),
                chamfer_mm,
                uses: vec![fit.into()],
            }
        }
    })
}

/// One end of a dovetail `depth_mm` deep, `width_mm` wide at the face
/// ([`DOVETAIL_WIDTH_PER_DEPTH`] times the depth without one), with the
/// fit `fit`. A tail is built as the call gives it, its flanks at
/// [`DOVETAIL_FLANK_DEG`] to the face. Its slot keeps the fit's clearance
/// from the tail on both flanks and on the floor, and runs the clearance
/// past each end of the tail. A slot needs `table`; a tail does not.
pub fn dovetail(
    end: DovetailEnd,
    depth_mm: f64,
    width_mm: Option<f64>,
    fit: FitClass,
    table: Option<&FitTable>,
) -> Result<DovetailSize, Error> {
    let width = width_mm.unwrap_or(DOVETAIL_WIDTH_PER_DEPTH * depth_mm);
    let flank = DOVETAIL_FLANK_DEG.to_radians();
    // How far a flank leans out over a height `h`.
    let lean = |h: f64| h / flank.tan();
    Ok(match end {
        DovetailEnd::Tail => DovetailSize {
            end,
            fit,
            neck_mm: step(width),
            wide_mm: step(width + 2.0 * lean(depth_mm)),
            depth_mm: step(depth_mm),
            extend_mm: 0.0,
            uses: Vec::new(),
        },
        DovetailEnd::Slot => {
            let c = needs(table, "a dovetail's slot")?.clearance_mm(fit);
            // Each flank moves out by c, square to itself, so it meets the
            // face c / sin(flank) further out.
            let neck = width + 2.0 * c / flank.sin();
            DovetailSize {
                end,
                fit,
                neck_mm: step(neck),
                wide_mm: step(neck + 2.0 * lean(depth_mm + c)),
                depth_mm: step(depth_mm + c),
                extend_mm: step(c),
                uses: vec![fit.into()],
            }
        }
    })
}

/// The chamfer of an alignment pin `d_mm` wide.
fn alignment_chamfer(d_mm: f64) -> Result<f64, Error> {
    ALIGNMENT_PINS
        .iter()
        .find(|(d, _)| (d - d_mm).abs() < 1e-9)
        .map(|&(_, c)| c)
        .ok_or_else(|| Error::UnknownSize {
            kind: "alignment pin".into(),
            size: format!("{} mm", step(d_mm)),
            known: ALIGNMENT_PINS
                .iter()
                .map(|(d, _)| format!("{d} mm"))
                .collect::<Vec<_>>()
                .join(", "),
        })
}

/// The table a female end needs.
fn needs<'a>(table: Option<&'a FitTable>, what: &str) -> Result<&'a FitTable, Error> {
    table.ok_or_else(|| Error::NoFitTable {
        what: what.to_string(),
    })
}

/// `mm` kept to the micrometre, as hole sizes are.
fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

#[cfg(test)]
mod tests;
