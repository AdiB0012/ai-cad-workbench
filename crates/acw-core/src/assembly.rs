//! Placed parts: where each part stands in the project (F-111, F-117;
//! architecture, "Skeleton and placed parts").
//!
//! A placement holds one part by an anchor of its own, its origin, one of
//! its axes or one of its named faces, on one element of the skeleton. It
//! or on an interface that lies on it (F-118). It never names another part,
//! so parts meet through the skeleton and the interfaces alone (architecture
//! rule 9). A part may have several placements: one wheel stands at each
//! corner of the car.
//!
//! **A placement is no part of the part.** It is never in a `rebuild_part`
//! request, so moving a part keeps its version and its print records
//! (AD-14). [`Pose`] is worked out from the placement, the skeleton and the
//! rebuild the part has anyway, and is stored nowhere.
//!
//! How a part comes to stand, in this order ([`Mount::pose`]):
//!
//! 1. The part turns the shortest way until its anchor lies along the
//!    element: a flat face against a plane, so the two face each other, and
//!    everything else the same way. `flip` turns it the other way round. An
//!    anchor or an element that is only a point leaves the part as modeled.
//! 2. `turn` turns it about the anchor's point: about the project's X, then
//!    Y, then Z.
//! 3. The anchor's point goes to the element's point, then `offset` moves
//!    the part along the project's X, Y and Z.
//!
//! On an interface the part goes through the same steps in the interface's
//! own space, whose X and Y are the axes in its plane, as if it lay level at
//! the origin. Then the two go where the interface lies.
//!
//! The point of a plane, and of a face or an axis of the part, is the one
//! nearest the origin: a face that only grows moves nothing.
//!
//! **A mirrored place** says no more than which place it mirrors, across which
//! plane of the project, and in which of its own planes the part is the mirror
//! image of the one that stands there ([`crate::mirrored`]). The part then
//! stands where the image of the other one is, whatever holds that one
//! ([`Image`]).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Fault};
use crate::graph::{BaseAxis, BasePlane, Quantity};
use crate::params::Evaluation;
use crate::skeleton::{Frame, FrameKind, Point3, along, axes, point_fields};
use crate::sketch_frame::Drawn;
use crate::state::ProjectState;
use crate::units::Dimension;
use crate::why::Why;

/// The schema version of `assembly.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// Two poses closer than this are the same: far below what a printer or an
/// eye resolves, far above the noise of the arithmetic.
const SAME: f64 = 1e-9;

/// Two frames of one face name lie on one plane or axis within this, in
/// millimetres and in the direction's components, as for a kernel's faces.
const ALIGNED: f64 = 1e-6;

/// What of the part is held.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Anchor {
    /// One of the part's axes, through its origin.
    Axis(AxisAnchor),
    /// A named face: a flat one by its plane, a round one by its axis.
    Face(FaceAnchor),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AxisAnchor {
    pub axis: BaseAxis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceAnchor {
    /// A face name or an alias of the part (Appendix B, 5.1).
    pub face: String,
}

/// What the part stands on, by name, in the form Appendix B, section 5.3
/// gives a cross-part reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum On {
    /// An element of the skeleton (F-117).
    Skeleton(OnSkeleton),
    /// An interface (F-118).
    Interface(OnInterface),
    /// Where the mirror image of the part at another place is.
    Mirrored(OnMirrored),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnMirrored {
    /// The place of the other part.
    pub mirrored: String,
    /// The plane between the two: one of the skeleton by its name, or `XY`,
    /// `XZ` or `YZ`, a plane of the project through its origin.
    pub across: String,
    /// The plane through its own origin in which this part is the image of
    /// the other one.
    pub plane: BasePlane,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnSkeleton {
    pub skeleton: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnInterface {
    pub interface: String,
}

impl On {
    /// The element of the skeleton the part stands on itself.
    pub fn skeleton(&self) -> Option<&str> {
        match self {
            Self::Skeleton(on) => Some(&on.skeleton),
            Self::Interface(_) | Self::Mirrored(_) => None,
        }
    }

    pub fn interface(&self) -> Option<&str> {
        match self {
            Self::Interface(on) => Some(&on.interface),
            Self::Skeleton(_) | Self::Mirrored(_) => None,
        }
    }

    pub fn mirrored(&self) -> Option<&OnMirrored> {
        match self {
            Self::Mirrored(on) => Some(on),
            Self::Skeleton(_) | Self::Interface(_) => None,
        }
    }

    /// The name of what the part stands on, whichever it is.
    pub fn name(&self) -> &str {
        match self {
            Self::Skeleton(on) => &on.skeleton,
            Self::Interface(on) => &on.interface,
            Self::Mirrored(on) => &on.mirrored,
        }
    }
}

/// One place a part stands at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub part: String,
    /// The part's origin when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    pub on: On,
    /// How far it is moved from there, along the project's X, Y and Z, or
    /// along the axes of the interface it stands on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Point3>,
    /// Angles about the project's X, then Y, then Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Point3>,
    /// Turned the other way round on its element.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip: bool,
}

impl Placement {
    /// The face that holds the part, when one does. Its place comes from
    /// the part's rebuild.
    pub fn face(&self) -> Option<&str> {
        match &self.anchor {
            Some(Anchor::Face(face)) => Some(&face.face),
            Some(Anchor::Axis(_)) | None => None,
        }
    }

    /// The placement that says what holds the part: this one, or for a
    /// mirrored place the one it mirrors. Its part is the one to rebuild when
    /// a face holds it.
    pub fn held<'a>(&'a self, state: &'a ProjectState) -> &'a Placement {
        let mirrored = self.on.mirrored();
        mirrored
            .and_then(|on| state.placement(&on.mirrored))
            .unwrap_or(self)
    }

    /// The name the face that holds the part has in `state`'s rebuild of
    /// it: an alias stands for the face it points at (Appendix B, 5.1).
    pub fn face_in<'a>(&'a self, state: &'a ProjectState) -> Option<&'a str> {
        let held = self.held(state);
        Some(named_face(state, &held.part, held.face()?))
    }

    /// Every expression of the placement, with the field it stands in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        [("offset", &self.offset), ("turn", &self.turn)]
            .into_iter()
            .filter_map(|(field, point)| Some(point_fields(field, point.as_ref()?)))
            .flatten()
            .collect()
    }

    /// The same expressions, to be written anew, as when a parameter gets
    /// another name.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        [&mut self.offset, &mut self.turn]
            .into_iter()
            .flatten()
            .flatten()
            .collect()
    }

    /// The placement as numbers, but for the face that holds the part.
    /// `id` is what the error calls it. An element that is gone is a
    /// reference that is not found; nothing falls back to another one
    /// (architecture rule 8).
    pub fn mount(
        &self,
        id: &str,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Mount, Error> {
        let wrong = |field: String, message: String| Error::Placement {
            id: id.to_string(),
            part: self.part.clone(),
            field,
            message,
            why: None,
        };
        // A value that does not resolve also says why as data.
        let unresolved = |field: String, err: &Error| Error::Placement {
            id: id.to_string(),
            part: self.part.clone(),
            field,
            message: err.to_string(),
            why: Why::of(err).map(Box::new),
        };
        if state.part(&self.part).is_none() {
            return Err(wrong(
                "part".into(),
                format!("there is no part {:?}", self.part),
            ));
        }
        let gone = |name: &str, fault, message: &str| Error::PlacementReference {
            id: id.to_string(),
            part: self.part.clone(),
            reference: name.to_string(),
            fault,
            message: message.into(),
        };
        let (base, on) = match &self.on {
            On::Mirrored(on) => return self.mirrored(id, on, state, values),
            On::Skeleton(OnSkeleton { skeleton: name }) => {
                let on = state
                    .skeleton_element(name)
                    .ok_or_else(|| {
                        gone(name, Fault::NoElement, "the skeleton has no such element")
                    })?
                    .resolve(name, values)
                    .map_err(|err| wrong("on.skeleton".into(), err.to_string()))?;
                (Pose::AS_MODELED, on)
            }
            On::Interface(OnInterface { interface: name }) => {
                let interface = state
                    .interface(name)
                    .ok_or_else(|| {
                        gone(
                            name,
                            Fault::NoInterface,
                            "the project has no such interface",
                        )
                    })?
                    .resolve(name, state, values)
                    .map_err(|err| wrong("on.interface".into(), err.to_string()))?;
                let level = Frame {
                    kind: FrameKind::Plane,
                    point: [0.0; 3],
                    direction: Some(along(BaseAxis::Z)),
                    size: None,
                };
                (interface.pose, level)
            }
        };
        if self.flip && (self.anchor.is_none() || on.direction.is_none()) {
            return Err(wrong(
                "flip".into(),
                "a part turns round on a plane or an axis, held by one of its faces or axes".into(),
            ));
        }
        let numbers = |field: &str, point: &Option<Point3>, dimension| {
            let mut out = [0.0; 3];
            let Some(point) = point else {
                return Ok(out);
            };
            for (slot, (field, source)) in out.iter_mut().zip(point_fields(field, point)) {
                *slot = values
                    .resolve(source, dimension)
                    .map_err(|err| unresolved(field, &err))?;
            }
            Ok(out)
        };
        Ok(Mount {
            base,
            on,
            flip: self.flip,
            turn_deg: numbers("turn", &self.turn, Dimension::ANGLE)?,
            offset_mm: numbers("offset", &self.offset, Dimension::LENGTH)?,
            image: None,
        })
    }

    /// [`Placement::mount`] of a mirrored place: that of the place it mirrors,
    /// and the two planes.
    fn mirrored(
        &self,
        id: &str,
        on: &OnMirrored,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Mount, Error> {
        let wrong = |field: &str, message: String| Error::Placement {
            id: id.to_string(),
            part: self.part.clone(),
            field: field.to_string(),
            message,
            why: None,
        };
        let gone = |name: &str, fault, message: &str| Error::PlacementReference {
            id: id.to_string(),
            part: self.part.clone(),
            reference: name.to_string(),
            fault,
            message: message.into(),
        };
        if self.anchor.is_some() || self.offset.is_some() || self.turn.is_some() || self.flip {
            return Err(wrong(
                "on.mirrored",
                "a mirrored place takes no anchor, offset, turn or flip: the place it mirrors \
                 has them"
                    .into(),
            ));
        }
        let other = state
            .placement(&on.mirrored)
            .ok_or_else(|| gone(&on.mirrored, Fault::Mirrored, "no part stands there"))?;
        if other.on.mirrored().is_some() {
            return Err(wrong(
                "on.mirrored",
                format!("{:?} is a mirrored place itself", on.mirrored),
            ));
        }
        let (point, normal) = across(state, values, &on.across).map_err(|err| match err {
            NotAcross::Gone => gone(
                &on.across,
                Fault::Across,
                "the skeleton has no such element",
            ),
            NotAcross::Wrong(why) => wrong("on.across", why),
        })?;
        let mount = other.mount(&on.mirrored, state, values)?;
        Ok(Mount {
            image: Some(Image {
                point,
                normal,
                plane: on.plane,
            }),
            ..mount
        })
    }

    /// The anchor in the part's own space. A face's comes from `rebuilt`,
    /// the part's `rebuild_part` result: the origin and an axis need none.
    /// For a mirrored place both are those of the place it mirrors
    /// ([`Placement::held`]).
    pub fn anchored(
        &self,
        id: &str,
        state: &ProjectState,
        rebuilt: Option<&Value>,
    ) -> Result<Frame, Error> {
        if self.on.mirrored().is_some() {
            let held = self.held(state);
            if held.on.mirrored().is_none() {
                return held.anchored(id, state, rebuilt);
            }
        }
        let face = match &self.anchor {
            None => {
                return Ok(Frame {
                    kind: FrameKind::Point,
                    point: [0.0; 3],
                    direction: None,
                    size: None,
                });
            }
            Some(Anchor::Axis(AxisAnchor { axis })) => {
                return Ok(Frame {
                    kind: FrameKind::Axis,
                    point: [0.0; 3],
                    direction: Some(along(*axis)),
                    size: None,
                });
            }
            Some(Anchor::Face(FaceAnchor { face })) => face,
        };
        let name = self.face_in(state).unwrap_or(face);
        let fault = |fault, message: String| Error::PlacementReference {
            id: id.to_string(),
            part: self.part.clone(),
            reference: face.clone(),
            fault,
            message,
        };
        match find_face(rebuilt, name) {
            Found::None => Err(fault(
                Fault::NoFace,
                "the part has no face of this name".into(),
            )),
            Found::One(frame) if frame.kind != FrameKind::Point => Ok(frame),
            Found::Several(pieces) => Err(fault(
                Fault::SeveralFaces,
                format!("it names {pieces} faces that lie on no one plane or axis"),
            )),
            // A ball has a middle, but no way to turn a part.
            Found::One(_) | Found::NoFrame => Err(Error::Placement {
                id: id.to_string(),
                part: self.part.clone(),
                field: "anchor.face".into(),
                message: format!(
                    "{face:?} is neither flat nor round: a part is held by a flat face or by \
                     the axis of a round one"
                ),
                why: None,
            }),
        }
    }
}

/// The name `face` has in the rebuild of `part`: an alias stands for the face
/// it points at (Appendix B, 5.1).
pub(crate) fn named_face<'a>(state: &'a ProjectState, part: &str, face: &'a str) -> &'a str {
    state
        .part(part)
        .and_then(|graph| graph.get("aliases")?.get(face)?.as_str())
        .unwrap_or(face)
}

/// Where the part at the place `id` stands, without its rebuild, seen from
/// what it stands on, after where that is. Where a face of its own holds it,
/// that has to be a flat end of an extrusion ([`Drawn::face`]). Any other
/// face comes from the rebuild, which needs `what`, such as
/// `interface "mount"`, first: the message says so.
pub(crate) fn unbuilt(
    state: &ProjectState,
    values: &Evaluation,
    id: &str,
    what: &str,
) -> Result<(Pose, Pose), String> {
    let held = state
        .placement(id)
        .ok_or_else(|| format!("there is no place {id:?}"))?;
    let anchor = match held.face_in(state) {
        None => held
            .anchored(id, state, None)
            .map_err(|err| err.to_string())?,
        Some(face) => drawn_anchor(state, values, held, face).ok_or_else(|| {
            format!(
                "{part} stands on its face {face:?}, and only a build tells where that one lies, \
                 while {what} is needed for the build; hold {part} by its origin, by one of its \
                 axes, or by a flat end of an extrusion",
                part = held.part
            )
        })?,
    };
    held_by(held, id, state, values, &anchor).map_err(|err| err.to_string())
}

/// The plane of the face `face` that holds the part of the place `held`, in
/// the part's own space, where that can be told without a rebuild.
fn drawn_anchor(
    state: &ProjectState,
    values: &Evaluation,
    held: &Placement,
    face: &str,
) -> Option<Frame> {
    let part = state.part(&held.held(state).part)?;
    let lies = Drawn::new(part, values).face(face)?;
    Some(Frame {
        kind: FrameKind::Plane,
        point: lies.origin,
        direction: Some(lies.normal),
        size: None,
    })
}

/// As [`unbuilt`], for a part that is held by `anchor` at its place `held`.
fn held_by(
    held: &Placement,
    id: &str,
    state: &ProjectState,
    values: &Evaluation,
    anchor: &Frame,
) -> Result<(Pose, Pose), Error> {
    let mount = held.mount(id, state, values)?;
    if mount.image.is_some() {
        return Ok((Pose::AS_MODELED, mount.pose(anchor)));
    }
    Ok((mount.base, mount.on_its_base(anchor)))
}

/// Where the part at the place `id` stands in the project, as far as that can
/// be told without its rebuild: also where a flat end of an extrusion holds
/// it ([`Drawn::face`]).
pub(crate) fn standing(state: &ProjectState, values: &Evaluation, id: &str) -> Option<Pose> {
    let (base, pose) = unbuilt(state, values, id, "its place").ok()?;
    Some(base.then(&pose))
}

/// Why nothing is mirrored across an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAcross {
    /// The skeleton has none of that name.
    Gone,
    /// It does not resolve, or is no plane.
    Wrong(String),
}

/// The plane `name` that parts are mirrored across, by a point of it and the
/// way it faces: one of the skeleton, or `XY`, `XZ` or `YZ`.
pub fn across(
    state: &ProjectState,
    values: &Evaluation,
    name: &str,
) -> Result<([f64; 3], [f64; 3]), NotAcross> {
    if let Some(plane) = base_plane_named(name) {
        return Ok(([0.0; 3], axes(plane)[2]));
    }
    let element = state.skeleton_element(name).ok_or(NotAcross::Gone)?;
    let frame = element
        .resolve(name, values)
        .map_err(|err| NotAcross::Wrong(err.to_string()))?;
    match (frame.kind, frame.direction) {
        (FrameKind::Plane, Some(normal)) => Ok((frame.point, normal)),
        _ => Err(NotAcross::Wrong(format!(
            "{name:?} is no plane, and a part is mirrored across one"
        ))),
    }
}

/// The base plane a mirrored place names in capital letters: no element of a
/// skeleton is called so.
pub fn base_plane_named(name: &str) -> Option<BasePlane> {
    match name {
        "XY" => Some(BasePlane::Xy),
        "XZ" => Some(BasePlane::Xz),
        "YZ" => Some(BasePlane::Yz),
        _ => None,
    }
}

/// What a face name comes to in a rebuild.
pub(crate) enum Found {
    None,
    One(Frame),
    /// More faces than one, on no one plane or axis.
    Several(u64),
    /// One face, neither flat nor round.
    NoFrame,
}

/// The plane or the axis of the faces named `name`, over every body of the
/// result and the standard parts in it (Appendix B, 4.3). The worker says
/// for each name how many faces carry it (`names`) and, when they share
/// one, their plane or axis (`frames`).
pub(crate) fn find_face(rebuilt: Option<&Value>, name: &str) -> Found {
    let solids = ["bodies", "standard_parts"]
        .into_iter()
        .filter_map(|group| rebuilt?.get(group)?.as_object())
        .flat_map(|group| group.values());
    let mut pieces = 0;
    let mut frame: Option<Frame> = None;
    let mut one = true;
    for solid in solids {
        let Some(n) = solid
            .get("names")
            .and_then(|names| names.get(name)?.as_u64())
        else {
            continue;
        };
        pieces += n;
        let here = solid
            .get("frames")
            .and_then(|frames| frames.get(name))
            .and_then(|value| Frame::deserialize(value).ok());
        match (&frame, here) {
            (None, Some(here)) => frame = Some(here),
            (Some(first), Some(here)) => one &= same_frame(first, &here),
            (_, None) => one = false,
        }
    }
    match frame {
        _ if pieces == 0 => Found::None,
        Some(frame) if one => Found::One(frame),
        None if pieces == 1 => Found::NoFrame,
        _ => Found::Several(pieces),
    }
}

fn same_frame(a: &Frame, b: &Frame) -> bool {
    let ways = match (a.direction, b.direction) {
        (Some(way), Some(other)) => near(way, other, ALIGNED),
        (None, None) => true,
        _ => false,
    };
    a.kind == b.kind && ways && near(a.point, b.point, ALIGNED)
}

fn near(a: [f64; 3], b: [f64; 3], within: f64) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= within)
}

/// A placement as numbers, but for the face that holds the part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mount {
    /// Where the interface lies that the part stands on: the rest is in the
    /// interface's own space. A part on the skeleton itself has the project's.
    pub base: Pose,
    pub on: Frame,
    pub flip: bool,
    pub turn_deg: [f64; 3],
    pub offset_mm: [f64; 3],
    /// For a mirrored place: the rest is of the place it mirrors.
    pub image: Option<Image>,
}

/// What a mirrored place mirrors in: the plane between the two places, by a
/// point of it and the way it faces, and the plane of the part's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Image {
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub plane: BasePlane,
}

impl Image {
    /// Where the image of a part stands that itself stands at `pose`. A point
    /// of the image is mirrored back into the part, goes where the part
    /// stands, and is mirrored across: twice mirrored, the image is only
    /// turned and moved.
    pub fn of(&self, pose: &Pose) -> Pose {
        let across = mirror(self.normal);
        let rotation = product(
            &product(&across, &pose.rotation),
            &mirror(axes(self.plane)[2]),
        );
        let from: [f64; 3] = std::array::from_fn(|i| pose.move_mm[i] - self.point[i]);
        let there = times(&across, from);
        Pose {
            rotation: rotation.map(|row| row.map(|c| c + 0.0)),
            move_mm: std::array::from_fn(|i| there[i] + self.point[i] + 0.0),
        }
    }
}

/// The mirror image in the plane through the origin that faces `normal`.
fn mirror(normal: [f64; 3]) -> Matrix {
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let one = if i == j { 1.0 } else { 0.0 };
            one - 2.0 * normal[i] * normal[j]
        })
    })
}

/// Where a part stands: a point `p` of the part is at
/// `rotation * p + move_mm` in the project.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    /// The rows of the rotation matrix.
    pub rotation: [[f64; 3]; 3],
    /// Where the part's origin stands.
    pub move_mm: [f64; 3],
}

impl Pose {
    /// The part as modeled, at the project's origin.
    pub const AS_MODELED: Self = Self {
        rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        move_mm: [0.0; 3],
    };

    /// The part turned the shortest way so that the unit vector `up` of the
    /// part points up, with its origin kept in place: how a part lies that
    /// prints otherwise than modeled (F-506). The geometry worker turns the
    /// part the same way for the checks and the slicer file, half a turn
    /// about X for one that stands on its head.
    pub fn upright(up: [f64; 3]) -> Self {
        Self {
            rotation: shortest_turn(up, [0.0, 0.0, 1.0]).map(|row| row.map(|c| c + 0.0)),
            move_mm: [0.0; 3],
        }
    }

    /// This place turned about the project's Z axis through its origin by
    /// `degrees`, counter-clockwise seen from above.
    pub fn turned_about_z(&self, degrees: f64) -> Self {
        let turn = about(2, degrees);
        Self {
            rotation: product(&turn, &self.rotation).map(|row| row.map(|c| c + 0.0)),
            move_mm: times(&turn, self.move_mm).map(|c| c + 0.0),
        }
    }

    /// The space of a base plane whose frame has its origin at `origin`
    /// (Appendix B, 4.2): X and Y are the axes in the plane, and Z is the way
    /// it faces.
    pub(crate) fn on_plane(plane: BasePlane, origin: [f64; 3]) -> Self {
        let axes = axes(plane);
        Self {
            rotation: std::array::from_fn(|i| std::array::from_fn(|j| axes[j][i])),
            move_mm: origin,
        }
    }

    /// This place, `by` further along the project's axes.
    pub(crate) fn moved(&self, by: [f64; 3]) -> Self {
        Self {
            rotation: self.rotation,
            move_mm: std::array::from_fn(|i| self.move_mm[i] + by[i]),
        }
    }

    /// Where something stands that stands at `inner` in a space that itself
    /// stands here.
    pub fn then(&self, inner: &Self) -> Self {
        Self {
            rotation: product(&self.rotation, &inner.rotation).map(|row| row.map(|c| c + 0.0)),
            move_mm: self.apply(inner.move_mm),
        }
    }

    /// Where a point of the part is in the project.
    pub fn apply(&self, point: [f64; 3]) -> [f64; 3] {
        let turned = times(&self.rotation, point);
        std::array::from_fn(|i| turned[i] + self.move_mm[i] + 0.0)
    }

    /// This place as seen from the part that stands at `other`: a point `p`
    /// of this one's part is at `rotation * p + move_mm` in the space of
    /// that part. Two parts that move together stand as before to each
    /// other.
    pub fn seen_from(&self, other: &Self) -> Self {
        let back = transposed(&other.rotation);
        let between = std::array::from_fn(|i| self.move_mm[i] - other.move_mm[i]);
        Self {
            rotation: product(&back, &self.rotation).map(|row| row.map(|c| c + 0.0)),
            move_mm: times(&back, between).map(|c| c + 0.0),
        }
    }

    /// The box around the box `min` to `max` of the part, once it stands
    /// here. For a part turned by right angles that is the part's own box;
    /// at any other angle the part may fill less of it.
    pub fn box_of(&self, min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for corner in 0..8 {
            let at = self.apply(std::array::from_fn(|i| {
                if corner >> i & 1 == 0 { min[i] } else { max[i] }
            }));
            for i in 0..3 {
                lo[i] = lo[i].min(at[i]);
                hi[i] = hi[i].max(at[i]);
            }
        }
        (lo, hi)
    }

    /// The angles about the project's X, then Y, then Z that turn a part as
    /// it stands here, in degrees, as a placement says them.
    pub fn turn_deg(&self) -> [f64; 3] {
        let r = self.rotation;
        let level = r[0][0].hypot(r[1][0]);
        let y = (-r[2][0]).atan2(level);
        // Turned about Y by 90 degrees, X and Z are one axis.
        let [x, z] = if level < ALIGNED {
            [(y.signum() * r[0][1]).atan2(r[1][1]), 0.0]
        } else {
            [r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0])]
        };
        [x, y, z].map(f64::to_degrees)
    }

    /// This place without the noise of the arithmetic, so that two things that
    /// move together stand to each other with the same numbers as before
    /// (AD-14, NF-09).
    pub(crate) fn tidy(&self) -> Self {
        let to = |digits: f64| move |c: f64| (c * digits).round() / digits + 0.0;
        Self {
            rotation: self.rotation.map(|row| row.map(to(1e12))),
            move_mm: self.move_mm.map(to(1e9)),
        }
    }

    /// Whether the part stands elsewhere, or otherwise turned, in `other`.
    pub fn differs(&self, other: &Self) -> bool {
        !(near(self.move_mm, other.move_mm, SAME)
            && self
                .rotation
                .iter()
                .zip(other.rotation)
                .all(|(a, b)| near(*a, b, SAME)))
    }
}

impl Mount {
    /// Where the part stands in the project when `anchor`, in the part's own
    /// space, holds it here.
    pub fn pose(&self, anchor: &Frame) -> Pose {
        let pose = self.base.then(&self.on_its_base(anchor));
        self.image.map_or(pose, |image| image.of(&pose))
    }

    /// The same in the space of the interface the part stands on: the three
    /// steps of the module's text.
    pub(crate) fn on_its_base(&self, anchor: &Frame) -> Pose {
        let mut rotation = Pose::AS_MODELED.rotation;
        if let (Some(from), Some(to)) = (anchor.direction, self.on.direction) {
            // Two planes face each other; anything else goes the same way.
            let against = anchor.kind == FrameKind::Plane && self.on.kind == FrameKind::Plane;
            let to = if against != self.flip {
                to.map(|c| -c)
            } else {
                to
            };
            rotation = shortest_turn(from, to);
        }
        for (axis, degrees) in self.turn_deg.iter().enumerate() {
            rotation = product(&about(axis, *degrees), &rotation);
        }
        let held = times(&rotation, anchor.point);
        Pose {
            rotation: rotation.map(|row| row.map(|c| c + 0.0)),
            move_mm: std::array::from_fn(|i| self.on.point[i] + self.offset_mm[i] - held[i] + 0.0),
        }
    }

    /// Whether a part held here stands as it does at `other`, on the same
    /// element and by the same anchor, but for what that element leaves free
    /// ([`Mount::apart`]). If it does, the answer is how far along the axis it
    /// stands from there, in mm.
    pub fn stands_as(&self, other: &Self) -> Option<f64> {
        let (here, there) = (self.turned(), other.turned());
        let moved = std::array::from_fn(|i| self.offset_mm[i] - other.offset_mm[i]);
        let apart = other.apart(&product(&here, &transposed(&there)), moved);
        (self.flip == other.flip && apart.fits()).then_some(apart.past)
    }

    /// The same for a thing that stands at `pose` and is no part held here,
    /// such as what another part brings along: how it stands beside where it
    /// would, held here by `anchor`.
    pub fn from(&self, anchor: &Frame, pose: &Pose) -> Apart {
        let there = self.on_its_base(anchor);
        let pose = pose.seen_from(&self.base);
        let moved = std::array::from_fn(|i| pose.move_mm[i] - there.move_mm[i]);
        let between = product(&pose.rotation, &transposed(&there.rotation));
        let apart = self.apart(&between, moved);
        Apart {
            beside: times(&self.base.rotation, apart.beside),
            ..apart
        }
    }

    /// How this place has to change so that a thing that stands at `is` and
    /// goes along with the part comes to `to`: the turn about Z that is added,
    /// in degrees, and the way, in mm. `round` is for a thing that is the same
    /// however it is turned about its own Z. None where the part would have to
    /// tip over, and for one that stands on no element of the skeleton itself.
    pub fn change(
        &self,
        anchor: &Frame,
        is: &Pose,
        to: &Pose,
        round: bool,
    ) -> Option<(f64, [f64; 3])> {
        if self.base != Pose::AS_MODELED || self.image.is_some() {
            return None;
        }
        let up = along(BaseAxis::Z);
        let turn = if round {
            let [from, to] = [is, to].map(|pose| times(&pose.rotation, up));
            let flat = |way: [f64; 3]| way[1].atan2(way[0]);
            let upright = from[0].hypot(from[1]) < ALIGNED;
            let level = (from[2] - to[2]).abs() < ALIGNED;
            level.then(|| if upright { 0.0 } else { flat(to) - flat(from) })?
        } else {
            let between = product(&to.rotation, &transposed(&is.rotation));
            near(times(&between, up), up, ALIGNED).then(|| between[1][0].atan2(between[0][0]))?
        };
        let turn = turn.to_degrees();
        let turn = turn - 360.0 * (turn / 360.0).round();
        let here = self.pose(anchor);
        let mut there = *self;
        there.turn_deg[2] += turn;
        let after = there.pose(anchor).then(&is.seen_from(&here));
        let way = std::array::from_fn(|i| to.move_mm[i] - after.move_mm[i]);
        Some((turn, way))
    }

    /// The turns about the project's axes alone.
    fn turned(&self) -> Matrix {
        let turns = self.turn_deg.iter().enumerate();
        turns.fold(Pose::AS_MODELED.rotation, |all, (axis, degrees)| {
            product(&about(axis, *degrees), &all)
        })
    }

    /// What stands `moved` from here and turned by `between`, but for what the
    /// element leaves free: on an axis, how far along and how far round. In a
    /// space it may stand higher, never lower, and the other way round, with
    /// its front where its back was.
    fn apart(&self, between: &Matrix, mut moved: [f64; 3]) -> Apart {
        let keeps = |way: [f64; 3]| near(times(between, way), way, ALIGNED);
        let (mut past, mut higher) = (0.0, 0.0);
        let alike = match (self.on.kind, self.on.direction) {
            (FrameKind::Axis, Some(way)) => {
                past = dot(moved, way);
                moved = std::array::from_fn(|i| moved[i] - past * way[i]);
                keeps(times(&self.turned(), way))
            }
            (FrameKind::Space, _) => {
                higher = moved[2].max(0.0);
                moved[2] = moved[2].min(0.0);
                let x = along(BaseAxis::X);
                let front = times(between, x);
                keeps(along(BaseAxis::Z)) && (keeps(x) || near(front, x.map(|c| -c), ALIGNED))
            }
            _ => [BaseAxis::X, BaseAxis::Y].into_iter().map(along).all(keeps),
        };
        Apart {
            past: past.abs(),
            higher,
            beside: moved,
            alike,
        }
    }
}

/// How something stands beside a place on an element.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Apart {
    /// How far along the element's axis, which leaves that free, in mm.
    pub past: f64,
    /// How much higher in a space, which leaves that free, in mm.
    pub higher: f64,
    /// The rest of the way there.
    pub beside: [f64; 3],
    /// Whether it is turned as the place has it, but for what is free.
    pub alike: bool,
}

impl Apart {
    /// Whether it stands there, but for what the element leaves free.
    pub fn fits(&self) -> bool {
        self.alike && near(self.beside, [0.0; 3], ALIGNED)
    }

    /// How far beside the place it is, in mm.
    pub fn off_mm(&self) -> f64 {
        dot(self.beside, self.beside).sqrt()
    }
}

/// Rows of a 3x3 matrix.
pub(crate) type Matrix = [[f64; 3]; 3];

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn times(m: &Matrix, v: [f64; 3]) -> [f64; 3] {
    m.map(|row| dot(row, v))
}

pub(crate) fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

/// A turn the other way round.
pub(crate) fn transposed(m: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

/// The sine and the cosine of an angle, exact for quarter turns.
pub(crate) fn sin_cos(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.0) {
        0.0 => (0.0, 1.0),
        90.0 => (1.0, 0.0),
        180.0 => (0.0, -1.0),
        270.0 => (-1.0, 0.0),
        other => other.to_radians().sin_cos(),
    }
}

/// The turn about the project's X (0), Y (1) or Z (2) by `degrees`. A
/// quarter turn is exact, so a part turned by right angles keeps its flat
/// sides level.
pub(crate) fn about(axis: usize, degrees: f64) -> Matrix {
    let (sin, cos) = sin_cos(degrees);
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = [[0.0; 3]; 3];
    m[axis][axis] = 1.0;
    m[u][u] = cos;
    m[u][v] = -sin;
    m[v][u] = sin;
    m[v][v] = cos;
    m
}

/// The shortest turn that takes the unit vector `from` onto `to`. When the
/// two are opposite, every half turn about a line square to them is as
/// short: it is taken about the one nearest the project's Z, or about X
/// for a vector along Z.
pub(crate) fn shortest_turn(from: [f64; 3], to: [f64; 3]) -> Matrix {
    let cos = dot(from, to);
    if cos < -1.0 + 1e-12 {
        let square = |axis: [f64; 3]| {
            let off = dot(axis, from);
            let v: [f64; 3] = std::array::from_fn(|i| axis[i] - off * from[i]);
            (dot(v, v).sqrt(), v)
        };
        let (mut length, mut line) = square([0.0, 0.0, 1.0]);
        if length < 1e-6 {
            (length, line) = square([1.0, 0.0, 0.0]);
        }
        let line = line.map(|c| c / length);
        // Half a turn about the unit vector u is 2 u u^T - I.
        return std::array::from_fn(|i| {
            std::array::from_fn(|j| 2.0 * line[i] * line[j] - if i == j { 1.0 } else { 0.0 })
        });
    }
    // Rodrigues' formula with the axis from x to, unscaled: exact for a
    // quarter turn between two of X, Y and Z.
    let w = [
        from[1] * to[2] - from[2] * to[1],
        from[2] * to[0] - from[0] * to[2],
        from[0] * to[1] - from[1] * to[0],
    ];
    let cross = [[0.0, -w[2], w[1]], [w[2], 0.0, -w[0]], [-w[1], w[0], 0.0]];
    let twice = product(&cross, &cross);
    std::array::from_fn(|i| {
        std::array::from_fn(|j| {
            let one = if i == j { 1.0 } else { 0.0 };
            one + cross[i][j] + twice[i][j] / (1.0 + cos)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ChangeSet;
    use serde_json::json;

    /// A car's skeleton with one wheel, one plate and one nose: the shapes
    /// matter only by what `rebuilt` says of their faces.
    fn car() -> ProjectState {
        let element = |v: Value| serde_json::from_value(v).unwrap();
        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .set_parameter("wheelbase", "430 mm")
            .set_parameter("tilt", "30 deg")
            .set_part("wheel", json!({"aliases": {"hub": "bore.wall"}}))
            .set_part("nose", json!({}))
            .set_element(
                "ground",
                element(json!({"kind": "plane", "plane": "XY", "offset": "-20 mm"})),
            )
            .set_element(
                "front_axle",
                element(json!({
                    "kind": "axis", "axis": "Y",
                    "through": ["wheelbase / 2", "0 mm", "10 mm"]
                })),
            )
            .set_element(
                "camera",
                element(json!({"kind": "point", "at": ["5 mm", "6 mm", "7 mm"]})),
            )
            .set_element(
                "split",
                element(json!({"kind": "plane", "plane": "YZ", "offset": "100 mm"})),
            );
        state.apply(&change).unwrap();
        state
    }

    fn placement(value: Value) -> Placement {
        serde_json::from_value(value).unwrap()
    }

    /// The wheel: a disc of 20 mm on the XY plane with a bore off its
    /// middle, so its axis runs through (3, 4).
    fn wheel() -> Value {
        json!({ "bodies": { "main": {
            "names": { "disc.end": 1, "disc.start": 1, "bore.wall": 1, "spokes.side[a]": 2,
                       "ball.side[r]": 1, "rim.end": 2 },
            "frames": {
                "disc.end": {"kind": "plane", "point": [0.0, 0.0, 20.0], "direction": [0.0, 0.0, 1.0]},
                "disc.start": {"kind": "plane", "point": [0.0, 0.0, 0.0], "direction": [0.0, 0.0, -1.0]},
                "bore.wall": {"kind": "axis", "point": [3.0, 4.0, 0.0], "direction": [0.0, 0.0, 1.0]},
                "rim.end": {"kind": "plane", "point": [0.0, 0.0, 18.0], "direction": [0.0, 0.0, 1.0]}
            }
        }}})
    }

    fn stands(state: &ProjectState, written: Value) -> Pose {
        let placement = placement(written);
        let mount = placement
            .mount("p", state, &state.params().evaluate())
            .unwrap();
        let anchor = placement.anchored("p", state, Some(&wheel())).unwrap();
        mount.pose(&anchor)
    }

    fn close(a: [f64; 3], b: [f64; 3]) {
        assert!(near(a, b, 1e-9), "{a:?} is not {b:?}");
    }

    /// F-506: the rows are what the worker's `orient._rotation` gives for
    /// the same directions, so the window shows a part as it is checked and
    /// exported.
    #[test]
    fn a_part_is_stood_upright_as_the_geometry_worker_turns_it() {
        for (up, rows) in [
            (
                [1.0, 0.0, 0.0],
                [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            ),
            (
                [-1.0, 0.0, 0.0],
                [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
            ),
            (
                [0.0, 1.0, 0.0],
                [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
            ),
            (
                [0.0, -1.0, 0.0],
                [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
            ),
            ([0.0, 0.0, 1.0], Pose::AS_MODELED.rotation),
            (
                [0.0, 0.0, -1.0],
                [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]],
            ),
            (
                [0.48, -0.6, -0.64],
                [[0.36, 0.8, -0.48], [0.8, 0.0, 0.6], [0.48, -0.6, -0.64]],
            ),
        ] {
            let upright = Pose::upright(up);
            let expected = Pose {
                rotation: rows,
                move_mm: [0.0; 3],
            };
            assert!(!upright.differs(&expected), "{up:?}: {upright:?}");
        }
    }

    #[test]
    fn a_wheel_s_bore_goes_on_the_axle() {
        let state = car();
        let pose = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "bore.wall"},
                   "on": {"skeleton": "front_axle"}, "offset": ["0 mm", "80 mm", "0 mm"]}),
        );
        // The bore's nearest point to the wheel's origin is on the axle,
        // moved out by half the track.
        close(pose.apply([3.0, 4.0, 0.0]), [215.0, 80.0, 10.0]);
        // The wheel's Z runs along the project's Y, exactly.
        assert_eq!(times(&pose.rotation, [0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]);
        close(pose.apply([3.0, 4.0, 20.0]), [215.0, 100.0, 10.0]);
        // The alias says the same.
        let alias = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "hub"},
                   "on": {"skeleton": "front_axle"}, "offset": ["0 mm", "80 mm", "0 mm"]}),
        );
        assert_eq!(alias, pose);
        // Turned round, its outside looks the other way.
        let other = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "bore.wall"}, "flip": true,
                   "on": {"skeleton": "front_axle"}, "offset": ["0 mm", "-80 mm", "0 mm"]}),
        );
        close(other.apply([3.0, 4.0, 20.0]), [215.0, -100.0, 10.0]);
    }

    #[test]
    fn a_flat_face_stands_against_a_plane() {
        let state = car();
        // The lower face of the disc looks down and the ground looks up:
        // the part is not turned, only lowered onto it.
        let on_ground = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "disc.start"}, "on": {"skeleton": "ground"}}),
        );
        assert_eq!(on_ground.rotation, Pose::AS_MODELED.rotation);
        assert_eq!(on_ground.move_mm, [0.0, 0.0, -20.0]);
        // Its upper face goes there upside down, half a turn about X since
        // it looks along Z.
        let upside_down = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "disc.end"}, "on": {"skeleton": "ground"}}),
        );
        close(upside_down.apply([1.0, 2.0, 20.0]), [1.0, -2.0, -20.0]);
        close(upside_down.apply([1.0, 2.0, 0.0]), [1.0, -2.0, 0.0]);
        // Flipped, the upper face looks up as the plane does.
        let flipped = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "disc.end"}, "flip": true,
                   "on": {"skeleton": "ground"}}),
        );
        assert_eq!(flipped.rotation, Pose::AS_MODELED.rotation);
        assert_eq!(flipped.move_mm, [0.0, 0.0, -40.0]);
    }

    #[test]
    fn an_opposite_face_turns_about_z() {
        // A face that looks along the split's own way has to look back:
        // half a turn about Z, so the part stays upright.
        let state = car();
        let mount = placement(json!({"part": "nose", "anchor": {"face": "x"},
                                     "on": {"skeleton": "split"}}))
        .mount("p", &state, &state.params().evaluate())
        .unwrap();
        let pose = mount.pose(&Frame {
            kind: FrameKind::Plane,
            point: [40.0, 0.0, 0.0],
            direction: Some([1.0, 0.0, 0.0]),
            size: None,
        });
        close(pose.apply([40.0, 1.0, 2.0]), [100.0, -1.0, 2.0]);
        close(pose.apply([0.0, 0.0, 0.0]), [140.0, 0.0, 0.0]);
    }

    #[test]
    fn the_part_s_own_origin_and_axes_hold_it_too() {
        let state = car();
        // An origin on an axis keeps the part as modeled.
        let origin = stands(
            &state,
            json!({"part": "wheel", "on": {"skeleton": "front_axle"}}),
        );
        assert_eq!(origin.rotation, Pose::AS_MODELED.rotation);
        assert_eq!(origin.move_mm, [215.0, 0.0, 10.0]);
        let axis = stands(
            &state,
            json!({"part": "wheel", "anchor": {"axis": "X"}, "on": {"skeleton": "front_axle"}}),
        );
        close(axis.apply([1.0, 0.0, 0.0]), [215.0, 1.0, 10.0]);
        // An axis on a plane stands square to it, the way the plane faces.
        let square = stands(
            &state,
            json!({"part": "wheel", "anchor": {"axis": "Z"}, "on": {"skeleton": "split"}}),
        );
        close(square.apply([0.0, 0.0, 5.0]), [105.0, 0.0, 0.0]);
        // A point turns nothing.
        let point = stands(
            &state,
            json!({"part": "wheel", "anchor": {"axis": "Z"}, "on": {"skeleton": "camera"}}),
        );
        assert_eq!(point.rotation, Pose::AS_MODELED.rotation);
        assert_eq!(point.move_mm, [5.0, 6.0, 7.0]);
    }

    #[test]
    fn a_turn_goes_about_x_then_y_then_z_through_the_anchor() {
        let state = car();
        let pose = stands(
            &state,
            json!({"part": "wheel", "on": {"skeleton": "camera"},
                   "turn": ["90 deg", "0 deg", "90 deg"]}),
        );
        // Z goes to -Y about X, then to +X about Z.
        assert_eq!(times(&pose.rotation, [0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]);
        assert_eq!(pose.move_mm, [5.0, 6.0, 7.0]);
        // About the bore, which stays where it is, and by an expression.
        let turned = stands(
            &state,
            json!({"part": "wheel", "anchor": {"face": "bore.wall"},
                   "on": {"skeleton": "front_axle"}, "turn": ["0 deg", "tilt", "0 deg"]}),
        );
        close(turned.apply([3.0, 4.0, 9.0]), [215.0, 9.0, 10.0]);
        // 30 degrees about Y, a right-handed turn: the wheel's X points
        // along the project's X before it, and 30 degrees below after.
        close(
            times(&turned.rotation, [1.0, 0.0, 0.0]),
            [3f64.sqrt() / 2.0, 0.0, -0.5],
        );
    }

    #[test]
    fn every_turn_keeps_lengths_and_sides() {
        let ways = [
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.6, 0.0, 0.8],
            [-0.6, 0.0, -0.8],
            [0.0, 0.0, -1.0],
        ];
        for from in ways {
            for to in ways {
                let m = shortest_turn(from, to);
                close(times(&m, from), to);
                let rows = [0, 1, 2].map(|i| m[i]);
                for i in 0..3 {
                    for j in 0..3 {
                        let want = if i == j { 1.0 } else { 0.0 };
                        assert!(
                            (dot(rows[i], rows[j]) - want).abs() < 1e-9,
                            "{from:?} {to:?}"
                        );
                    }
                }
                // Right-handed: a part is never mirrored.
                let cross = [
                    rows[0][1] * rows[1][2] - rows[0][2] * rows[1][1],
                    rows[0][2] * rows[1][0] - rows[0][0] * rows[1][2],
                    rows[0][0] * rows[1][1] - rows[0][1] * rows[1][0],
                ];
                close(cross, rows[2]);
            }
        }
    }

    #[test]
    fn a_name_that_is_gone_is_not_found() {
        let state = car();
        let values = state.params().evaluate();
        let gone = placement(json!({"part": "wheel", "on": {"skeleton": "rear_axle"}}))
            .mount("wheel_rl", &state, &values)
            .unwrap_err();
        assert!(
            matches!(&gone, Error::PlacementReference { fault: Fault::NoElement, reference, .. }
                if reference == "rear_axle"),
            "{gone:?}"
        );
        assert_eq!(
            gone.to_string(),
            "placement \"wheel_rl\" of part \"wheel\" on \"rear_axle\": the skeleton has no such element"
        );
        let on = json!({"skeleton": "front_axle"});
        for (face, fault) in [
            ("bore.floor", Some(Fault::NoFace)),
            // A split face on two planes names no one place.
            ("spokes.side[a]", Some(Fault::SeveralFaces)),
            ("ball.side[r]", None),
        ] {
            let err = placement(json!({"part": "wheel", "anchor": {"face": face}, "on": on}))
                .anchored("p", &state, Some(&wheel()))
                .unwrap_err();
            match (&err, fault) {
                (Error::PlacementReference { fault: is, .. }, Some(want)) => {
                    assert_eq!(*is, want, "{face}")
                }
                (Error::Placement { field, .. }, None) => assert_eq!(field, "anchor.face"),
                _ => panic!("{face}: {err:?}"),
            }
        }
        // The pieces of a split face on one plane are one place.
        let pieces = placement(json!({"part": "wheel", "anchor": {"face": "rim.end"}, "on": on}))
            .anchored("p", &state, Some(&wheel()))
            .unwrap();
        assert_eq!(pieces.point, [0.0, 0.0, 18.0]);
    }

    #[test]
    fn a_placement_says_which_field_is_wrong() {
        let state = car();
        let values = state.params().evaluate();
        let on = json!({"skeleton": "front_axle"});
        for (written, wrong) in [
            (json!({"part": "wing", "on": on}), "part"),
            (
                json!({"part": "wheel", "on": on, "offset": ["0 mm", "track", "0 mm"]}),
                "offset[1]",
            ),
            (
                json!({"part": "wheel", "on": on, "turn": ["0 deg", "0 deg", "5 mm"]}),
                "turn[2]",
            ),
            (json!({"part": "wheel", "on": on, "flip": true}), "flip"),
            (
                json!({"part": "wheel", "anchor": {"axis": "Z"}, "flip": true,
                       "on": {"skeleton": "camera"}}),
                "flip",
            ),
        ] {
            let err = placement(written.clone())
                .mount("p", &state, &values)
                .unwrap_err();
            assert!(
                matches!(&err, Error::Placement { field, .. } if field == wrong),
                "{written}: {err:?}"
            );
        }
    }

    #[test]
    fn a_name_two_bodies_hold_is_one_place_only_where_they_agree() {
        let plane = |z: f64| {
            json!({ "names": {"cut.end": 1}, "frames": {"cut.end":
                {"kind": "plane", "point": [0.0, 0.0, z], "direction": [0.0, 0.0, 1.0]}} })
        };
        let level = json!({"bodies": {"a": plane(1.0)}, "standard_parts": {"b": plane(1.0)}});
        assert!(matches!(find_face(Some(&level), "cut.end"), Found::One(_)));
        let apart = json!({"bodies": {"a": plane(1.0), "b": plane(2.0)}});
        assert!(matches!(
            find_face(Some(&apart), "cut.end"),
            Found::Several(2)
        ));
        assert!(matches!(find_face(None, "cut.end"), Found::None));
    }

    #[test]
    fn a_turned_box_is_the_box_around_it() {
        let quarter = Pose {
            rotation: about(2, 90.0),
            move_mm: [100.0, 0.0, 0.0],
        };
        assert_eq!(
            quarter.box_of([0.0, 0.0, 0.0], [10.0, 20.0, 30.0]),
            ([80.0, 0.0, 0.0], [100.0, 10.0, 30.0])
        );
        assert!(quarter.differs(&Pose::AS_MODELED));
        assert!(!quarter.differs(&quarter));
    }

    #[test]
    fn a_place_is_seen_from_another_one() {
        let corner = Pose {
            rotation: about(2, 90.0),
            move_mm: [100.0, 0.0, 5.0],
        };
        let wheel = Pose {
            rotation: about(0, 180.0),
            move_mm: [100.0, 30.0, 5.0],
        };
        let seen = wheel.seen_from(&corner);
        // What the corner's part has 30 mm along its X stands 30 mm along
        // the project's Y.
        assert_eq!(seen.move_mm, [30.0, 0.0, 0.0]);
        for point in [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [-4.0, 0.5, 9.0]] {
            assert!(near(
                corner.apply(seen.apply(point)),
                wheel.apply(point),
                1e-12
            ));
        }
        assert_eq!(corner.seen_from(&Pose::AS_MODELED), corner);
        // Both moved alike, they stand to each other as before.
        let moved = |pose: &Pose| Pose {
            move_mm: pose.move_mm.map(|c| c + 7.0),
            ..*pose
        };
        assert!(!moved(&wheel).seen_from(&moved(&corner)).differs(&seen));
    }

    #[test]
    fn a_file_with_a_field_this_app_does_not_know_is_refused() {
        for written in [
            json!({"part": "wheel", "on": {"skeleton": "a"}, "mirror": true}),
            json!({"part": "wheel", "on": {"part": "chassis"}}),
            json!({"part": "wheel", "on": {"skeleton": "a"}, "anchor": {"edge": ["a.end", "b.end"]}}),
            json!({"part": "wheel"}),
        ] {
            assert!(
                serde_json::from_value::<Placement>(written.clone()).is_err(),
                "{written}"
            );
        }
        let whole = json!({"part": "wheel", "anchor": {"axis": "Z"}, "on": {"skeleton": "a"},
                           "offset": ["1 mm", "0 mm", "0 mm"], "flip": true});
        assert_eq!(
            serde_json::to_value(placement(whole.clone())).unwrap(),
            whole
        );
    }

    /// ACW-269: the angles of a pose turn a part as it stands there.
    #[test]
    fn a_pose_says_its_angles() {
        for turn in [
            [0.0, 0.0, 0.0],
            [90.0, 0.0, 0.0],
            [90.0, 0.0, -90.0],
            [30.0, -40.0, 170.0],
            [20.0, 90.0, 0.0],
            [-75.0, -90.0, 0.0],
        ] {
            let of = |turn: [f64; 3]| {
                let turns = turn.into_iter().enumerate();
                turns.fold(Pose::AS_MODELED.rotation, |all, (axis, degrees)| {
                    product(&about(axis, degrees), &all)
                })
            };
            let pose = Pose {
                rotation: of(turn),
                move_mm: [1.0, 2.0, 3.0],
            };
            let said = pose.turn_deg();
            assert!(near(said, turn, 1e-9), "{said:?} for {turn:?}");
            for (row, there) in of(said).into_iter().zip(pose.rotation) {
                assert!(near(row, there, 1e-12), "{turn:?}");
            }
        }
    }
}
