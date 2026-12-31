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

use std::f64::consts::SQRT_2;

use serde::{Deserialize, Serialize};

use super::{
    CATCH_TOP_MM, SCARF_DEG, SCARF_TIP_MM, V_TIP_MM, catch_height, cone_height, puzzle_height,
    puzzle_widths, scarf_length, step, v_height,
};
use crate::error::Error;
use crate::joint::ALIGNMENT_PINS;
use crate::standard::{Head, StandardParts};

/// A kind of joint, in the order the picker shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Lugs beside the wall, screwed into heat inserts and lined up by
    /// cones.
    ScrewFlange,
    /// Loose pins in holes on both sides of the cut, glued.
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
    ///
    /// `wall_mm` is the thinnest wall that prints on both pieces' targets,
    /// and `gap_mm` the clearance of the fit. A cut that is thick enough for
    /// a 0.4 mm nozzle may leave a wide one less than that beside a groove or
    /// at a tip, so its limit is higher there.
    pub fn thickness_mm(self, wall_mm: f64, gap_mm: f64) -> (f64, f64) {
        let any = f64::INFINITY;
        // What stays beside a socket has to be a wall after the gap.
        let wall = wall_mm + MORE_MM;
        let lip = wall + gap_mm;
        let least = |usual: f64, needs: f64| usual.max(up_to(needs, 0.1));
        match self {
            Self::ScrewFlange | Self::GlueTabs => (0.8, any),
            // The smallest pin that prints, in the middle of the cut.
            Self::Pins => {
                let room = smallest_pin_mm(wall_mm).map(|d| 2.0 * pin_room_mm(d, wall_mm, gap_mm));
                (least(THINNEST_FOR_A_PIN_MM, room.unwrap_or(any)), any)
            }
            // Each half keeps about three lines after the gap.
            Self::Lap => (least(3.0, 2.0 * lip), 15.0),
            // Between two tips there is as much slope as tip.
            Self::Scarf => (least(4.0, 3.0 * scarf_tip_mm(wall_mm, gap_mm)), 10.0),
            Self::Finger | Self::Puzzle => (2.0, 12.0),
            // The key is half as thick, five lines at least.
            Self::BowTie => (least(4.0, 2.0 * lip), any),
            Self::Dovetail => (3.0, any),
            Self::SlideCatch => (SHORTEST_SLIDE_MM, any),
            // The V takes half the cut, and its groove's mouth is wider by
            // the gap at 45 degrees on each side.
            Self::VGuide => (least(8.0, 4.0 * (wall + gap_mm * SQRT_2)), any),
            // A third each for the tongue and the two lips, four lines at
            // least.
            Self::TongueGroove => (least(4.8, 3.0 * lip), any),
        }
    }
}

/// How much more than a wall is left at a tip or beside a socket, so that no
/// rounding makes it thinner.
const MORE_MM: f64 = 0.05;

/// How wide the flat at the tip of a V, or of a catch's ridge, is where the
/// thinnest wall that prints is `wall_mm`: [`V_TIP_MM`] for a 0.4 mm nozzle,
/// and wider for a wide one. A tip that lies on its side as the piece prints
/// is a wall like any other.
pub fn tip_mm(wall_mm: f64) -> f64 {
    V_TIP_MM
        .max(CATCH_TOP_MM)
        .max(up_to(wall_mm + MORE_MM, 0.05))
}

/// How thick the tips of a scarf are: [`SCARF_TIP_MM`] for a 0.4 mm nozzle
/// at a sliding fit, and at least a wall where the socket's flank has moved
/// away by `gap_mm`, square to itself.
pub fn scarf_tip_mm(wall_mm: f64, gap_mm: f64) -> f64 {
    let gone = gap_mm / SCARF_DEG.to_radians().cos();
    SCARF_TIP_MM.max(up_to(wall_mm + gone + MORE_MM, 0.05))
}

/// `mm` up to the next whole `grid_mm`.
fn up_to(mm: f64, grid_mm: f64) -> f64 {
    step((mm / grid_mm - 1e-6).ceil() * grid_mm)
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

/// The thinnest cut that takes a pin: the smallest one's hole keeps two lines
/// of a 0.4 mm nozzle on each side of the bevel at its mouth, 2 + 2 x (0.2 +
/// 0.35 + 0.84) mm at a sliding fit.
const THINNEST_FOR_A_PIN_MM: f64 = 5.0;

/// The widest pin a cut gets. Its holes lie on their side when the pieces
/// print flat, and at a loose fit a 5 mm pin's hole is 5.8 mm wide, under
/// the 6.35 mm a round roof prints without support (`printability.toml`).
const WIDEST_PIN_MM: f64 = 5.0;

/// The pin for a cut: the widest one that is at most a third of the cut, as
/// woodworking's dowel rule has it, and [`WIDEST_PIN_MM`] at most; the
/// smallest one where the cut takes only that. None where the cut is too
/// thin for a pin.
///
/// A pin prints lying down, and where its sides start to lean by 45 degrees
/// it is `d / sqrt(2)` wide. So the smallest one is as wide there as
/// `wall_mm`, the thinnest wall that prints on the pieces' targets.
pub fn pin_diameter_mm(thickness_mm: f64, wall_mm: f64) -> Option<f64> {
    if thickness_mm < THINNEST_FOR_A_PIN_MM - 1e-9 {
        return None;
    }
    let smallest = smallest_pin_mm(wall_mm)?;
    pin_sizes()
        .rfind(|d| *d <= WIDEST_PIN_MM && *d <= thickness_mm / 3.0 + 1e-9)
        .filter(|d| *d >= smallest)
        .or(Some(smallest))
}

fn pin_sizes() -> impl DoubleEndedIterator<Item = f64> {
    ALIGNMENT_PINS.iter().map(|(d, _)| *d)
}

fn smallest_pin_mm(wall_mm: f64) -> Option<f64> {
    pin_sizes().find(|d| *d >= wall_mm * SQRT_2 - 1e-9)
}

/// How far the middle of a pin's hole stays from the surface of its piece at
/// least: half the pin, the gap, the bevel at the hole's mouth, and a wall
/// beside that. The bevel counts, since on a piece that prints on its end the
/// wall beside it is one of the print.
pub fn pin_room_mm(diameter_mm: f64, wall_mm: f64, gap_mm: f64) -> f64 {
    let size = ALIGNMENT_PINS
        .iter()
        .rfind(|(d, _)| *d <= diameter_mm + 1e-9);
    let bevel = size.map_or(0.0, |(_, bevel)| *bevel);
    diameter_mm / 2.0 + gap_mm + bevel + wall_mm + MORE_MM
}

/// How far a pin reaches into each piece: twice its diameter, the
/// engagement of a dowel.
pub fn pin_length_mm(diameter_mm: f64) -> f64 {
    step(2.0 * diameter_mm)
}

/// How far below its middle a loose pin is cut flat, as a part of its
/// radius: from there on its round sides lean less than 45 degrees, so it
/// prints lying down without support.
const PIN_FLAT: f64 = 0.7;

/// The pin of a `pins` joint, a part of its own that goes into a hole in
/// each piece.
///
/// A pin that grows out of a cut hangs in the air when its piece prints
/// flat, and its layers lie across it when the piece prints on end, where it
/// snaps. A loose one prints lying down, with its layers along it, which is
/// also what a slicer's dowel does: it "subtracts the pin from both sides
/// and generates an extra object to print as the connector" (Prusa, "Cut
/// tool", <https://help.prusa3d.com/article/cut-tool_1779>, read
/// 2026-12-25). Its flat takes a tenth off its section and lets the air and
/// the glue out of a hole that has no other way out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PinSize {
    pub diameter_mm: f64,
    /// The whole pin, both ends.
    pub length_mm: f64,
    /// From its middle to its flat.
    pub flat_mm: f64,
}

/// The loose pin of `diameter_mm` that reaches [`pin_length_mm`] into each
/// piece.
pub fn loose_pin(diameter_mm: f64) -> PinSize {
    PinSize {
        diameter_mm,
        length_mm: step(2.0 * pin_length_mm(diameter_mm)),
        flat_mm: step(PIN_FLAT * diameter_mm / 2.0),
    }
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

/// How far a V of `width_mm` with a tip of `tip_mm` stands out.
pub fn v_reach_mm(width_mm: f64, tip_mm: f64) -> Result<f64, Error> {
    v_height(width_mm, tip_mm).map(step)
}

/// How far a scarf with tips of `tip_mm` reaches over the other piece.
pub fn scarf_reach_mm(thickness_mm: f64, tip_mm: f64) -> Result<f64, Error> {
    scarf_length(thickness_mm, tip_mm).map(step)
}

/// A tongue's width, and how far it stands out: a third of the cut, as in
/// boards, and 6 mm at most.
pub fn tongue_mm(thickness_mm: f64) -> f64 {
    step((thickness_mm / 3.0).min(6.0))
}

/// How long the ridge of a sliding joint's catch is.
pub const CATCH_LENGTH_MM: f64 = 8.0;

/// How far the middle of a catch lies from the open side of its plate: 3 mm,
/// so that it meets the other piece only on the last millimetres of the way,
/// and more where the wall beside its groove would get too thin.
pub fn catch_in_mm(wall_mm: f64, gap_mm: f64) -> f64 {
    let half = catch_height(gap_mm) + tip_mm(wall_mm) / 2.0 + gap_mm * SQRT_2;
    up_to(half + wall_mm + MORE_MM, 0.1).max(3.0)
}

/// The ridge of a sliding joint's catch at an interface between two parts
/// (F-118), which knows no plate: how far its near end lies beside the
/// tail's widest place, and how far its middle lies from the end of the run
/// the tail goes in by. Both sides take these, whatever each is printed
/// with, so they meet: a slot of the loosest fit and a groove keep a wall of
/// two lines of a 0.8 mm nozzle between them, and as much is left before the
/// groove.
pub const CATCH_BESIDE_MM: f64 = 3.0;
/// See [`CATCH_BESIDE_MM`].
pub const CATCH_FROM_START_MM: f64 = 4.0;

/// Where the middle of that ridge lies from the middle of a tail that runs
/// `length_mm` and is `wide_mm` wide at its widest: along the way the tail
/// slides, and to the right of it.
pub fn catch_at_mm(length_mm: f64, wide_mm: f64) -> [f64; 2] {
    [
        step(CATCH_FROM_START_MM - length_mm / 2.0),
        step(wide_mm / 2.0 + CATCH_BESIDE_MM + CATCH_LENGTH_MM / 2.0),
    ]
}

/// How far the middles of two such joints beside each other lie apart at
/// least, their tails `wide_mm` wide at the widest: a ridge keeps the same
/// [`CATCH_BESIDE_MM`] from the tail on its other side as from its own.
pub fn catch_apart_mm(wide_mm: f64) -> f64 {
    step(wide_mm + 2.0 * CATCH_BESIDE_MM + CATCH_LENGTH_MM)
}

/// The shortest run of a sliding joint with a catch at an interface: the
/// thinnest plate such a joint is made for.
pub const SHORTEST_SLIDE_MM: f64 = 10.0;

/// How much of the plate stays beyond a sliding joint's stop: six lines of a
/// 0.4 mm nozzle, or a wall after the slot's slope has moved out by the gap
/// at 45 degrees.
pub fn stop_mm(wall_mm: f64, gap_mm: f64) -> f64 {
    up_to(wall_mm + gap_mm * SQRT_2 + MORE_MM, 0.1).max(2.5)
}

/// A glue tab's thickness: five lines of a 0.4 mm nozzle, and never less
/// than a wall.
pub fn tab_thickness_mm(wall_mm: f64) -> f64 {
    up_to(wall_mm, 0.1).max(2.0)
}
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
    /// The centre of the cone that lines the lugs up, the same way.
    pub cone_at_mm: [f64; 2],
    /// The cone's diameter at the face, and how far it stands out.
    pub cone_width_mm: f64,
    pub cone_height_mm: f64,
    /// The length of the socket head screw to buy.
    pub screw_length_mm: f64,
}

/// What stays of a lug beside its cone's hole at least, before the fit: the
/// hole's mouth takes 0.3 mm of it at a sliding fit, and three lines of a
/// 0.4 mm nozzle are left.
const CONE_EDGE_MM: f64 = 1.5;
/// How much of that the hole's mouth takes.
const CONE_MOUTH_MM: f64 = 0.3;
/// The floor under a heat insert's hole at least: three lines of a 0.4 mm
/// nozzle.
const INSERT_FLOOR_MM: f64 = 1.2;

/// The length of the socket head screw a flange takes whose lug behind the head
/// is `clearance_lug_mm` thick: the screw ends inside the insert's hole and
/// fills most of the insert. Of the lengths that are sold, it is the longest.
pub fn flange_screw_mm(
    thread: &str,
    parts: &StandardParts,
    clearance_lug_mm: f64,
) -> Result<f64, Error> {
    let deepest = clearance_lug_mm + parts.insert(thread)?.1.hole_depth_mm;
    let screw = parts.screw(Head::SocketHead, thread)?.1;
    screw
        .lengths_mm
        .iter()
        .copied()
        .rfind(|l| *l <= deepest - 0.5)
        .ok_or_else(|| Error::Joint {
            message: format!("no {thread} screw is short enough for a screw flange"),
        })
}

/// The lugs for screws of `thread`, such as `M3`. A screw's centre lies two
/// diameters from the lug's edges: joint guides for plastics ask for a hole
/// diameter of material beside a screw, and for a boss two to two and a half
/// times as wide as an insert (Lanxess, "Joining Guide"; BASF, "Design
/// Solutions Guide"). The lug behind the head is one and a half diameters
/// thick; the other holds the insert's hole and a floor under it. The cone
/// beside the screw is twice the screw's diameter wide at its foot.
///
/// `wall_mm` is the thinnest wall that prints on the pieces' targets: with a
/// wide nozzle the floor under the insert and the edge beside the cone's
/// hole grow to it.
pub fn lug(thread: &str, parts: &StandardParts, wall_mm: f64) -> Result<LugSize, Error> {
    let d = parts.thread(thread)?.1.d_mm;
    let insert = parts.insert(thread)?.1;
    let clearance_lug = step(1.5 * d);
    let screw_length_mm = flange_screw_mm(thread, parts, clearance_lug)?;
    let cone = 2.0 * d;
    let edge = CONE_EDGE_MM.max(wall_mm + CONE_MOUTH_MM);
    let (screw_zone, cone_zone) = (4.0 * d, cone + 2.0 * (d / 2.0).max(edge));
    let length = screw_zone + cone_zone;
    let reach = 4.0 * d;
    Ok(LugSize {
        thread: thread.to_string(),
        reach_mm: step(reach),
        length_mm: step(length),
        clearance_lug_mm: clearance_lug,
        insert_lug_mm: step(insert.hole_depth_mm + INSERT_FLOOR_MM.max(wall_mm)),
        screw_at_mm: [step(2.0 * d), step(-length / 2.0 + screw_zone / 2.0)],
        cone_at_mm: [step(2.0 * d), step(length / 2.0 - cone_zone / 2.0)],
        cone_width_mm: step(cone),
        cone_height_mm: step(cone_height(cone)),
        screw_length_mm,
    })
}
