//! The joints that close a loop, on the gate (F-111; architecture, "Joints
//! that close a loop").
//!
//! Whether the parts of a loop still meet hangs on all of them: a longer
//! wishbone can leave a push rod too short. The core works that out
//! ([`acw_core::motion::moved`]) from where the joints are on their parts,
//! which the gate has from the rebuilds.
//!
//! - **A change that opens a loop goes through, with a warning.** The user
//!   changes one part after the other, so the loop can be open for a while.
//!   The warning names the parts, the joint and what is missing there.
//! - **A joint in a loop is measured with the loop**: how far it goes until
//!   another joint is at its end, and which one that is.

use std::collections::BTreeMap;

use acw_core::assembly::Pose;
use acw_core::linkage::MEETS;
use acw_core::motion::shocks::Shock;
use acw_core::motion::ways::Locked;
use acw_core::motion::{Asked, HALF, Kind, Link, MovingJoint, Net, OpenLoop, Stopped, moved};
use acw_core::{Evaluation, ProjectState};
use serde_json::{Map, Value, json};

use super::Gate;
use super::places::{Jointed, Layout, Placed};
use crate::envelope::Warning;
use crate::error::ToolError;

/// The joints of `state`, as [`moved`] takes them, with what the kept
/// rebuilds say of each ([`Gate::joints`]) and of where the parts stand
/// ([`Gate::places`]). One that waits or is nowhere moves nothing. Each shock
/// that a joint holds has one more, by which its rod slides.
pub fn links(
    state: &ProjectState,
    placed: &[(String, Placed)],
    joints: &[(String, Jointed)],
) -> Vec<Link> {
    let net = Net::of(state);
    let known = joints.iter().filter_map(|(name, at)| {
        let mut link = bare(&net, name, state.joint(name)?);
        if let Jointed::At { axles, range } = at {
            (link.axles, link.range) = (*axles, *range);
        }
        Some(link)
    });
    let mut links: Vec<Link> = known.collect();
    if !net.shocks.is_empty() {
        let (values, stands) = (state.params().evaluate(), poses(placed));
        let shocks = net.shocks.values();
        links.extend(shocks.map(|shock| slide(shock, &values, stands.get(&shock.place))));
    }
    links
}

/// The joint by which the rod of `shock` slides, which stands at `pose`.
fn slide(shock: &Shock, values: &Evaluation, pose: Option<&Pose>) -> Link {
    // The rebuild of the shock says what is wrong with its length.
    shock.link(shock.stroke(values).ok(), pose)
}

/// Where the places are that stand somewhere.
pub fn poses(placed: &[(String, Placed)]) -> BTreeMap<String, Pose> {
    let stands = placed.iter().filter_map(|(place, at)| match at {
        Placed::At(pose) => Some((place.clone(), *pose)),
        Placed::Waits | Placed::Nowhere(_) => None,
    });
    stands.collect()
}

fn bare(net: &Net, name: &str, joint: &MovingJoint) -> Link {
    let ends = net.pieces(name).cloned();
    let (moves, on) = ends.unwrap_or_else(|| (joint.moves.clone(), joint.on.clone()));
    Link {
        name: name.to_string(),
        kind: joint.kind,
        moves,
        on,
        axles: None,
        range: None,
        zero: 0.0,
    }
}

impl Gate {
    /// A warning for each loop that `after` leaves open and that `before` did
    /// not leave open in the same way. It reads only kept results: a loop
    /// with a part that waits for its rebuild says nothing yet.
    pub(crate) fn loops_opened(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Vec<Warning> {
        let open = self.open_loops(after);
        if open.is_empty() {
            return Vec::new();
        }
        let was = self.open_loops(before);
        let new = open.iter().filter(|open| !was.contains(open));
        new.map(|open| {
            Warning::new("JOINTS_OPEN")
                .at_reference(&open.joint)
                .saying(said(open))
        })
        .collect()
    }

    fn open_loops(&mut self, state: &ProjectState) -> Vec<OpenLoop> {
        if !Net::of(state).has_loop() {
            return Vec::new();
        }
        let placed = self.places(state);
        let joints = self.joints(state, &placed);
        moved(&links(state, &placed, &joints), &poses(&placed), &[]).open
    }

    /// The joint `name` with where it is, whose parts are rebuilt for it when
    /// it is at a face of theirs.
    pub(super) fn link_of(
        &mut self,
        layout: &Layout<'_>,
        net: &Net,
        name: &str,
        joint: &MovingJoint,
    ) -> Result<Link, ToolError> {
        let (range, seat) = self.seat_of(layout, name, joint)?;
        let mut link = bare(net, name, joint);
        link.range = range;
        if let Some(seat) = seat {
            let mut stands = |place: Option<&String>| {
                let place = place.and_then(|id| Some((id, layout.state.placement(id)?)));
                place.map_or(Ok(Pose::AS_MODELED), |(id, placement)| {
                    self.pose_of(layout, id, placement)
                })
            };
            let moves = stands(Some(&joint.moves))?;
            link.axles = Some(seat.axles(&moves, &stands(joint.on.as_ref())?));
        }
        Ok(link)
    }

    /// How far `link` goes in the loop it is in, and what stops it there.
    /// Nothing for one in no loop: it goes as far as its range.
    pub(super) fn measure_travel(
        &mut self,
        layout: &Layout<'_>,
        net: &Net,
        link: Link,
    ) -> Result<Map<String, Value>, String> {
        let state = layout.state;
        let beside = net.in_loop_with(&link.name);
        let mut measure = Map::new();
        if beside.is_empty() {
            return Ok(measure);
        }
        let mut links = Vec::new();
        for name in &beside {
            let said = |err: ToolError| err.message.clone();
            if let Some(joint) = state.joint(name) {
                links.push(self.link_of(layout, net, name, joint).map_err(said)?);
            }
            let shock = name.split_once(HALF);
            let shock = shock.and_then(|(place, _)| net.shocks.get(place));
            if let Some((shock, at)) = shock.zip(shock.and_then(|s| state.placement(&s.place))) {
                let pose = self.pose_of(layout, &shock.place, at).map_err(said)?;
                links.push(slide(shock, &layout.values, Some(&pose)));
            }
        }
        measure.insert("in_loop_with".into(), json!(beside));
        let (name, kind, range) = (link.name.clone(), link.kind, link.range);
        links.push(link);
        let none = BTreeMap::new();
        let unit = match kind {
            Kind::Revolute => "deg",
            Kind::Slider => "mm",
            Kind::Fixed | Kind::Ball => return Ok(measure),
        };
        let Some(range) = range.filter(|_| moved(&links, &none, &[]).open.is_empty()) else {
            return Ok(measure);
        };
        let ends = [range.lowest, range.highest].map(|end| {
            let there = moved(&links, &none, &[Asked::joint(&name, &[end])]);
            let at = there
                .positions
                .get(&name)
                .and_then(|at| at.first())
                .copied();
            (at.unwrap_or_default(), there.stopped)
        });
        let round = |value: f64| (value * 1000.0).round() / 1000.0 + 0.0;
        let travel = ends.each_ref().map(|(at, _)| round(*at));
        measure.insert(format!("travel_{unit}"), json!(travel));
        let stops = ends.map(|(_, stopped)| match stopped {
            // Its own end is in its range already.
            None => Value::Null,
            Some(Stopped::Joint { joint, .. }) => json!(joint),
            Some(Stopped::Reach) => json!("reach"),
        });
        if stops.iter().any(|stop| !stop.is_null()) {
            measure.insert("travel_ends_at".into(), json!(stops));
        }
        Ok(measure)
    }
}

/// What is wrong with an open loop.
pub(super) fn said(open: &OpenLoop) -> String {
    let gap = if open.gap_mm > MEETS {
        format!("{:.2} mm are missing", open.gap_mm)
    } else {
        format!(
            "the two axes lean {:.2} degrees from each other",
            open.gap_deg
        )
    };
    format!(
        "the joints between {} do not close any more: at {} {gap}, however the parts are turned. \
         They stay in their places until a part or a joint of the loop is changed",
        open.places.join(", "),
        open.joint
    )
}

/// Why the joints of `locked` move nothing, in words for the user and the
/// model.
pub(super) fn said_locked(locked: &Locked) -> String {
    let joint = match locked.joints.len() {
        1 => "joint",
        _ => "joints",
    };
    let held = format!(
        "the {joint} {} cannot move, since the parts there hold each other",
        locked.joints.join(" and ")
    );
    let (stand, them) = match locked.still.len() {
        0 => return held,
        1 => ("stands", "it"),
        _ => ("stand", "them"),
    };
    format!(
        "{held}. {} {stand} still, since no joint moves {them}: a part that should go along, such \
         as a push rod, needs a joint that names it under `moves`",
        locked.still.join(" and ")
    )
}
