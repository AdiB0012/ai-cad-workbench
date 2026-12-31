//! Interfaces: what two parts share where they meet (F-118, D-14;
//! architecture, "Interfaces between parts").
//!
//! An interface lies on a plane of the skeleton. It holds the hole pattern,
//! what joins the two sides at each hole, and the outline both sides have
//! there. A part takes a side of it: its hole or pin feature goes `at` the
//! interface's points, and a sketch draws its outline (Appendix B, 5.3). No
//! part holds a copy of a position, so the two sides cannot drift apart.
//!
//! **Where it lies in a part** follows from where the part stands
//! ([`seat_in`]): on the interface itself, or on another element of the
//! skeleton. So the holes of both sides meet in the project whatever moves,
//! and a part that moves together with its interface keeps its geometry and
//! its version (AD-14). That needs a part whose place does not hang on its
//! own faces: they come from its rebuild, which would need the holes first.
//!
//! **What a side has** follows from the joint ([`Joint::side`]): the hole's
//! kind and size, the pin's diameter, length and fit, or the hooks and tails
//! of one side and the catches and slots of the other. The feature holds them
//! too, for everything that reads a part's file, and a rebuild refuses a
//! feature that says otherwise.

use std::collections::BTreeSet;
use std::fmt;

use acw_rules::joint;
use acw_rules::split::kind::{SHORTEST_SLIDE_MM, catch_apart_mm};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::assembly::{OnSkeleton, Pose, unbuilt};
use crate::error::Error;
use crate::graph::{
    DovetailEnd, FitClass, HoleKind, PinEnd, Point, Quantity, RunEnd, SnapEnd, SnapUse, SplitEnd,
    SplitShape,
};
use crate::names::is_identifier;
use crate::params::Evaluation;
use crate::pieces;
use crate::rebuild::to_nm;
use crate::shape;
use crate::skeleton::Element;
use crate::state::ProjectState;
use crate::units::Dimension;
use crate::why::Why;

/// The schema version of `interfaces.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The interface's hole pattern, as a feature's `at.item` names it.
pub const HOLE_POINTS: &str = "hole_points";

/// One interface, with its values as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interface {
    /// The plane of the skeleton it lies on. The attached part stands on the
    /// side the plane faces.
    pub on: OnSkeleton,
    /// Its middle, in the plane's frame (Appendix B, 4.2); the plane's own
    /// point when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
    /// How far it is turned about the plane's normal, from the plane's first
    /// axis toward the second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Quantity>,
    /// The hole pattern, around the middle: where each screw, pin, hook, tail
    /// or V is. The ids name them on both sides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<JoinedAt>,
    /// What joins the two sides at each hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<Joint>,
    /// The outline both sides have where they meet, around the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
}

/// One place of an interface where its two sides are joined.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinedAt {
    pub id: String,
    pub at: Point,
    /// Which way it points, from the interface's first axis toward the
    /// second: the way a hook's barb points, or the way a tail slides in.
    /// Along the first axis when absent. Screws and pins point nowhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toward: Option<Quantity>,
}

/// The two sides of an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The side the screws come through, or that takes the pins, the hooks
    /// or the tails.
    Base,
    /// The side the screws hold on to, or that the pins, the hooks or the
    /// tails stand on.
    Attached,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Base, Self::Attached];

    pub fn word(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Attached => "attached",
        }
    }
}

/// What joins the two sides at each hole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Joint {
    /// A screw through the base into the attached part.
    Screws {
        /// The thread, such as `M3`, or a heat insert's size, `M3x5.7`.
        size: String,
        /// What holds the screw in the attached part.
        into: Thread,
    },
    /// A pin that stands on the attached part, in a hole of the base.
    Pins {
        diameter: Quantity,
        length: Quantity,
        fit: FitClass,
    },
    /// Hooks on the attached part whose arms go down along the walls of the
    /// base and spring into catches there. The interface's plane is the face
    /// the arms stand on, and each place is where the front of an arm meets
    /// it, flat against its wall.
    SnapFit {
        length: Quantity,
        width: Quantity,
        undercut: Quantity,
        #[serde(rename = "use")]
        use_: SnapUse,
        fit: FitClass,
    },
    /// Tails on the attached part that slide into slots of the base, each
    /// `length` long with its middle at its place.
    Dovetail {
        length: Quantity,
        depth: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<Quantity>,
        fit: FitClass,
    },
    /// The same against a stop, with a ridge beside each tail that clicks in
    /// at the end of the way (F-507).
    SlideCatch {
        length: Quantity,
        depth: Quantity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<Quantity>,
        fit: FitClass,
    },
    /// A V on the attached part in a groove of the base: it lines the two up
    /// and holds nothing (F-507).
    VGuide {
        length: Quantity,
        width: Quantity,
        fit: FitClass,
    },
}

/// What the attached part has for a screw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thread {
    HeatInsert,
    Tapped,
    CaptiveNut,
    /// The screw goes through this side too, into a loose nut.
    Clearance,
}

impl Thread {
    /// The kind of the attached part's hole.
    pub fn hole(self) -> HoleKind {
        match self {
            Self::HeatInsert => HoleKind::HeatInsert,
            Self::Tapped => HoleKind::Tapped,
            Self::CaptiveNut => HoleKind::CaptiveNut,
            Self::Clearance => HoleKind::Clearance,
        }
    }
}

/// What one feature of a side has at each place of the pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Made<'j> {
    Hole {
        kind: HoleKind,
        size: &'j str,
    },
    Pin {
        end: PinEnd,
        diameter: &'j str,
        length: &'j str,
        fit: FitClass,
    },
    Snap {
        end: SnapEnd,
        length: &'j str,
        width: &'j str,
        undercut: &'j str,
        use_: SnapUse,
        fit: FitClass,
    },
    Dovetail {
        end: DovetailEnd,
        length: &'j str,
        depth: &'j str,
        width: Option<&'j str>,
        sloped: Option<RunEnd>,
        fit: FitClass,
    },
    Split {
        shape: SplitShape,
        end: SplitEnd,
        /// Of a ridge that clicks in, [`CATCH_LENGTH`].
        length: &'j str,
        width: Option<&'j str>,
        fit: FitClass,
    },
}

impl fmt::Display for Made<'_> {
    /// Such as `clearance holes for M3`, `pins 4 mm wide, 6 mm long, fit
    /// press`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let words = self.words();
        let word = |field: &str| {
            let one = words.iter().find(|(name, _)| *name == field);
            let word = one.and_then(|(_, value)| value.as_str());
            word.unwrap_or_default().replace('_', " ")
        };
        if let Self::Hole { size, .. } = self {
            return write!(f, "{} holes for {size}", word("kind"));
        }
        f.write_str(match self {
            Self::Hole { .. } => "holes",
            Self::Pin { end, .. } => match end {
                PinEnd::Pin => "pins",
                PinEnd::Hole => "holes for pins",
            },
            Self::Snap { end, .. } => match end {
                SnapEnd::Hook => "hooks",
                SnapEnd::Catch => "catches for hooks",
            },
            Self::Dovetail { end, .. } => match end {
                DovetailEnd::Tail => "tails",
                DovetailEnd::Slot => "slots for tails",
            },
            Self::Split { shape, end, .. } => match (shape, end) {
                (SplitShape::Catch, SplitEnd::Plug) => "ridges",
                (SplitShape::Catch, SplitEnd::Socket) => "grooves for ridges",
                (_, SplitEnd::Plug) => "guides",
                (_, SplitEnd::Socket) => "grooves for guides",
            },
        })?;
        for (i, (field, size)) in self.sizes().into_iter().enumerate() {
            f.write_str(if i == 0 { " " } else { ", " })?;
            match field {
                "length" => write!(f, "{size} long")?,
                "depth" => write!(f, "{size} deep")?,
                "undercut" => write!(f, "undercut {size}")?,
                _ => write!(f, "{size} wide")?,
            }
        }
        for field in ["use", "sloped", "fit"] {
            if !word(field).is_empty() {
                write!(f, ", {field} {}", word(field))?;
            }
        }
        Ok(())
    }
}

impl Made<'_> {
    /// The type of the feature that has it.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Hole { .. } => "hole",
            Self::Pin { .. } => "pin",
            Self::Snap { .. } => "snap_fit",
            Self::Dovetail { .. } => "dovetail",
            Self::Split { .. } => "split_joint",
        }
    }

    /// What is no length, by the fields of the feature (Appendix B, 4.3).
    pub fn words(&self) -> Vec<(&'static str, Value)> {
        match self {
            Self::Hole { kind, size } => vec![("kind", json!(kind)), ("size", json!(size))],
            Self::Pin { end, fit, .. } => vec![("end", json!(end)), ("fit", json!(fit))],
            Self::Snap { end, use_, fit, .. } => vec![
                ("end", json!(end)),
                ("use", json!(use_)),
                ("fit", json!(fit)),
            ],
            Self::Dovetail {
                end, sloped, fit, ..
            } => {
                let mut words = vec![("end", json!(end)), ("fit", json!(fit))];
                words.extend(sloped.map(|end| ("sloped", json!(end))));
                words
            }
            Self::Split {
                shape, end, fit, ..
            } => vec![
                ("shape", json!(shape)),
                ("end", json!(end)),
                ("fit", json!(fit)),
            ],
        }
    }

    /// Its lengths as written, by the fields of the feature.
    pub fn sizes(&self) -> Vec<(&'static str, &str)> {
        let mut sizes = Vec::new();
        match self {
            Self::Hole { .. } => {}
            Self::Pin {
                diameter, length, ..
            } => sizes.extend([("diameter", *diameter), ("length", *length)]),
            Self::Snap {
                length,
                width,
                undercut,
                ..
            } => sizes.extend([
                ("length", *length),
                ("width", *width),
                ("undercut", *undercut),
            ]),
            Self::Dovetail {
                length,
                depth,
                width,
                ..
            } => {
                sizes.extend([("length", *length), ("depth", *depth)]);
                sizes.extend(width.map(|width| ("width", width)));
            }
            Self::Split { length, width, .. } => {
                sizes.push(("length", *length));
                sizes.extend(width.map(|width| ("width", width)));
            }
        }
        sizes
    }

    /// Whether both make the same, where `equal` compares two quantities as
    /// written.
    pub fn agrees(&self, other: &Made<'_>, equal: impl Fn(&str, &str) -> bool) -> bool {
        let (mine, theirs) = (self.sizes(), other.sizes());
        self.type_name() == other.type_name()
            && self.words() == other.words()
            && mine.len() == theirs.len()
            && mine
                .iter()
                .zip(&theirs)
                .all(|((field, a), (other, b))| field == other && equal(a, b))
    }
}

/// The fields of a part's `feature` that an interface gives it, by their names
/// in the graph: those of a feature at its places. None for any other.
pub fn held(feature: &Value) -> &'static [&'static str] {
    if feature["at"].get("interface").is_none() {
        return &[];
    }
    match feature["type"].as_str() {
        Some("hole") => &["kind", "size"],
        Some("pin") => &["end", "fit", "diameter", "length"],
        Some("snap_fit") => &["end", "use", "fit", "length", "width", "undercut"],
        Some("dovetail") => &["end", "fit", "sloped", "length", "depth", "width"],
        Some("split_joint") => &["shape", "end", "fit", "length", "width"],
        _ => &[],
    }
}

/// How long the ridge beside a sliding joint's tail is, as a feature writes
/// it ([`CATCH_LENGTH_MM`]).
pub const CATCH_LENGTH: &str = "8 mm";

impl Joint {
    /// What the features of one side have, each at every place: one feature,
    /// or two for a sliding joint with a catch, whose ridge stands beside its
    /// tail.
    pub fn side(&self, side: Side) -> Vec<Made<'_>> {
        let attached = side == Side::Attached;
        let tail = if attached {
            DovetailEnd::Tail
        } else {
            DovetailEnd::Slot
        };
        let plug = if attached {
            SplitEnd::Plug
        } else {
            SplitEnd::Socket
        };
        match self {
            Self::Screws { size, into } => {
                let kind = match side {
                    Side::Base => HoleKind::Clearance,
                    Side::Attached => into.hole(),
                };
                // Only an insert's hole hangs on more than the thread.
                let size = match kind {
                    HoleKind::HeatInsert => size,
                    _ => size.split('x').next().unwrap_or(size),
                };
                vec![Made::Hole { kind, size }]
            }
            Self::Pins {
                diameter,
                length,
                fit,
            } => vec![Made::Pin {
                end: if attached { PinEnd::Pin } else { PinEnd::Hole },
                diameter,
                length,
                fit: *fit,
            }],
            Self::SnapFit {
                length,
                width,
                undercut,
                use_,
                fit,
            } => vec![Made::Snap {
                end: if attached {
                    SnapEnd::Hook
                } else {
                    SnapEnd::Catch
                },
                length,
                width,
                undercut,
                use_: *use_,
                fit: *fit,
            }],
            Self::Dovetail {
                length,
                depth,
                width,
                fit,
            } => vec![Made::Dovetail {
                end: tail,
                length,
                depth,
                width: width.as_deref(),
                sloped: None,
                fit: *fit,
            }],
            Self::SlideCatch {
                length,
                depth,
                width,
                fit,
            } => vec![
                Made::Dovetail {
                    end: tail,
                    length,
                    depth,
                    width: width.as_deref(),
                    // As at a cut: neither the end of the slot nor the
                    // tail's is a flat roof, whichever way up it prints.
                    sloped: Some(RunEnd::End),
                    fit: *fit,
                },
                Made::Split {
                    shape: SplitShape::Catch,
                    end: plug,
                    length: CATCH_LENGTH,
                    width: None,
                    fit: *fit,
                },
            ],
            Self::VGuide { length, width, fit } => vec![Made::Split {
                shape: SplitShape::V,
                end: plug,
                length,
                width: Some(width),
                fit: *fit,
            }],
        }
    }

    /// The kind, as `interfaces.json` names it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Screws { .. } => "screws",
            Self::Pins { .. } => "pins",
            Self::SnapFit { .. } => "snap_fit",
            Self::Dovetail { .. } => "dovetail",
            Self::SlideCatch { .. } => "slide_catch",
            Self::VGuide { .. } => "v_guide",
        }
    }

    /// Whether what stands at a place points a way.
    pub fn points(&self) -> bool {
        !matches!(self, Self::Screws { .. } | Self::Pins { .. })
    }

    /// Its lengths, by their fields.
    pub fn sizes(&self) -> Vec<(&'static str, &Quantity)> {
        match self {
            Self::Screws { .. } => Vec::new(),
            Self::Pins {
                diameter, length, ..
            } => vec![("diameter", diameter), ("length", length)],
            Self::SnapFit {
                length,
                width,
                undercut,
                ..
            } => vec![("length", length), ("width", width), ("undercut", undercut)],
            Self::Dovetail {
                length,
                depth,
                width,
                ..
            }
            | Self::SlideCatch {
                length,
                depth,
                width,
                ..
            } => {
                let mut sizes = vec![("length", length), ("depth", depth)];
                sizes.extend(width.as_ref().map(|width| ("width", width)));
                sizes
            }
            Self::VGuide { length, width, .. } => vec![("length", length), ("width", width)],
        }
    }

    fn sizes_mut(&mut self) -> Vec<&mut Quantity> {
        match self {
            Self::Screws { .. } => Vec::new(),
            Self::Pins {
                diameter, length, ..
            } => vec![diameter, length],
            Self::SnapFit {
                length,
                width,
                undercut,
                ..
            } => vec![length, width, undercut],
            Self::Dovetail {
                length,
                depth,
                width,
                ..
            }
            | Self::SlideCatch {
                length,
                depth,
                width,
                ..
            } => {
                let mut sizes = vec![length, depth];
                sizes.extend(width);
                sizes
            }
            Self::VGuide { length, width, .. } => vec![length, width],
        }
    }
}

/// The outline of an interface, around its middle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outline {
    Rect(OutlineRect),
    Circle(OutlineCircle),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineRect {
    /// Along the interface's first axis.
    pub length: Quantity,
    pub width: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<Quantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineCircle {
    pub d: Quantity,
}

/// An interface as numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// Where it lies in the project. X and Y of its own space are the axes in
    /// its plane, and Z is the way the plane faces.
    pub pose: Pose,
    /// The hole pattern around its middle.
    pub holes: Vec<Spot>,
    pub outline: Option<Drawn>,
}

/// Directions, and lengths in mm, that differ by less are the same.
const SAME: f64 = 1e-6;

/// One place of an interface as numbers, from the interface's middle.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub id: String,
    pub at: [f64; 2],
    /// Which way it points, from the first axis toward the second.
    pub toward_deg: f64,
}

impl Spot {
    /// The way it points in the interface's plane, of length 1.
    pub fn toward(&self) -> [f64; 2] {
        shape::direction(self.toward_deg)
    }

    /// The place `ahead` further the way it points, and `right` to the right
    /// of that, seen from the side the interface looks to.
    pub fn moved(&self, ahead: f64, right: f64) -> [f64; 2] {
        let [x, y] = self.toward();
        let [u, v] = self.at;
        [
            to_nm(u + ahead * x + right * y),
            to_nm(v + ahead * y - right * x),
        ]
    }

    /// How far `other` lies the way this one points, and to the right of it.
    fn to(&self, other: &Self) -> [f64; 2] {
        let [x, y] = self.toward();
        let [u, v] = [other.at[0] - self.at[0], other.at[1] - self.at[1]];
        [u * x + v * y, u * y - v * x]
    }

    /// Whether both point the same way.
    fn points_as(&self, other: &Self) -> bool {
        let [[a, b], [c, d]] = [self.toward(), other.toward()];
        (a - c).hypot(b - d) < SAME
    }
}

/// An interface's outline as numbers, around its middle.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// A rectangle's sides, with its round corners.
    Sides(Vec<shape::Side>),
    /// A circle's diameter.
    Circle(f64),
}

/// What a quantity of an interface may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Length,
    /// A length above zero.
    Size,
    Angle,
}

impl Interface {
    /// What is wrong with the entry whatever the rest of the project is, or
    /// `None`. A file edited by hand is read by the same rules as a call.
    pub fn problem(&self) -> Option<String> {
        if self.holes.is_empty() && self.outline.is_none() {
            return Some("it needs holes, an outline or both".into());
        }
        match (&self.joint, self.holes.is_empty()) {
            (None, false) => return Some("its holes need a joint: what goes through them".into()),
            (Some(_), true) => return Some("its joint needs holes".into()),
            _ => {}
        }
        let mut seen = BTreeSet::new();
        for hole in &self.holes {
            if !is_identifier(&hole.id) {
                return Some(format!(
                    "a hole's id is a lower-case letter, then a-z, 0-9 or _, not {:?}",
                    hole.id
                ));
            }
            if !seen.insert(hole.id.as_str()) {
                return Some(format!("two of its holes have the id {:?}", hole.id));
            }
            if let (Some(joint), Some(_)) = (&self.joint, &hole.toward)
                && !joint.points()
            {
                return Some(format!(
                    "hole {:?} says which way it points, and {} point nowhere: leave its toward out",
                    hole.id,
                    joint.kind()
                ));
            }
        }
        None
    }

    /// Every expression of the entry, with the field it stands in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        let typed = self.typed().into_iter();
        typed.map(|(field, source, _)| (field, source)).collect()
    }

    fn typed(&self) -> Vec<(String, &str, Takes)> {
        let mut all = Vec::new();
        for (axis, source) in self.at.iter().flatten().enumerate() {
            all.push((format!("at[{axis}]"), source.as_str(), Takes::Length));
        }
        if let Some(turn) = &self.turn {
            all.push(("turn".into(), turn, Takes::Angle));
        }
        for (i, hole) in self.holes.iter().enumerate() {
            for (axis, source) in hole.at.iter().enumerate() {
                all.push((format!("holes[{i}].at[{axis}]"), source, Takes::Length));
            }
            if let Some(toward) = &hole.toward {
                all.push((format!("holes[{i}].toward"), toward, Takes::Angle));
            }
        }
        for (field, source) in self.joint.iter().flat_map(Joint::sizes) {
            all.push((format!("joint.{field}"), source, Takes::Size));
        }
        match &self.outline {
            None => {}
            Some(Outline::Rect(rect)) => {
                all.push(("outline.rect.length".into(), &rect.length, Takes::Size));
                all.push(("outline.rect.width".into(), &rect.width, Takes::Size));
                if let Some(radius) = &rect.corner_radius {
                    all.push(("outline.rect.corner_radius".into(), radius, Takes::Size));
                }
            }
            Some(Outline::Circle(circle)) => {
                all.push(("outline.circle.d".into(), &circle.d, Takes::Size));
            }
        }
        all
    }

    /// The same expressions, to be written anew, as when a parameter gets
    /// another name.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        let mut all: Vec<&mut Quantity> = Vec::new();
        all.extend(self.at.iter_mut().flatten());
        all.extend(&mut self.turn);
        for hole in &mut self.holes {
            all.extend(&mut hole.at);
            all.extend(&mut hole.toward);
        }
        all.extend(self.joint.iter_mut().flat_map(Joint::sizes_mut));
        match &mut self.outline {
            None => {}
            Some(Outline::Rect(rect)) => {
                all.extend([&mut rect.length, &mut rect.width]);
                all.extend(&mut rect.corner_radius);
            }
            Some(Outline::Circle(circle)) => all.push(&mut circle.d),
        }
        all
    }

    /// The interface as numbers. `name` is what the error calls it. An
    /// element of the skeleton that is gone is a reference that is not
    /// found; nothing falls back to another one (F-106).
    pub fn resolve(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Resolved, Error> {
        let wrong = |field: &str, message: String| Error::Interface {
            name: name.to_string(),
            field: field.to_string(),
            message,
            gone: None,
            why: None,
        };
        for (field, source, takes) in self.typed() {
            let dimension = match takes {
                Takes::Angle => Dimension::ANGLE,
                Takes::Length | Takes::Size => Dimension::LENGTH,
            };
            let value = values
                .resolve(source, dimension)
                .map_err(|err| Error::Interface {
                    name: name.to_string(),
                    field: field.clone(),
                    message: err.to_string(),
                    gone: None,
                    why: Why::of(&err).map(Box::new),
                })?;
            if takes == Takes::Size && value <= 0.0 {
                return Err(wrong(&field, format!("{value} mm is not above zero")));
            }
        }
        // Every one of them resolves, as just seen.
        let number = |source: &str, dimension| values.resolve(source, dimension);
        let point = |[x, y]: &Point| -> Result<[f64; 2], Error> {
            Ok([number(x, Dimension::LENGTH)?, number(y, Dimension::LENGTH)?])
        };
        let element = &self.on.skeleton;
        let on = state
            .skeleton_element(element)
            .ok_or_else(|| Error::Interface {
                name: name.to_string(),
                field: "on.skeleton".into(),
                message: format!("the skeleton has no {element:?}"),
                gone: Some(element.clone()),
                why: None,
            })?;
        let Element::Plane { plane, .. } = on else {
            return Err(wrong(
                "on.skeleton",
                format!("an interface lies on a plane, and {element:?} is none"),
            ));
        };
        let origin = on
            .resolve(element, values)
            .map_err(|err| wrong("on.skeleton", err.to_string()))?
            .point;
        let turn = match &self.turn {
            Some(turn) => number(turn, Dimension::ANGLE)?,
            None => 0.0,
        };
        let [x, y] = match &self.at {
            Some(at) => point(at)?,
            None => [0.0; 2],
        };
        let level = Pose::on_plane(*plane, origin);
        let mut holes = Vec::new();
        for hole in &self.holes {
            let toward = hole.toward.as_ref();
            let toward = toward.map(|toward| number(toward, Dimension::ANGLE));
            holes.push(Spot {
                id: hole.id.clone(),
                at: point(&hole.at)?,
                toward_deg: toward.transpose()?.unwrap_or_default().rem_euclid(360.0),
            });
        }
        let mm = |source: &Quantity| number(source, Dimension::LENGTH);
        if let Some(Joint::Dovetail { .. } | Joint::SlideCatch { .. }) = &self.joint
            && let [first, rest @ ..] = holes.as_slice()
            && let Some(i) = rest.iter().position(|spot| !first.points_as(spot))
        {
            // One part has all the tails, and slides in one way.
            let (a, b) = (first, &rest[i]);
            return Err(wrong(
                &format!("holes[{}].toward", i + 1),
                format!(
                    "all tails slide in at once, so they point the same way: {:?} points {} \
                     degrees and {:?} {}",
                    a.id, a.toward_deg, b.id, b.toward_deg
                ),
            ));
        }
        if let Some(Joint::SlideCatch {
            length,
            depth,
            width,
            fit,
        }) = &self.joint
        {
            // The tail leans at its end, and its ridge stands beside it.
            let least = SHORTEST_SLIDE_MM.max(mm(depth)?);
            if mm(length)? < least {
                return Err(wrong(
                    "joint.length",
                    format!("a sliding joint with a catch runs {least} mm or more"),
                ));
            }
            let width = width.as_ref().map(mm).transpose()?;
            let tail = joint::dovetail(DovetailEnd::Tail, mm(depth)?, width, *fit, None)
                .map_err(|err| wrong("joint.width", err.to_string()))?;
            let (length, beside) = (mm(length)?, catch_apart_mm(tail.wide_mm));
            for (i, b) in holes.iter().enumerate() {
                let close = |a: &&Spot| {
                    let [ahead, right] = a.to(b).map(f64::abs);
                    let in_line = right < SAME && ahead > length - SAME;
                    !in_line && right < beside - SAME
                };
                if let Some(a) = holes[..i].iter().find(close) {
                    return Err(wrong(
                        &format!("holes[{i}].at"),
                        format!(
                            "the ridge of {:?} or {:?} runs into the other's tail: side by side \
                             they need {beside} mm between their middles, and in one line {length} \
                             mm",
                            a.id, b.id
                        ),
                    ));
                }
            }
        }
        let outline = match &self.outline {
            None => None,
            Some(Outline::Circle(circle)) => Some(Drawn::Circle(mm(&circle.d)?)),
            Some(Outline::Rect(rect)) => {
                let radius = rect.corner_radius.as_ref().map(mm).transpose()?;
                let place = shape::Place::new([0.0; 2], 0.0);
                let sides = shape::rect(place, mm(&rect.length)?, mm(&rect.width)?, radius);
                let sides = sides.map_err(|shape::RadiusTooLarge { largest_mm }| {
                    let largest = (largest_mm * 1e3 + 1e-6).floor() / 1e3;
                    Error::Interface {
                        name: name.to_string(),
                        field: "outline.rect.corner_radius".into(),
                        message: format!(
                            "the corner radius does not fit the outline; the largest that fits \
                             is {largest} mm, half its shorter side"
                        ),
                        gone: None,
                        why: Some(Box::new(Why::RadiusTooLarge {
                            largest: largest.to_string(),
                        })),
                    }
                })?;
                Some(Drawn::Sides(sides))
            }
        };
        Ok(Resolved {
            pose: level.then(&Pose::AS_MODELED.turned_about_z(turn).moved([x, y, 0.0])),
            holes,
            outline,
        })
    }
}

/// Where the interface `name` lies in the part `part`: a point of the
/// interface's own space, as [`Resolved::pose`] has it, in the part's.
///
/// It follows from where the part stands. The message says what stands in
/// the way: a part that stands nowhere, one that stands in several places of
/// which none is on this interface, and one that a face of its own holds.
pub fn seat_in(
    state: &ProjectState,
    values: &Evaluation,
    name: &str,
    part: &str,
) -> Result<Pose, String> {
    let interface = state
        .interface(name)
        .ok_or_else(|| format!("the project has no interface {name:?}"))?;
    let of_part = || state.placements().filter(|(_, held)| held.part == part);
    let what = format!("interface {name:?}");
    let stands = |id: &str| unbuilt(state, values, id, &what);
    let mut on_it = of_part()
        .filter(|(_, held)| held.on.interface() == Some(name))
        .map(|(id, _)| id);
    if let Some(first) = on_it.next() {
        // The part goes along with the interface, so where that lies says
        // nothing: the part keeps its geometry when both move (AD-14).
        let (_, pose) = stands(first)?;
        for other in on_it {
            if stands(other)?.1.differs(&pose) {
                return Err(format!(
                    "{part} stands on interface {name:?} in two ways, at {first:?} and {other:?}, \
                 so its holes would have two places"
                ));
            }
        }
        return Ok(Pose::AS_MODELED.seen_from(&pose).tidy());
    }
    let places: Vec<&str> = of_part().map(|(id, _)| id).collect();
    match places.as_slice() {
        [] => Err(format!(
            "{part} stands nowhere yet, so the app cannot tell where interface {name:?} lies in \
                 it; put the part on the interface or on the skeleton with place_part"
        )),
        [id] => {
            let (base, pose) = stands(id)?;
            let lies = interface
                .resolve(name, state, values)
                .map_err(|err| err.to_string())?;
            Ok(lies.pose.seen_from(&base.then(&pose)).tidy())
        }
        all => Err(format!(
            "{part} stands in {} places, and interface {name:?} would lie elsewhere in it at each; \
                 put one of them on the interface",
            all.len()
        )),
    }
}

/// A feature that takes a side of an interface.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Taken {
    pub part: String,
    pub feature: String,
    /// `None` for a sketch that draws the outline, which both sides share.
    pub side: Option<Side>,
}

/// The features that take a side of the interface `name` or draw its
/// outline, suppressed ones too, by part and in the order of its features. A
/// mirrored part has those of its original, and a piece those of the whole
/// part, and neither takes a side itself.
pub fn taken_by(state: &ProjectState, name: &str) -> Vec<Taken> {
    let mut taken = Vec::new();
    for part in state.part_ids() {
        for feature in pieces::own(state, part) {
            let Some(id) = feature.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut found = |side| {
                taken.push(Taken {
                    part: part.to_string(),
                    feature: id.to_string(),
                    side,
                });
            };
            if feature["at"]["interface"] == name {
                found(Side::deserialize(&feature["at"]["side"]).ok());
            }
            let drawn = feature["entities"].as_array().into_iter().flatten();
            if drawn.into_iter().any(|e| e["outline"]["interface"] == name) {
                found(None);
            }
        }
    }
    taken
}

/// The interfaces that the features of `graph` name, each once.
pub fn named_in(graph: &crate::graph::PartGraph) -> BTreeSet<&str> {
    use crate::graph::{Entity, Feature};
    let mut names = BTreeSet::new();
    for feature in &graph.features {
        names.extend(feature.interface().map(|on| on.interface.as_str()));
        if let Feature::Sketch(sketch) = feature {
            names.extend(sketch.entities.iter().filter_map(|entity| match entity {
                Entity::Outline(e) => Some(e.outline.interface.as_str()),
                _ => None,
            }));
        }
    }
    names
}
