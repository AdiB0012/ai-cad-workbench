//! Holes by kind (F-503): from a kind and a size's name to the numbers a
//! hole is drilled with.
//!
//! The model names the kind and the size, such as a heat insert for `M3`.
//! This module turns them into diameters and depths from two sources, and
//! from nothing else (AD-04):
//!
//! - the nominal size of the standard part the hole takes
//!   ([`crate::standard`]): a thread, an insert, a nut or a bearing;
//! - the part's fit table ([`crate::fit`]), default or calibrated (F-501).
//!
//! Every value of a fit table is in mm per side, so a diameter grows by
//! twice the value. Each kind follows one rule (docs/architecture.md,
//! "Rules engine"):
//!
//! | Kind | Diameter | Depth |
//! | --- | --- | --- |
//! | clearance | thread + 2 x loose | through, or as the call gives it |
//! | heat insert | the maker's hole + 2 x hole shrink | the maker's hole depth |
//! | tapped in plastic | tap drill (thread - pitch) + 2 x hole shrink | 2 x thread |
//! | captive nut | as clearance, through | pocket: nut flats + 2 x hole shrink, as deep as the nut |
//! | bearing seat | outer diameter + 2 x (hole shrink - press interference) | the bearing's width; then an opening through |
//!
//! A clearance hole follows the spec's table in section 4.5, with the loose
//! value alone: it adds no hole shrink, since a screw only needs room. A
//! heat insert's hole and a tap drill hold a metal part in the size its
//! maker or standard gives, and a printed hole comes out smaller than
//! designed by the hole shrink, so their designed size adds it (owner
//! decision on ACW-54). A captive nut's pocket and a bearing seat's opening
//! follow the same rule: the pocket so the nut slides in with no play, the
//! opening so it comes out at the middle of the bearing's shoulder range.
//!
//! The hole shrink is the one at the hole's own size
//! ([`FitTable::hole_shrink_at_mm`]): the table holds it for the coupon's
//! 6 mm pin, and a larger hole shrinks less. On the P1S default, a 4 mm
//! insert hole shrinks 0.202 mm per side and a 22 mm seat 0.088 mm.
//!
//! A bearing seat holds a metal bearing with a press fit. The coupon's
//! steel-pin row measures the hole shrink as the step where a metal pin
//! slides with no play, so a seat drawn at the outer diameter plus twice
//! the hole shrink holds the bearing with no play and no press. The seat
//! takes [`SEAT_INTERFERENCE_MM`] off each side of that, the press that
//! published practice gives for a metal bearing in a printed seat. It does
//! not use the press value: that one is measured between a printed peg and
//! a printed hole, and a printed peg comes out larger than designed while a
//! bearing does not (the owner asked for published practice on ACW-56).
//!
//! The result lists which values of the table it used ([`HoleSize::uses`]),
//! so a flag on default fits (F-501), a re-check after a target change
//! (F-805) and a fit correction (F-904) can tell which sizes of a part came
//! from the fit table.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{FitClass, FitTable};
use crate::standard::{NutStyle, StandardParts};

/// How deep a screw goes into a tapped hole, as a multiple of its thread:
/// the least depth of engagement in thermoplastics that TR Fastenings
/// gives for its screws for plastics ("Plas-Tech 30-20 technical
/// information", column C, 2d;
/// <https://trfastenings.com/knowledge-base/fasteners-for-plastic/plas-tech-30-20-technical-information>,
/// read 2026-12-22).
pub const TAPPED_ENGAGEMENT_D: f64 = 2.0;

/// The title of its source, for the user who asks (F-208).
pub(crate) const TAPPED_SOURCE: &str = "Plas-Tech 30-20 technical information (TR Fastenings)";

/// How much tighter than its bearing a seat is drawn, past the hole shrink
/// at the seat's size, in mm per side: the interference of a press fit.
/// The rule takes the low end of the published starting values, since a
/// printed seat cracks before it lets go, and a seat that is too loose can
/// be glued. The coupon reads the hole shrink in steps of 0.05 mm, so on a
/// calibrated table the press the bearing gets lies within one step of it.
///
/// - Creative3DP, "3D Print Press Fit Tolerance: The Numbers That Actually
///   Fit", 2026-07-10: a press fit, such as a bearing in a pocket, is drawn
///   0.10 mm smaller on the diameter, and the printer's hole compensation is
///   added to that; guides give 0.05 to 0.10 mm per side for a 608 in PLA
///   (<https://tools.creative3dp.com/blog/press-fit-tolerances-3d-printing/>,
///   read 2026-12-22).
/// - Sovol, "3D Printing Bearing Housings: How to Design and Fit Bearings
///   in FDM Parts", 2026-10-21: an interference pocket starts at 0.05 to
///   0.10 mm per side, proven with a coupon
///   (<https://www.sovol3d.com/blogs/news/3d-printing-bearing-housings-how-to-design-and-fit-bearings-in-fdm-parts>,
///   read 2026-12-22).
pub const SEAT_INTERFERENCE_MM: f64 = 0.05;

/// The titles of its sources, for the user who asks (F-208).
pub(crate) const SEAT_SOURCES: [&str; 2] = [
    "3D Print Press Fit Tolerance: The Numbers That Actually Fit (Creative3DP)",
    "3D Printing Bearing Housings: How to Design and Fit Bearings in FDM Parts (Sovol)",
];

/// How much room a steel pin has in a hole that turns on it, past the hole
/// shrink at its size, in mm per side. Without any the pin slides in and
/// binds where the print is a little off.
///
/// - QIDI, "How to Fix Loose Pivot Points in 3D Printed Hinge Repairs",
///   2026-05-08: the clearance of a hinge's pin on the diameter, on a
///   printer whose holes are right, is 0.10 to 0.15 mm for PLA and 0.15 to
///   0.20 mm for PETG. 0.15 mm is in both
///   (<https://qidi3d.com/blogs/print-lab/fix-loose-3d-printed-hinge-pivot-points>,
///   read 2026-12-29).
pub const TURNING_ROOM_MM: f64 = 0.075;

/// How a hole holds a steel pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinFit {
    /// The pin is pressed in and stays, with the press of a bearing in its
    /// seat ([`SEAT_INTERFERENCE_MM`]).
    Pressed,
    /// The part turns on the pin ([`TURNING_ROOM_MM`]).
    Turning,
}

/// The diameter a hole for a steel pin `pin_mm` thick is drawn with. A pin is
/// metal, so it follows the rule of a bearing's seat and of a gear's bore: a
/// printed hole comes out smaller by the hole shrink, which is added.
pub fn pin_hole_mm(pin_mm: f64, fit: PinFit, table: &FitTable) -> f64 {
    let room = match fit {
        PinFit::Pressed => -SEAT_INTERFERENCE_MM,
        PinFit::Turning => TURNING_ROOM_MM,
    };
    step(pin_mm + 2.0 * (table.hole_shrink_at_mm(pin_mm) + room))
}

/// How far the two flat sides of a hole's roof lean from the vertical, in
/// degrees (F-505). A hole that lies on its side closes over with them
/// instead of its round top, which would hang over. They run on from the
/// round wall without a corner, so the hole keeps its size where it is
/// round.
///
/// - Digitech Bytes, "Round, teardrop, or flat top: sideways holes": draw
///   screw and pin holes as teardrops with the point up in the print, each
///   side at 45 degrees; a hole that must be truly round, such as a
///   bearing's, stays round
///   (<https://digitechbytes.com/3d-printing/round-teardrop-flat-top-sideways-holes/>,
///   read 2026-12-24).
/// - NopSCADlib, `teardrop`: the same 45 degrees, and a flat top at the
///   circle's own height for a truncated one, 0.83 of its radius wide
///   (<https://github.com/nophead/NopSCADlib/blob/master/utils/core/teardrops.scad>,
///   read 2026-12-24).
pub const ROOF_LEAN_DEG: f64 = 45.0;

/// How many layers a sacrificial bridge is thick (F-505). It closes the
/// narrower hole over a counterbore, so the counterbore's ceiling is drawn
/// from side to side in one go, and it is drilled or pushed out after the
/// print. More layers would only be harder to open.
///
/// - Bambu Studio and OrcaSlicer, `counterbore_hole_bridging`, "Sacrificial
///   Layer: A full sacrificial bridge layer is created"
///   (<https://github.com/bambulab/BambuStudio/blob/master/src/libslic3r/PrintConfig.cpp>,
///   read 2026-12-24).
/// - Hackaday, "Sacrificial bridge avoids 3D printed supports": a thin but
///   solid bridge, drilled through afterwards
///   (<https://hackaday.com/2017/10/17/sacrificial-bridge-avoids-3d-printed-supports>,
///   read 2026-12-24).
pub const SACRIFICIAL_LAYERS: f64 = 1.0;

/// A layer's height in nozzle diameters, for a printer whose print settings
/// are not known, such as an imported one. Bambu Studio's standard preset
/// for each of the P1S's nozzles draws layers of half the nozzle's
/// diameter: 0.1, 0.2, 0.3 and 0.4 mm.
const LAYER_NOZZLES: f64 = 0.5;

/// How thick a sacrificial bridge is, in mm: whole layers of the target's
/// print settings, so the slicer draws exactly those. `layer_mm` is the
/// layer height, where the target's printer holds one for its nozzle.
pub fn sacrificial_mm(layer_mm: Option<f64>, nozzle_mm: f64) -> f64 {
    step(SACRIFICIAL_LAYERS * layer_mm.unwrap_or(LAYER_NOZZLES * nozzle_mm))
}

/// How much of a step's edge may hang over the opening of a seat, in nozzle
/// diameters: what the printability checks allow a ledge
/// (`data/printability.toml`, `ledge.nozzles`).
const STEP_LEDGE_NOZZLES: f64 = 2.0;

/// How far each side of a step reaches into the round opening, in mm. A side
/// that only touches the circle leaves faces that meet in a point.
const STEP_OVERLAP_MM: f64 = 0.02;

/// How the shoulder of a bearing's seat is built so that it prints without
/// support when it faces down (F-505). A sacrificial layer would not do: the
/// smallest seat is 10.2 mm wide, more than prints as one bridge, and where
/// a second seat faces the first, its opening runs through the layer.
///
/// Instead the shoulder closes in steps of one layer, and nothing has to be
/// drilled out. The first layer leaves a square open that is as wide as the
/// opening and whose corners reach into the seat's wall. So it is four short,
/// straight bridges from wall to wall, and the bearing sits flat on them. The
/// next layer leaves an octagon open, whose corners hold on to the square,
/// and so on, until the round opening hangs over by no more than a ledge that
/// prints.
///
/// - nophead, "Buried nuts and hanging holes", 2014-03-17: a square, then an
///   octagon, one layer each, over a hanging hole
///   (<https://hydraraptor.blogspot.com/2014/03/buried-nuts-and-hanging-holes.html>,
///   read 2026-12-24).
/// - Hackaday, "Look ma, no support for my floating holes", 2020-05-17:
///   polygons that bridge chords, each layer closer to the hole
///   (<https://hackaday.com/2020/05/17/look-ma-no-support-for-my-floating-holes>,
///   read 2026-12-24).
/// - Hackaday, "3D printing bores without support", 2023-05-28: the same
///   steps, as parts from Prusa Research have them
///   (<https://hackaday.com/2023/05/28/3d-printing-bores-without-support>,
///   read 2026-12-24).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShoulderSteps {
    /// How wide each step is open, across its flat sides.
    pub across_mm: f64,
    /// How many sides the opening of each step has, from the seat on.
    pub sides: Vec<u32>,
}

/// The steps of a seat's shoulder with an opening `opening_d_mm` wide,
/// printed with a nozzle of `nozzle_mm`.
pub fn shoulder_steps(opening_d_mm: f64, nozzle_mm: f64) -> ShoulderSteps {
    const MOST_SIDES: u32 = 64;
    let mut sides = vec![4];
    let mut last = 4;
    // What a polygon round the opening leaves of it at the corners is widest
    // in the middle: the radius less its part along the next side.
    while opening_d_mm / 2.0 * (1.0 - (std::f64::consts::PI / f64::from(last)).cos())
        > STEP_LEDGE_NOZZLES * nozzle_mm
        && last < MOST_SIDES
    {
        last *= 2;
        sides.push(last);
    }
    ShoulderSteps {
        across_mm: step(opening_d_mm - 2.0 * STEP_OVERLAP_MM),
        sides,
    }
}

/// The steps per mm a size is kept to: a micrometre, well below what a
/// printer makes and above the rounding noise of adding table values
/// (NF-21).
const STEPS_PER_MM: f64 = 1e3;

/// The kinds of hole whose numbers come from the rules engine. A plain
/// hole takes its diameter from the call and is not one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    /// A screw passes through with play.
    Clearance,
    /// A heat-set insert is melted in.
    HeatInsert,
    /// A screw cuts its own thread into the plastic.
    Tapped,
    /// A screw passes through, and a hex nut sits in a pocket at the face.
    CaptiveNut,
    /// A ball bearing is pressed in and sits on a shoulder.
    BearingSeat,
}

impl HoleKind {
    /// The kind's name in a feature graph and in tool inputs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Clearance => "clearance",
            Self::HeatInsert => "heat_insert",
            Self::Tapped => "tapped",
            Self::CaptiveNut => "captive_nut",
            Self::BearingSeat => "bearing_seat",
        }
    }
}

/// A value of the fit table that a hole's numbers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FitValue {
    Press,
    Sliding,
    Loose,
    HoleShrink,
}

impl FitValue {
    /// The table's values, in its order.
    pub const ALL: [Self; 4] = [Self::Press, Self::Sliding, Self::Loose, Self::HoleShrink];

    /// The value's name in a file and in a tool's answer.
    pub fn name(self) -> &'static str {
        match self {
            Self::Press => "press",
            Self::Sliding => "sliding",
            Self::Loose => "loose",
            Self::HoleShrink => "hole_shrink",
        }
    }

    /// The value's name in a message.
    pub fn words(self) -> &'static str {
        match self {
            Self::Press => "press clearance",
            Self::Sliding => "sliding clearance",
            Self::Loose => "loose clearance",
            Self::HoleShrink => "hole shrink",
        }
    }

    /// The value in `table`, in mm per side.
    pub fn mm(self, table: &FitTable) -> f64 {
        match self {
            Self::Press => table.clearance_mm(FitClass::Press),
            Self::Sliding => table.clearance_mm(FitClass::Sliding),
            Self::Loose => table.clearance_mm(FitClass::Loose),
            Self::HoleShrink => table.hole_shrink_mm,
        }
    }

    /// The value in `table`, to change it.
    pub(crate) fn slot(self, table: &mut FitTable) -> &mut f64 {
        match self {
            Self::Press => &mut table.press_mm,
            Self::Sliding => &mut table.sliding_mm,
            Self::Loose => &mut table.loose_mm,
            Self::HoleShrink => &mut table.hole_shrink_mm,
        }
    }
}

impl HoleKind {
    /// Whether a hole of this kind may have a roof ([`ROOF_LEAN_DEG`]): one
    /// that a screw only passes. An insert, a thread and a bearing hold on
    /// to the wall all round, so theirs stays round.
    pub fn takes_roof(self) -> bool {
        matches!(self, Self::Clearance | Self::CaptiveNut)
    }

    /// Whether a hole of this kind can be made to print without support where
    /// it gets narrower, or over its floor: a sacrificial bridge
    /// ([`SACRIFICIAL_LAYERS`]) closes it there, and a bearing seat's
    /// shoulder is built in steps ([`ShoulderSteps`]). An insert's and a
    /// tapped hole take a metal part right from the face.
    pub fn takes_bridge(self) -> bool {
        matches!(self, Self::Clearance | Self::CaptiveNut | Self::BearingSeat)
    }
}

/// A captive nut's hexagon pocket.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NutPocket {
    /// The pocket's width across flats, as designed.
    pub flats_mm: f64,
    /// How deep the pocket goes from the face.
    pub depth_mm: f64,
}

/// The numbers one kind of hole is drilled with, as designed: what the
/// printer makes comes out smaller by the hole shrink.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HoleSize {
    pub kind: HoleKind,
    /// The standard part's name in the tables, such as `M3`, `M3x5.7` for
    /// the insert `M3` stands for, or `608` for `608ZZ`.
    pub part: String,
    /// The size of what the hole holds, which decides its fit: the screw's
    /// thread, the hole the insert's maker asks for, the tap drill, the
    /// nut's width across flats, or the bearing's outer diameter.
    pub held_mm: f64,
    /// The hole's diameter: the screw's hole for a clearance hole and a
    /// captive nut, the insert's hole, the tap hole, or the bearing's seat.
    pub diameter_mm: f64,
    /// How deep the hole goes, where the kind decides it: the insert's
    /// hole, the tapped hole, or the bearing's seat. None for a hole that
    /// goes through, or whose depth the call gives.
    pub depth_mm: Option<f64>,
    /// A captive nut's pocket at the face.
    pub nut: Option<NutPocket>,
    /// A bearing seat's opening through the shoulder, so the inner ring
    /// and the shaft turn free.
    pub opening_d_mm: Option<f64>,
    /// The values of the fit table the numbers use.
    pub uses: Vec<FitValue>,
}

/// The numbers of a hole of `kind` for the standard size `size`, with the
/// clearances of `table`. A size the tables lack is
/// [`Error::UnknownSize`], never the nearest one; a bearing whose tables
/// give no shoulder has no seat ([`Error::NoSeat`]).
pub fn hole(
    parts: &StandardParts,
    kind: HoleKind,
    size: &str,
    table: &FitTable,
) -> Result<HoleSize, Error> {
    // A metal part's hole grows by the hole shrink at its own size.
    let grow = |d_mm: f64| d_mm + 2.0 * table.hole_shrink_at_mm(d_mm);
    let loose = 2.0 * table.loose_mm;
    let made = |part: &str, held_mm: f64, diameter_mm: f64, uses: Vec<FitValue>| HoleSize {
        kind,
        part: part.to_string(),
        held_mm,
        diameter_mm: step(diameter_mm),
        depth_mm: None,
        nut: None,
        opening_d_mm: None,
        uses,
    };
    Ok(match kind {
        HoleKind::Clearance => {
            let (name, thread) = parts.thread(size)?;
            made(
                name,
                thread.d_mm,
                thread.d_mm + loose,
                vec![FitValue::Loose],
            )
        }
        HoleKind::HeatInsert => {
            let (name, insert) = parts.insert(size)?;
            HoleSize {
                depth_mm: Some(step(insert.hole_depth_mm)),
                ..made(
                    name,
                    insert.hole_d_mm,
                    grow(insert.hole_d_mm),
                    vec![FitValue::HoleShrink],
                )
            }
        }
        HoleKind::Tapped => {
            let (name, thread) = parts.thread(size)?;
            let drill_mm = tap_drill_mm(thread.d_mm, thread.pitch_mm);
            HoleSize {
                depth_mm: Some(step(TAPPED_ENGAGEMENT_D * thread.d_mm)),
                ..made(name, drill_mm, grow(drill_mm), vec![FitValue::HoleShrink])
            }
        }
        HoleKind::CaptiveNut => {
            let (name, thread) = parts.thread(size)?;
            let (_, nut) = parts.nut(NutStyle::Hex, name)?;
            HoleSize {
                nut: Some(NutPocket {
                    flats_mm: step(grow(nut.flats_mm)),
                    depth_mm: step(nut.height_mm),
                }),
                ..made(
                    name,
                    nut.flats_mm,
                    thread.d_mm + loose,
                    vec![FitValue::Loose, FitValue::HoleShrink],
                )
            }
        }
        HoleKind::BearingSeat => {
            let (name, bearing) = parts.bearing(size)?;
            let shoulder = bearing.shoulder_mm.ok_or_else(|| Error::NoSeat {
                bearing: name.to_string(),
                seated: seated(parts),
            })?;
            // F-503: no play at the hole shrink, less the interference of a
            // press fit (see the module's notes).
            HoleSize {
                depth_mm: Some(step(bearing.width_mm)),
                opening_d_mm: Some(step(grow((shoulder.min + shoulder.max) / 2.0))),
                ..made(
                    name,
                    bearing.outer_d_mm,
                    grow(bearing.outer_d_mm) - 2.0 * SEAT_INTERFERENCE_MM,
                    vec![FitValue::HoleShrink],
                )
            }
        }
    })
}

/// The tap drill of an ISO metric thread: its nominal diameter less its
/// pitch, which leaves about three quarters of the thread's depth for the
/// screw to cut (Wikipedia, "Tap and die", tap drill sizes; the M10 x 1.5
/// example gives 8.5 mm; <https://en.wikipedia.org/wiki/Tap_and_die>, read
/// 2026-12-22). FIRST's design guide drills an M4 screw's hole in a print
/// to the same 3.3 mm (<https://ftc-docs.firstinspires.org/manufacturing/3d_printing/designing_and_slicing/working_with_screws/working_with_screws.html>).
pub fn tap_drill_mm(d_mm: f64, pitch_mm: f64) -> f64 {
    d_mm - pitch_mm
}

/// The bearings that have a seat: those whose tables give a shoulder.
fn seated(parts: &StandardParts) -> String {
    let names: Vec<&str> = parts
        .bearings()
        .into_iter()
        .filter(|(_, b)| b.shoulder_mm.is_some())
        .map(|(name, _)| name)
        .collect();
    names.join(", ")
}

/// `mm` kept to the micrometre ([`STEPS_PER_MM`]), so the same table
/// always gives the same number however its values were added (NF-09).
fn step(mm: f64) -> f64 {
    (mm * STEPS_PER_MM).round() / STEPS_PER_MM
}

#[cfg(test)]
mod tests;
