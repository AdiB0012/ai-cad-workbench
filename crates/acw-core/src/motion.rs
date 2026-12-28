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
//! follows from the two placements, and a loop of joints is closed at
//! position 0 whatever its parts look like.
//!
//! Turning is counter-clockwise seen from the tip of the axis, and an axis
//! points the positive way of the project's X, Y or Z it lies nearest. So a
//! part that was turned round in its place turns the same way as before, and
//! two wheels on one axle have one direction.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::assembly::{
    AxisAnchor, FaceAnchor, Found, Matrix, OnInterface, OnSkeleton, Placement, Pose, dot,
    find_face, named_face, product, times,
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

/// Where a joint is, before anybody knows where the moving part stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    point: [f64; 3],
    /// A ball at a bare point has none.
    direction: Option<[f64; 3]>,
    /// The two are in the space of the moving part.
    in_part: bool,
}

impl Seat {
    /// The same in the project, once the moving part stands at `pose`.
    pub fn axle(&self, pose: &Pose) -> Axle {
        let (point, direction) = if self.in_part {
            let turned = self.direction.map(|way| times(&pose.rotation, way));
            (pose.apply(self.point), turned)
        } else {
            (self.point, self.direction)
        };
        Axle {
            point,
            direction: direction.map_or(along(crate::graph::BaseAxis::Z), positive),
        }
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
#[derive(Default)]
struct Offer {
    middle: Option<[f64; 3]>,
    /// A point of the line, or of the plane when there is no line.
    through: [f64; 3],
    line: bool,
    way: Option<[f64; 3]>,
}

impl MovingJoint {
    /// Why this can be no joint, whatever the project holds, if it cannot.
    pub fn problem(&self) -> Option<&'static str> {
        let (lowest, highest) = (self.lowest.is_some(), self.highest.is_some());
        match self.kind {
            Kind::Fixed if self.at.is_some() || lowest || highest => {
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
        (self.on.as_ref() == Some(&self.moves)).then_some("a part cannot hang on itself")
    }

    /// The face of the moving part the joint is at, when one says so. Where
    /// it is comes from the part's rebuild.
    pub fn face(&self) -> Option<&str> {
        match &self.at {
            Some(At::Face(face)) => Some(&face.face),
            _ => None,
        }
    }

    /// The name that face has in `state`'s rebuild of the part.
    pub fn face_in<'a>(&'a self, state: &'a ProjectState) -> Option<&'a str> {
        let part = &state.placement(&self.moves)?.part;
        Some(named_face(state, part, self.face()?))
    }

    /// Whether the joint is at `element` of the skeleton.
    pub fn is_at_element(&self, element: &str) -> bool {
        matches!(&self.at, Some(At::Skeleton(at)) if at.skeleton == element)
    }

    /// Whether the joint is at the interface `name`.
    pub fn is_at_interface(&self, name: &str) -> bool {
        matches!(&self.at, Some(At::Interface(at)) if at.interface == name)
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

    /// The places the joint links, both there and in one tree with the other
    /// joints: a part hangs on one joint, and on no part that hangs on it.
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
        let twin = state
            .joints()
            .find(|(other, joint)| *other != name && joint.moves == self.moves);
        if let Some((twin, _)) = twin {
            let message = format!("{} moves by the joint {twin} already", self.moves);
            return Err(self.wrong(name, state, "moves", message));
        }
        let mut on = self.on.as_deref();
        // Longer than there are joints, with this one when it is new, is a
        // loop that this one hangs on.
        for _ in 0..=state.joints().count() {
            let Some(carrier) = on else { break };
            if carrier == self.moves {
                let on = self.on.as_deref().unwrap_or_default();
                let message = format!("{on} hangs on {} itself", self.moves);
                return Err(self.wrong(name, state, "on", message));
            }
            on = state
                .joints()
                .find(|(_, joint)| joint.moves == carrier)
                .and_then(|(_, joint)| joint.on.as_deref());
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
        if self.face().is_none() {
            self.seat(name, state, values, None)?;
        }
        Ok(range)
    }

    /// Where the joint is; none for a fixed one. `rebuilt` is the
    /// `rebuild_part` result of the moving part, which only a face needs.
    pub fn seat(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
        rebuilt: Option<&Value>,
    ) -> Result<Option<Seat>, Error> {
        let Some(at) = &self.at else {
            return Ok(None);
        };
        let (field, offer) = match at {
            At::Axis(AxisAnchor { axis }) => (
                "at.axis",
                Offer {
                    middle: Some([0.0; 3]),
                    line: true,
                    way: Some(along(*axis)),
                    ..Offer::default()
                },
            ),
            At::Face(FaceAnchor { face }) => ("at.face", self.at_face(name, state, face, rebuilt)?),
            At::Skeleton(OnSkeleton { skeleton }) => {
                let element = state.skeleton_element(skeleton).ok_or_else(|| {
                    let message = "the skeleton has no such element".to_string();
                    let fault = Fault::NoElement;
                    self.gone(name, state, "at.skeleton", skeleton, fault, message)
                })?;
                let frame = element
                    .resolve(skeleton, values)
                    .map_err(|err| self.wrong(name, state, "at.skeleton", err.to_string()))?;
                let offer = Offer {
                    middle: (frame.kind == FrameKind::Point).then_some(frame.point),
                    through: frame.point,
                    line: frame.kind == FrameKind::Axis,
                    way: frame.direction,
                };
                ("at.skeleton", offer)
            }
            At::Interface(OnInterface { interface }) => {
                let shared = state.interface(interface).ok_or_else(|| {
                    let message = "the project has no such interface".to_string();
                    let fault = Fault::NoInterface;
                    self.gone(name, state, "at.interface", interface, fault, message)
                })?;
                let lies = shared
                    .resolve(interface, state, values)
                    .map_err(|err| self.wrong(name, state, "at.interface", err.to_string()))?;
                let offer = Offer {
                    middle: Some(lies.pose.move_mm),
                    through: lies.pose.move_mm,
                    line: true,
                    way: Some(lies.pose.rotation.map(|row| row[2])),
                };
                ("at.interface", offer)
            }
        };
        let point = offer.middle.unwrap_or(offer.through);
        let fits = match self.kind {
            Kind::Fixed => None,
            Kind::Revolute => (offer.line && offer.way.is_some())
                .then_some(())
                .ok_or(
                    "a part turns about an axis: a round face or an axis of the part, an axis of \
                     the skeleton, or an interface",
                )
                .err(),
            Kind::Slider => offer
                .way
                .ok_or("a part slides along an axis or square to a flat face, not at a point")
                .err(),
            Kind::Ball => offer
                .middle
                .ok_or(
                    "a ball swings about a point: a point of the skeleton, a round face of the \
                     part, or an interface",
                )
                .err(),
        };
        match fits {
            Some(message) => Err(self.wrong(name, state, field, message.to_string())),
            None => Ok(Some(Seat {
                point,
                direction: offer.way,
                in_part: matches!(at, At::Axis(_) | At::Face(_)),
            })),
        }
    }

    fn at_face(
        &self,
        name: &str,
        state: &ProjectState,
        face: &str,
        rebuilt: Option<&Value>,
    ) -> Result<Offer, Error> {
        let called = self.face_in(state).unwrap_or(face);
        let fault =
            |fault, message: String| self.gone(name, state, "at.face", face, fault, message);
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
                "at.face",
                format!("{face:?} is neither flat nor round, so nothing moves about it"),
            )),
            Found::One(frame) => Ok(Offer {
                middle: match frame.kind {
                    FrameKind::Point => Some(frame.point),
                    FrameKind::Axis => middle_of(rebuilt, called, &frame),
                    FrameKind::Plane | FrameKind::Space => None,
                },
                through: frame.point,
                line: frame.kind == FrameKind::Axis,
                way: frame.direction,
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

/// A joint with every number of it, as [`moved`] takes it. One that could
/// not be worked out has no `axle` or no `range`, and moves nothing itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub name: String,
    pub kind: Kind,
    pub moves: String,
    pub on: Option<String>,
    pub axle: Option<Axle>,
    pub range: Option<Range>,
}

/// A joint, and the position it is to take: one number, in degrees or
/// millimetres, and for a ball three angles, how far it tilts, to which side,
/// and how far it spins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    pub joint: String,
    pub position: Vec<f64>,
}

/// Where the parts stand with some joints moved.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Moved {
    /// Where every joint that can move is now. One that was asked for is at
    /// the position asked for, or at the end of its range that is nearest.
    pub positions: BTreeMap<String, Vec<f64>>,
    /// Each place that stands elsewhere than its placement puts it.
    pub poses: BTreeMap<String, Pose>,
}

/// Where the parts stand once the joints are where `asked` wants them, the
/// one asked for last at the end. All others are at 0. `placed` says where
/// each part stands in its place.
///
/// Every joint is moved where it was with all parts in their places, and
/// then taken along by what it hangs on, the outermost joint first (the
/// product of exponentials; Lynch and Park, "Modern Robotics", 4.1). So the
/// order makes no difference while the joints are one tree.
pub fn moved(links: &[Link], placed: &BTreeMap<String, Pose>, asked: &[Asked]) -> Moved {
    let by_place: BTreeMap<&str, &Link> = links.iter().map(|l| (l.moves.as_str(), l)).collect();
    let mut positions: BTreeMap<String, Vec<f64>> = links
        .iter()
        .filter_map(|link| Some((link.name.clone(), link.held(link.at_rest()?)?)))
        .collect();
    for Asked { joint, position } in asked {
        let link = links.iter().find(|link| link.name == *joint);
        if let Some(held) = link.and_then(|link| link.held(position)) {
            positions.insert(joint.clone(), held);
        }
    }
    let mut poses = BTreeMap::new();
    for (place, pose) in placed {
        let mut way = Pose::AS_MODELED;
        let mut at = place.as_str();
        // No chain is longer than there are joints, unless it is a loop,
        // which has no link that moves.
        for _ in links {
            let Some(link) = by_place.get(at) else { break };
            way = link.step(positions.get(&link.name)).then(&way);
            let Some(on) = &link.on else { break };
            at = on;
        }
        let stands = way.then(pose);
        if stands.differs(pose) {
            poses.insert(place.clone(), stands);
        }
    }
    Moved { positions, poses }
}

/// The places that go along when the one at `place` moves, in order.
pub fn carried(state: &ProjectState, place: &str) -> Vec<String> {
    let mut found = BTreeSet::from([place]);
    // Each round finds at least one more, or is the last.
    loop {
        let more: Vec<&str> = state
            .joints()
            .filter(|(_, joint)| joint.on.as_deref().is_some_and(|on| found.contains(on)))
            .map(|(_, joint)| joint.moves.as_str())
            .filter(|moves| !found.contains(moves))
            .collect();
        if more.is_empty() {
            break;
        }
        found.extend(more);
    }
    found.remove(place);
    found.into_iter().map(str::to_string).collect()
}

impl Link {
    /// The position in which the part stands in its place.
    fn at_rest(&self) -> Option<&'static [f64]> {
        match self.kind {
            Kind::Fixed => None,
            Kind::Revolute | Kind::Slider => Some(&[0.0]),
            Kind::Ball => Some(&[0.0; 3]),
        }
    }

    /// `position` within what the joint can do. None for a joint that does
    /// not move, and for a position that is none of this kind.
    fn held(&self, position: &[f64]) -> Option<Vec<f64>> {
        let range = self.range?;
        self.axle?;
        let whole = |angle: f64| {
            if angle.abs() <= 180.0 {
                angle
            } else {
                (angle + 180.0).rem_euclid(360.0) - 180.0
            }
        };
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

    /// The way everything on the joint goes from position 0 to `position`,
    /// while what it hangs on stays. A joint that is not worked out has no
    /// position, so it is at 0 like a fixed one: it moves nothing itself, and
    /// goes along with what it hangs on.
    fn step(&self, position: Option<&Vec<f64>>) -> Pose {
        let (Some(axle), Some(position)) = (self.axle, position) else {
            return Pose::AS_MODELED;
        };
        let way = axle.direction;
        match (self.kind, position.as_slice()) {
            (Kind::Revolute, [angle]) => about_point(&turn(way, *angle), axle.point),
            (Kind::Slider, [far]) => Pose {
                move_mm: way.map(|c| c * far),
                ..Pose::AS_MODELED
            },
            (Kind::Ball, [tilt, side, spin]) => {
                let hinge = times(&turn(way, *side), square_to(way));
                let rotation = product(&turn(hinge, *tilt), &turn(way, *spin));
                about_point(&rotation, axle.point)
            }
            _ => Pose::AS_MODELED,
        }
    }
}

/// The unit vector a ball with the axis `way` tilts about when it leans to
/// side 0: towards the project's axis after the one `way` lies nearest, from
/// X to Y, from Y to Z and from Z to X. Side 90 is then the one after that.
fn square_to(way: [f64; 3]) -> [f64; 3] {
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

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The turn about the unit vector `way` by `degrees` (Rodrigues' formula),
/// exact for quarter turns about X, Y and Z.
fn turn(way: [f64; 3], degrees: f64) -> Matrix {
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
fn about_point(rotation: &Matrix, point: [f64; 3]) -> Pose {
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
            Some(&upright([0.0, 0.0, 1.0])),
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
                let seat = joint.seat(name, state, &values, Some(&rebuilt)).unwrap();
                Link {
                    name: name.to_string(),
                    kind: joint.kind,
                    moves: joint.moves.clone(),
                    on: joint.on.clone(),
                    axle: seat.map(|seat| seat.axle(&placed[&joint.moves])),
                    range: joint.range(name, state, &values).unwrap(),
                }
            })
            .collect();
        (links, placed)
    }

    fn at(positions: &[(&str, &[f64])]) -> Vec<Asked> {
        let pairs = positions.iter().map(|(joint, position)| Asked {
            joint: (*joint).into(),
            position: position.to_vec(),
        });
        pairs.collect()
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
        assert_eq!(carried(&state, "upright_fl"), ["cap_fl", "wheel_fl"]);
        assert_eq!(carried(&state, "cap_fl"), [""; 0]);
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
        (spin.axle, spin.range) = (None, None);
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
            let axle = links[0].axle.unwrap();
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
            let axle = Seat {
                point: [0.0; 3],
                direction: Some(way),
                in_part: true,
            }
            .axle(&Pose::AS_MODELED);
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
        assert_eq!(of("ball", bore).unwrap().unwrap().point, [0.0, 0.0, 4.0]);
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
    fn the_joints_are_one_tree() {
        let state = with(&corner(), &[("steer_fl", steer())]);
        let fixed = |moves: &str, on: &str| json!({ "kind": "fixed", "moves": moves, "on": on });
        let why = |joints: &[(&str, Value)], name: &str| {
            let state = with(&state, joints);
            let err = state.joint(name).unwrap().links(name, &state).unwrap_err();
            err.to_string()
        };
        assert!(
            why(&[("again", fixed("upright_fl", "wheel_fl"))], "again")
                .contains("moves by the joint steer_fl already")
        );
        let ring = [
            ("a", fixed("wheel_fl", "cap_fl")),
            ("b", fixed("cap_fl", "wheel_fl")),
        ];
        for name in ["a", "b"] {
            assert!(why(&ring, name).contains("itself"));
        }
        // The one that would close the ring is at fault before it is there.
        let open = with(&state, &ring[..1]);
        let closes: MovingJoint = read(ring[1].1.clone());
        let err = closes.links("b", &open).unwrap_err().to_string();
        assert!(err.contains("wheel_fl hangs on cap_fl itself"), "{err}");
        // One that hangs on a ring it is no part of is not at fault.
        let mut steers = steer();
        steers["on"] = json!("wheel_fl");
        let hung = with(
            &state,
            &[ring[0].clone(), ring[1].clone(), ("steer_fl", steers)],
        );
        assert!(
            hung.joint("steer_fl")
                .unwrap()
                .links("steer_fl", &hung)
                .is_ok()
        );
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
                axle: None,
                range: None,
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
