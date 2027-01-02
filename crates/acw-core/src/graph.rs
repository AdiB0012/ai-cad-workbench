//! A part's feature graph, `parts/<part>.feat.json`, schema version 1
//! (Appendix B; F-101, D-03, D-04).
//!
//! These types hold the file as written: quantities are expression strings
//! with units, references are names. The core resolves both before anything
//! reaches a worker ([`crate::rebuild`]). Unknown keys are refused, so a typo
//! in a file never silently drops an input.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::interface::Side;
use crate::mirrored::Mirrored;
use crate::pieces::{PieceOf, Side as CutSide, Split};

pub use acw_rules::fit::FitClass;
pub use acw_rules::hole::FitValue;
pub use acw_rules::joint::{DovetailEnd, PinEnd};
pub use acw_rules::lettering::{TextAlign, TextStyle};
pub use acw_rules::orientation::{Axis, Up};
pub use acw_rules::slope::RunEnd;
pub use acw_rules::snap::{SnapEnd, SnapUse};
pub use acw_rules::split::{End as SplitEnd, Shape as SplitShape};

/// The schema version this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The body a feature works on when it names none.
pub const MAIN_BODY: &str = "main";

/// An expression with units, such as `"6 mm"` or `"floor_t + 2 mm"`.
pub type Quantity = String;

/// A point in a sketch frame: two lengths.
pub type Point = [Quantity; 2];

/// One part's feature graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartGraph {
    pub schema_version: u32,
    pub part: String,
    /// What the user calls the part (D-03). Absent: it is called after its
    /// id ([`crate::display`]). No geometry comes from it, so one that is no
    /// text counts as absent rather than stopping the rebuild.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "text_or_none"
    )]
    pub name: Option<String>,
    /// A manufacturing target that overrides the project default (F-800).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// How the part lies on the plate when it prints (F-506). Absent: as
    /// modeled, its +Z up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    /// The print warnings the user accepted (F-900). No geometry comes from
    /// them, so an entry that does not read is left out rather than
    /// stopping the rebuild.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "those_that_read"
    )]
    pub accepted: Vec<Accepted>,
    /// Whether the part is bought, such as a steel rod: it stands in the
    /// model, and nobody prints it ([`crate::ProjectState::is_bought`]). No
    /// geometry comes from it, so what is no yes or no counts as absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "flag_or_none"
    )]
    pub bought: Option<bool>,
    /// Whether the user prints the part with supports
    /// ([`crate::ProjectState::prints_with_supports`]). No geometry comes from
    /// it, so what is no yes or no counts as absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "flag_or_none"
    )]
    pub supports: Option<bool>,
    /// The part it is the mirror image of. Its bodies, aliases and features
    /// are that part's ([`crate::mirrored`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirrored: Option<Mirrored>,
    /// Where the part is cut into the pieces it is printed in
    /// ([`crate::pieces`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<Split>,
    /// Which piece of another part it is. Its first features are that part's
    /// ([`crate::pieces`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<PieceOf>,
    pub bodies: Vec<String>,
    /// Short names that point at a face name, such as `top`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aliases: BTreeMap<String, String>,
    pub features: Vec<Feature>,
}

/// How a part lies on the plate when it prints (Appendix B, section 2;
/// F-506). It turns nothing in the model: the checks and the exports turn
/// the finished part.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Orientation {
    /// The flat face that lies on the plate, by its name, not by an alias.
    /// At most one of `face` and `up`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// The direction of the model that points up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Up>,
    /// The axis of the model the part is mainly loaded along, for the
    /// score. Absent: its shape suggests one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub load: Option<Axis>,
}

/// A print warning the user accepted (Appendix B, section 2; F-900). It
/// changes nothing in the model. The core only keeps it: whether it still
/// covers what a check finds is decided where the checks run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accepted {
    /// The check that warned, by its name.
    pub check: String,
    /// The target it warned for, by its name in `targets.lock`.
    pub target: String,
    /// Why the user accepts it, in their own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What the check had found: the fields of its result, such as the
    /// faces and the measured value.
    pub found: Map<String, Value>,
    /// Which part a check of the box alone saw: its version and how it lay.
    /// The box is no sign of the outline in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
}

impl Accepted {
    /// The entries of a graph's `accepted` that read.
    pub fn those_in(listed: &Value) -> Vec<Self> {
        let entries = listed.as_array().into_iter().flatten();
        entries.filter_map(|e| Self::deserialize(e).ok()).collect()
    }
}

fn those_that_read<'de, D: Deserializer<'de>>(listed: D) -> Result<Vec<Accepted>, D::Error> {
    Ok(Accepted::those_in(&Value::deserialize(listed)?))
}

/// Reads a name, or none where the file holds something else.
fn text_or_none<'de, D: Deserializer<'de>>(name: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(name)? {
        Value::String(name) => Some(name),
        _ => None,
    })
}

/// Reads a yes or a no, or none where the file holds something else.
fn flag_or_none<'de, D: Deserializer<'de>>(flag: D) -> Result<Option<bool>, D::Error> {
    Ok(Value::deserialize(flag)?.as_bool())
}

/// The fields every feature has (Appendix B, 4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Common<'a> {
    pub id: &'a str,
    pub intent: &'a str,
    pub suppressed: bool,
    pub body: &'a str,
}

/// Declares one feature type's struct: the common fields, then its own.
macro_rules! feature_type {
    ($(#[$meta:meta])* $name:ident { $($(#[$fmeta:meta])* pub $field:ident : $ty:ty,)* }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $name {
            pub id: String,
            /// The id of the feature's record in `intent.jsonl` (F-207).
            pub intent: String,
            /// What the user calls the feature (D-03), as for a part.
            #[serde(
                default,
                skip_serializing_if = "Option::is_none",
                deserialize_with = "text_or_none"
            )]
            pub name: Option<String>,
            /// `true` leaves the feature out of the rebuild (F-107).
            #[serde(default, skip_serializing_if = "is_false")]
            pub suppressed: bool,
            /// The body the feature works on; `main` when absent.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            pub body: Option<String>,
            $($(#[$fmeta])* pub $field: $ty,)*
        }
    };
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One feature, by its `type` (Appendix B, 4.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Feature {
    Sketch(Sketch),
    Extrude(Extrude),
    Revolve(Revolve),
    Loft(Loft),
    Sweep(Sweep),
    Fillet(Fillet),
    Chamfer(Chamfer),
    Shell(Shell),
    Boolean(Boolean),
    Pattern(Pattern),
    Mirror(Mirror),
    Hole(Hole),
    StandardPart(StandardPart),
    Component(Component),
    Import(Import),
    Pin(Pin),
    AlignmentPin(AlignmentPin),
    Dovetail(Dovetail),
    SnapFit(SnapFit),
    SplitJoint(SplitJoint),
    Text(Text),
    Gear(Gear),
    MirrorImage(MirrorImage),
    CutPiece(CutPiece),
}

impl Feature {
    /// The feature type as the file writes it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Sketch(_) => "sketch",
            Self::Extrude(_) => "extrude",
            Self::Revolve(_) => "revolve",
            Self::Loft(_) => "loft",
            Self::Sweep(_) => "sweep",
            Self::Fillet(_) => "fillet",
            Self::Chamfer(_) => "chamfer",
            Self::Shell(_) => "shell",
            Self::Boolean(_) => "boolean",
            Self::Pattern(_) => "pattern",
            Self::Mirror(_) => "mirror",
            Self::Hole(_) => "hole",
            Self::StandardPart(_) => "standard_part",
            Self::Component(_) => "component",
            Self::Import(_) => "import",
            Self::Pin(_) => "pin",
            Self::AlignmentPin(_) => "alignment_pin",
            Self::Dovetail(_) => "dovetail",
            Self::SnapFit(_) => "snap_fit",
            Self::SplitJoint(_) => "split_joint",
            Self::Text(_) => "text",
            Self::Gear(_) => "gear",
            Self::MirrorImage(_) => "mirror_image",
            Self::CutPiece(_) => "cut_piece",
        }
    }

    /// The fields every feature has.
    pub fn common(&self) -> Common<'_> {
        macro_rules! common {
            ($f:expr) => {
                Common {
                    id: &$f.id,
                    intent: &$f.intent,
                    suppressed: $f.suppressed,
                    body: $f.body.as_deref().unwrap_or(MAIN_BODY),
                }
            };
        }
        match self {
            Self::Sketch(f) => common!(f),
            Self::Extrude(f) => common!(f),
            Self::Revolve(f) => common!(f),
            Self::Loft(f) => common!(f),
            Self::Sweep(f) => common!(f),
            Self::Fillet(f) => common!(f),
            Self::Chamfer(f) => common!(f),
            Self::Shell(f) => common!(f),
            Self::Boolean(f) => common!(f),
            Self::Pattern(f) => common!(f),
            Self::Mirror(f) => common!(f),
            Self::Hole(f) => common!(f),
            Self::StandardPart(f) => common!(f),
            Self::Component(f) => common!(f),
            Self::Import(f) => common!(f),
            Self::Pin(f) => common!(f),
            Self::AlignmentPin(f) => common!(f),
            Self::Dovetail(f) => common!(f),
            Self::SnapFit(f) => common!(f),
            Self::SplitJoint(f) => common!(f),
            Self::Text(f) => common!(f),
            Self::Gear(f) => common!(f),
            Self::MirrorImage(f) => common!(f),
            Self::CutPiece(f) => common!(f),
        }
    }
}

/// `new` makes a body; the others change one an earlier feature made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    New,
    Add,
    Cut,
    Intersect,
}

/// Whether a reference expects one face or edge, or every piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    #[default]
    One,
    All,
}

/// `{"face": "floor.end"}` (Appendix B, 5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceRef {
    pub face: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

/// The edge two named faces share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeRef {
    pub edge: [String; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

/// An edge reference with an id that names the faces made from it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedEdgeRef {
    pub id: String,
    pub edge: [String; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BasePlane {
    #[serde(rename = "XY")]
    Xy,
    #[serde(rename = "XZ")]
    Xz,
    #[serde(rename = "YZ")]
    Yz,
}

/// A base plane with an optional offset along its normal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasePlaneRef {
    pub plane: BasePlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Quantity>,
}

/// A plane something stands on or is mirrored in: a base plane or a planar
/// face. A sketch's may also be tilted ([`SketchOn`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PlaneRef {
    Base(BasePlaneRef),
    Face(FaceRef),
}

/// The plane a sketch lies on: a base plane, which may be tilted, or a
/// planar face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SketchOn {
    Base(SketchPlane),
    Face(FaceRef),
}

/// A base plane, moved along its normal by `offset` and then turned by
/// `tilt` (Appendix B, 4.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchPlane {
    pub plane: BasePlane,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<Tilt>,
}

/// A turn of a sketch's plane about a line in it, as of a door on its hinge:
/// what the sketch draws on that line stays where it is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tilt {
    /// The axis the hinge runs along: one of the two in the plane.
    pub about: BaseAxis,
    /// Right-handed about that axis.
    pub angle: Quantity,
    /// Where the hinge crosses the other axis in the plane; at the part's
    /// origin when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge: Option<Quantity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseAxis {
    X,
    Y,
    Z,
}

/// An axis with a sense (Appendix B, 5.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AxisRef {
    Base(BaseAxisRef),
    Edge(EdgeAxisRef),
    SketchLine(SketchLineRef),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseAxisRef {
    pub axis: BaseAxis,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EdgeAxisRef {
    pub edge: [String; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
}

/// `{"sketch_line": "outline.e_axis"}`: a sketch line, from `from` to `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchLineRef {
    pub sketch_line: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reverse: bool,
}

/// A reference to the skeleton, an interface, a component of the part or one
/// that stands in the project by itself (Appendix B, 5.3). A hole may go at a
/// component's points or an interface's, and a pin at an interface's. The
/// skeleton is reserved: the file may hold one, and the core refuses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum CrossPartRef {
    Skeleton { skeleton: String },
    Interface(InterfaceRef),
    Component { component: String, item: String },
    Placed(PlacedRef),
}

/// `{"placed": "motor", "item": "mount.holes"}`: the points of the component
/// that stands in the project at the place `motor` ([`crate::carried`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedRef {
    pub placed: String,
    pub item: String,
}

/// `{"interface": "mount", "item": "hole_points", "side": "base"}`: what an
/// interface has for one of its sides (F-118).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InterfaceRef {
    pub interface: String,
    /// [`crate::interface::HOLE_POINTS`].
    pub item: String,
    pub side: Side,
}

/// One sketch entity with its id (Appendix B, 4.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Entity {
    Line(LineEntity),
    Arc(ArcEntity),
    Circle(CircleEntity),
    Point(PointEntity),
    Rect(RectEntity),
    Slot(SlotEntity),
    Polygon(PolygonEntity),
    Spline(SplineEntity),
    Wing(WingEntity),
    Outline(OutlineEntity),
    Drawing(DrawingEntity),
}

impl Entity {
    pub fn id(&self) -> &str {
        match self {
            Self::Line(e) => &e.id,
            Self::Arc(e) => &e.id,
            Self::Circle(e) => &e.id,
            Self::Point(e) => &e.id,
            Self::Rect(e) => &e.id,
            Self::Slot(e) => &e.id,
            Self::Polygon(e) => &e.id,
            Self::Spline(e) => &e.id,
            Self::Wing(e) => &e.id,
            Self::Outline(e) => &e.id,
            Self::Drawing(e) => &e.id,
        }
    }
}

/// The closed outlines of an SVG or DXF file, such as a logo (F-701). The
/// sketch says in `drawn_over` which file they came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawingEntity {
    pub id: String,
    pub drawing: Drawing,
}

/// Outlines as they were read from a file, and where they lie. They are kept
/// here and not read again, so the part is the same whether or not the file is
/// there ([`crate::drawing`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    /// The middle of the box round all outlines.
    pub centre: Point,
    /// How wide that box is before it is turned. The height follows.
    pub width: Quantity,
    /// The turn from the first axis toward the second; none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
    /// How wide and how high the box is in the file's own units.
    pub size: [f64; 2],
    /// Each outline in the file's own units, about the middle of the box:
    /// `M x y`, then `L x y` for a line and `A mx my x y` for an arc over a
    /// point to its end; or `O x y d` for a circle.
    pub loops: Vec<String>,
}

/// The outline an interface has, where it lies in the part (F-118). Its
/// sides are named like a rect's, and a round one like a circle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineEntity {
    pub id: String,
    pub outline: OutlineRef,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineRef {
    pub interface: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineEntity {
    pub id: String,
    pub line: Line,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub from: Point,
    pub to: Point,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArcEntity {
    pub id: String,
    pub arc: Arc,
}

/// A circular arc through three points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arc {
    pub from: Point,
    pub through: Point,
    pub to: Point,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CircleEntity {
    pub id: String,
    pub circle: Circle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Circle {
    pub centre: Point,
    /// The diameter.
    pub d: Quantity,
    /// Flat sides in place of a stretch of the circle ([`Roof`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roof: Option<Roof>,
}

/// How a round hole that lies on its side closes over as it prints (F-505).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofShape {
    /// Two flat sides that meet in an edge.
    Teardrop,
    /// The same sides, cut off level at the height of the circle.
    Flat,
}

/// A roof in place of a hole's round top, so that it prints without support
/// (F-505). The hole keeps its size where it is round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roof {
    pub shape: RoofShape,
    /// Where the roof points, the way up as the part prints: an angle from
    /// the frame's first axis toward its second.
    pub toward: Quantity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointEntity {
    pub id: String,
    pub point: PointAt,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointAt {
    pub at: Point,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RectEntity {
    pub id: String,
    pub rect: Rect,
}

/// A rectangle around its centre, with sharp or round corners. The core
/// works out its lines and arcs ([`crate::shape`]), as for a slot and a
/// polygon.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub centre: Point,
    /// Along the sketch's first axis, turned by `angle`.
    pub length: Quantity,
    /// Across the length.
    pub width: Quantity,
    /// Absent: sharp corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<Quantity>,
    /// The turn from the first axis toward the second; none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotEntity {
    pub id: String,
    pub slot: Slot,
}

/// A straight slot with round ends, given in exactly one of two ways: by its
/// middle, its length and its turn, or by the centres of its two ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// The middle of the slot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre: Option<Point>,
    /// From the centre of one round end to that of the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between_centres: Option<Quantity>,
    /// The turn of its run from the first axis toward the second. A slot
    /// between two points has none: its ends say which way it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
    /// The centre of its round end `west`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Point>,
    /// The centre of its round end `east`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<Point>,
    pub width: Quantity,
}

/// How a slot is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlotRun<'a> {
    Around {
        centre: &'a Point,
        between_centres: &'a Quantity,
        angle: Option<&'a Quantity>,
    },
    Between {
        from: &'a Point,
        to: &'a Point,
    },
}

impl Slot {
    /// The way the slot is given, or `None` when a field is missing or it
    /// mixes the two.
    pub fn run(&self) -> Option<SlotRun<'_>> {
        match self {
            Self {
                centre: Some(centre),
                between_centres: Some(between_centres),
                angle,
                from: None,
                to: None,
                ..
            } => Some(SlotRun::Around {
                centre,
                between_centres,
                angle: angle.as_ref(),
            }),
            Self {
                centre: None,
                between_centres: None,
                angle: None,
                from: Some(from),
                to: Some(to),
                ..
            } => Some(SlotRun::Between { from, to }),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolygonEntity {
    pub id: String,
    pub polygon: Polygon,
}

/// A regular polygon, by exactly one of its two widths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Polygon {
    pub centre: Point,
    pub sides: Count,
    /// The diameter of the circle inside it, which touches every side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across_flats: Option<Quantity>,
    /// The diameter of the circle through its corners.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across_corners: Option<Quantity>,
    /// The turn of its first corner from the first axis toward the second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SplineEntity {
    pub id: String,
    pub spline: Spline,
}

/// A smooth curve through points. The core works it out ([`crate::spline`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spline {
    pub points: Vec<Point>,
    /// Whether it runs on from the last point to the first.
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    /// The way it leaves its first point, from the first axis toward the
    /// second. Absent: as the points near it say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle: Option<Quantity>,
    /// The way it runs on at its last point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle: Option<Quantity>,
    /// The ends that carry on the line or the arc they meet, without a kink.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth: Option<Smooth>,
}

/// The ends of a spline that carry on what they meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Smooth {
    Start,
    End,
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WingEntity {
    pub id: String,
    pub wing: Wing,
}

/// The profile of a wing, by its NACA number ([`acw_rules::airfoil`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wing {
    /// The four digits, such as `6412`: no value and no expression.
    pub naca: String,
    /// The tip of its nose, where the chord starts.
    pub leading_edge: Point,
    /// From the nose straight to the tail.
    pub chord: Quantity,
    /// The turn of the chord about the nose, from the first axis toward the
    /// second; none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
    /// Whether it lies upside down, so that it pushes down, as on a race car.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flipped: bool,
    /// How thick the tail is. Absent: the thinnest wall the part's target
    /// prints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trailing_edge: Option<Quantity>,
}

/// Which way an extrusion runs from the sketch plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Normal,
    Reverse,
    /// Half the distance each way.
    Symmetric,
}

/// A count: a positive integer or an expression without a unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Count {
    Number(u32),
    Expr(Quantity),
}

feature_type!(
    /// Lines, arcs, circles, points and shapes on a plane or a planar face.
    Sketch {
        pub on: SketchOn,
        pub entities: Vec<Entity>,
        /// Reserved for F-108 (R2); empty in R1.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub constraints: Vec<serde_json::Value>,
        /// The file of the project it was drawn over (F-704). It changes no
        /// shape: the file's license goes with what is made of it (F-709).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub drawn_over: Option<String>,
        /// Which edge of a body its one line is, as the user traced it on a
        /// blueprint (F-700). It changes no shape either.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub traced: Option<Traced>,
    }
);

/// The edge of a body that a line on a blueprint traces (F-700).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Traced {
    /// The upper edge, in the side view.
    Top,
    /// The lower edge, in the side view.
    Bottom,
    /// One side, in the top view. The other is its mirror image, unless that
    /// has a line of its own.
    Side,
    OtherSide,
    /// Half the outline in the front view, from the middle of the top to the
    /// middle of the bottom.
    Front,
}

/// Which way of an axis, such as `+Z` for up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Way {
    #[serde(rename = "+X")]
    PlusX,
    #[serde(rename = "-X")]
    MinusX,
    #[serde(rename = "+Y")]
    PlusY,
    #[serde(rename = "-Y")]
    MinusY,
    #[serde(rename = "+Z")]
    PlusZ,
    #[serde(rename = "-Z")]
    MinusZ,
}

impl Way {
    pub fn axis(self) -> BaseAxis {
        match self {
            Self::PlusX | Self::MinusX => BaseAxis::X,
            Self::PlusY | Self::MinusY => BaseAxis::Y,
            Self::PlusZ | Self::MinusZ => BaseAxis::Z,
        }
    }

    /// The way along `axis`, or against it.
    pub fn of(axis: BaseAxis, positive: bool) -> Self {
        match (axis, positive) {
            (BaseAxis::X, true) => Self::PlusX,
            (BaseAxis::X, false) => Self::MinusX,
            (BaseAxis::Y, true) => Self::PlusY,
            (BaseAxis::Y, false) => Self::MinusY,
            (BaseAxis::Z, true) => Self::PlusZ,
            (BaseAxis::Z, false) => Self::MinusZ,
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::PlusX => Self::MinusX,
            Self::MinusX => Self::PlusX,
            Self::PlusY => Self::MinusY,
            Self::MinusY => Self::PlusY,
            Self::PlusZ => Self::MinusZ,
            Self::MinusZ => Self::PlusZ,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::PlusX => "+X",
            Self::MinusX => "-X",
            Self::PlusY => "+Y",
            Self::MinusY => "-Y",
            Self::PlusZ => "+Z",
            Self::MinusZ => "-Z",
        }
    }
}

/// A line that a loft follows: its edge on one side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoftGuide {
    /// The sketch with the line.
    pub line: String,
    pub side: Way,
    /// Whether its mirror image is the edge on the other side.
    #[serde(default, skip_serializing_if = "is_false")]
    pub mirrored: bool,
}

feature_type!(
    /// A sketch's closed loops pushed along the sketch normal.
    Extrude {
        pub profile: String,
        /// The total length, also for a symmetric extrusion, or `through`
        /// for a cut through the whole body.
        pub distance: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub direction: Option<Direction>,
        pub operation: Operation,
    }
);

feature_type!(
    Revolve {
        pub profile: String,
        pub axis: AxisRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub angle: Option<Quantity>,
        pub operation: Operation,
    }
);

feature_type!(
    Loft {
        pub profiles: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub ruled: Option<bool>,
        /// Lines along the loft that say how far it reaches between its
        /// profiles.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pub guides: Vec<LoftGuide>,
        pub operation: Operation,
    }
);

feature_type!(
    Sweep {
        pub profile: String,
        pub path: String,
        pub operation: Operation,
    }
);

feature_type!(
    Fillet {
        pub edges: Vec<NamedEdgeRef>,
        pub radius: Quantity,
    }
);

feature_type!(
    Chamfer {
        pub edges: Vec<NamedEdgeRef>,
        pub distance: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub distance2: Option<Quantity>,
    }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellDirection {
    Inward,
    Outward,
}

feature_type!(
    Shell {
        pub open: Vec<FaceRef>,
        pub thickness: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub direction: Option<ShellDirection>,
    }
);

/// A boolean's operation; a helper body is never made by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOperation {
    Add,
    Cut,
    Intersect,
}

feature_type!(
    /// Adds, cuts or intersects a helper body, which it uses up.
    Boolean {
        pub operation: BooleanOperation,
        pub tool: String,
    }
);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Linear {
    pub direction: AxisRef,
    pub count: Count,
    pub spacing: Quantity,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Polar {
    pub axis: AxisRef,
    pub count: Count,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<Quantity>,
}

feature_type!(
    /// Copies of earlier features along a direction or around an axis.
    Pattern {
        pub features: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub linear: Option<Linear>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub polar: Option<Polar>,
    }
);

feature_type!(
    Mirror {
        pub features: Vec<String>,
        pub plane: PlaneRef,
    }
);

feature_type!(
    /// The whole part, as it is so far, as its mirror image in a base plane
    /// through its origin ([`crate::mirrored`]).
    MirrorImage {
        pub plane: BasePlane,
    }
);

feature_type!(
    /// What is left of the whole part, as it is so far, between cuts: one of
    /// the pieces it is printed in ([`crate::pieces`]).
    CutPiece {
        pub sides: Vec<CutAway>,
    }
);

/// One cut of a [`CutPiece`], and the side of it that stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CutAway {
    pub cut: String,
    pub across: Axis,
    pub at: Quantity,
    pub side: CutSide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoleKind {
    Plain,
    Clearance,
    HeatInsert,
    Tapped,
    CaptiveNut,
    BearingSeat,
}

/// One hole position with its id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolePoint {
    pub id: String,
    pub at: Point,
}

/// Where holes go: listed points, a sketch's point entities, the points of a
/// component the part holds (F-404), or, reserved, an interface's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HoleAt {
    Points(Vec<HolePoint>),
    Sketch { sketch: String },
    CrossPart(CrossPartRef),
}

impl HoleAt {
    pub fn interface(&self) -> Option<&InterfaceRef> {
        match self {
            Self::CrossPart(CrossPartRef::Interface(on)) => Some(on),
            _ => None,
        }
    }
}

impl Feature {
    /// The side of an interface the feature takes at its places (F-118).
    pub fn interface(&self) -> Option<&InterfaceRef> {
        match self {
            Self::Hole(f) => f.at.interface(),
            Self::Pin(f) => f.at.interface(),
            Self::AlignmentPin(f) => f.at.interface(),
            Self::SnapFit(f) => f.at.interface(),
            Self::Dovetail(f) => f.at.as_ref(),
            Self::SplitJoint(f) => f.at.interface(),
            _ => None,
        }
    }
}

/// A fit value of one feature's own, in place of the fit table's: what the
/// user's report on a print of the part showed it needs (F-904). The rules
/// engine works it out and `propose_fit_correction` writes it; no other
/// tool takes one, so no model ever picks it (AD-04).
///
/// It holds for the printer and the material the print came from, at the
/// size the feature had. A part made for another pair is sized from that
/// pair's table, and a feature of another size from its own; both take the
/// value again when they are back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FitCorrection {
    /// The id of the printer the print came from, and the material whose
    /// fit table it stands in for.
    pub printer: String,
    pub material: String,
    /// The value it replaces: the one the feature's fit rests on.
    pub value: FitValue,
    /// The value, per side at the feature's own size. For a plain hole it
    /// is how much larger the hole is drawn than its diameter, per side.
    pub per_side: Quantity,
    /// The size it was measured on, as the design gives it
    /// ([`crate::fits::FitPoint::design_mm`]). `None` for a feature that
    /// comes in one size, and in a file older than this field: the value
    /// then holds at every size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_size: Option<Quantity>,
}

feature_type!(
    /// Holes by kind (F-503). Only a `plain` hole takes a diameter; the
    /// others take a size name, and the core takes the numbers from
    /// `targets.lock` (AD-04).
    Hole {
        pub on: FaceRef,
        pub at: HoleAt,
        pub kind: HoleKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub size: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub diameter: Option<Quantity>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub depth: Option<Quantity>,
        /// Only for a hole that nothing holds on to ([`Roof`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub roof: Option<Roof>,
        /// The hole prints without support where it gets narrower (F-505):
        /// one layer closes the narrower hole over a counterbore, to be
        /// drilled out after the print, or the shoulder of a bearing's seat
        /// is built in steps.
        #[serde(default, skip_serializing_if = "is_false")]
        pub bridge: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

/// The kinds of standard part (F-401).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardKind {
    Screw,
    Nut,
    HeatInsert,
    Bearing,
    Shaft,
}

/// The shapes a screw or a nut comes in. A screw without one has a socket
/// head, and a nut without one is the regular hexagon nut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardStyle {
    SocketHead,
    ButtonHead,
    Countersunk,
    Hex,
    Thin,
}

/// A sketch whose point entities place something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtSketch {
    pub sketch: String,
}

/// A hole feature whose holes place something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtHole {
    pub hole: String,
}

/// Where standard parts stand: listed points, a sketch's point entities,
/// or the centres of a hole feature's holes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StandardAt {
    Points(Vec<HolePoint>),
    Sketch(AtSketch),
    Hole(AtHole),
}

feature_type!(
    /// Screws, nuts, heat inserts, bearings or shafts from the built-in
    /// tables (F-401). They are references: they stand beside the part's
    /// bodies and never become part of one.
    StandardPart {
        pub on: PlaneRef,
        pub at: StandardAt,
        pub kind: StandardKind,
        /// The size's name, such as `M3` or `608`. The core takes the
        /// dimensions from the rules engine's tables (AD-04).
        pub size: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub style: Option<StandardStyle>,
        /// Only for a screw, which comes in the lengths sold, and a shaft.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub length: Option<Quantity>,
        /// How far the parts stand off the plane, along its normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub offset: Option<Quantity>,
        /// `true` turns the parts round, to point the other way.
        #[serde(default, skip_serializing_if = "is_false")]
        pub reverse: bool,
    }
);

feature_type!(
    /// A bought component to design around (F-400, F-407): a motor, a servo,
    /// a battery. It is a reference like a standard part, at its real size:
    /// every size comes from the spec `components.lock` pins, and the
    /// feature holds none.
    Component {
        /// Its id in `components.lock`, which is its library id.
        pub component: String,
        /// The plane its mounting face lies on.
        pub on: PlaneRef,
        /// Where the middle of its mounting face lies, in the plane's frame.
        /// The frame's origin without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<Point>,
        /// How far it is turned about the plane's normal, counter-clockwise
        /// seen from outside.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub turn: Option<Quantity>,
        /// How far its mounting face stands off the plane, along the normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub offset: Option<Quantity>,
        /// How far apart its two ends are, for one that can be pushed
        /// together, such as a shock. The longest it can be without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub length: Option<Quantity>,
        /// `true` turns it round, so that its body goes in where it stood
        /// out.
        #[serde(default, skip_serializing_if = "is_false")]
        pub reverse: bool,
    }
);

/// What one unit of an STL file is. A STEP file says so itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileUnit {
    Mm,
    Cm,
    M,
    Inch,
}

impl FileUnit {
    /// The unit in millimetres.
    pub fn mm(self) -> f64 {
        match self {
            Self::Mm => 1.0,
            Self::Cm => 10.0,
            Self::M => 1000.0,
            Self::Inch => 25.4,
        }
    }
}

/// What of an imported file lies at the point it is placed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOrigin {
    /// The file's own origin.
    #[default]
    File,
    /// The middle of its underside.
    Base,
}

feature_type!(
    /// A STEP or STL file as a reference body (F-700, F-704): something to
    /// design around or after, such as a maker's model of a motor or a
    /// scanned body. Like a component it stands beside the part's bodies and
    /// is in no volume, no check and no export.
    Import {
        /// The file in `references/`, by its name there: its SHA-256 and
        /// what it is, `step` or `stl`.
        pub file: String,
        /// What one unit of an STL file is; mm when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub unit: Option<FileUnit>,
        /// `true` for a model as large as the real thing, which the
        /// project's scale makes smaller (F-103). Absent, the file is at the
        /// size it is meant to have, as a component is.
        #[serde(default, skip_serializing_if = "is_false")]
        pub full_size: bool,
        /// The plane it stands on.
        pub on: PlaneRef,
        /// The axis of the file that points out of the plane; `+Z` when
        /// absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub up: Option<Up>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub origin: Option<FileOrigin>,
        /// Where it stands, in the plane's frame; the frame's origin when
        /// absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<Point>,
        /// How far it is turned about the plane's normal, counter-clockwise
        /// seen from outside.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub turn: Option<Quantity>,
        /// How far it stands off the plane, along the normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub offset: Option<Quantity>,
        /// `true` turns it round, so that it goes in where it stood out.
        #[serde(default, skip_serializing_if = "is_false")]
        pub reverse: bool,
    }
);

feature_type!(
    /// Pin joints (F-503): pins standing out of a planar face, or the holes
    /// they go into. Both ends take the pin's diameter and length and the
    /// fit class; the core sizes a hole from the part's fit table (AD-04).
    Pin {
        pub on: FaceRef,
        pub at: HoleAt,
        pub end: PinEnd,
        pub diameter: Quantity,
        pub length: Quantity,
        pub fit: FitClass,
        /// Only on the end the fit table sizes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

feature_type!(
    /// Alignment pins (F-503): as [`Pin`], with a dowel pin's diameter and
    /// a chamfer at the pin's tip and the hole's mouth, from the rules
    /// engine.
    AlignmentPin {
        pub on: FaceRef,
        pub at: HoleAt,
        pub end: PinEnd,
        pub diameter: Quantity,
        pub length: Quantity,
        pub fit: FitClass,
        /// Only on the end the fit table sizes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

feature_type!(
    /// A dovetail (F-503): a tail standing on a planar face, or the slot it
    /// slides into, from `from` to `to` in the face's frame. Both ends take
    /// the depth, the width at the face and the fit class; the core sizes
    /// a slot from the part's fit table (AD-04).
    ///
    /// At an interface (F-118) it has `at` and `length` in place of `from`
    /// and `to`: one run through the middle of each of the interface's
    /// places, the way that place points.
    Dovetail {
        pub on: FaceRef,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub from: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub to: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<InterfaceRef>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub length: Option<Quantity>,
        pub end: DovetailEnd,
        pub depth: Quantity,
        /// The width at the face; 4 times the depth when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub width: Option<Quantity>,
        /// The end of the run that leans at 45 degrees, `start` at `from`:
        /// where the tail stops inside the slot's part, so that it prints
        /// without support (F-504). Both ends are flat when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub sloped: Option<RunEnd>,
        pub fit: FitClass,
        /// Only on the end the fit table sizes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

feature_type!(
    /// A cantilever snap fit (F-503): arms standing on a planar face, each
    /// with a hook at its tip, or the pockets the hooks spring into. Both
    /// ends take the layout and the fit class. The core sizes an arm's
    /// thickness from the material's strain limit, and a catch from the
    /// part's fit table (AD-04).
    SnapFit {
        pub on: FaceRef,
        pub at: HoleAt,
        pub end: SnapEnd,
        /// In the face's frame, from its x axis: the way each hook points,
        /// or the way an arm moves as it goes into the catch. Not at an
        /// interface, whose places say it themselves (F-118).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub toward: Option<Quantity>,
        /// From the face to the hook's underside.
        pub length: Quantity,
        /// Across the arm.
        pub width: Quantity,
        /// How far the hook stands out from the arm.
        pub undercut: Quantity,
        #[serde(rename = "use")]
        pub use_: SnapUse,
        pub fit: FitClass,
        /// Only on the end the fit table sizes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

/// One place of a joint for split parts, with its id and the way it points
/// in the face's frame, from its x axis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointPoint {
    pub id: String,
    pub at: Point,
    pub toward: Quantity,
    /// The end of the run of a tab or a lug that leans at 45 degrees into
    /// its wall, the lower one as the part prints, so that it needs no
    /// support (F-504). Both ends are flat when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sloped: Option<RunEnd>,
}

/// Where a joint for split parts goes: points of its own, or the places of
/// an interface (F-118).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JointAt {
    Points(Vec<JointPoint>),
    Interface(InterfaceRef),
}

impl JointAt {
    /// The points the feature lists itself: none at an interface.
    pub fn listed(&self) -> &[JointPoint] {
        match self {
            Self::Points(points) => points,
            Self::Interface(_) => &[],
        }
    }

    pub fn interface(&self) -> Option<&InterfaceRef> {
        match self {
            Self::Points(_) => None,
            Self::Interface(on) => Some(on),
        }
    }
}

feature_type!(
    /// One end of a joint between the pieces of a split part (F-507): the
    /// profiles that stand out of the cut, or the sockets they go into. Both
    /// ends take the same shape, layout and fit class. The rules engine
    /// draws the profile and sizes a socket from the part's fit table
    /// (AD-04).
    SplitJoint {
        pub shape: SplitShape,
        pub end: SplitEnd,
        pub on: FaceRef,
        pub at: JointAt,
        /// The run, square to the way each point points. Every shape but a
        /// cone, which is turned about the face's normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub length: Option<Quantity>,
        /// The way each point points: how wide the profile is there. The
        /// rules engine says which shapes take it, `depth` and `wall`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub width: Option<Quantity>,
        /// Along the face's normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub depth: Option<Quantity>,
        /// How far each point lies behind the wall a tab or a lug stands on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub wall: Option<Quantity>,
        /// How thick the tip of a V, a scarf or a catch is; the rules
        /// engine's own, for a 0.4 mm nozzle, when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub tip: Option<Quantity>,
        /// Every shape but a lug, which takes nothing from the fit table.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit: Option<FitClass>,
        /// Only on a socket.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

feature_type!(
    /// Text on a planar face, cut into it or raised on it (ACW-99). The
    /// rules engine draws the letters, from the lettering that comes with
    /// the app, so they are the same on every system (AD-04, NF-09).
    Text {
        pub on: FaceRef,
        /// One line of characters the lettering has.
        pub text: String,
        pub style: TextStyle,
        /// The height of a capital letter.
        pub height: Quantity,
        /// How deep the letters are cut, or how far they stand out.
        pub depth: Quantity,
        /// The point the text is held by, in the face's frame: half a
        /// capital's height up, at the end `align` names.
        pub at: Point,
        /// The end of the text that `at` holds; its middle when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub align: Option<TextAlign>,
        /// How far the text is turned about `at`, counter-clockwise as it is
        /// read; not at all when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub angle: Option<Quantity>,
    }
);

/// The hole of a gear for its shaft (F-410).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GearBore {
    /// The shaft's diameter. The hole of a printed gear is drawn larger, by
    /// the fit; a bought gear's is as wide as this.
    pub diameter: Quantity,
    /// How a printed gear sits on its shaft; `sliding` when absent. Not on a
    /// bought gear, which comes with its bore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit: Option<FitClass>,
    /// For a shaft with a flat: across the shaft, from the flat to the far
    /// side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across_flat: Option<Quantity>,
}

feature_type!(
    /// A spur gear (F-410). The rules engine draws its teeth from the pitch
    /// and their number (AD-04). It is printed with the body, or bought: a
    /// reference beside the bodies, such as a motor's metal pinion.
    Gear {
        /// The plane its first face lies on.
        pub on: PlaneRef,
        /// Where its axis stands, in the plane's frame; the frame's origin
        /// without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub at: Option<Point>,
        /// How far it is turned about its axis, counter-clockwise seen from
        /// outside. A tooth stands on the plane's first axis without it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub turn: Option<Quantity>,
        /// How far its first face stands off the plane, along the normal.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub offset: Option<Quantity>,
        /// `true` builds it into the plane instead of out of it.
        #[serde(default, skip_serializing_if = "is_false")]
        pub reverse: bool,
        pub teeth: Count,
        /// The pitch diameter over the teeth. Exactly one of `module` and
        /// `diametral_pitch`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub module: Option<Quantity>,
        /// The teeth on each inch of the pitch diameter, such as 48.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub diametral_pitch: Option<Count>,
        /// 20 degrees when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub pressure_angle: Option<Quantity>,
        /// How wide it is, along its axis.
        pub width: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub bore: Option<GearBore>,
        /// How much thinner its teeth are at the pitch circle; full teeth
        /// when absent, whose play comes from the centre distance.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub backlash: Option<Quantity>,
        /// `new` or `add` for a printed gear; a bought one has none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub operation: Option<Operation>,
        /// It is bought and stands beside the bodies.
        #[serde(default, skip_serializing_if = "is_false")]
        pub bought: bool,
        /// Only on the bore of a printed gear.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub fit_correction: Option<FitCorrection>,
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../../docs/appendix-b/chassis.feat.json");

    #[test]
    fn the_appendix_b_sample_reads_and_writes_back_unchanged() {
        let graph: PartGraph = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(graph.schema_version, SCHEMA_VERSION);
        assert_eq!(graph.features.len(), 25);
        let types: Vec<_> = graph.features.iter().map(Feature::type_name).collect();
        for kind in [
            "sketch", "extrude", "hole", "mirror", "fillet", "chamfer", "pattern",
        ] {
            assert!(types.contains(&kind), "{kind} missing");
        }
        let original: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
        assert_eq!(serde_json::to_value(&graph).unwrap(), original);
    }

    #[test]
    fn common_fields_default_to_the_main_body() {
        let graph: PartGraph = serde_json::from_str(SAMPLE).unwrap();
        let first = graph.features[0].common();
        assert_eq!(
            (first.id, first.body, first.suppressed),
            ("outline", MAIN_BODY, false)
        );
    }

    /// Appendix B, section 6, rule 16: a name that is no text stops nothing.
    #[test]
    fn a_name_that_is_no_text_counts_as_absent() {
        for (name, read) in [
            (serde_json::json!(5), None),
            (serde_json::json!(null), None),
            (serde_json::json!("Floor"), Some("Floor".to_owned())),
        ] {
            let mut file: serde_json::Value = serde_json::from_str(SAMPLE).unwrap();
            file["name"] = name.clone();
            file["features"][0]["name"] = name;
            let graph: PartGraph = serde_json::from_value(file).unwrap();
            assert_eq!(graph.name, read);
            let feature = serde_json::to_value(&graph.features[0]).unwrap();
            assert_eq!(
                feature.get("name").and_then(|n| n.as_str()),
                read.as_deref()
            );
        }
    }

    /// Appendix B, section 6, rule 12: what the user accepted is no
    /// geometry, so an entry a hand edit broke stops no rebuild.
    #[test]
    fn an_accepted_warning_that_does_not_read_is_left_out() {
        let good = serde_json::json!({ "check": "overhang", "target": "p1s_pla",
            "found": { "angle_deg": 60.0 } });
        let mut graph: Value = serde_json::from_str(SAMPLE).unwrap();
        graph["accepted"] = serde_json::json!([{ "check": "overhang" }, good, 7]);
        let read = PartGraph::deserialize(&graph).unwrap();
        assert_eq!(serde_json::to_value(&read.accepted).unwrap()[0], good);
        assert_eq!(read.accepted.len(), 1);
        graph["accepted"] = serde_json::json!("all of them");
        assert!(PartGraph::deserialize(&graph).unwrap().accepted.is_empty());
    }

    #[test]
    fn unknown_keys_and_types_are_refused() {
        let extra = r#"{"schema_version":1,"part":"p","bodies":["main"],"features":[
            {"type":"extrude","id":"x","intent":"i-1","profile":"s","distance":"1 mm",
             "operation":"new","height":"2 mm"}]}"#;
        assert!(serde_json::from_str::<PartGraph>(extra).is_err());
        let kind = r#"{"schema_version":1,"part":"p","bodies":["main"],"features":[
            {"type":"script","id":"x","intent":"i-1"}]}"#;
        assert!(serde_json::from_str::<PartGraph>(kind).is_err());
        let at = r#"{"schema_version":1,"part":"p","bodies":["main"],"features":[
            {"type":"standard_part","id":"x","intent":"i-1","on":{"plane":"XY"},
             "at":{"sketch":"s","hole":"h"},"kind":"nut","size":"M3"}]}"#;
        assert!(serde_json::from_str::<PartGraph>(at).is_err());
        let entity = r#"{"schema_version":1,"part":"p","bodies":["main"],"features":[
            {"type":"sketch","id":"s","intent":"i-1","on":{"plane":"XY"},
             "entities":[{"id":"e","line":{"from":["0 mm","0 mm"],"to":["1 mm","0 mm"]},
                          "circle":{"centre":["0 mm","0 mm"],"d":"1 mm"}}]}]}"#;
        assert!(serde_json::from_str::<PartGraph>(entity).is_err());
    }
}
