//! Where the parts stand, on the gate (F-111, F-117, F-119).
//!
//! A place follows from its placement, the skeleton and, for a part held by
//! a face, the part's rebuild. The gate has that rebuild, so it works the
//! places out, and does for them what it does for parts:
//!
//! - **A change that leaves a place without its element or its face is
//!   refused**, with `REF_NOT_FOUND` or `REF_AMBIGUOUS` and the name: the
//!   part is never put at the nearest place (F-106). A place that was
//!   broken before does not block the change, so it can be mended step by
//!   step.
//! - **So is one that leaves a moving joint** without a place, its element or
//!   its face, or with nothing that holds its parts.
//! - **The places a change moves are listed** (F-119), apart from the parts
//!   it rebuilds. No rebuild is made for a move, and no part gets a new
//!   version for it: a placement is in no `rebuild_part` request (AD-14).

use std::collections::BTreeMap;
use std::sync::Arc;

use acw_core::assembly::{Mount, Pose};
use acw_core::motion::{Axle, MovingJoint, Net, Range, Seat, Side};
use acw_core::{Evaluation, Placement, ProjectState};
use serde_json::{Map, Value, json};

use super::{Gate, Request, part_size, point};
use crate::assembly::stands;
use crate::core_executor::from_core;
use crate::envelope::Moved;
use crate::error::{ErrorCode, ToolError};

/// The two corners of a box, the lower one first.
pub(crate) type Corners = ([f64; 3], [f64; 3]);

/// Where a placement puts its part, as far as the kept rebuilds say.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    At(Pose),
    /// A face holds the part, and the part's rebuild is not kept yet.
    Waits,
    /// What it stands on or is held by is not there: it is shown nowhere,
    /// never at the nearest place (F-106).
    Nowhere(ToolError),
}

/// The two sides of a moving joint.
const SIDES: [Side; 2] = [Side::Moves, Side::On];

/// What a moving joint comes to, as far as the kept rebuilds say.
#[derive(Debug, Clone, PartialEq)]
pub enum Jointed {
    /// Where it is on the part it moves and on the one it hangs on. A fixed
    /// joint has neither that nor a range.
    At {
        axles: Option<(Axle, Axle)>,
        range: Option<Range>,
    },
    /// It is at a face, or one of its parts is held by one, and that part's
    /// rebuild is not kept yet.
    Waits,
    /// What it moves, hangs on or is at is not there: it moves nothing
    /// (F-106).
    Nowhere(ToolError),
}

/// One state of the model, with what its places are worked out from.
pub(super) struct Layout<'s> {
    pub(super) state: &'s ProjectState,
    pub(super) values: Arc<Evaluation>,
    /// The rebuild request of each part asked for, by its key.
    keys: BTreeMap<String, Option<String>>,
}

impl<'s> Layout<'s> {
    pub(super) fn of(state: &'s ProjectState) -> Self {
        Self {
            state,
            values: state.params().evaluate(),
            keys: BTreeMap::new(),
        }
    }

    fn mount(&self, id: &str, placement: &Placement) -> Result<Mount, ToolError> {
        placement
            .mount(id, self.state, &self.values)
            .map_err(from_core)
    }

    /// What the place hangs on, when a face holds its part, or the part it is
    /// the mirrored place of: the key of that part's rebuild request.
    fn shape(&mut self, placement: &Placement) -> Option<String> {
        let held = placement.held(self.state);
        held.face()?;
        self.shape_of(&held.part)
    }

    /// The key of `part`'s rebuild request.
    fn shape_of(&mut self, part: &str) -> Option<String> {
        let (state, values) = (self.state, &self.values);
        self.keys
            .entry(part.to_string())
            .or_insert_with(|| match Gate::request(state, part, values) {
                Request::Made(request) => Some(request.key().to_owned()),
                Request::Absent | Request::Refused(_) => None,
            })
            .clone()
    }
}

impl Gate {
    /// Refuse the change from `before` to `after` if it leaves a place
    /// without its element or its face that had them before, or that the
    /// change sets. The error names the part and the reference. A change
    /// that passes comes with the places it moves, by id: those whose part
    /// stood somewhere before and stands elsewhere now.
    ///
    /// A place is worked out only when something it hangs on changed, so a
    /// change of one part never rebuilds another.
    pub fn check_places(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Result<Vec<Moved>, ToolError> {
        interfaces_hold(before, after)?;
        let moves = self.places_after(before, after, false)?;
        self.joints_hold(before, after, false)?;
        Ok(moves)
    }

    /// [`Gate::check_places`] for a change that brings a kept version back
    /// (F-114): a place or a joint that was broken when the version was kept
    /// comes back broken.
    pub fn check_places_kept(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Result<Vec<Moved>, ToolError> {
        let moves = self.places_after(before, after, true)?;
        self.joints_hold(before, after, true)?;
        Ok(moves)
    }

    /// Refuse the change from `before` to `after` if it leaves a joint that
    /// does not hold, or sets one. One that was broken before does not block
    /// it.
    fn joints_hold(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        kept: bool,
    ) -> Result<(), ToolError> {
        let (mut old, mut new) = (Layout::of(before), Layout::of(after));
        for (name, joint) in after.joints() {
            let as_before = before.joint(name) == Some(joint);
            let mut same_face = |side| {
                let part = |state: &ProjectState| {
                    let (place, _) = joint.face(side)?;
                    Some(state.placement(place)?.part.clone())
                };
                joint.face_in(before, side) == joint.face_in(after, side)
                    && part(before) == part(after)
                    && part(after).is_none_or(|part| old.shape_of(&part) == new.shape_of(&part))
            };
            // A part's rebuild is asked for only when its face can be gone.
            let holds = if as_before && SIDES.into_iter().all(&mut same_face) {
                let values = Arc::clone(&new.values);
                joint
                    .resolve(name, after, &values)
                    .map(drop)
                    .map_err(from_core)
            } else {
                self.seat_of(&new, name, joint).map(drop)
            };
            let Err(err) = holds else { continue };
            let bears = lasting(&err)
                && (kept
                    || as_before
                        && self
                            .seat_of(&old, name, joint)
                            .is_err_and(|err| lasting(&err)));
            if !bears {
                return Err(err);
            }
        }
        Ok(())
    }

    /// The range of a joint, and where it is, with the rebuild of each part
    /// at whose face it is.
    pub(super) fn seat_of(
        &mut self,
        layout: &Layout<'_>,
        name: &str,
        joint: &MovingJoint,
    ) -> Result<(Option<Range>, Option<Seat>), ToolError> {
        let (state, values) = (layout.state, &layout.values);
        let range = joint.resolve(name, state, values).map_err(from_core)?;
        let mut rebuilt = [None, None];
        for (side, rebuilt) in SIDES.into_iter().zip(&mut rebuilt) {
            let at = joint
                .face(side)
                .and_then(|(place, _)| state.placement(place));
            if let Some(at) = at {
                *rebuilt = self.rebuilt_part(layout, &at.part)?;
            }
        }
        let rebuilt = rebuilt.each_ref().map(Option::as_deref);
        let seat = joint
            .seat(name, state, values, rebuilt)
            .map_err(from_core)?;
        Ok((range, seat))
    }

    /// Every moving joint of `state`, by name, with its parts where `placed`
    /// says they stand ([`Gate::places`]). It reads only kept results: a joint
    /// at a face waits for the part's rebuild.
    pub fn joints(
        &mut self,
        state: &ProjectState,
        placed: &[(String, Placed)],
    ) -> Vec<(String, Jointed)> {
        let mut layout = Layout::of(state);
        let mut joints = Vec::new();
        for (name, joint) in state.joints() {
            let stands = |place: &str| {
                let found = placed.iter().find(|(other, _)| other == place);
                found.map(|(_, placed)| placed)
            };
            let on = joint.on.as_deref();
            let ends = [stands(&joint.moves), on.and_then(stands)];
            let mut waits = ends.contains(&Some(&Placed::Waits));
            for side in SIDES {
                let at = joint.face(side).and_then(|(at, _)| state.placement(at));
                let key = at.and_then(|at| layout.shape_of(&at.part));
                waits |= key.is_some_and(|key| !self.kept.contains_key(&key));
            }
            let at = if waits {
                Jointed::Waits
            } else {
                let nowhere = ends.iter().find_map(|placed| match placed {
                    Some(Placed::Nowhere(err)) => Some(err.clone()),
                    _ => None,
                });
                match (self.seat_of(&layout, name, joint), nowhere) {
                    (Err(err), _) | (Ok(_), Some(err)) => Jointed::Nowhere(err),
                    (Ok((range, seat)), None) => {
                        let [moves, on] = ends.map(|placed| match placed {
                            Some(Placed::At(pose)) => *pose,
                            _ => Pose::AS_MODELED,
                        });
                        Jointed::At {
                            axles: seat.map(|seat| seat.axles(&moves, &on)),
                            range,
                        }
                    }
                }
            };
            joints.push((name.to_string(), at));
        }
        joints
    }

    /// What `set_moving_joint@1` measures: where the joint is in the project
    /// while the parts stand in their places. A fixed one is nowhere.
    pub(crate) fn measure_joint(
        &mut self,
        state: &ProjectState,
        name: &str,
    ) -> Result<Map<String, Value>, String> {
        let layout = Layout::of(state);
        let joint = state
            .joint(name)
            .ok_or_else(|| format!("there is no moving joint {name:?}"))?;
        let net = Net::of(state);
        let link = self
            .link_of(&layout, &net, name, joint)
            .map_err(|err| err.message.clone())?;
        let mut measure = Map::new();
        if let Some((_, on)) = link.axles {
            measure.insert("point_mm".into(), json!(on.point));
            measure.insert("direction_unit".into(), json!(on.direction));
        }
        measure.extend(self.measure_travel(&layout, &net, link)?);
        Ok(measure)
    }

    fn places_after(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        kept: bool,
    ) -> Result<Vec<Moved>, ToolError> {
        let (mut old, mut new) = (Layout::of(before), Layout::of(after));
        let mut moves = Vec::new();
        for (id, placement) in after.placements() {
            let was = before.placement(id);
            let mount = new.mount(id, placement);
            let as_before = was == Some(placement);
            if as_before
                && old.mount(id, placement).ok() == mount.as_ref().ok().copied()
                && old.shape(placement) == new.shape(placement)
                // An alias is in no rebuild request, and may point at
                // another face now, or be gone.
                && placement.face_in(before) == placement.face_in(after)
                // A mirrored place says nothing of the face, the point and
                // the turn that hold the other one.
                && placement.held(before) == placement.held(after)
            {
                continue;
            }
            let stood = was.map(|was| self.pose_of(&old, id, was));
            let stands = match mount {
                Ok(_) => self.pose_of(&new, id, placement),
                Err(err) => Err(err),
            };
            match (stood, stands) {
                (Some(Ok(stood)), Ok(stands)) => {
                    if stood.differs(&stands) {
                        moves.push(Moved {
                            place: id.to_string(),
                            part: placement.part.clone(),
                        });
                    }
                }
                // What it hangs on changed, and only trouble of the worker's
                // own hides where it stood: it is listed rather than left
                // out.
                (Some(Err(err)), Ok(_)) if !lasting(&err) => moves.push(Moved {
                    place: id.to_string(),
                    part: placement.part.clone(),
                }),
                (_, Ok(_)) => {}
                // It was broken, and the change leaves it as it was.
                (Some(Err(err)), Err(_)) if as_before && lasting(&err) => {}
                (_, Err(err)) if kept && lasting(&err) => {}
                (_, Err(err)) => return Err(err),
            }
        }
        Ok(moves)
    }

    /// Every place of `state`, by id, as the window shows it. It reads only
    /// kept results, as [`Gate::shown`] does: a place whose part is held by
    /// a face waits for the part's rebuild.
    pub fn places(&mut self, state: &ProjectState) -> Vec<(String, Placed)> {
        let mut layout = Layout::of(state);
        let mut placed = Vec::new();
        for (id, placement) in state.placements() {
            let key = layout.shape(placement);
            let waits = key.is_some_and(|key| !self.kept.contains_key(&key));
            let at = if waits {
                Placed::Waits
            } else {
                match self.pose_of(&layout, id, placement) {
                    Ok(pose) => Placed::At(pose),
                    Err(err) => Placed::Nowhere(err),
                }
            };
            placed.push((id.to_string(), at));
        }
        placed
    }

    /// Where the part at the place `id` stands.
    pub(crate) fn pose_at(&mut self, state: &ProjectState, id: &str) -> Result<Pose, ToolError> {
        let placement = state
            .placement(id)
            .ok_or_else(|| ToolError::invalid("place", format!("there is no place {id:?}")))?;
        self.pose_of(&Layout::of(state), id, placement)
    }

    /// Where `placement` puts its part, which is rebuilt for it when a face
    /// holds the part.
    pub(super) fn pose_of(
        &mut self,
        layout: &Layout<'_>,
        id: &str,
        placement: &Placement,
    ) -> Result<Pose, ToolError> {
        let mount = layout.mount(id, placement)?;
        let held = placement.held(layout.state);
        let rebuilt = match held.face() {
            Some(_) => self.rebuilt_part(layout, &held.part)?,
            None => None,
        };
        let anchor = placement
            .anchored(id, layout.state, rebuilt.as_deref())
            .map_err(from_core)?;
        Ok(mount.pose(&anchor))
    }

    pub(super) fn rebuilt_part(
        &mut self,
        layout: &Layout<'_>,
        part: &str,
    ) -> Result<Option<Arc<Value>>, ToolError> {
        match Self::request(layout.state, part, &layout.values) {
            Request::Made(request) => self.rebuild(&request).map(Some).map_err(|mut err| {
                err.part.get_or_insert_with(|| part.to_string());
                err
            }),
            Request::Absent => Ok(None),
            Request::Refused(err) => Err(err),
        }
    }

    /// What `place_part@1` measures: where the part's origin stands and the
    /// box around the part there. A part without a body, or that does not
    /// rebuild, has no box.
    pub(crate) fn measure_place(
        &mut self,
        state: &ProjectState,
        id: &str,
    ) -> Result<Map<String, Value>, String> {
        let (pose, size) = self
            .stands_at(state, id)
            .map_err(|err| err.message.clone())?;
        Ok(stands(&pose, size))
    }

    /// Where the place `id` puts its part, and the corners of the part's box
    /// in the part's own space. A part without a body, or that does not
    /// rebuild, has no box, but a component that stands by itself has its own
    /// (F-404).
    pub(crate) fn stands_at(
        &mut self,
        state: &ProjectState,
        id: &str,
    ) -> Result<(Pose, Option<Corners>), ToolError> {
        let pose = self.pose_at(state, id)?;
        let values = state.params().evaluate();
        if let Ok(spec) = acw_core::carried::set_at(state, &values, id) {
            let takes = spec.takes();
            let blocks = takes.iter().map(|(_, block)| block);
            let as_it_is = Pose::AS_MODELED;
            let reach = acw_checks::spaces::extent(blocks, as_it_is.rotation, as_it_is.move_mm);
            let size = reach.map(|[x, y, z]| ([x[0], y[0], z[0]], [x[1], y[1], z[1]]));
            return Ok((pose, size));
        }
        let part = state.placement(id).map(|at| at.part.as_str());
        let size = self
            .rebuilt_part(&Layout::of(state), part.unwrap_or_default())
            .ok()
            .flatten()
            .and_then(|rebuilt| {
                let (_, bbox) = part_size(&rebuilt)?;
                Some((point(bbox.get("min")?)?, point(bbox.get("max")?)?))
            });
        Ok((pose, size))
    }
}

/// Refuse a change that leaves an interface without its plane or a value, as
/// one that takes a place's element away is (F-118). One that was broken
/// before does not block the change.
fn interfaces_hold(before: &ProjectState, after: &ProjectState) -> Result<(), ToolError> {
    let (was, now) = (before.params().evaluate(), after.params().evaluate());
    for (name, interface) in after.interfaces() {
        if let Err(err) = interface.resolve(name, after, &now) {
            let earlier = before.interface(name);
            let broken = earlier.is_some_and(|earlier| {
                earlier == interface && earlier.resolve(name, before, &was).is_err()
            });
            if !broken {
                return Err(from_core(err));
            }
        }
    }
    Ok(())
}

/// Whether a place that could not be worked out would not be on another try
/// either: anything but trouble of the worker's own.
fn lasting(err: &ToolError) -> bool {
    !matches!(
        err.code,
        ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
    )
}
