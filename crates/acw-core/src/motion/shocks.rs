//! Shocks between the joints: a bought part whose two ends go nearer to each
//! other and apart again (F-111, F-400; architecture, "Joints that close a
//! loop").
//!
//! Such a part is one thing in the project and two pieces for the joints: its
//! housing, which is the place itself, and its rod ([`HALF`]). The rod slides
//! in the housing by a joint of its own that nobody has to add. Its library
//! entry says between which two lengths, and its place how long it is there.
//!
//! **A joint at a shock names one of its faces**, such as the hole of an eye,
//! `damper[m2].wall`. That says which of the two pieces it holds, which
//! nothing else could without a guess.

use std::collections::BTreeMap;

use acw_rules::component::solid::{Linked, Piece, Solid};

use super::{Axle, HALF, Kind, Link, MovingJoint, Range, Side, moved};
use crate::assembly::Pose;
use crate::carried;
use crate::component::{self, Spec};
use crate::params::Evaluation;
use crate::state::ProjectState;

/// A placed part that can be pushed together.
#[derive(Debug, Clone)]
pub struct Shock {
    pub place: String,
    /// The piece that goes in and out. The joint that slides it has this name
    /// too.
    pub rod: String,
    spec: Spec,
    length: Option<String>,
    pieces: Vec<Piece>,
}

/// How long a shock is, and how long it can be, from eye to eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// As it stands in its place.
    pub length_mm: f64,
    pub shortest_mm: f64,
    pub longest_mm: f64,
}

impl Shock {
    /// The shock that stands at `place`, if the part there is one. A spec
    /// that cannot be read is none: the rebuild of the part says so.
    pub fn at(state: &ProjectState, place: &str) -> Option<Self> {
        let held = carried::at(state, place).ok()?;
        let spec = carried::spec_at(state, place).ok()?;
        let [shortest, longest] = spec.lengths_mm()?;
        let Solid::Linked(Linked { pieces, .. }) = spec.solid().ok()? else {
            return None;
        };
        let slides = shortest < longest && pieces.iter().any(|piece| piece.name == ROD);
        slides.then(|| Self {
            place: place.to_string(),
            rod: format!("{place}{HALF}{}", held.feature),
            spec,
            length: held.length.map(str::to_string),
            pieces,
        })
    }

    /// What the faces of its rod are called, and those of its spring, which
    /// goes from one end to the other: what follows the feature's name.
    pub fn faces(&self) -> [Vec<String>; 2] {
        [ROD, SPRING].map(|name| {
            let pieces = self.pieces.iter().filter(|piece| piece.name == name);
            pieces.flat_map(roles).map(str::to_string).collect()
        })
    }

    /// The piece that the face `face` of the part is on. `None` when it is no
    /// face of the shock.
    fn piece(&self, face: &str) -> Option<&str> {
        let role = &face[face.find(['.', '['])?..];
        let on = (self.pieces.iter()).find(|piece| roles(piece).any(|other| other == role))?;
        let rod = on.name == ROD;
        Some(if rod { &self.rod } else { &self.place })
    }

    /// Its lengths, once the parameters say how long it is in its place.
    pub fn stroke(&self, values: &Evaluation) -> Result<Stroke, String> {
        let [shortest_mm, longest_mm] = self.spec.lengths_mm().unwrap_or_default();
        let set = component::at_length(self.spec.clone(), self.length.as_deref(), values)?;
        let [_, length_mm] = set.lengths_mm().unwrap_or_default();
        Ok(Stroke {
            length_mm,
            shortest_mm,
            longest_mm,
        })
    }

    /// The joint by which the rod slides, with the shock standing at `pose`.
    /// Its position is the length from eye to eye.
    pub fn link(&self, stroke: Option<Stroke>, pose: Option<&Pose>) -> Link {
        slide(&self.place, &self.rod, stroke, pose)
    }

    /// What a joint is told that names none of its faces.
    pub(super) fn hint(&self) -> String {
        format!(
            "{} gets longer and shorter, so the joint has to say which of its two ends it holds: \
             name a face of it, such as {{\"face\": \"{}[m2].wall\"}} for the hole of its second \
             eye",
            self.place,
            self.rod.split_once(HALF).map_or("", |(_, feature)| feature)
        )
    }
}

/// As [`Shock::link`], for the window, which has the numbers and no spec: the
/// rod is the piece `rod` of the shock at `place`.
pub fn slide(place: &str, rod: &str, stroke: Option<Stroke>, pose: Option<&Pose>) -> Link {
    // A shock lies along X in its part, from its first eye, and its place
    // turns it.
    let axle = pose.map(|pose| Axle {
        point: pose.move_mm,
        direction: pose.rotation.map(|row| row[0]),
    });
    Link {
        name: rod.to_string(),
        kind: Kind::Slider,
        moves: rod.to_string(),
        on: Some(place.to_string()),
        axles: axle.map(|axle| (axle, axle)),
        range: stroke.map(|stroke| Range {
            lowest: stroke.shortest_mm - stroke.length_mm,
            highest: stroke.longest_mm - stroke.length_mm,
            free: false,
        }),
        zero: stroke.map_or(0.0, |stroke| stroke.length_mm),
    }
}

const ROD: &str = "rod";
const SPRING: &str = "spring";

fn roles(piece: &Piece) -> impl Iterator<Item = &str> {
    let bars = piece.bars.iter().chain(&piece.bores);
    bars.flat_map(|bar| [&bar.side, &bar.low, &bar.high])
        .flatten()
        .map(String::as_str)
}

/// What the joints of a project connect: the placed parts, and each shock
/// among them as two pieces.
pub struct Net {
    /// The shocks that a joint holds, by their places.
    pub shocks: BTreeMap<String, Shock>,
    names: Vec<String>,
    /// For each joint, the piece it moves and the one it hangs on.
    ends: Vec<(String, Option<String>)>,
}

impl Net {
    /// The net of every moving joint of `state`.
    pub fn of(state: &ProjectState) -> Self {
        Self::with(state, state.joints())
    }

    /// The net of `joints`, which need not be those of `state`.
    pub(super) fn with<'j>(
        state: &ProjectState,
        joints: impl Iterator<Item = (&'j str, &'j MovingJoint)>,
    ) -> Self {
        let mut found: BTreeMap<String, Option<Shock>> = BTreeMap::new();
        let (mut names, mut ends) = (Vec::new(), Vec::new());
        for (name, joint) in joints {
            let mut piece = |side: Side, place: &str| {
                let shock = (found.entry(place.to_string()))
                    .or_insert_with(|| Shock::at(state, place))
                    .as_ref()?;
                shock.piece(joint.face_in(state, side)?).map(str::to_string)
            };
            let moves = piece(Side::Moves, &joint.moves);
            let on = joint
                .on
                .as_ref()
                .map(|on| piece(Side::On, on).unwrap_or_else(|| on.clone()));
            names.push(name.to_string());
            ends.push((moves.unwrap_or_else(|| joint.moves.clone()), on));
        }
        let shocks: BTreeMap<String, Shock> = (found.into_iter())
            .filter_map(|(place, shock)| Some((place, shock?)))
            .collect();
        for shock in shocks.values() {
            names.push(shock.rod.clone());
            ends.push((shock.rod.clone(), Some(shock.place.clone())));
        }
        Self {
            shocks,
            names,
            ends,
        }
    }

    pub(super) fn graph(&self) -> moved::Graph<'_> {
        let ends = self.ends.iter();
        let ends: Vec<_> = ends
            .map(|(moves, on)| (moves.as_str(), on.as_deref()))
            .collect();
        moved::Graph::of(&ends)
    }

    /// The piece that the joint `name` moves, and the one it hangs on.
    pub fn pieces(&self, name: &str) -> Option<&(String, Option<String>)> {
        let nth = self.names.iter().position(|other| other == name)?;
        self.ends.get(nth)
    }

    /// The places that go along when the part at `place` moves by one of its
    /// joints, however far down the chain and round a loop. The place itself
    /// is not among them.
    pub fn carried(&self, place: &str) -> Vec<String> {
        let graph = self.graph();
        let at = |piece: &str| moved::place_of(piece) == place;
        let moving = (self.ends.iter().enumerate())
            // A shock's own joint moves its rod against itself.
            .filter(|(_, (moves, on))| at(moves) && !on.as_deref().is_some_and(at))
            .flat_map(|(nth, _)| graph.carried(nth));
        let mut found: Vec<String> = moving
            .filter(|other| *other != place)
            .map(str::to_string)
            .collect();
        found.sort();
        found.dedup();
        found
    }

    /// The joints that move together with the joint `name`, since they close
    /// a loop with it. A shock among them goes by the name of its rod. None
    /// for one in no loop.
    pub fn in_loop_with(&self, name: &str) -> Vec<String> {
        let graph = self.graph();
        let own = |group: &&Vec<usize>| group.iter().any(|nth| self.names[*nth] == name);
        let group = graph.groups.iter().find(own).into_iter().flatten();
        let others = group.map(|nth| &self.names[*nth]);
        others.filter(|other| *other != name).cloned().collect()
    }

    /// Whether any of the joints close a loop.
    pub fn has_loop(&self) -> bool {
        self.graph().groups.iter().any(|group| group.len() > 1)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::assembly::Placement;
    use crate::motion::{Asked, Stopped, moved};
    use crate::state::ChangeSet;

    const KING: &str = "rc4wd-king-dual-spring-110";

    fn read<T: serde::de::DeserializeOwned>(value: Value) -> T {
        serde_json::from_value(value).unwrap()
    }

    /// A shock between a chassis and a rocker, and one that nothing holds.
    fn state(length: &Value, joints: &[(&str, Value)]) -> ProjectState {
        let spec = acw_rules::component::builtin_component(KING)
            .unwrap()
            .unwrap();
        let mut damper = carried::graph("damper", KING, "i-1");
        damper["features"][0]["length"] = length.clone();
        let on = |part: &str| -> Placement {
            read(json!({ "part": part, "on": { "skeleton": "ground" } }))
        };
        let mut change = ChangeSet::default()
            .set_component(KING, serde_json::to_value(&spec).unwrap())
            .set_parameter("sag", "10 mm")
            .set_part("damper", damper)
            .set_part("chassis", json!({}))
            .set_part("rocker", json!({}))
            .set_element("ground", read(json!({ "kind": "plane", "plane": "XY" })))
            .set_placement("chassis", on("chassis"))
            .set_placement("rocker", on("rocker"))
            .set_placement("shock_fl", on("damper"))
            .set_placement("shock_fr", on("damper"));
        for (name, joint) in joints {
            change = change.set_joint(name, read(joint.clone()));
        }
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    fn eyes() -> [(&'static str, Value); 3] {
        let ball = |name, moves, on, at: Value| {
            let joint = json!({ "kind": "ball", "moves": moves, "on": on, "at": at,
                                "highest": "20 deg" });
            (name, joint)
        };
        [
            ball(
                "shock_in",
                "shock_fl",
                "chassis",
                json!({ "face": "damper[m1].wall" }),
            ),
            ball(
                "shock_out",
                "shock_fl",
                "rocker",
                json!({ "face": "damper[m2].wall" }),
            ),
            (
                "rock",
                json!({ "kind": "revolute", "moves": "rocker", "on": "chassis",
                        "at": { "axis": "Z" } }),
            ),
        ]
    }

    #[test]
    fn is_two_pieces_that_its_faces_tell_apart() {
        let state = state(&json!("110 mm - sag"), &eyes());
        let shock = Shock::at(&state, "shock_fl").unwrap();
        assert_eq!(shock.rod, "shock_fl/damper");
        for (face, piece) in [
            ("damper[m1].wall", Some("shock_fl")),
            ("damper.side[housing]", Some("shock_fl")),
            ("damper.side[spring]", Some("shock_fl")),
            ("damper[m2].wall", Some("shock_fl/damper")),
            ("damper.side[rod]", Some("shock_fl/damper")),
            ("damper[m3].wall", None),
            ("damper", None),
        ] {
            assert_eq!(shock.piece(face), piece, "{face}");
        }
        let [rod, spring] = shock.faces();
        assert!(rod.contains(&"[m2].wall".to_string()) && !rod.contains(&"[m1].wall".into()));
        assert!(spring.contains(&".side[spring]".to_string()), "{spring:?}");
        assert!(Shock::at(&state, "chassis").is_none());
    }

    #[test]
    fn slides_between_its_two_lengths_from_how_it_stands() {
        let state = state(&json!("110 mm - sag"), &eyes());
        let shock = Shock::at(&state, "shock_fl").unwrap();
        let stroke = shock.stroke(&state.params().evaluate()).unwrap();
        let lengths = [stroke.shortest_mm, stroke.length_mm, stroke.longest_mm];
        assert_eq!(lengths, [75.0, 100.0, 110.0]);
        // Turned by a quarter about Z, it lies along Y.
        let pose = Pose {
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [5.0, 0.0, 0.0],
        };
        let link = shock.link(Some(stroke), Some(&pose));
        let placed = BTreeMap::from([("shock_fl".to_string(), pose)]);
        for (to, is, stopped) in [
            (80.0, 80.0, None),
            (60.0, 75.0, Some(false)),
            (200.0, 110.0, Some(true)),
        ] {
            let there = moved(
                std::slice::from_ref(&link),
                &placed,
                &[Asked::joint("shock_fl/damper", &[to])],
            );
            assert_eq!(there.positions["shock_fl/damper"], [is]);
            let rod = there.poses["shock_fl/damper"].move_mm;
            assert_eq!(rod, [5.0, is - 100.0, 0.0]);
            assert!(!there.poses.contains_key("shock_fl"));
            let stop = stopped.map(|highest| Stopped::Joint {
                joint: "shock_fl/damper".into(),
                highest,
            });
            assert_eq!(there.stopped, stop);
        }
    }

    #[test]
    fn closes_the_loop_it_stands_in() {
        let state = state(&json!(null), &eyes());
        let net = Net::of(&state);
        assert_eq!(net.shocks.keys().collect::<Vec<_>>(), ["shock_fl"]);
        let (moves, on) = net.pieces("shock_out").unwrap();
        assert_eq!(
            (moves.as_str(), on.as_deref()),
            ("shock_fl/damper", Some("rocker"))
        );
        assert!(net.has_loop());
        assert_eq!(
            net.in_loop_with("rock"),
            ["shock_in", "shock_out", "shock_fl/damper"]
        );
        assert_eq!(net.carried("rocker"), ["shock_fl"]);
        assert_eq!(net.carried("shock_fl"), ["rocker"]);
    }

    #[test]
    fn a_joint_at_a_shock_says_which_end_it_holds() {
        let [_, _, rock] = eyes();
        let state = state(&json!(null), &[rock]);
        let ball = |more: Value| {
            let mut joint = json!({ "kind": "ball", "moves": "rocker", "on": "shock_fl",
                                    "at": { "axis": "Z" }, "highest": "20 deg" });
            for (key, value) in more.as_object().unwrap() {
                joint[key] = value.clone();
            }
            read::<MovingJoint>(joint).links("j", &state).map(drop)
        };
        let refused = |more: Value, field: &str| {
            let err = ball(more).unwrap_err().to_string();
            assert!(
                err.contains("which of its two ends") && err.contains("damper[m2].wall"),
                "{err}"
            );
            assert!(err.contains(field), "{err}");
        };
        refused(json!({}), "on_at");
        refused(json!({ "on_at": { "axis": "X" } }), "on_at");
        refused(json!({ "moves": "shock_fl", "on": "rocker" }), "at");
        ball(json!({ "on_at": { "face": "damper[m2].wall" } })).unwrap();
        // One that stands still on a part goes along whole.
        let fixed = json!({ "kind": "fixed", "moves": "shock_fl", "on": "chassis" });
        read::<MovingJoint>(fixed).links("j", &state).unwrap();
    }
}
