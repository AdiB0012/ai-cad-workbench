//! Moving joints: what turns, slides or swings between the placed parts,
//! and where the parts stand once a joint is moved (F-111; architecture,
//! "Moving joints").
//!
//! A [`MovingJoint`] links two places: the part that stands at `moves`
//! hangs on the one at `on`, or on the project itself, and can turn about an
//! axis, slide along one, swing about a point, or only go along. The parts
//! stand where their placements put them, and that is position 0 of every
//! joint. So a joint holds no position: looking at another one changes
//! nothing of the project, and [`moved`] works it out.
//!
//! **One point says where a joint is**, by a name of the skeleton, of an
//! interface or of the moving part itself (F-106, F-119). Both sides of the
//! joint meet there as the parts stand, so where it is in each of them
//! follows from the two placements.
//!
//! **A second name may say where it is on the part it hangs on**, `on_at`.
//! Then the parts can fail to meet: a wishbone that got longer no longer ends
//! where the upright begins. The joint brings them together, and position 0
//! is where they stand once they meet.
//!
//! **Joints may close a loop**, as those of a suspension do. A place may then
//! move by several joints, and whoever moves one of them moves them all
//! ([`moved`]).
//!
//! Turning is counter-clockwise seen from the tip of the axis, and an axis
//! points the positive way of the project's X, Y or Z it lies nearest. So a
//! part that was turned round in its place turns the same way as before, and
//! two wheels on one axle have one direction.

use std::collections::{BTreeMap, BTreeSet};

mod moved;
pub mod shocks;
pub mod ways;
pub mod wheels;

pub use shocks::Net;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::assembly::{
    AxisAnchor, FaceAnchor, Found, Matrix, OnInterface, OnSkeleton, Placement, Pose, dot,
    find_face, named_face, product, shortest_turn, times,
};
use crate::error::{Error, Fault};
use crate::graph::Quantity;
use crate::params::Evaluation;
use crate::skeleton::{FrameKind, along};
use crate::state::ProjectState;
use crate::units::Dimension;
use crate::why::Why;

/// Two parts of a direction are as large as each other within this, as for
/// the worker's axes.
const AS_LARGE: f64 = 1e-6;

/// The sine of the tilt below which a ball is upright, so that it leans to no
/// side.
const UPRIGHT: f64 = 1e-9;

/// Further than any project is large, in millimetres.
const OUT_OF_REACH_MM: f64 = 1e5;

/// How a joint moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// It does not: the part goes along with the one it hangs on.
    Fixed,
    /// It turns about an axis.
    Revolute,
    /// It slides along an axis.
    Slider,
    /// It swings about a point, to any side, and spins about its own axis.
    Ball,
}

/// Where a joint is, by name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum At {
    /// An axis of the moving part, through its origin.
    Axis(AxisAnchor),
    /// A face of the moving part.
    Face(FaceAnchor),
    /// An element of the skeleton (F-117).
    Skeleton(OnSkeleton),
    /// The middle of an interface, and the way it looks (F-118).
    Interface(OnInterface),
}

/// A joint as `assembly.json` holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovingJoint {
    pub kind: Kind,
    /// The place that moves.
    pub moves: String,
    /// The place it hangs on; the project itself when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// A fixed joint has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<At>,
    /// The same spot on the part it hangs on. When absent, that part is taken
    /// to be there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_at: Option<At>,
    /// How far it goes back and forth from where the part stands: angles, or
    /// lengths for a slider. A revolute joint without them turns all the way
    /// round. A ball has only `highest`, how far it tilts to any side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lowest: Option<Quantity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest: Option<Quantity>,
}

/// The positions a joint can take, in degrees or, for a slider, in
/// millimetres. A ball's tilt goes from 0 to `highest`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Range {
    pub lowest: f64,
    pub highest: f64,
    /// It turns all the way round, and stops nowhere.
    pub free: bool,
}

/// Where a joint is in the project while every part stands in its place.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Axle {
    pub point: [f64; 3],
    /// The axis it turns about or slides along, a unit vector, and for a
    /// ball the one it spins about.
    pub direction: [f64; 3],
}

/// Where a joint is on its two parts, before anybody knows where these stand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    kind: Kind,
    at: Offer,
    /// None when only the moving part says where the joint is.
    on_at: Option<Offer>,
}

impl Seat {
    /// The joint in the project, first on the part it moves and then on the
    /// one it hangs on, once these stand at `moves` and `on`.
    ///
    /// A line says nothing of where along it the joint is. The other side
    /// says that, as the parts stand, and between two lines the middle of the
    /// moving part's own face does.
    pub fn axles(&self, moves: &Pose, on: &Pose) -> (Axle, Axle) {
        let at = self.at.seen(moves);
        let Some(on) = self.on_at.map(|on_at| on_at.seen(on)) else {
            let axle = Axle {
                point: at.point(),
                direction: at.direction(),
            };
            return (axle, axle);
        };
        let (mut point, mut on_point) = (at.point(), on.point());
        match self.kind {
            Kind::Ball if at.exact && on.exact => {}
            Kind::Ball if on.exact || !at.exact && at.middle.is_none() => {
                point = at.nearest(on_point);
            }
            Kind::Slider if !(at.line && on.line) => on_point = point,
            _ => on_point = on.nearest(point),
        }
        // A ball that has an axis on one side only is upright as it stands.
        let direction = if at.way.is_some() { &at } else { &on }.direction();
        let on_direction = on.way.map_or(direction, |way| {
            let same = dot(way, direction) >= 0.0;
            way.map(|c| if same { c } else { 0.0 - c })
        });
        (
            Axle { point, direction },
            Axle {
                point: on_point,
                direction: on_direction,
            },
        )
    }
}

/// `way` or its opposite: the one that points the positive way of the X, Y
/// or Z it lies nearest, of two as near the earlier.
fn positive(way: [f64; 3]) -> [f64; 3] {
    let largest = way.iter().fold(0.0_f64, |most, c| most.max(c.abs()));
    let first = way.iter().find(|c| c.abs() >= largest - AS_LARGE);
    let sign = if first.is_some_and(|c| *c < 0.0) {
        -1.0
    } else {
        1.0
    };
    way.map(|c| c * sign + 0.0)
}

/// What a name offers a joint: a definite point, a line it can turn about,
/// and a way it can slide.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Offer {
    middle: Option<[f64; 3]>,
    /// The middle is a point of its own, not halfway along a hole.
    exact: bool,
    /// A point of the line, or of the plane when there is no line.
    through: [f64; 3],
    line: bool,
    /// A unit vector; a ball at a bare point has none.
    way: Option<[f64; 3]>,
    /// All of it is in the space of the part.
    in_part: bool,
}

impl Offer {
    /// The same in the project, once its part stands at `pose`.
    fn seen(self, pose: &Pose) -> Self {
        if !self.in_part {
            return self;
        }
        Self {
            middle: self.middle.map(|point| pose.apply(point)),
            through: pose.apply(self.through),
            way: self.way.map(|way| times(&pose.rotation, way)),
            ..self
        }
    }

    fn point(&self) -> [f64; 3] {
        self.middle.unwrap_or(self.through)
    }

    fn direction(&self) -> [f64; 3] {
        self.way.map_or(along(crate::graph::BaseAxis::Z), positive)
    }

    /// The point of the line that is nearest to `point`.
    fn nearest(&self, point: [f64; 3]) -> [f64; 3] {
        let way = self.direction();
        let off = std::array::from_fn(|i| point[i] - self.through[i]);
        let far = dot(off, way);
        std::array::from_fn(|i| self.through[i] + far * way[i])
    }

    /// Why no joint of the kind `kind` can be there. One side of a ball says
    /// where its middle is, and `beside` another one a line is enough.
    fn problem(&self, kind: Kind, beside: bool) -> Option<&'static str> {
        match kind {
            Kind::Revolute if !self.line || self.way.is_none() => Some(
                "a part turns about an axis: a round face or an axis of the part, an axis of \
                 the skeleton, or an interface",
            ),
            Kind::Slider if self.way.is_none() => {
                Some("a part slides along an axis or square to a flat face, not at a point")
            }
            Kind::Ball if self.middle.is_none() && !(beside && self.line) => Some(
                "a ball swings about a point: a point of the skeleton, a round face of the \
                 part, or an interface",
            ),
            _ => None,
        }
    }
}

/// One of the two sides of a joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The part it moves, `at`.
    Moves,
    /// The part it hangs on, `on_at`.
    On,
}

impl MovingJoint {
    /// Why this can be no joint, whatever the project holds, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        let (lowest, highest) = (self.lowest.is_some(), self.highest.is_some());
        match self.kind {
            Kind::Fixed if self.at.is_some() || self.on_at.is_some() || lowest || highest => {
                return Some("a fixed joint does not move, so it has no at and no range");
            }
            Kind::Fixed => {}
            _ if self.at.is_none() => {
                return Some("it needs at, the name of where the parts meet");
            }
            Kind::Revolute if lowest != highest => {
                return Some("a range has a lowest and a highest value");
            }
            Kind::Slider if !(lowest && highest) => {
                return Some("a slider needs a lowest and a highest value");
            }
            Kind::Ball if lowest || !highest => {
                return Some("a ball needs how far it tilts to any side, and nothing else");
            }
            _ => {}
        }
        if self.on.is_none() && matches!(self.on_at, Some(At::Axis(_) | At::Face(_))) {
            return Some("on_at names a face or an axis of the part it hangs on, so it needs on");
        }
        (self.on.as_ref() == Some(&self.moves)).then_some("a part cannot hang on itself")
    }

    /// The place and the face of its part that one side of the joint is at,
    /// when a face says so. Where that is comes from the part's rebuild.
    pub fn face(&self, side: Side) -> Option<(&str, &str)> {
        let (place, at) = match side {
            Side::Moves => (Some(&self.moves), &self.at),
            Side::On => (self.on.as_ref(), &self.on_at),
        };
        match (place, at) {
            (Some(place), Some(At::Face(face))) => Some((place, &face.face)),
            _ => None,
        }
    }

    /// The name that face has in `state`'s rebuild of the part.
    pub fn face_in<'a>(&'a self, state: &'a ProjectState, side: Side) -> Option<&'a str> {
        let (place, face) = self.face(side)?;
        Some(named_face(state, &state.placement(place)?.part, face))
    }

    fn sides(&self) -> impl Iterator<Item = &At> {
        self.at.iter().chain(&self.on_at)
    }

    /// Whether the joint is at `element` of the skeleton.
    pub fn is_at_element(&self, element: &str) -> bool {
        self.sides()
            .any(|at| matches!(at, At::Skeleton(at) if at.skeleton == element))
    }

    /// Whether the joint is at the interface `name`.
    pub fn is_at_interface(&self, name: &str) -> bool {
        self.sides()
            .any(|at| matches!(at, At::Interface(at) if at.interface == name))
    }

    /// Whether the joint moves the place or carries it.
    pub fn names(&self, place: &str) -> bool {
        self.moves == place || self.on.as_deref() == Some(place)
    }

    /// Every expression of the joint, with the field it stands in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        [("lowest", &self.lowest), ("highest", &self.highest)]
            .into_iter()
            .filter_map(|(field, value)| Some((field.to_string(), value.as_deref()?)))
            .collect()
    }

    /// The same expressions, to be written anew, as when a parameter gets
    /// another name.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        self.lowest.iter_mut().chain(&mut self.highest).collect()
    }

    fn wrong(&self, name: &str, state: &ProjectState, field: &str, message: String) -> Error {
        Error::Joint {
            name: name.to_string(),
            part: self.part(state),
            field: field.to_string(),
            message,
            why: None,
        }
    }

    fn gone(
        &self,
        name: &str,
        state: &ProjectState,
        field: &'static str,
        reference: &str,
        fault: Fault,
        message: String,
    ) -> Error {
        Error::JointReference {
            name: name.to_string(),
            part: self.part(state).map(String::into_boxed_str),
            field,
            reference: reference.to_string(),
            fault,
            message,
        }
    }

    fn part(&self, state: &ProjectState) -> Option<String> {
        Some(state.placement(&self.moves)?.part.clone())
    }

    /// The place the joint moves, once both its places are there and the
    /// parts hang on the project: over other joints or not, one of them has
    /// to be on a part that no joint moves.
    pub fn links<'s>(&self, name: &str, state: &'s ProjectState) -> Result<&'s Placement, Error> {
        let place = |field, place: &str| {
            state.placement(place).ok_or_else(|| {
                let message = "no part stands at a place of this name".to_string();
                self.gone(name, state, field, place, Fault::NoPlace, message)
            })
        };
        let moves = place("moves", &self.moves)?;
        if let Some(on) = &self.on {
            place("on", on)?;
        }
        let others = state.joints().filter(|(other, _)| *other != name);
        let net = Net::with(state, others.chain([(name, self)]));
        // A shock is two pieces, and only a face of it says which one.
        let sides = [
            ("at", Some(&self.moves), &self.at),
            ("on_at", self.on.as_ref(), &self.on_at),
        ];
        for (field, place, at) in sides {
            let shock = place.and_then(|place| net.shocks.get(place));
            if let Some(shock) = shock
                && self.kind != Kind::Fixed
                && !matches!(at, Some(At::Face(_)))
            {
                return Err(self.wrong(name, state, field, shock.hint()));
            }
        }
        if !net.graph().holds(&self.moves) {
            let on = self.on.as_deref().unwrap_or_default();
            let message = format!(
                "nothing holds {} and {on}: the joints that carry them lead to no part that \
                 stands still, and none of them is on the project itself",
                self.moves
            );
            return Err(self.wrong(name, state, "on", message));
        }
        Ok(moves)
    }

    /// The positions the joint can take; none for a fixed one. Position 0,
    /// where the part stands, is one of them.
    pub fn range(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Option<Range>, Error> {
        let dimension = match self.kind {
            Kind::Fixed => return Ok(None),
            Kind::Slider => Dimension::LENGTH,
            Kind::Revolute | Kind::Ball => Dimension::ANGLE,
        };
        let value = |field: &str, source: &Option<Quantity>| {
            let Some(source) = source else {
                return Ok(None);
            };
            let resolved = values.resolve(source, dimension);
            resolved.map(Some).map_err(|err| Error::Joint {
                name: name.to_string(),
                part: self.part(state),
                field: field.to_string(),
                message: err.to_string(),
                why: Why::of(&err).map(Box::new),
            })
        };
        let lowest = value("lowest", &self.lowest)?;
        let Some(highest) = value("highest", &self.highest)? else {
            return Ok(Some(Range {
                lowest: -180.0,
                highest: 180.0,
                free: true,
            }));
        };
        let wrong = |field, message: &str| self.wrong(name, state, field, message.to_string());
        let lowest = lowest.unwrap_or(0.0);
        if self.kind == Kind::Ball && !(highest > 0.0 && highest <= 180.0) {
            let message = "a ball tilts by more than 0 and by at most 180 degrees";
            return Err(wrong("highest", message));
        }
        if lowest > 0.0 || highest < 0.0 {
            let field = if lowest > 0.0 { "lowest" } else { "highest" };
            let message = "the part stands at 0 in its place, so the range goes from 0 or below \
                           to 0 or above";
            return Err(wrong(field, message));
        }
        if highest <= lowest {
            return Err(wrong("highest", "the two are the same, so nothing moves"));
        }
        if self.kind == Kind::Revolute && !(lowest >= -360.0 && highest <= 360.0) {
            let field = if lowest < -360.0 { "lowest" } else { "highest" };
            let message = "it is at most a full turn, 360 degrees, either way; one that turns \
                           freely has no range";
            return Err(wrong(field, message));
        }
        Ok(Some(Range {
            lowest,
            highest,
            free: false,
        }))
    }

    /// The positions the joint can take, once all that needs no rebuild is
    /// known to hold: only whether its face is there is left open.
    pub fn resolve(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Option<Range>, Error> {
        self.links(name, state)?;
        let range = self.range(name, state, values)?;
        for side in [Side::Moves, Side::On] {
            if self.face(side).is_none() {
                self.offer(name, state, values, side, None)?;
            }
        }
        Ok(range)
    }

    /// Where the joint is; none for a fixed one. `rebuilt` gives the
    /// `rebuild_part` results of the part it moves and of the one it hangs
    /// on. Only a side at a face needs its own.
    pub fn seat(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
        rebuilt: [Option<&Value>; 2],
    ) -> Result<Option<Seat>, Error> {
        let offer = |side, rebuilt| self.offer(name, state, values, side, rebuilt);
        let at = offer(Side::Moves, rebuilt[0])?;
        let on_at = offer(Side::On, rebuilt[1])?;
        let Some(at) = at else { return Ok(None) };
        if self.kind == Kind::Ball
            && at.middle.is_none()
            && on_at.is_some_and(|on| on.middle.is_none())
        {
            let message = "both sides of a ball give a line, and none the point it swings about";
            return Err(self.wrong(name, state, "on_at", message.to_string()));
        }
        Ok(Some(Seat {
            kind: self.kind,
            at,
            on_at,
        }))
    }

    /// Where one side of the joint is, once a joint of its kind can be there.
    fn offer(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
        side: Side,
        rebuilt: Option<&Value>,
    ) -> Result<Option<Offer>, Error> {
        let (at, beside) = match side {
            Side::Moves => (&self.at, self.on_at.is_some()),
            Side::On => (&self.on_at, true),
        };
        let Some(at) = at else { return Ok(None) };
        let field = match (side, at) {
            (Side::Moves, At::Axis(_)) => "at.axis",
            (Side::Moves, At::Face(_)) => "at.face",
            (Side::Moves, At::Skeleton(_)) => "at.skeleton",
            (Side::Moves, At::Interface(_)) => "at.interface",
            (Side::On, At::Axis(_)) => "on_at.axis",
            (Side::On, At::Face(_)) => "on_at.face",
            (Side::On, At::Skeleton(_)) => "on_at.skeleton",
            (Side::On, At::Interface(_)) => "on_at.interface",
        };
        let offer = match at {
            At::Axis(AxisAnchor { axis }) => Offer {
                middle: Some([0.0; 3]),
                exact: true,
                line: true,
                way: Some(along(*axis)),
                in_part: true,
                ..Offer::default()
            },
            At::Face(_) => self.at_face(name, state, side, field, rebuilt)?,
            At::Skeleton(OnSkeleton { skeleton }) => {
                let element = state.skeleton_element(skeleton).ok_or_else(|| {
                    let message = "the skeleton has no such element".to_string();
                    self.gone(name, state, field, skeleton, Fault::NoElement, message)
                })?;
                let frame = element
                    .resolve(skeleton, values)
                    .map_err(|err| self.wrong(name, state, field, err.to_string()))?;
                let point = frame.kind == FrameKind::Point;
                Offer {
                    middle: point.then_some(frame.point),
                    exact: point,
                    through: frame.point,
                    line: frame.kind == FrameKind::Axis,
                    way: frame.direction,
                    in_part: false,
                }
            }
            At::Interface(OnInterface { interface }) => {
                let shared = state.interface(interface).ok_or_else(|| {
                    let message = "the project has no such interface".to_string();
                    self.gone(name, state, field, interface, Fault::NoInterface, message)
                })?;
                let lies = shared
                    .resolve(interface, state, values)
                    .map_err(|err| self.wrong(name, state, field, err.to_string()))?;
                Offer {
                    middle: Some(lies.pose.move_mm),
                    exact: true,
                    through: lies.pose.move_mm,
                    line: true,
                    way: Some(lies.pose.rotation.map(|row| row[2])),
                    in_part: false,
                }
            }
        };
        match offer.problem(self.kind, beside) {
            Some(message) => Err(self.wrong(name, state, field, message.to_string())),
            None => Ok(Some(offer)),
        }
    }

    fn at_face(
        &self,
        name: &str,
        state: &ProjectState,
        side: Side,
        field: &'static str,
        rebuilt: Option<&Value>,
    ) -> Result<Offer, Error> {
        let (_, face) = self.face(side).unwrap_or_default();
        let called = self.face_in(state, side).unwrap_or(face);
        let fault = |fault, message: String| self.gone(name, state, field, face, fault, message);
        match find_face(rebuilt, called) {
            Found::None => Err(fault(
                Fault::NoFace,
                "the part has no face of this name".into(),
            )),
            Found::Several(pieces) => Err(fault(
                Fault::SeveralFaces,
                format!("it names {pieces} faces that lie on no one plane or axis"),
            )),
            Found::NoFrame => Err(self.wrong(
                name,
                state,
                field,
                format!("{face:?} is neither flat nor round, so nothing moves about it"),
            )),
            Found::One(frame) => Ok(Offer {
                middle: match frame.kind {
                    FrameKind::Point => Some(frame.point),
                    FrameKind::Axis => middle_of(rebuilt, called, &frame),
                    FrameKind::Plane | FrameKind::Space => None,
                },
                exact: frame.kind == FrameKind::Point,
                through: frame.point,
                line: frame.kind == FrameKind::Axis,
                way: frame.direction,
                in_part: true,
            }),
        }
    }
}

/// The point halfway along the round faces named `name`, on their axis: the
/// worker says from where to where they go (`along_mm`, from the axis' own
/// point).
fn middle_of(rebuilt: Option<&Value>, name: &str, axis: &crate::Frame) -> Option<[f64; 3]> {
    let way = axis.direction?;
    let ends = ["bodies", "standard_parts"]
        .into_iter()
        .filter_map(|group| rebuilt?.get(group)?.as_object())
        .flat_map(|group| group.values())
        .filter_map(|solid| solid.get("frames")?.get(name)?.get("along_mm"))
        .filter_map(|ends| <[f64; 2]>::deserialize(ends).ok());
    let (from, to) = ends
        .map(|[from, to]| (from, to))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
    let half = (from + to) / 2.0;
    Some(std::array::from_fn(|i| axis.point[i] + way[i] * half))
}

/// Between the place of a shock and its feature, in the name of the half that
/// goes in and out: the rod of the shock `damper` at the place `shock_fl` is
/// the piece `shock_fl/damper` ([`shocks`]). No name of a place or a feature
/// holds this character.
pub const HALF: char = '/';

/// A joint with every number of it, as [`moved`] takes it. One that could
/// not be worked out has no `axles` or no `range`, and moves nothing itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub name: String,
    pub kind: Kind,
    pub moves: String,
    pub on: Option<String>,
    /// Where the joint is on the part it moves and on the one it hangs on, as
    /// these stand in their places ([`Seat::axles`]).
    pub axles: Option<(Axle, Axle)>,
    pub range: Option<Range>,
    /// What a slider's position is called when nothing has moved: the length
    /// of a shock is said as a length. `range` counts from there.
    pub zero: f64,
}

/// What is to move, and how far.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Asked {
    /// A joint, and the position it is to take: one number, in degrees or
    /// millimetres, and for a ball three angles, how far it tilts, to which
    /// side, and how far it spins.
    Joint { joint: String, position: Vec<f64> },
    /// A place that hangs on a loop, and how far its part's origin goes up,
    /// as the wheel of a car over a bump. Up is along Z of the project, and
    /// counts from where the part is with only what the loop hangs on moved.
    Lift { place: String, up_mm: f64 },
}

impl Asked {
    /// The joint `name` at `position`.
    pub fn joint(name: &str, position: &[f64]) -> Self {
        Self::Joint {
            joint: name.to_string(),
            position: position.to_vec(),
        }
    }

    /// The place `name` goes up by `up_mm`, or down.
    pub fn lift(name: &str, up_mm: f64) -> Self {
        Self::Lift {
            place: name.to_string(),
            up_mm,
        }
    }
}

/// Where the parts stand with some joints moved.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Moved {
    /// Where every joint that can move is now. One that was asked for is at
    /// the position asked for, or as near to it as it gets.
    pub positions: BTreeMap<String, Vec<f64>>,
    /// How far up each place went that can be lifted ([`Asked::Lift`]).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub lifts: BTreeMap<String, f64>,
    /// Each place that stands elsewhere than its placement puts it, and each
    /// half of a bought part that does ([`HALF`]).
    pub poses: BTreeMap<String, Pose>,
    /// The joints of a loop that only go along: nothing can be asked of them
    /// where the parts stand.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub follows: BTreeSet<String>,
    /// Why what was asked for last did not go all the way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<Stopped>,
    /// The loops whose parts do not meet, however they are turned. They stay
    /// in their places.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<OpenLoop>,
}

/// What ends the travel of a joint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stopped {
    /// This joint is at the end of its own range.
    Joint { joint: String, highest: bool },
    /// The parts reach no further: two of them are in line.
    Reach,
}

/// A loop of joints that cannot be closed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpenLoop {
    /// The joint whose two sides stay furthest apart.
    pub joint: String,
    pub gap_mm: f64,
    pub gap_deg: f64,
    /// The places in the loop.
    pub places: Vec<String>,
}

/// Where the parts stand once all that `asked` names moved, what it asks for
/// last at the end. All others are at 0, except in a loop,
/// where they go where the parts take them. `placed` says where each part
/// stands in its place.
///
/// A joint that is in no loop is moved where it was with all parts in their
/// places, and then taken along by what it hangs on, the outermost joint
/// first (the product of exponentials; Lynch and Park, "Modern Robotics",
/// 4.1). So the order makes no difference among those. The joints of a loop
/// are solved together ([`crate::linkage`]): there the one asked for last
/// gets its position, and the others keep theirs as far as they can.
pub fn moved(links: &[Link], placed: &BTreeMap<String, Pose>, asked: &[Asked]) -> Moved {
    moved::moved(links, placed, asked)
}

/// How far a place goes up and down in its loop.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Travel {
    /// Millimetres from where its part stands; below 0 is down.
    pub lowest: f64,
    pub highest: f64,
    /// What ends it there: at the lowest first.
    pub ends: [Option<Stopped>; 2],
}

/// How far the part at `place` can be lifted ([`Asked::Lift`]), with all else
/// as `asked` has it. None for a place that cannot be.
pub fn travel(
    links: &[Link],
    placed: &BTreeMap<String, Pose>,
    asked: &[Asked],
    place: &str,
) -> Option<Travel> {
    let own = |asked: &&Asked| matches!(asked, Asked::Lift { place: other, .. } if other == place);
    let mut asked: Vec<Asked> = asked.iter().filter(|one| !own(one)).cloned().collect();
    asked.push(Asked::lift(place, 0.0));
    let last = asked.len() - 1;
    let mut end = |up_mm| {
        asked[last] = Asked::lift(place, up_mm);
        let there = moved(links, placed, &asked);
        Some((*there.lifts.get(place)?, there.stopped))
    };
    let (lowest, low_end) = end(-OUT_OF_REACH_MM)?;
    let (highest, high_end) = end(OUT_OF_REACH_MM)?;
    Some(Travel {
        lowest,
        highest,
        ends: [low_end, high_end],
    })
}

impl Link {
    /// The position in which the part stands in its place. A ball between two
    /// parts that each have an axis tilts there as these two do.
    fn at_rest(&self) -> Option<Vec<f64>> {
        let rest = match self.kind {
            Kind::Fixed => return None,
            Kind::Revolute | Kind::Slider => vec![0.0],
            Kind::Ball => self.angles(&Pose::AS_MODELED.rotation)?,
        };
        self.held(&rest)
    }

    /// The position of a ball once its part has turned by `rotation` from its
    /// place, seen from the part it hangs on.
    fn angles(&self, rotation: &Matrix) -> Option<Vec<f64>> {
        let (axle, on) = self.axles?;
        let way = on.direction;
        let rotation = product(rotation, &shortest_turn(way, axle.direction));
        let leans = times(&rotation, way);
        let hinge = cross(way, leans);
        let sin = dot(hinge, hinge).sqrt();
        let mark = square_to(way);
        let about = |from, to| dot(cross(from, to), way).atan2(dot(from, to)).to_degrees();
        let tilt = sin.atan2(dot(way, leans)).to_degrees();
        let (side, spun) = if sin <= UPRIGHT {
            (0.0, rotation)
        } else {
            let hinge = hinge.map(|c| c / sin);
            (about(mark, hinge), product(&turn(hinge, -tilt), &rotation))
        };
        Some(vec![tilt, side, about(mark, times(&spun, mark))])
    }

    /// The position `held` as it is said to the user.
    fn said(&self, held: Vec<f64>) -> Vec<f64> {
        held.into_iter().map(|value| value + self.zero).collect()
    }

    /// The position the user means by `said`.
    fn meant(&self, said: &[f64]) -> Vec<f64> {
        said.iter().map(|value| value - self.zero).collect()
    }

    /// `position` within what the joint can do. None for a joint that does
    /// not move, and for a position that is none of this kind.
    fn held(&self, position: &[f64]) -> Option<Vec<f64>> {
        let range = self.range?;
        self.axles?;
        if !position.iter().all(|value| value.is_finite()) {
            return None;
        }
        match (self.kind, position) {
            (Kind::Revolute, [angle]) if range.free => Some(vec![whole(*angle)]),
            (Kind::Revolute | Kind::Slider, [value]) => {
                Some(vec![value.clamp(range.lowest, range.highest)])
            }
            (Kind::Ball, [tilt, side, spin]) => Some(vec![
                tilt.clamp(0.0, range.highest),
                whole(*side),
                whole(*spin),
            ]),
            _ => None,
        }
    }

    /// The way everything on the joint goes from its place to `position`,
    /// while what it hangs on stays. A joint that is not worked out has no
    /// position, so it is at rest like a fixed one: it moves nothing itself,
    /// and goes along with what it hangs on.
    fn step(&self, position: Option<&Vec<f64>>) -> Pose {
        let (Some((axle, on)), Some(position)) = (self.axles, position) else {
            return Pose::AS_MODELED;
        };
        let way = on.direction;
        let step = match (self.kind, position.as_slice()) {
            (Kind::Revolute, [angle]) => about_point(&turn(way, *angle), on.point),
            (Kind::Slider, [far]) => Pose {
                move_mm: way.map(|c| c * far),
                ..Pose::AS_MODELED
            },
            (Kind::Ball, [tilt, side, spin]) => {
                let hinge = times(&turn(way, *side), square_to(way));
                let rotation = product(&turn(hinge, *tilt), &turn(way, *spin));
                about_point(&rotation, on.point)
            }
            _ => return Pose::AS_MODELED,
        };
        if axle == on {
            return step;
        }
        // The part comes to the one it hangs on, turned the shortest way.
        let rotation = shortest_turn(axle.direction, way);
        let meets = Pose {
            move_mm: std::array::from_fn(|i| on.point[i] - times(&rotation, axle.point)[i]),
            rotation,
        };
        step.then(&meets)
    }
}

/// The same angle within half a turn either way.
fn whole(angle: f64) -> f64 {
    if angle.abs() <= 180.0 {
        angle
    } else {
        (angle + 180.0).rem_euclid(360.0) - 180.0
    }
}

/// The unit vector a ball with the axis `way` tilts about when it leans to
/// side 0: towards the project's axis after the one `way` lies nearest, from
/// X to Y, from Y to Z and from Z to X. Side 90 is then the one after that.
pub(crate) fn square_to(way: [f64; 3]) -> [f64; 3] {
    let largest = way.iter().fold(0.0_f64, |most, c| most.max(c.abs()));
    let nearest = way.iter().position(|c| c.abs() >= largest - AS_LARGE);
    let next = (nearest.unwrap_or(2) + 1) % 3;
    let mut towards = [0.0; 3];
    towards[next] = 1.0;
    let off = dot(towards, way);
    let level: [f64; 3] = std::array::from_fn(|i| towards[i] - off * way[i]);
    let long = dot(level, level).sqrt();
    cross(way, level.map(|c| c / long))
}

pub(crate) fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The turn about the unit vector `way` by `degrees` (Rodrigues' formula),
/// exact for quarter turns about X, Y and Z.
pub(crate) fn turn(way: [f64; 3], degrees: f64) -> Matrix {
    let (sin, cos) = crate::assembly::sin_cos(degrees);
    let [x, y, z] = way;
    let over = [[0.0, -z, y], [z, 0.0, -x], [-y, x, 0.0]];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let one = if i == j { cos } else { 0.0 };
            one + sin * over[i][j] + (1.0 - cos) * way[i] * way[j]
        })
    })
}

/// `rotation` about `point` instead of the origin.
pub(crate) fn about_point(rotation: &Matrix, point: [f64; 3]) -> Pose {
    let goes = times(rotation, point);
    Pose {
        rotation: rotation.map(|row| row.map(|c| c + 0.0)),
        move_mm: std::array::from_fn(|i| point[i] - goes[i] + 0.0),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::state::ChangeSet;

    fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    /// The front left corner of a car: an upright on its king pin, which
    /// leans, with a wheel on it, and a cap on the wheel.
    fn corner() -> ProjectState {
        let mut state = ProjectState::new();
        let axle = json!({ "kind": "axis", "axis": "Y", "through": ["200 mm", "0 mm", "50 mm"] });
        let pin = json!({ "kind": "point", "at": ["200 mm", "70 mm", "50 mm"] });
        let on = |part: &str, element: &str, y: &str| -> Placement {
            read(json!({ "part": part, "on": { "skeleton": element },
                         "offset": ["0 mm", y, "0 mm"] }))
        };
        let change = ChangeSet::default()
            .set_parameter("lock", "30 deg")
            .set_part("upright", json!({ "aliases": { "pin": "king_pin.wall" } }))
            .set_part("wheel", json!({}))
            .set_part("cap", json!({}))
            .set_element("front_axle", read(axle))
            .set_element("knuckle", read(pin))
            .set_element("ground", read(json!({ "kind": "plane", "plane": "XY" })))
            .set_placement("upright_fl", on("upright", "knuckle", "0 mm"))
            .set_placement("wheel_fl", on("wheel", "front_axle", "90 mm"))
            .set_placement("cap_fl", on("cap", "front_axle", "110 mm"));
        state.apply(&change).unwrap();
        state
    }

    fn steer() -> Value {
        json!({ "kind": "revolute", "moves": "upright_fl", "at": { "face": "pin" },
                "lowest": "-lock", "highest": "lock" })
    }

    fn with(state: &ProjectState, joints: &[(&str, Value)]) -> ProjectState {
        let mut state = state.clone();
        for (name, joint) in joints {
            let change = ChangeSet::default().set_joint(name, read(joint.clone()));
            state.apply(&change).unwrap();
        }
        state
    }

    /// The upright's rebuild: its king pin's bore, along the unit vector
    /// `way` through its origin, and a ball.
    fn upright(way: [f64; 3]) -> Value {
        json!({ "bodies": { "main": {
            "names": { "king_pin.wall": 1, "base.end": 1, "stud.side[a]": 1, "blend.face": 1,
                       "ribs.side": 2 },
            "frames": {
                "king_pin.wall": { "kind": "axis", "point": [0.0, 0.0, 0.0], "direction": way,
                                   "along_mm": [-6.0, 14.0] },
                "base.end": { "kind": "plane", "point": [0.0, 0.0, 9.0],
                              "direction": [0.0, 0.0, 1.0] },
                "stud.side[a]": { "kind": "point", "point": [1.0, 2.0, 3.0] },
            }
        } } })
    }

    fn seat(state: &ProjectState, name: &str) -> Result<Option<Seat>, Error> {
        let joint = state.joint(name).unwrap();
        joint.seat(
            name,
            state,
            &state.params().evaluate(),
            [Some(&upright([0.0, 0.0, 1.0])); 2],
        )
    }

    /// The links of `state`, with the upright's bore along `way`, and where
    /// its parts stand.
    fn linked(state: &ProjectState, way: [f64; 3]) -> (Vec<Link>, BTreeMap<String, Pose>) {
        let values = state.params().evaluate();
        let placed: BTreeMap<String, Pose> = state
            .placements()
            .map(|(id, placement)| {
                let mount = placement.mount(id, state, &values).unwrap();
                let anchor = placement.anchored(id, state, None).unwrap();
                (id.to_string(), mount.pose(&anchor))
            })
            .collect();
        let links = state
            .joints()
            .map(|(name, joint)| {
                joint.links(name, state).unwrap();
                let rebuilt = upright(way);
                let rebuilt = [Some(&rebuilt); 2];
                let seat = joint.seat(name, state, &values, rebuilt).unwrap();
                let on = joint.on.as_ref().map_or(Pose::AS_MODELED, |on| placed[on]);
                Link {
                    name: name.to_string(),
                    kind: joint.kind,
                    moves: joint.moves.clone(),
                    on: joint.on.clone(),
                    axles: seat.map(|seat| seat.axles(&placed[&joint.moves], &on)),
                    range: joint.range(name, state, &values).unwrap(),
                    zero: 0.0,
                }
            })
            .collect();
        (links, placed)
    }

    fn at(positions: &[(&str, &[f64])]) -> Vec<Asked> {
        let asked = positions.iter();
        asked.map(|(joint, to)| Asked::joint(joint, to)).collect()
    }

    fn close(a: [f64; 3], b: [f64; 3]) {
        assert!(
            a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9),
            "{a:?} is not {b:?}"
        );
    }

    /// "An upright with a wheel swings by 30 degrees each way about its king
    /// pin, and both limits hold."
    #[test]
    fn an_upright_swings_about_its_king_pin_and_takes_the_wheel_along() {
        let state = with(
            &corner(),
            &[
                ("steer_fl", steer()),
                (
                    "spin_fl",
                    json!({ "kind": "revolute", "moves": "wheel_fl", "on": "upright_fl",
                            "at": { "skeleton": "front_axle" } }),
                ),
                (
                    "cap",
                    json!({ "kind": "fixed", "moves": "cap_fl", "on": "wheel_fl" }),
                ),
            ],
        );
        let (links, placed) = linked(&state, [0.0, 0.0, 1.0]);
        let still = moved(&links, &placed, &at(&[("steer_fl", &[0.0])]));
        assert!(still.poses.is_empty());

        // The knuckle is at (200, 70); the wheel stands 20 mm further out.
        for (asked, took) in [(30.0, 30.0), (-30.0, -30.0), (75.0, 30.0), (-31.0, -30.0)] {
            let there = moved(&links, &placed, &at(&[("steer_fl", &[asked])]));
            assert_eq!(there.positions["steer_fl"], [took]);
            let (sin, cos) = f64::to_radians(took).sin_cos();
            let along = |out: f64| [200.0 - out * sin, 70.0 + out * cos, 50.0];
            close(there.poses["upright_fl"].move_mm, along(0.0));
            close(there.poses["wheel_fl"].move_mm, along(20.0));
            close(there.poses["cap_fl"].move_mm, along(40.0));
        }

        // The steered wheel turns about its own axle, which went along.
        assert_eq!(
            Net::of(&state).carried("upright_fl"),
            ["cap_fl", "wheel_fl"]
        );
        assert_eq!(Net::of(&state).carried("cap_fl"), [""; 0]);
        let both = at(&[("steer_fl", &[30.0]), ("spin_fl", &[90.0])]);
        let there = moved(&links, &placed, &both);
        let (sin, cos) = f64::to_radians(30.0).sin_cos();
        let wheel = &there.poses["wheel_fl"];
        close(wheel.move_mm, [200.0 - 20.0 * sin, 70.0 + 20.0 * cos, 50.0]);
        // Its own X, which pointed forwards, points down.
        close(times(&wheel.rotation, [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        assert_eq!(wheel, &there.poses["wheel_fl"]);
        let cap = &there.poses["cap_fl"];
        close(times(&cap.rotation, [1.0, 0.0, 0.0]), [0.0, 0.0, -1.0]);
        // A wheel stops nowhere: once round is where it was.
        let round = moved(&links, &placed, &at(&[("spin_fl", &[450.0])]));
        assert_eq!(round.positions["spin_fl"], [90.0]);
        // Every joint that moves says where it is, asked for or not, and of
        // two positions for one joint the last counts.
        let twice = at(&[("spin_fl", &[10.0]), ("spin_fl", &[20.0])]);
        let there = moved(&links, &placed, &twice).positions;
        assert_eq!(there["spin_fl"], [20.0]);
        assert_eq!((there["steer_fl"].as_slice(), there.len()), (&[0.0][..], 2));
    }

    /// A joint that is broken, or waits for a rebuild, stays at 0. The joints
    /// on both sides of it go on working.
    #[test]
    fn a_joint_that_is_not_worked_out_holds_up_no_other() {
        let spin = json!({ "kind": "revolute", "moves": "wheel_fl", "on": "upright_fl",
                           "at": { "skeleton": "front_axle" } });
        let cap = json!({ "kind": "revolute", "moves": "cap_fl", "on": "wheel_fl",
                          "at": { "skeleton": "front_axle" } });
        let joints = [("steer_fl", steer()), ("spin_fl", spin), ("cap", cap)];
        let (mut links, placed) = linked(&with(&corner(), &joints), [0.0, 0.0, 1.0]);
        let asked = |names: &[&str]| -> Vec<Asked> {
            let one = |name: &&str| at(&[(*name, &[20.0])]);
            names.iter().flat_map(one).collect()
        };
        let sound = moved(&links, &placed, &asked(&["steer_fl", "cap"]));
        let spin = links.iter_mut().find(|l| l.name == "spin_fl").unwrap();
        (spin.axles, spin.range) = (None, None);
        let there = moved(&links, &placed, &asked(&["steer_fl", "spin_fl", "cap"]));
        assert_eq!(there.poses, sound.poses);
        assert_eq!(there.poses.len(), 3);
        assert!(!there.positions.contains_key("spin_fl"));
    }

    /// The bore says where the axis is, so it leans with the part and stays
    /// with the bore when the part is edited (F-106).
    #[test]
    fn a_joint_keeps_to_its_face_when_the_part_changes() {
        let state = with(&corner(), &[("steer_fl", steer())]);
        for lean in [0.0_f64, 7.0, 12.0] {
            let (sin, cos) = lean.to_radians().sin_cos();
            let (links, placed) = linked(&state, [0.0, -sin, cos]);
            let (axle, _) = links[0].axles.unwrap();
            close(axle.direction, [0.0, -sin, cos]);
            // The middle of the bore, 4 mm up along it.
            close(axle.point, [200.0, 70.0 - 4.0 * sin, 50.0 + 4.0 * cos]);
            let there = moved(&links, &placed, &at(&[("steer_fl", &[20.0])]));
            // What lies on the king pin stays there.
            let pose = &there.poses["upright_fl"];
            for far in [-6.0, 14.0] {
                let point = [0.0, -sin * far, cos * far];
                close(pose.apply(point), placed["upright_fl"].apply(point));
            }
        }
    }

    /// A part put in its place the other way round turns the same way.
    #[test]
    fn a_joint_turns_the_same_way_however_the_part_stands() {
        for way in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [-0.6, 0.0, -0.8]] {
            let at = Offer {
                way: Some(way),
                in_part: true,
                ..Offer::default()
            };
            let seat = Seat {
                kind: Kind::Revolute,
                at,
                on_at: None,
            };
            let (axle, _) = seat.axles(&Pose::AS_MODELED, &Pose::AS_MODELED);
            assert!(axle.direction[2] > 0.0, "{axle:?}");
        }
        // Halfway between two axes the earlier one says which way is on.
        let half = std::f64::consts::FRAC_1_SQRT_2;
        assert_eq!(positive([-half, 0.0, half]), [half, 0.0, -half]);
    }

    #[test]
    fn a_slider_goes_along_its_axis_between_its_ends() {
        let state = with(
            &corner(),
            &[(
                "travel",
                json!({ "kind": "slider", "moves": "upright_fl", "at": { "skeleton": "ground" },
                        "lowest": "-5 mm", "highest": "20 mm" }),
            )],
        );
        let (links, placed) = linked(&state, [0.0, 0.0, 1.0]);
        for (asked, took) in [(12.5, 12.5), (90.0, 20.0), (-90.0, -5.0)] {
            let there = moved(&links, &placed, &at(&[("travel", &[asked])]));
            assert_eq!(there.positions["travel"], [took]);
            close(
                there.poses["upright_fl"].move_mm,
                [200.0, 70.0, 50.0 + took],
            );
            // The wheel hangs on nothing, so it stays.
            assert_eq!(there.poses.len(), 1);
        }
    }

    /// A ball tilts to any side by as much as it may, whatever the side, and
    /// its point never moves.
    #[test]
    fn a_ball_swings_about_its_point_to_any_side() {
        let state = with(
            &corner(),
            &[(
                "rod",
                json!({ "kind": "ball", "moves": "wheel_fl", "on": "upright_fl",
                        "at": { "skeleton": "knuckle" }, "highest": "25 deg" }),
            )],
        );
        let (links, placed) = linked(&state, [0.0, 0.0, 1.0]);
        let up = |pose: &Pose| times(&pose.rotation, [0.0, 0.0, 1.0]);
        let (sin, cos) = f64::to_radians(25.0).sin_cos();
        for (side, leans) in [
            (0.0, [sin, 0.0, cos]),
            (90.0, [0.0, sin, cos]),
            (180.0, [-sin, 0.0, cos]),
        ] {
            let there = moved(&links, &placed, &at(&[("rod", &[60.0, side, 70.0])]));
            assert_eq!(there.positions["rod"], [25.0, side, 70.0]);
            let pose = &there.poses["wheel_fl"];
            close(up(pose), leans);
            // The knuckle, 20 mm in from the wheel's origin.
            let knuckle = [0.0, -20.0, 0.0];
            close(pose.apply(knuckle), [200.0, 70.0, 50.0]);
        }
        // Upright, it only spins.
        let there = moved(&links, &placed, &at(&[("rod", &[0.0, 90.0, 30.0])]));
        close(up(&there.poses["wheel_fl"]), [0.0, 0.0, 1.0]);
        assert_eq!(there.poses.len(), 1);
        // A position of another kind, or none at all, moves nothing.
        for wrong in [&[5.0][..], &[f64::NAN, 0.0, 0.0], &[]] {
            let there = moved(&links, &placed, &at(&[("rod", wrong)]));
            assert!(there.poses.is_empty(), "{wrong:?}");
            assert_eq!(there.positions["rod"], [0.0; 3]);
        }
    }

    #[test]
    fn each_kind_takes_the_names_that_can_carry_it() {
        let state = corner();
        let of = |kind: &str, at: Value| {
            let mut joint = json!({ "kind": kind, "moves": "upright_fl", "at": at });
            if kind != "revolute" {
                joint["highest"] = json!("10 deg");
            }
            if kind == "slider" {
                joint["lowest"] = json!("0 mm");
            }
            seat(&with(&state, &[("j", joint)]), "j")
        };
        let bore = json!({ "face": "pin" });
        let flat = json!({ "face": "base.end" });
        let stud = json!({ "face": "stud.side[a]" });
        let own = json!({ "axis": "Y" });
        let axis = json!({ "skeleton": "front_axle" });
        let plane = json!({ "skeleton": "ground" });
        let point = json!({ "skeleton": "knuckle" });
        for (kind, takes, refuses) in [
            (
                "revolute",
                [&bore, &own, &axis].as_slice(),
                [&flat, &stud, &plane, &point].as_slice(),
            ),
            (
                "slider",
                &[&bore, &own, &axis, &flat, &plane],
                &[&stud, &point],
            ),
            (
                "ball",
                &[&bore, &own, &stud, &point],
                &[&flat, &axis, &plane],
            ),
        ] {
            for at in takes {
                assert!(of(kind, (*at).clone()).unwrap().is_some(), "{kind} {at}");
            }
            for at in refuses {
                let err = of(kind, (*at).clone()).unwrap_err();
                assert!(matches!(err, Error::Joint { .. }), "{kind} {at}: {err:?}");
            }
        }
        // A ball sits halfway along its bore.
        assert_eq!(
            of("ball", bore).unwrap().unwrap().at.point(),
            [0.0, 0.0, 4.0]
        );
        for (at, fault) in [
            (json!({ "face": "gone.wall" }), Fault::NoFace),
            (json!({ "face": "ribs.side" }), Fault::SeveralFaces),
            (json!({ "skeleton": "rear_axle" }), Fault::NoElement),
            (json!({ "interface": "hub" }), Fault::NoInterface),
        ] {
            match of("revolute", at.clone()).unwrap_err() {
                Error::JointReference {
                    fault: is, part, ..
                } => {
                    assert_eq!((is, part.as_deref()), (fault, Some("upright")), "{at}");
                }
                other => panic!("{at}: {other:?}"),
            }
        }
        let err = of("revolute", json!({ "face": "blend.face" })).unwrap_err();
        assert!(err.to_string().contains("neither flat nor round"), "{err}");
    }

    #[test]
    fn the_joints_hang_on_something_that_stands() {
        let state = with(&corner(), &[("steer_fl", steer())]);
        let fixed = |moves: &str, on: &str| json!({ "kind": "fixed", "moves": moves, "on": on });
        let ring = [
            ("a", fixed("wheel_fl", "cap_fl")),
            ("b", fixed("cap_fl", "wheel_fl")),
        ];
        let turning = with(&state, &ring);
        for name in ["a", "b"] {
            let joint = turning.joint(name).unwrap();
            let err = joint.links(name, &turning).unwrap_err().to_string();
            assert!(err.contains("nothing holds"), "{err}");
        }
        assert!(
            turning
                .joint("steer_fl")
                .unwrap()
                .links("steer_fl", &turning)
                .is_ok()
        );
        // One that holds any of its parts holds the ring.
        let held = with(&turning, &[("c", fixed("cap_fl", "upright_fl"))]);
        for (name, joint) in held.joints() {
            assert!(joint.links(name, &held).is_ok(), "{name}");
        }
        assert_eq!(Net::of(&held).carried("upright_fl"), ["cap_fl", "wheel_fl"]);
        for (joint, field) in [
            (fixed("mirror", "wheel_fl"), "moves"),
            (fixed("cap_fl", "mirror"), "on"),
        ] {
            let state = with(&state, &[("j", joint)]);
            match state.joint("j").unwrap().links("j", &state) {
                Err(Error::JointReference { field: at, .. }) => assert_eq!(at, field),
                other => panic!("{other:?}"),
            }
        }
        // Nothing moves on a ring, and nothing hangs for ever.
        let links: Vec<Link> = [("a", "x", "y"), ("b", "y", "x"), ("c", "z", "y")]
            .into_iter()
            .map(|(name, moves, on)| Link {
                name: name.into(),
                kind: Kind::Revolute,
                moves: moves.into(),
                on: Some(on.into()),
                axles: None,
                range: None,
                zero: 0.0,
            })
            .collect();
        let placed = ["x", "y", "z"].map(|p| (p.to_string(), Pose::AS_MODELED));
        let there = moved(&links, &BTreeMap::from(placed), &at(&[("a", &[9.0])]));
        assert_eq!(there, Moved::default());
    }

    #[test]
    fn a_range_holds_the_place_the_part_stands_in() {
        let state = corner();
        let range = |lowest: &str, highest: &str| {
            let joint = json!({ "kind": "revolute", "moves": "upright_fl",
                "at": { "axis": "Z" }, "lowest": lowest, "highest": highest });
            let state = with(&state, &[("j", joint)]);
            let values = state.params().evaluate();
            state.joint("j").unwrap().range("j", &state, &values)
        };
        let whole = range("-lock / 2", "0 deg").unwrap().unwrap();
        assert_eq!(
            (whole.lowest, whole.highest, whole.free),
            (-15.0, 0.0, false)
        );
        for (lowest, highest, field) in [
            ("5 deg", "30 deg", "lowest"),
            ("-30 deg", "-5 deg", "highest"),
            ("0 deg", "0 deg", "highest"),
            ("-400 deg", "0 deg", "lowest"),
            ("0 deg", "3 mm", "highest"),
            ("-steering", "3 deg", "lowest"),
        ] {
            match range(lowest, highest) {
                Err(Error::Joint { field: at, .. }) => assert_eq!(at, field, "{lowest} {highest}"),
                other => panic!("{lowest} to {highest}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_joint_that_makes_no_sense_is_refused() {
        let at = json!({ "axis": "Z" });
        for bad in [
            json!({ "kind": "fixed", "moves": "a", "at": at }),
            json!({ "kind": "revolute", "moves": "a" }),
            json!({ "kind": "revolute", "moves": "a", "at": at, "highest": "3 deg" }),
            json!({ "kind": "slider", "moves": "a", "at": at }),
            json!({ "kind": "ball", "moves": "a", "at": at }),
            json!({ "kind": "ball", "moves": "a", "at": at, "lowest": "0 deg", "highest": "3 deg" }),
            json!({ "kind": "fixed", "moves": "a", "on": "a" }),
        ] {
            let mut state = ProjectState::new();
            let change = ChangeSet::default().set_joint("j", read(bad.clone()));
            let err = state.apply(&change);
            assert!(matches!(err, Err(Error::BadJoint { .. })), "{bad}: {err:?}");
        }
        let fixed: MovingJoint = read(json!({ "kind": "fixed", "moves": "a" }));
        let change = ChangeSet::default().set_joint("Not a name", fixed);
        assert!(ProjectState::new().apply(&change).is_err());
        assert!(
            serde_json::from_value::<MovingJoint>(
                json!({ "kind": "fixed", "moves": "a", "speed": 3 })
            )
            .is_err()
        );
    }

    /// A joint is one item: it is undone alone, and moves no part's version.
    #[test]
    fn a_joint_comes_and_goes_as_one_step() {
        let before = corner();
        let mut state = before.clone();
        let change = ChangeSet::default().set_joint("steer_fl", read(steer()));
        let inverse = state.apply(&change).unwrap();
        assert_eq!(before.diff(&state), change);
        // It reads back from the journal.
        let text = serde_json::to_string(&change).unwrap();
        assert_eq!(serde_json::from_str::<ChangeSet>(&text).unwrap(), change);
        let removed = ChangeSet::default().remove_joint("steer_fl");
        let mut gone = state.clone();
        assert_eq!(gone.apply(&removed).unwrap(), change);
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
    }
}
