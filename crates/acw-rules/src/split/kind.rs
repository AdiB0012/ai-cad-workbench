//! The kinds of joint the user picks from when two printed pieces meet on a
//! plane (F-507): what each is good for, and how it is sized for the cut.
//!
//! `thickness` is the cut's own: how thick the material is across the seam.
//! The strengths rank the kinds against each other and are no loads; they
//! follow two guides to splitting prints
//! (<https://clt3dprinting.com/blog/splitting-large-parts-for-fdm-printing>,
//! <https://partform.eu/guides/splitting-oversized-parts>, both read
//! 2026-12-23) and tests in which the best printed interlock held 16 % of
//! what solid PLA holds, so an interlock is weak without glue.
//!
//! Counts, spacings and the sizes of lugs and tabs are agent choices
//! (ACW-112); the owner can change them.

use serde::{Deserialize, Serialize};

use super::{puzzle_height, puzzle_widths, scarf_length, step, v_height};
use crate::error::Error;
use crate::joint::ALIGNMENT_PINS;
use crate::standard::{Head, StandardParts};

/// A kind of joint, in the order the picker shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Lugs beside the wall, screwed into heat inserts and lined up by
    /// alignment pins.
    ScrewFlange,
    /// Alignment pins in the cut, glued.
    Pins,
    /// Strips behind the seam, glued: the joint for thin bodywork.
    GlueTabs,
    /// Two halves of the thickness laid over each other, glued.
    Lap,
    /// The cut at a flat angle, glued: the least visible seam.
    Scarf,
    /// Straight fingers through a plate, glued.
    Finger,
    /// Rounded heads through a plate, which lift out sideways.
    Puzzle,
    /// A key of its own in two dovetail slots.
    BowTie,
    /// Tails that slide in across the plate.
    Dovetail,
    /// A dovetail that ends at a stop, with a ridge that clicks in.
    SlideCatch,
    /// A V along the seam, which finds its place by itself.
    VGuide,
    /// A straight tongue in a groove, which prints badly.
    TongueGroove,
}

/// Whether a joint needs glue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Glue {
    /// It holds by itself.
    None,
    /// It stays together without glue and is weak until it is glued.
    ForStrength,
    /// It does not hold without glue.
    Needed,
}

/// What a kind of joint is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// 1 to 3, against the other kinds.
    pub strength: u8,
    /// Whether the pieces come apart again, as long as nobody glued them.
    pub comes_apart: bool,
    pub glue: Glue,
    /// Whether it takes screws and heat inserts.
    pub screws: bool,
    /// Whether published practice asks to avoid it on printed parts.
    pub avoid: bool,
}

impl Kind {
    pub const ALL: [Self; 12] = [
        Self::ScrewFlange,
        Self::Pins,
        Self::GlueTabs,
        Self::Lap,
        Self::Scarf,
        Self::Finger,
        Self::Puzzle,
        Self::BowTie,
        Self::Dovetail,
        Self::SlideCatch,
        Self::VGuide,
        Self::TongueGroove,
    ];

    /// The name a call uses.
    pub fn name(self) -> &'static str {
        match self {
            Self::ScrewFlange => "screw_flange",
            Self::Pins => "pins",
            Self::GlueTabs => "glue_tabs",
            Self::Lap => "lap",
            Self::Scarf => "scarf",
            Self::Finger => "finger",
            Self::Puzzle => "puzzle",
            Self::BowTie => "bow_tie",
            Self::Dovetail => "dovetail",
            Self::SlideCatch => "slide_catch",
            Self::VGuide => "v_guide",
            Self::TongueGroove => "tongue_groove",
        }
    }

    pub fn facts(self) -> Facts {
        let (strength, comes_apart, glue) = match self {
            Self::ScrewFlange => (3, true, Glue::None),
            Self::Pins | Self::GlueTabs | Self::Finger => (2, false, Glue::Needed),
            Self::Lap | Self::Scarf => (3, false, Glue::Needed),
            Self::Puzzle | Self::BowTie | Self::TongueGroove => (1, true, Glue::ForStrength),
            Self::Dovetail | Self::SlideCatch => (2, true, Glue::None),
            Self::VGuide => (1, true, Glue::None),
        };
        Facts {
            strength,
            comes_apart,
            glue,
            screws: self == Self::ScrewFlange,
            // Markforged's joinery guide asks to avoid the tongue and groove
            // on printed parts: the groove's far face is a poorly supported
            // one with bad accuracy
            // (<https://markforged.com/resources/blog/joinery-onyx>, read
            // 2026-12-23).
            avoid: self == Self::TongueGroove,
        }
    }

    /// The thinnest and the thickest cut the kind is made for, in mm. A
    /// screw flange and glue tabs stand beside the wall, so they take any
    /// wall a lug or a tab can stand on.
    pub fn thickness_mm(self) -> (f64, f64) {
        let any = f64::INFINITY;
        match self {
            Self::ScrewFlange | Self::GlueTabs => (0.8, any),
            // The smallest dowel pin, 2 mm, takes at most half of the cut.
            Self::Pins => (2.0 * ALIGNMENT_PINS[0].0, any),
            // Each half keeps about three lines after the gap.
            Self::Lap => (3.0, 15.0),
            // Between two tips there is as much slope as tip.
            Self::Scarf => (4.0, 10.0),
            Self::Finger | Self::Puzzle => (2.0, 12.0),
            // The key is half as thick, five lines at least.
            Self::BowTie => (4.0, any),
            Self::Dovetail => (3.0, any),
            Self::SlideCatch => (10.0, any),
            Self::VGuide => (8.0, any),
            // A third each for the tongue and the two lips, four lines at
            // least.
            Self::TongueGroove => (4.8, any),
        }
    }
}

/// How far the two halves of a lap reach over each other: 10 to 15 mm in
/// CLT's guide, three times the cut's thickness between.
pub fn lap_overlap_mm(thickness_mm: f64) -> f64 {
    step((3.0 * thickness_mm).clamp(10.0, 15.0))
}

/// How wide a finger is, and how far it reaches: as wide as the plate is
/// thick, and 6 mm at least, so it is stiff after the gap on both sides.
pub fn finger_width_mm(thickness_mm: f64) -> f64 {
    step(thickness_mm.max(6.0))
}

/// The neck of a puzzle head: 5 mm held most in tests of printed joints with
/// necks of 5 and 7 mm (All3DP's report on 135 printed joints), and at
/// least the plate's thickness.
pub fn puzzle_neck_mm(thickness_mm: f64) -> f64 {
    step(thickness_mm.max(5.0))
}

/// The room a puzzle head takes along the seam, and how far it reaches.
pub fn puzzle_room_mm(neck_mm: f64) -> (f64, f64) {
    (puzzle_widths(neck_mm).1, puzzle_height(neck_mm))
}

/// The dowel pin for a cut: the widest one that is at most a third of the
/// cut, as woodworking's dowel rule has it, and 6 mm at most; the smallest
/// one where the cut takes only that, at up to half of it. None where the
/// cut is too thin for a pin.
pub fn pin_diameter_mm(thickness_mm: f64) -> Option<f64> {
    let smallest = ALIGNMENT_PINS[0].0;
    ALIGNMENT_PINS
        .iter()
        .map(|(d, _)| *d)
        .rfind(|d| *d <= 6.0 && *d <= thickness_mm / 3.0 + 1e-9)
        .or_else(|| (smallest <= thickness_mm / 2.0 + 1e-9).then_some(smallest))
}

/// How far a pin stands out of the cut: twice its diameter, the engagement
/// of a dowel.
pub fn pin_length_mm(diameter_mm: f64) -> f64 {
    step(2.0 * diameter_mm)
}

/// How deep a dovetail across a plate is: half the plate's thickness, from
/// 3 to 6 mm.
pub fn dovetail_depth_mm(thickness_mm: f64) -> f64 {
    step((thickness_mm / 2.0).clamp(3.0, 6.0))
}

/// How far each half of a bow-tie key reaches into its piece, which is also
/// how wide its waist is.
pub fn bow_tie_reach_mm(thickness_mm: f64) -> f64 {
    step((1.5 * thickness_mm).clamp(6.0, 12.0))
}

/// How thick a bow-tie key is: half the cut.
pub fn bow_tie_thickness_mm(thickness_mm: f64) -> f64 {
    step(thickness_mm / 2.0)
}

/// How wide a V along the seam is at the face: half the cut, from 4 to
/// 10 mm.
pub fn v_width_mm(thickness_mm: f64) -> f64 {
    step((thickness_mm / 2.0).clamp(4.0, 10.0))
}

/// How far a V of `width_mm` stands out.
pub fn v_reach_mm(width_mm: f64) -> Result<f64, Error> {
    v_height(width_mm).map(step)
}

/// How far a scarf reaches over the other piece.
pub fn scarf_reach_mm(thickness_mm: f64) -> Result<f64, Error> {
    scarf_length(thickness_mm).map(step)
}

/// A tongue's width, and how far it stands out: a third of the cut, as in
/// boards, and 6 mm at most.
pub fn tongue_mm(thickness_mm: f64) -> f64 {
    step((thickness_mm / 3.0).min(6.0))
}

/// How long the ridge of a sliding joint's catch is.
pub const CATCH_LENGTH_MM: f64 = 8.0;

/// How much of the plate stays beyond a sliding joint's stop.
pub const STOP_MM: f64 = 2.5;

/// A glue tab's thickness, five lines of a 0.4 mm nozzle.
pub const TAB_THICKNESS_MM: f64 = 2.0;
/// How far a tab lies along each piece: the short end of the 10 to 15 mm
/// overlap CLT's guide gives.
pub const TAB_OVERLAP_MM: f64 = 10.0;
/// How long a tab is along the wall.
pub const TAB_LENGTH_MM: f64 = 16.0;

/// How many joints of a kind a seam of `length_mm` gets: one more than it
/// has whole `pitch_mm`, between `least` and `most`.
pub fn count(length_mm: f64, pitch_mm: f64, least: usize, most: usize) -> usize {
    let whole = (length_mm / pitch_mm).floor().max(0.0);
    // A seam is a few metres at most, so the count fits.
    ((whole as usize) + 1).clamp(least, most)
}

/// The seam length each screw, pin, tab or key looks after.
pub const PITCH_MM: f64 = 70.0;

/// The lugs of a screw flange for one screw size, in mm.
#[derive(Debug, Clone, PartialEq)]
pub struct LugSize {
    /// The screw's thread, such as `M3`.
    pub thread: String,
    /// How far a lug stands out of the wall.
    pub reach_mm: f64,
    /// How long it is along the wall.
    pub length_mm: f64,
    /// How thick the lug the screw goes through is.
    pub clearance_lug_mm: f64,
    /// How thick the lug with the heat insert is.
    pub insert_lug_mm: f64,
    /// The screw's centre: how far from the wall, and along it from the
    /// lug's middle.
    pub screw_at_mm: [f64; 2],
    /// The alignment pin's centre, the same way.
    pub pin_at_mm: [f64; 2],
    pub pin_diameter_mm: f64,
    pub pin_length_mm: f64,
    /// The length of the socket head screw to buy.
    pub screw_length_mm: f64,
}

/// The lugs for screws of `thread`, such as `M3`. A screw's centre lies two
/// diameters from the lug's edges: joint guides for plastics ask for a hole
/// diameter of material beside a screw, and for a boss two to two and a half
/// times as wide as an insert (Lanxess, "Joining Guide"; BASF, "Design
/// Solutions Guide"). The lug behind the head is one and a half diameters
/// thick; the other holds the insert's hole and a floor under it.
pub fn lug(thread: &str, parts: &StandardParts) -> Result<LugSize, Error> {
    let d = parts.thread(thread)?.1.d_mm;
    let insert = parts.insert(thread)?.1;
    let clearance_lug = step(1.5 * d);
    // The screw ends inside the insert's hole and fills most of the insert.
    let deepest = clearance_lug + insert.hole_depth_mm;
    let screw = parts.screw(Head::SocketHead, thread)?.1;
    let screw_length_mm = screw
        .lengths_mm
        .iter()
        .copied()
        .rfind(|l| *l <= deepest - 0.5)
        .ok_or_else(|| Error::Joint {
            message: format!("no {thread} screw is short enough for a screw flange"),
        })?;
    let pin_diameter_mm = pin_for(d);
    let (screw_zone, pin_zone) = (4.0 * d, 3.0 * pin_diameter_mm);
    let length = screw_zone + pin_zone;
    let reach = 4.0 * d;
    Ok(LugSize {
        thread: thread.to_string(),
        reach_mm: step(reach),
        length_mm: step(length),
        clearance_lug_mm: clearance_lug,
        insert_lug_mm: step(insert.hole_depth_mm + 1.2),
        screw_at_mm: [step(2.0 * d), step(-length / 2.0 + screw_zone / 2.0)],
        pin_at_mm: [step(2.0 * d), step(length / 2.0 - pin_zone / 2.0)],
        pin_diameter_mm,
        pin_length_mm: step(clearance_lug.min(pin_length_mm(pin_diameter_mm))),
        screw_length_mm,
    })
}

/// The alignment pin beside a screw: the dowel nearest to the screw's own
/// diameter, not above it.
fn pin_for(d_mm: f64) -> f64 {
    ALIGNMENT_PINS
        .iter()
        .map(|(d, _)| *d)
        .rfind(|d| *d <= d_mm + 1e-9)
        .unwrap_or(ALIGNMENT_PINS[0].0)
}
