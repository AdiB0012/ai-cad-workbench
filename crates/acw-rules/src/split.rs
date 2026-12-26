//! Joints for split parts (F-507): the profiles that connect two printed
//! pieces where they meet on a plane, and the numbers each kind of joint is
//! laid out with.
//!
//! A joint has two ends, one on each piece, and each end is a feature of its
//! own, as a pin's and a dovetail's are ([`crate::joint`]). The **plug** is
//! built to the layout. The **socket** that takes it grows by the fit table's
//! clearance for the call's fit class, so the gap between two printed faces,
//! or the gap the glue fills, is the printer's own (AD-04, F-501).
//!
//! Every shape is an outline in the plane of two directions, swept along the
//! third: `a` runs the way the feature points along the face, `h` along the
//! face's normal, out of the piece, and the sweep runs square to both. So
//! the geometry worker needs one operation for all of them, and receives
//! finished numbers. A cone is the one shape that is turned about the
//! face's normal instead: its outline is half of its section.
//!
//! | Shape | Plug | Socket |
//! | --- | --- | --- |
//! | tongue | a rail | the groove, wider by twice the fit, deeper by it, and longer by it at each end |
//! | v | a rail with 45 degree flanks and a blunt tip | the groove, its flanks and floor the fit away |
//! | lap | half the cut's thickness, as long as the overlap | the other piece's half, cut back by the fit |
//! | scarf | a wedge at 15 degrees with blunt tips | the wedge moved away by the fit, square to its flank |
//! | finger | a finger through the whole thickness | its slot, grown as a groove |
//! | puzzle | a rounded head on a narrower neck | the same arcs, the fit away |
//! | catch | a ridge that stands above the joint's play | its groove |
//! | tab | a strip behind the seam, for glue; it keeps the fit from the other piece's wall | none: the other piece is not cut |
//! | lug | a block beside the wall that a screw goes through | none: both pieces carry a lug |
//! | cone | a blunt cone with a 45 degree flank, which lines two faces up | the same cone, its flank and floor the fit away |
//!
//! These are agent choices from published practice (ACW-112); each constant
//! names its source, and the owner can change them.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{FitClass, FitTable};
use crate::hole::FitValue;
use crate::slope::Sloped;

/// A joint's profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Tongue,
    V,
    Lap,
    Scarf,
    Finger,
    Puzzle,
    Catch,
    Tab,
    Lug,
    Cone,
}

impl Shape {
    /// The name the feature graph and the rebuild request use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Tongue => "tongue",
            Self::V => "v",
            Self::Lap => "lap",
            Self::Scarf => "scarf",
            Self::Finger => "finger",
            Self::Puzzle => "puzzle",
            Self::Catch => "catch",
            Self::Tab => "tab",
            Self::Lug => "lug",
            Self::Cone => "cone",
        }
    }

    /// The numbers of the layout this shape takes from the call: its width,
    /// its depth, how far its point lies behind the wall's surface, and how
    /// thick its tip is.
    pub fn takes(self) -> Takes {
        let (width, depth, wall) = match self {
            Self::Tongue | Self::Lap | Self::Finger => (true, true, false),
            Self::V | Self::Scarf | Self::Puzzle | Self::Cone => (true, false, false),
            Self::Catch => (false, false, false),
            Self::Tab | Self::Lug => (true, true, true),
        };
        Takes {
            width,
            depth,
            wall,
            tip: self.tip_mm().is_some(),
        }
    }

    /// How thick the tip of the shape is when its layout does not say: two
    /// lines of a 0.4 mm nozzle and a little more. None for a shape without
    /// a tip of its own.
    pub fn tip_mm(self) -> Option<f64> {
        match self {
            Self::V => Some(V_TIP_MM),
            Self::Catch => Some(CATCH_TOP_MM),
            Self::Scarf => Some(SCARF_TIP_MM),
            _ => None,
        }
    }

    /// Whether an end of the shape's run may slope to the wall it stands on
    /// ([`SplitSize::sloped`]).
    pub fn slopes(self) -> bool {
        matches!(self, Self::Tab | Self::Lug)
    }

    /// Whether the shape is turned about the face's normal, and so has no
    /// length. Every other one is swept along its run.
    pub fn turned(self) -> bool {
        self == Self::Cone
    }

    /// Whether the shape has a socket. A tab and a lug stand beside the
    /// wall, so the other piece is not cut.
    pub fn has_socket(self) -> bool {
        !matches!(self, Self::Tab | Self::Lug)
    }

    /// Whether the shape runs through the whole cut, so its plug is trimmed
    /// to the outline of the face it stands on and its socket runs out of
    /// the piece.
    pub fn runs_through(self) -> bool {
        matches!(
            self,
            Self::V | Self::Lap | Self::Scarf | Self::Finger | Self::Puzzle
        )
    }

    /// Whether this end takes its clearance from the fit table: a socket
    /// does, a tab keeps it from the other piece's wall, and a catch's ridge
    /// has to stand above the play it leaves.
    pub fn takes_fit(self, end: End) -> bool {
        end == End::Socket || matches!(self, Self::Tab | Self::Catch)
    }
}

/// The faces one point of a joint's end makes, by the roles that name them.
/// `start` and `end`, at the ends of its run, and a plug's `outer`, where it
/// is trimmed to its face's outline, are there where the end stops inside
/// the piece, or is trimmed. A cone's `outer` is its flank.
pub fn roles(shape: Shape, end: End) -> &'static [&'static str] {
    let socket = end == End::Socket;
    match shape {
        Shape::Tongue | Shape::Catch if socket => {
            &["side[front]", "side[back]", "floor", "start", "end"]
        }
        Shape::Tongue | Shape::Catch => &["side[front]", "side[back]", "top", "start", "end"],
        Shape::V | Shape::Finger if socket => {
            &["side[front]", "side[back]", "floor", "start", "end"]
        }
        Shape::Puzzle if socket => &[
            "side[front]",
            "side[back]",
            "floor",
            "chamfer",
            "start",
            "end",
        ],
        Shape::V | Shape::Finger | Shape::Puzzle => {
            &["side[front]", "side[back]", "top", "outer", "start", "end"]
        }
        Shape::Lap | Shape::Scarf if socket => &["side[back]", "floor", "start", "end"],
        Shape::Lap | Shape::Scarf => &["side[back]", "top", "outer", "start", "end"],
        Shape::Tab => &["side[front]", "side[back]", "top", "bottom", "start", "end"],
        Shape::Lug => &["side[front]", "top", "bottom", "start", "end"],
        Shape::Cone if socket => &["wall", "floor"],
        Shape::Cone => &["outer", "top"],
    }
}

/// Which of the layout's numbers a shape takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Takes {
    pub width: bool,
    pub depth: bool,
    pub wall: bool,
    /// Never needed: a shape that takes one has its own ([`Shape::tip_mm`]).
    pub tip: bool,
}

/// Which end of the joint a feature builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    /// The end that stands out of its piece, built to the layout.
    Plug,
    /// The end the plug goes into, cut out of its piece.
    Socket,
}

/// The layout of one end, in mm. Both ends of a joint take the same one.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Layout {
    /// Along the way the feature points: a tongue's, a finger's or a V's
    /// width at the face, the thickness of the cut a lap or a scarf goes
    /// through, a puzzle head's neck, a tab's thickness, how far a lug
    /// stands out of the wall, or a cone's diameter at the face.
    pub width_mm: Option<f64>,
    /// Along the face's normal: a tongue's or a finger's height, how far a
    /// lap or a tab reaches over the other piece, or how thick a lug is.
    pub depth_mm: Option<f64>,
    /// How far a tab's or a lug's point lies behind the surface of the wall
    /// it stands on.
    pub wall_mm: Option<f64>,
    /// How thick the tip of a V, a scarf or a catch is, where a wide nozzle
    /// needs more than [`Shape::tip_mm`].
    pub tip_mm: Option<f64>,
}

/// One corner of an outline: the edge from here to the next corner is a
/// straight line, or an arc through `via`, and it sweeps the face `role`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Corner {
    /// Where it lies: the way the feature points, and out of the face.
    pub at_mm: [f64; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_mm: Option<[f64; 2]>,
    /// The face's role in its name, or None for a face that lies inside the
    /// piece or outside its outline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

/// The numbers of one end of a joint for split parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitSize {
    pub shape: Shape,
    pub end: End,
    pub fit: FitClass,
    /// The closed outline the worker sweeps, or turns about the face's
    /// normal through its point.
    pub outline: Vec<Corner>,
    /// How far the sweep runs past each end of the run.
    pub extend_mm: f64,
    /// Whether the plug is cut to the outline of the face it stands on.
    pub trim: bool,
    /// The size at the face, along the way the feature points.
    pub width_mm: f64,
    /// How far it stands out of the face, or how deep it is cut.
    pub depth_mm: f64,
    /// A tab's distance from the other piece's wall.
    pub gap_mm: Option<f64>,
    /// The values of the fit table the numbers use.
    pub uses: Vec<FitValue>,
}

impl SplitSize {
    /// How an end of the run of a tab or a lug that stands on a wall
    /// `wall_mm` past its point slopes, so that it prints when that end is
    /// the lower one. None for every other shape.
    pub fn sloped(&self, wall_mm: f64) -> Option<Sloped> {
        let most = |axis: usize| {
            let places = self.outline.iter().map(|c| c.at_mm[axis]);
            places.fold(0.0, f64::max)
        };
        match self.shape {
            Shape::Lug => Some(Sloped::lug(wall_mm, most(0) - wall_mm)),
            Shape::Tab => Some(Sloped::tab(wall_mm, most(0), most(1))),
            _ => None,
        }
    }
}

/// How far a shape that runs through the cut is drawn past its outline, so
/// that no two faces lie on each other by accident. A plug is trimmed back.
pub const PAST_MM: f64 = 1.0;

/// A scarf's angle to the direction the pieces are pulled apart in: the
/// flat end of the 15 to 45 degrees a guide to glued joints gives
/// (<https://bestadhesive.com>, read 2026-12-23). In glued FDM bars cut at
/// 13.9, 28.9 and 90 degrees, a longer bond spread the load better
/// (<https://doi.org/10.3390/jmmp9040115>).
pub const SCARF_DEG: f64 = 15.0;

/// How thick a scarf's tips are left. A sharp tip is thinner than one line;
/// 1.1 mm is two lines of a 0.4 mm nozzle and a little more, and the other
/// piece's tip keeps two after the gap, so neither is a thin wall when the
/// pieces stand on their side (F-504). A wider nozzle, or a wider gap, needs
/// a thicker tip ([`kind::scarf_tip_mm`]).
pub const SCARF_TIP_MM: f64 = 1.1;

/// A puzzle head's locking angle: how far its arcs undercut. It must stay
/// under 60 degrees, where the neck closes. Of the printed jigsaw joints
/// Malik, Mirkhalaf and Barthelat pulled apart, the greased ones held most
/// at 35 degrees, and dry ones broke rather than slid out from 20 on
/// ("Bio-inspired jigsaw-like interlocking sutures", JMPS 102, 2017). The
/// pieces of a cut drop in from the side, so none has to slide out.
pub const PUZZLE_DEG: f64 = 35.0;

/// The flat at a V's tip: two lines of 0.42 mm, a 0.4 mm nozzle's, and a
/// little more. A wider nozzle needs a wider one ([`kind::tip_mm`]).
pub const V_TIP_MM: f64 = 0.9;

/// How much of a cone's diameter at the face its height is: with a flank at
/// 45 degrees that leaves a tip a third of it wide, which is five lines of a
/// 0.4 mm nozzle on an M3 flange.
///
/// A cone lines two printed faces up where a pin would hang in the air. Its
/// flank leans 45 degrees where the face stands upright, the most an overhang
/// may (`printability.toml`, after Prusa), as a V's does. Chamfered pins and
/// holes are the published cure: that "allows the object to be printed in a
/// different orientations without compromising the fit", and "makes the
/// features less brittle" (Slant 3D's advice in Hackaday, "Alternatives To
/// Pins And Holes For 3D Printed Assemblies",
/// <https://hackaday.com/2023/04/29/alternatives-to-pins-and-holes-for-3d-printed-assemblies>,
/// read 2026-12-25).
pub const CONE_HEIGHT_PER_WIDTH: f64 = 1.0 / 3.0;

/// The interference a catch's ridge has beyond the joint's play: the middle
/// of the 0.05 to 0.15 mm a printed press fit holds with; beyond 0.2 mm
/// parts split (QIDI, "How to 3D Print Interlocking Parts and Assemblies",
/// <https://qidi3d.com/en-br/blogs/news/how-to-3d-print-interlocking-parts-and-assemblies>,
/// read 2026-12-23).
pub const CATCH_INTERFERENCE_MM: f64 = 0.1;

/// The flat on a catch's ridge: as wide as a V's.
pub const CATCH_TOP_MM: f64 = V_TIP_MM;

/// One end of a joint of `shape`, laid out by `layout`, with the fit `fit`.
/// A socket, a tab and a catch need `table`; the other plugs do not.
pub fn split(
    shape: Shape,
    end: End,
    layout: Layout,
    fit: FitClass,
    table: Option<&FitTable>,
) -> Result<SplitSize, Error> {
    if end == End::Socket && !shape.has_socket() {
        return Err(refused(format!(
            "a {} has no socket: it stands beside the wall, and the other piece is not cut",
            shape.name()
        )));
    }
    let clearance = if shape.takes_fit(end) {
        let table = table.ok_or_else(|| Error::NoFitTable {
            what: match shape {
                Shape::Tab => "a glue tab's gap".into(),
                Shape::Catch => "a catch".into(),
                _ => format!("the socket of a {}", shape.name()),
            },
        })?;
        table.clearance_mm(fit)
    } else {
        0.0
    };
    let takes = shape.takes();
    let number = |taken: bool, given: Option<f64>, name: &str| match (taken, given) {
        (true, None) => Err(refused(format!("a {} needs a {name}", shape.name()))),
        (true, Some(mm)) if !(mm.is_finite() && mm > 0.0) => Err(refused(format!(
            "a {}'s {name} must be above zero",
            shape.name()
        ))),
        (false, Some(_)) => Err(refused(format!(
            "a {} takes no {name}: the rules engine decides it",
            shape.name()
        ))),
        (_, given) => Ok(given.unwrap_or(0.0)),
    };
    let width = number(takes.width, layout.width_mm, "width")?;
    let depth = number(takes.depth, layout.depth_mm, "depth")?;
    let wall = number(takes.wall, layout.wall_mm, "wall")?;
    let tip = match layout.tip_mm {
        None => shape.tip_mm().unwrap_or_default(),
        given => number(takes.tip, given, "tip")?,
    };
    let socket = end == End::Socket;
    let c = clearance;
    // The far side of a plug is its top, and of a socket its floor.
    let far = if socket { "floor" } else { "top" };
    let mut gap_mm = None;
    let (outline, width_mm, depth_mm) = match shape {
        Shape::Tongue | Shape::Finger => {
            let half = width / 2.0 + if socket { c } else { 0.0 };
            let deep = depth + if socket { c } else { 0.0 };
            let outline = vec![
                line(-half, 0.0, None),
                line(half, 0.0, Some("side[front]")),
                line(half, deep, Some(far)),
                line(-half, deep, Some("side[back]")),
            ];
            (outline, 2.0 * half, deep)
        }
        Shape::V => {
            let height = v_height(width, tip)?;
            // The flanks move out by c, square to themselves, so they meet
            // the face c x sqrt(2) further out. Both sizes are rounded
            // before the tip is taken from them, so a flank leans 45 degrees
            // and not a hair more, which the overhang check would list.
            let half = step(width / 2.0 + if socket { c * 2f64.sqrt() } else { 0.0 });
            let deep = step(height + if socket { c } else { 0.0 });
            let far_half = half - deep;
            let outline = vec![
                line(-half, 0.0, None),
                line(half, 0.0, Some("side[front]")),
                line(far_half, deep, Some(far)),
                line(-far_half, deep, Some("side[back]")),
            ];
            (outline, 2.0 * half, deep)
        }
        Shape::Lap => {
            let inner = if socket { -c } else { 0.0 };
            let deep = depth + if socket { c } else { 0.0 };
            let open = width / 2.0 + PAST_MM;
            let outline = vec![
                line(inner, 0.0, None),
                line(open, 0.0, None),
                line(open, deep, Some(far)),
                line(inner, deep, Some("side[back]")),
            ];
            (outline, width / 2.0 - inner, deep)
        }
        Shape::Scarf => {
            let length = scarf_length(width, tip)?;
            let slope = SCARF_DEG.to_radians();
            let near = -(width / 2.0 - tip);
            // The flank moves out by c, square to itself.
            let shift = if socket { c / slope.cos() } else { 0.0 };
            let deep = length + if socket { c } else { 0.0 };
            let open = width / 2.0 + PAST_MM;
            let foot = near - shift;
            let outline = vec![
                line(foot, 0.0, None),
                line(open, 0.0, None),
                line(open, deep, Some(far)),
                line(foot + deep * slope.tan(), deep, Some("side[back]")),
            ];
            (outline, width / 2.0 - foot, deep)
        }
        Shape::Puzzle => puzzle(width, socket, c)?,
        Shape::Catch => {
            let height = catch_height(c);
            // Its flanks lie at 45 degrees, as a V's do.
            let open = if socket { c * 2f64.sqrt() } else { 0.0 };
            let half = step(height + tip / 2.0 + open);
            let deep = step(height + if socket { c } else { 0.0 });
            let outline = vec![
                line(-half, 0.0, None),
                line(half, 0.0, Some("side[front]")),
                line(half - deep, deep, Some(far)),
                line(deep - half, deep, Some("side[back]")),
            ];
            (outline, 2.0 * half, deep)
        }
        Shape::Tab => {
            gap_mm = Some(step(c));
            let near = wall + c;
            let outer = near + width;
            let outline = vec![
                line(0.0, -depth, None),
                line(0.0, 0.0, None),
                line(near, 0.0, Some("side[back]")),
                line(near, depth, Some("top")),
                line(outer, depth, Some("side[front]")),
                line(outer, -depth, Some("bottom")),
            ];
            (outline, width, depth)
        }
        Shape::Cone => {
            // As a V's, its flank moves out by c, square to itself.
            let base = step(width / 2.0 + if socket { c * 2f64.sqrt() } else { 0.0 });
            let deep = step(cone_height(width) + if socket { c } else { 0.0 });
            let side = if socket { "wall" } else { "outer" };
            let outline = vec![
                line(0.0, 0.0, None),
                line(base, 0.0, Some(side)),
                line(base - deep, deep, Some(far)),
                line(0.0, deep, None),
            ];
            (outline, 2.0 * base, deep)
        }
        Shape::Lug => {
            let outer = wall + width;
            let outline = vec![
                line(0.0, -depth, None),
                line(0.0, 0.0, Some("top")),
                line(outer, 0.0, Some("side[front]")),
                line(outer, -depth, Some("bottom")),
            ];
            (outline, width, depth)
        }
    };
    let extend_mm = if shape.runs_through() {
        PAST_MM
    } else if socket && !shape.turned() {
        step(c)
    } else {
        0.0
    };
    Ok(SplitSize {
        shape,
        end,
        fit,
        outline: outline.into_iter().map(Corner::kept).collect(),
        extend_mm,
        trim: !socket && shape.runs_through(),
        width_mm: step(width_mm),
        depth_mm: step(depth_mm),
        gap_mm,
        uses: if shape.takes_fit(end) {
            vec![fit.into()]
        } else {
            Vec::new()
        },
    })
}

impl Corner {
    /// With its places kept to the micrometre, as every size is.
    fn kept(mut self) -> Self {
        self.at_mm = self.at_mm.map(step);
        self.via_mm = self.via_mm.map(|via| via.map(step));
        self
    }
}

fn line(a: f64, h: f64, role: Option<&str>) -> Corner {
    Corner {
        at_mm: [a, h],
        via_mm: None,
        role: role.map(str::to_string),
    }
}

fn refused(message: String) -> Error {
    Error::Joint { message }
}

/// How high a V of `width_mm` at the face stands, with its flanks at 45
/// degrees and its tip `tip_mm` wide.
pub fn v_height(width_mm: f64, tip_mm: f64) -> Result<f64, Error> {
    let height = (width_mm - tip_mm) / 2.0;
    if height <= 0.0 {
        return Err(refused(format!(
            "a V's tip is {} mm wide, so its width must be more than that, not {} mm",
            step(tip_mm),
            step(width_mm)
        )));
    }
    Ok(height)
}

/// How far a catch's ridge stands out: past the play of its joint, whose
/// flanks at 60 degrees let the pieces part by c / cos(60) before they touch.
fn catch_height(clearance_mm: f64) -> f64 {
    let flank = crate::joint::DOVETAIL_FLANK_DEG.to_radians();
    clearance_mm / flank.cos() + CATCH_INTERFERENCE_MM
}

/// How far a cone of `width_mm` at the face stands out of it.
pub fn cone_height(width_mm: f64) -> f64 {
    width_mm * CONE_HEIGHT_PER_WIDTH
}

/// How long a scarf through a cut `thickness_mm` thick is: at
/// [`SCARF_DEG`], between two tips `tip_mm` thick.
pub fn scarf_length(thickness_mm: f64, tip_mm: f64) -> Result<f64, Error> {
    let rise = thickness_mm - 2.0 * tip_mm;
    if rise <= 0.0 {
        return Err(refused(format!(
            "a scarf keeps tips of {} mm on both pieces, so the cut must be thicker than {} mm, \
             not {} mm",
            step(tip_mm),
            step(2.0 * tip_mm),
            step(thickness_mm)
        )));
    }
    Ok(rise / SCARF_DEG.to_radians().tan())
}

/// The radius of the arcs of a puzzle head whose neck is `neck_mm` wide.
/// The head and the two hollows beside its neck are arcs of the same
/// radius; the lines between their centres lean [`PUZZLE_DEG`].
fn puzzle_radius(neck_mm: f64) -> f64 {
    neck_mm / (2.0 * (2.0 * PUZZLE_DEG.to_radians().cos() - 1.0))
}

/// How wide a puzzle head with a neck of `neck_mm` is at its widest, and how
/// wide its foot is at the face.
pub fn puzzle_widths(neck_mm: f64) -> (f64, f64) {
    let r = puzzle_radius(neck_mm);
    (2.0 * r, 4.0 * r * PUZZLE_DEG.to_radians().cos())
}

/// How far a puzzle head with a neck of `neck_mm` stands out of its face.
pub fn puzzle_height(neck_mm: f64) -> f64 {
    2.0 * puzzle_radius(neck_mm) * (1.0 + PUZZLE_DEG.to_radians().sin())
}

/// A puzzle head's outline: two hollows of radius r, which start flat on the
/// face, and the head's arc between them. A socket's arcs have the same
/// centres and lie `c` further out.
fn puzzle(neck_mm: f64, socket: bool, c: f64) -> Result<(Vec<Corner>, f64, f64), Error> {
    let r = puzzle_radius(neck_mm);
    let c = if socket { c } else { 0.0 };
    if r - c < 0.5 {
        return Err(refused(format!(
            "a puzzle head with a neck of {} mm is too small for the gap of {} mm; make it wider",
            step(neck_mm),
            step(c)
        )));
    }
    let lock = PUZZLE_DEG.to_radians();
    let (hollow_a, hollow_h) = (2.0 * r * lock.cos(), r);
    let head_h = r + 2.0 * r * lock.sin();
    // The arcs meet on the line between their centres.
    let meet = [
        hollow_a - (r - c) * lock.cos(),
        hollow_h + (r - c) * lock.sin(),
    ];
    // Half way round the hollow, from straight down to that line.
    let turn = (270.0 + 180.0 - PUZZLE_DEG) / 2.0;
    let mid = [
        hollow_a + (r - c) * turn.to_radians().cos(),
        hollow_h + (r - c) * turn.to_radians().sin(),
    ];
    let top = head_h + r + c;
    let far = if socket { "floor" } else { "top" };
    let arc = |at: [f64; 2], via: [f64; 2], role: &str| Corner {
        at_mm: at,
        via_mm: Some(via),
        role: Some(role.to_string()),
    };
    let foot = [hollow_a, hollow_h - (r - c)];
    let mut outline = Vec::new();
    if socket {
        // The socket's hollows end the fit above the face; a chamfer opens
        // its mouth from there, the fit wider than the plug's foot.
        outline.push(line(-(hollow_a + c), 0.0, None));
        outline.push(line(hollow_a + c, 0.0, Some("chamfer")));
    } else {
        outline.push(line(-hollow_a, 0.0, None));
    }
    outline.push(arc(foot, mid, "side[front]"));
    outline.push(arc(meet, [0.0, top], far));
    outline.push(arc([-meet[0], meet[1]], [-mid[0], mid[1]], "side[back]"));
    if socket {
        outline.push(line(-foot[0], foot[1], Some("chamfer")));
    }
    Ok((outline, 2.0 * (hollow_a + c), top))
}

/// `mm` kept to the micrometre, as hole sizes are.
fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

pub mod kind;

#[cfg(test)]
mod tests;
