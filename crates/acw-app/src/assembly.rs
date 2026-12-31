//! The project's skeleton, the interfaces between its parts, where the parts
//! stand and how they move, as the window's Assemble mode shows them (F-111,
//! F-117, F-118, F-119; architecture, "Skeleton and placed parts",
//! "Interfaces between parts" and "Moving joints").
//!
//! The core works every number out. The window gets each element as a point
//! and a direction, and each place as a pose to draw the part's own mesh
//! with. A place that cannot be worked out has no pose and says why: the
//! part is never shown at the nearest place (F-106).

use std::collections::{BTreeMap, BTreeSet};

use acw_core::assembly::{OnMirrored, Pose};
use acw_core::interface::{Interface, Joint, Taken, taken_by};
use acw_core::motion::shocks::{Shock, Stroke, slide};
use acw_core::motion::wheels::{WheelAngles, drives, wheel_angles};
use acw_core::motion::{Asked, Axle, Kind, Link, Moved, Net, Range, Travel, moved, travel};
use acw_core::skeleton::{Frame, FrameKind};
use acw_core::{Evaluation, Placement, ProjectState};
use acw_tools::assembly::{element_input, place_input};
use acw_tools::interfaces::interface_input;
use acw_tools::motion::joint_input;
use acw_tools::steering::Steering;
use acw_tools::{Jointed, Placed};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::preview::{Change, FieldChange, compare};
use crate::workbench::{Failure, IntentView, intent_of};

/// One element of the skeleton (F-117).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementView {
    pub name: String,
    pub kind: FrameKind,
    /// Its values as `set_skeleton@1` takes them, without the name: the
    /// form starts from them.
    pub input: Map<String, Value>,
    /// Where it is in the project, once its values evaluate.
    pub frame: Option<Frame>,
    /// Why it is nowhere.
    pub error: Option<String>,
    /// Why it is there (F-207).
    pub intent: Option<IntentView>,
}

/// One interface between parts (F-118).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InterfaceView {
    pub name: String,
    /// Its values as `set_interface@1` takes them, without the name: the
    /// form starts from them.
    pub input: Map<String, Value>,
    /// Where each of its holes lies in the project, once its values evaluate.
    pub holes: Vec<HoleAt>,
    /// What the parts make of it: each feature that takes a side of it or
    /// draws its outline.
    pub taken: Vec<Taken>,
    /// Why it lies nowhere.
    pub error: Option<String>,
    /// Why it is there (F-207).
    pub intent: Option<IntentView>,
}

/// One hole of an interface, in the project's space.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HoleAt {
    pub id: String,
    pub at_mm: [f64; 3],
    /// The way a hook, a tail or a guide points there, of length 1. A hole
    /// for a screw or a pin points nowhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toward: Option<[f64; 3]>,
}

/// One place a part stands at (F-111).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceView {
    pub place: String,
    pub part: String,
    /// The placement as `place_part@1` takes it, without the place's name.
    pub input: Map<String, Value>,
    /// Where the part stands. While the place waits for the part's rebuild
    /// it is where the part stood before, if it stood anywhere.
    pub pose: Option<Pose>,
    /// A face holds the part, and the part's rebuild is still to come.
    pub waits: bool,
    /// Why the part stands nowhere: `code` is a tool's error code, or
    /// `rebuild_stopped`.
    pub error: Option<Failure>,
    /// Why the part stands there (F-207).
    pub intent: Option<IntentView>,
    /// How long the shock is that stands there, when the part is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shock: Option<ShockView>,
    /// The place of the original whose mirror image it is, when its part
    /// follows another one and stands there by that: its `input` says of
    /// nothing it stands on (F-111).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirrors: Option<OnMirrored>,
}

/// A shock at a place: its rod goes in and out of the housing (F-111).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShockView {
    /// What the joints call its rod, and the joint by which it slides.
    pub rod: String,
    /// From eye to eye, as it stands in its place, and how far that goes.
    pub length_mm: f64,
    pub shortest_mm: f64,
    pub longest_mm: f64,
    /// The faces that go along with the rod, and those of the spring, which
    /// gets shorter with it: what follows the feature's name in each.
    pub rod_faces: Vec<String>,
    pub spring_faces: Vec<String>,
}

impl ShockView {
    fn of(shock: &Shock, values: &Evaluation) -> Option<Self> {
        let stroke = shock.stroke(values).ok()?;
        let [rod_faces, spring_faces] = shock.faces();
        Some(Self {
            rod: shock.rod.clone(),
            length_mm: stroke.length_mm,
            shortest_mm: stroke.shortest_mm,
            longest_mm: stroke.longest_mm,
            rod_faces,
            spring_faces,
        })
    }

    fn stroke(&self) -> Stroke {
        Stroke {
            length_mm: self.length_mm,
            shortest_mm: self.shortest_mm,
            longest_mm: self.longest_mm,
        }
    }
}

/// One moving joint between placed parts (F-111).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JointView {
    pub joint: String,
    pub kind: Kind,
    /// The place that moves.
    pub moves: String,
    /// The place it hangs on; the project itself when `None`.
    pub on: Option<String>,
    /// The places that go along when it moves, beside the one it moves.
    pub carries: Vec<String>,
    /// The joints it closes a loop with: whoever moves one moves them all.
    pub in_loop_with: Vec<String>,
    /// The joint as `set_moving_joint@1` takes it, without its name: the
    /// form starts from it.
    pub input: Map<String, Value>,
    /// Where it is on the part it hangs on while every part stands in its
    /// place, and how far it goes; a fixed joint has neither. While the joint
    /// waits for a rebuild both are what they were before it, if it was
    /// somewhere.
    pub axle: Option<Axle>,
    /// Where it is on the part it moves, when that is not the same spot: the
    /// core brings the two together, so the window has no use for it.
    #[serde(skip)]
    pub own_axle: Option<Axle>,
    /// The piece it moves and the one it hangs on: a shock is two
    /// ([`acw_core::motion::shocks`]).
    #[serde(skip)]
    pub pieces: (String, Option<String>),
    pub range: Option<Range>,
    /// A face says where the joint is, or holds its part, and that part's
    /// rebuild is still to come.
    pub waits: bool,
    /// Why nothing moves by it: `code` is a tool's error code, or
    /// `rebuild_stopped`.
    pub error: Option<Failure>,
    /// Why it is there (F-207).
    pub intent: Option<IntentView>,
}

/// A place as the core worked it out last.
#[derive(Debug, Clone, PartialEq)]
pub struct Stood {
    pub place: String,
    pub part: String,
    pub pose: Option<Pose>,
    pub waits: bool,
    pub error: Option<Failure>,
}

/// The places of `state` now, from what the gate says of them and where
/// they were shown before. `stopped` holds why the rebuild of a part ended
/// without a result: a place that hangs on it waits for nothing then.
pub fn stood(
    state: &ProjectState,
    placed: Vec<(String, Placed)>,
    was: &[Stood],
    stopped: &BTreeMap<String, String>,
) -> Vec<Stood> {
    placed
        .into_iter()
        .filter_map(|(place, placed)| {
            let part = state.placement(&place)?.part.clone();
            let (pose, waits, error) = match placed {
                Placed::At(pose) => (Some(pose), false, None),
                Placed::Nowhere(err) => {
                    let why = Failure::new(err.code.as_str(), err.message.clone());
                    (None, false, Some(why))
                }
                Placed::Waits => match stopped.get(&part) {
                    Some(why) => {
                        let why = Failure::new("rebuild_stopped", why.clone());
                        (None, false, Some(why))
                    }
                    None => {
                        let before = was.iter().find(|w| w.place == place && w.part == part);
                        (before.and_then(|w| w.pose), true, None)
                    }
                },
            };
            Some(Stood {
                place,
                part,
                pose,
                waits,
                error,
            })
        })
        .collect()
}

/// The joints slice: each moving joint of `state`, by name, from what the
/// gate says of them and what they were shown as before. `stopped` is as for
/// [`stood`].
pub fn joints(
    state: &ProjectState,
    jointed: Vec<(String, Jointed)>,
    was: &[JointView],
    stopped: &BTreeMap<String, String>,
) -> Vec<JointView> {
    let net = Net::of(state);
    jointed
        .into_iter()
        .filter_map(|(name, at)| {
            let joint = state.joint(&name)?;
            let (axles, range, waits, error) = match at {
                Jointed::At { axles, range } => (axles, range, false, None),
                Jointed::Nowhere(err) => {
                    let why = Failure::new(err.code.as_str(), err.message.clone());
                    (None, None, false, Some(why))
                }
                Jointed::Waits => {
                    let ends = [Some(&joint.moves), joint.on.as_ref()];
                    let mut parts = ends.into_iter().flatten();
                    let why = parts.find_map(|at| stopped.get(&state.placement(at)?.part));
                    match why {
                        Some(why) => {
                            let why = Failure::new("rebuild_stopped", why.clone());
                            (None, None, false, Some(why))
                        }
                        None => {
                            let same = |w: &&JointView| w.joint == name && w.kind == joint.kind;
                            let before = was.iter().find(same);
                            let axles = before.and_then(JointView::axles);
                            (axles, before.and_then(|w| w.range), true, None)
                        }
                    }
                }
            };
            Some(JointView {
                kind: joint.kind,
                moves: joint.moves.clone(),
                on: joint.on.clone(),
                carries: net.carried(&joint.moves),
                in_loop_with: net.in_loop_with(&name),
                pieces: net.pieces(&name).cloned()?,
                input: joint_input(joint),
                axle: axles.map(|(_, on)| on),
                own_axle: axles.filter(|(own, on)| own != on).map(|(own, _)| own),
                range,
                waits,
                error,
                intent: intent_of(state, &format!("joint.{name}")),
                joint: name,
            })
        })
        .collect()
}

/// Where the parts stand with some joints moved, and how the wheels among
/// them do (F-412).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct JointsMoved {
    #[serde(flatten)]
    pub moved: Moved,
    /// Each wheel by its place.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub wheels: BTreeMap<String, WheelAngles>,
}

/// How far a part goes up and down, and how the wheel on it stands on the
/// way.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftTravel {
    #[serde(flatten)]
    pub travel: Travel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheel: Option<OverTravel>,
}

/// The angles of one wheel from the lowest to the highest point.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OverTravel {
    pub place: String,
    pub at: Vec<WheelAt>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WheelAt {
    pub up_mm: f64,
    #[serde(flatten)]
    pub angles: WheelAngles,
}

/// How many points of its travel a wheel is measured at, beside the one it
/// stands at: enough for a smooth line.
const ON_THE_WAY: u32 = 12;

/// What moves and where it stands, as the window was last sent it.
pub struct Slices<'s> {
    pub places: &'s [PlaceView],
    pub joints: &'s [JointView],
    pub skeleton: &'s [ElementView],
    pub steering: &'s [Steering],
}

impl Slices<'_> {
    /// Where the parts stand with the joints moved as `asked` (F-111). It
    /// reads these slices and nothing else, so a slider moves the parts while
    /// a rebuild runs (NF-05).
    pub fn positions(&self, asked: &[Asked]) -> JointsMoved {
        let (links, stand) = (links(self.places, self.joints), poses(self.places));
        let moved = moved(&links, &stand, asked);
        JointsMoved {
            wheels: wheel_angles(&links, &stand, &moved, self.forward()),
            moved,
        }
    }

    /// How far the part at `place` goes up and down in its loop, with the
    /// joints moved as `asked`, what ends it there (F-111), and how its wheel
    /// stands on the way (F-412).
    pub fn lift_travel(&self, asked: &[Asked], place: &str) -> Option<LiftTravel> {
        let (links, stand) = (links(self.places, self.joints), poses(self.places));
        let travel = travel(&links, &stand, asked, place)?;
        let own =
            |asked: &&Asked| !matches!(asked, Asked::Lift { place: other, .. } if other == place);
        let mut asked: Vec<Asked> = asked.iter().filter(own).cloned().collect();
        let forward = self.forward();
        let mut measured = |up_mm: f64| {
            asked.push(Asked::lift(place, up_mm));
            let there = moved(&links, &stand, &asked);
            asked.pop();
            wheel_angles(&links, &stand, &there, forward)
        };
        // The wheel that is lifted, or the one on the upright that is.
        let of = |wheel: &String| {
            let on_it = |link: &Link| link.moves == *wheel && link.on.as_deref() == Some(place);
            wheel == place || links.iter().any(on_it)
        };
        let wheel = measured(0.0).into_keys().find(of);
        let wheel = wheel.map(|wheel| {
            let step = |i: u32| {
                let share = f64::from(i) / f64::from(ON_THE_WAY);
                travel.lowest * (1.0 - share) + travel.highest * share
            };
            let mut ups: Vec<f64> = (0..=ON_THE_WAY).map(step).chain([0.0]).collect();
            ups.sort_by(f64::total_cmp);
            ups.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
            let at = ups.into_iter().filter_map(|up_mm| {
                let angles = *measured(up_mm).get(&wheel)?;
                Some(WheelAt { up_mm, angles })
            });
            OverTravel {
                at: at.collect(),
                place: wheel,
            }
        });
        Some(LiftTravel { travel, wheel })
    }

    /// Which way the vehicle drives, by the names its layout gives its axles
    /// (F-413), or by the ones its steering was asked for with.
    fn forward(&self) -> Option<[f64; 3]> {
        let at = |name: &str| {
            let element = self.skeleton.iter().find(|element| element.name == name)?;
            Some(element.frame.as_ref()?.point)
        };
        let named = || drives([at("rear_axle")?, at("front_axle")?]);
        let steered = |steering: &Steering| {
            let pin = steering.input.get("kingpins")?.get(0)?;
            let rear = steering.input.get("rear")?;
            drives([at(rear.as_str()?)?, at(pin.as_str()?)?])
        };
        named().or_else(|| self.steering.iter().find_map(steered))
    }
}

/// The joints, and one more for the rod of each shock that they hold.
fn links(places: &[PlaceView], joints: &[JointView]) -> Vec<Link> {
    let links = joints.iter().map(|joint| Link {
        name: joint.joint.clone(),
        kind: joint.kind,
        moves: joint.pieces.0.clone(),
        on: joint.pieces.1.clone(),
        axles: joint.axles(),
        range: joint.range,
        zero: 0.0,
    });
    let held = |place: &str| {
        let ends = |joint: &JointView| joint.moves == place || joint.on.as_deref() == Some(place);
        joints.iter().any(ends)
    };
    let shocks = places.iter().filter(|at| held(&at.place));
    let slides = shocks.filter_map(|at| {
        let shock = at.shock.as_ref()?;
        let stroke = Some(shock.stroke());
        Some(slide(&at.place, &shock.rod, stroke, at.pose.as_ref()))
    });
    links.chain(slides).collect()
}

fn poses(places: &[PlaceView]) -> BTreeMap<String, Pose> {
    let stand = places.iter();
    let stand = stand.filter_map(|place| Some((place.place.clone(), place.pose?)));
    stand.collect()
}

impl JointView {
    /// Where it is on the part it moves and on the one it hangs on.
    fn axles(&self) -> Option<(Axle, Axle)> {
        let on = self.axle?;
        Some((self.own_axle.unwrap_or(on), on))
    }
}

/// The skeleton slice: each element of `state`, by name.
pub fn skeleton(state: &ProjectState, values: &Evaluation) -> Vec<ElementView> {
    state
        .skeleton()
        .map(|(name, element)| {
            let frame = element.resolve(name, values);
            ElementView {
                name: name.to_string(),
                kind: element.kind(),
                input: element_input(element),
                error: frame.as_ref().err().map(ToString::to_string),
                frame: frame.ok(),
                intent: intent_of(state, &format!("skeleton.{name}")),
            }
        })
        .collect()
}

/// The interfaces slice: each interface of `state`, by name.
pub fn interfaces(state: &ProjectState, values: &Evaluation) -> Vec<InterfaceView> {
    state
        .interfaces()
        .map(|(name, interface)| {
            let laid = interface.resolve(name, state, values);
            let error = laid.as_ref().err().map(ToString::to_string);
            let holes = laid.map_or_else(
                |_| Vec::new(),
                |laid| {
                    let points = interface.joint.as_ref().is_some_and(Joint::points);
                    let at = |[x, y]: [f64; 2]| laid.pose.apply([x, y, 0.0]);
                    let turned = Pose {
                        move_mm: [0.0; 3],
                        ..laid.pose
                    };
                    let holes = laid.holes.into_iter();
                    holes
                        .map(|spot| {
                            let [x, y] = spot.toward();
                            HoleAt {
                                at_mm: at(spot.at),
                                toward: points.then(|| turned.apply([x, y, 0.0])),
                                id: spot.id,
                            }
                        })
                        .collect()
                },
            );
            InterfaceView {
                name: name.to_string(),
                input: interface_input(interface),
                holes,
                taken: taken_by(state, name),
                error,
                intent: intent_of(state, &format!("interface.{name}")),
            }
        })
        .collect()
}

/// The places slice: each place of `state`, by name.
pub fn places(state: &ProjectState, stood: &[Stood]) -> Vec<PlaceView> {
    let values = state.params().evaluate();
    stood
        .iter()
        .filter_map(|s| {
            let placement = state.placement(&s.place)?;
            Some(PlaceView {
                place: s.place.clone(),
                part: s.part.clone(),
                input: place_input(placement),
                pose: s.pose,
                waits: s.waits,
                error: s.error.clone(),
                intent: intent_of(state, &format!("place.{}", s.place)),
                shock: Shock::at(state, &s.place).and_then(|at| ShockView::of(&at, &values)),
                mirrors: placement.on.mirrored().cloned(),
            })
        })
        .collect()
}

/// An element a waiting change adds, removes, alters or moves (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementChange {
    pub name: String,
    pub change: Change,
    /// Each value written otherwise than before, as `set_skeleton@1` takes
    /// it. Empty when only a parameter moves the element.
    pub fields: Vec<FieldChange>,
    /// Where it was and where it is then.
    pub before: Option<Frame>,
    pub after: Option<Frame>,
}

/// An interface a waiting change adds, removes or alters (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InterfaceChange {
    pub name: String,
    pub change: Change,
    /// Each value written otherwise than before, as `set_interface@1` takes
    /// it, each hole as `holes.<id>` and the way it points as
    /// `toward_deg.<id>`.
    pub fields: Vec<FieldChange>,
}

/// A moving joint a waiting change adds, removes or alters (F-111, F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JointChange {
    pub joint: String,
    pub kind: Kind,
    /// The place that moves by it.
    pub moves: String,
    pub change: Change,
    /// Each value written otherwise than before, as `set_moving_joint@1`
    /// takes it.
    pub fields: Vec<FieldChange>,
}

/// A place a waiting change adds, removes, alters or moves (F-119, F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlaceChange {
    pub place: String,
    pub part: String,
    pub change: Change,
    /// Each value written otherwise than before, as `place_part@1` takes
    /// it. Empty when the skeleton or the part moves the place.
    pub fields: Vec<FieldChange>,
    /// The part stands elsewhere than before.
    pub moves: bool,
    pub before: Option<Pose>,
    pub after: Option<Pose>,
}

/// The elements that differ between the two models, by name.
pub fn element_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<ElementChange> {
    let of = |state: &ProjectState| -> BTreeMap<String, ElementView> {
        skeleton(state, &state.params().evaluate())
            .into_iter()
            .map(|element| (element.name.clone(), element))
            .collect()
    };
    let (was, now) = (of(committed), of(staged));
    let names: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let (before, after) = (was.get(name), now.get(name));
            let same = |a: &ElementView, b: &ElementView| a.input == b.input && a.frame == b.frame;
            let (change, fields) = match (before, after) {
                (Some(a), Some(b)) if same(a, b) => return None,
                (Some(a), Some(b)) => (Change::Changed, differing(&a.input, &b.input)),
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            Some(ElementChange {
                name: name.clone(),
                change,
                fields,
                before: before.and_then(|e| e.frame),
                after: after.and_then(|e| e.frame),
            })
        })
        .collect()
}

/// The interfaces that differ between the two models, by name.
pub fn interface_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<InterfaceChange> {
    // Its holes by their ids, so that one that moves is one field, and one
    // that turns another.
    let input = |interface: &Interface| {
        let mut input = interface_input(interface);
        if let Some(Value::Array(mut holes)) = input.remove("holes") {
            for (field, by_id) in [("at_mm", "holes"), ("toward_deg", "toward_deg")] {
                let values = holes.iter_mut().filter_map(|hole| {
                    let value = hole.get_mut(field).map(Value::take)?;
                    Some((hole["id"].as_str()?.to_string(), value))
                });
                let values: Map<String, Value> = values.collect();
                input.insert(by_id.into(), Value::Object(values));
            }
        }
        input
    };
    let (was, now) = (committed.interfaces(), staged.interfaces());
    let names: BTreeSet<&str> = was.chain(now).map(|(name, _)| name).collect();
    names
        .into_iter()
        .filter_map(|name| {
            let (change, fields) = match (committed.interface(name), staged.interface(name)) {
                (Some(a), Some(b)) if a == b => return None,
                (Some(a), Some(b)) => (Change::Changed, differing(&input(a), &input(b))),
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            Some(InterfaceChange {
                name: name.to_string(),
                change,
                fields,
            })
        })
        .collect()
}

/// The moving joints that differ between the two models, by name.
pub fn joint_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<JointChange> {
    let names: BTreeSet<&str> = committed
        .joints()
        .chain(staged.joints())
        .map(|(name, _)| name)
        .collect();
    names
        .into_iter()
        .filter_map(|name| {
            let (a, b) = (committed.joint(name), staged.joint(name));
            let (change, fields) = match (a, b) {
                (Some(a), Some(b)) if a == b => return None,
                (Some(a), Some(b)) => {
                    (Change::Changed, differing(&joint_input(a), &joint_input(b)))
                }
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            let joint = b.or(a)?;
            Some(JointChange {
                joint: name.to_string(),
                kind: joint.kind,
                moves: joint.moves.clone(),
                change,
                fields,
            })
        })
        .collect()
}

/// The places that differ between the two models, by name. `was` and `now`
/// say where the parts stand in each.
pub fn place_changes(
    committed: &ProjectState,
    staged: &ProjectState,
    was: &[Stood],
    now: &[Stood],
) -> Vec<PlaceChange> {
    let names: BTreeSet<&str> = committed
        .placements()
        .chain(staged.placements())
        .map(|(place, _)| place)
        .collect();
    let at = |stood: &[Stood], place: &str| stood.iter().find(|s| s.place == place).cloned();
    names
        .into_iter()
        .filter_map(|place| {
            let (a, b) = (committed.placement(place), staged.placement(place));
            let (stood, stands) = (at(was, place), at(now, place));
            let before = stood.as_ref().and_then(|s| s.pose);
            let after = stands.and_then(|s| s.pose);
            let moves = match (before, after) {
                (Some(before), Some(after)) => before.differs(&after),
                _ => false,
            };
            // It stood nowhere, and the change mends that. One that waits for
            // its rebuild may stand somewhere still.
            let mended = before.is_none() && after.is_some() && stood.is_some_and(|s| !s.waits);
            let (change, fields) = match (a, b) {
                (Some(a), Some(b)) if a == b && !moves && !mended => return None,
                (Some(a), Some(b)) => (Change::Changed, differing(&written(a), &written(b))),
                (None, _) => (Change::Added, Vec::new()),
                (_, None) => (Change::Removed, Vec::new()),
            };
            Some(PlaceChange {
                place: place.to_string(),
                part: b.or(a)?.part.clone(),
                change,
                fields,
                moves,
                before,
                after,
            })
        })
        .collect()
}

/// What is written of a place. For a mirrored one that is also which place it
/// mirrors and across what, which `place_part@1` does not take.
fn written(placement: &Placement) -> Map<String, Value> {
    let mut input = place_input(placement);
    if let Some(on) = placement.on.mirrored() {
        let on = json!({ "mirrored": on.mirrored, "across": on.across });
        input.insert("on".into(), on);
    }
    input
}

fn differing(before: &Map<String, Value>, after: &Map<String, Value>) -> Vec<FieldChange> {
    let mut fields = Vec::new();
    compare(before, after, &mut fields);
    fields
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;
    use serde_json::json;

    use super::*;

    fn car() -> ProjectState {
        let axle =
            json!({ "kind": "axis", "axis": "Y", "through": ["wheelbase / 2", "0 mm", "30 mm"] });
        let ground = json!({ "kind": "plane", "plane": "XY" });
        let wheel = json!({ "part": "wheel", "on": { "skeleton": "axle" } });
        let mut state = ProjectState::new();
        state
            .apply(
                &ChangeSet::default()
                    .set_parameter("wheelbase", "430 mm")
                    .set_part("wheel", json!({ "part": "wheel", "features": [] }))
                    .set_element("axle", serde_json::from_value(axle).unwrap())
                    .set_element("ground", serde_json::from_value(ground).unwrap())
                    .set_placement("wheel_f", serde_json::from_value(wheel).unwrap()),
            )
            .unwrap();
        state
    }

    /// The names of the layout say which way the car drives, and else its
    /// steering does (F-412).
    #[test]
    fn a_car_drives_from_its_rear_axle_to_its_steered_wheels() {
        let point = |x: f64| {
            let at = [format!("{x} mm"), "0 mm".into(), "0 mm".into()];
            serde_json::from_value(json!({ "kind": "point", "at": at })).unwrap()
        };
        let mut state = ProjectState::new();
        let change = ChangeSet::default()
            .set_element("back", point(200.0))
            .set_element("pin", point(-100.0));
        state.apply(&change).unwrap();
        let input = json!({ "kingpins": ["pin", "pin_right"], "rear": "back" });
        let steering = Steering {
            name: "steering".into(),
            input: input.as_object().unwrap().clone(),
            as_made: true,
            measure: None,
        };
        let forward = |state: &ProjectState, steering: &[Steering]| {
            let skeleton = skeleton(state, &state.params().evaluate());
            let slices = Slices {
                places: &[],
                joints: &[],
                skeleton: &skeleton,
                steering,
            };
            slices.forward()
        };
        let steered = [steering];
        assert_eq!(forward(&state, &[]), None);
        assert_eq!(forward(&state, &steered), Some([-1.0, 0.0, 0.0]));
        let change = ChangeSet::default()
            .set_element("rear_axle", point(0.0))
            .set_element("front_axle", point(300.0));
        state.apply(&change).unwrap();
        assert_eq!(forward(&state, &steered), Some([1.0, 0.0, 0.0]));
    }

    fn at(x: f64) -> Vec<Stood> {
        vec![Stood {
            place: "wheel_f".into(),
            part: "wheel".into(),
            pose: Some(Pose {
                move_mm: [x, 0.0, 30.0],
                ..Pose::AS_MODELED
            }),
            waits: false,
            error: None,
        }]
    }

    /// A longer wheelbase alters neither the axle's own values nor the
    /// wheel's place, and moves both: each is listed with where it was and
    /// where it is then. The ground stays and is not listed.
    #[test]
    fn a_parameter_moves_an_element_and_its_place() {
        let committed = car();
        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_parameter("wheelbase", "460 mm"))
            .unwrap();
        let elements = element_changes(&committed, &staged);
        assert_eq!(elements.len(), 1);
        assert_eq!(
            (elements[0].name.as_str(), elements[0].change),
            ("axle", Change::Changed)
        );
        assert!(elements[0].fields.is_empty());
        let x = |frame: Option<Frame>| frame.unwrap().point[0];
        assert_eq!(
            (x(elements[0].before), x(elements[0].after)),
            (215.0, 230.0)
        );

        let places = place_changes(&committed, &staged, &at(215.0), &at(230.0));
        assert_eq!(places.len(), 1);
        assert!(places[0].moves && places[0].fields.is_empty());
        assert!(place_changes(&committed, &staged, &at(215.0), &at(215.0)).is_empty());
    }

    /// An interface says where each of its holes is in the project and who
    /// takes a side of it. A hole that moves is one field of a change, by
    /// its id, and a new wheelbase alters no field of the interface.
    #[test]
    fn an_interface_shows_its_holes_and_a_moved_one_is_one_field() {
        let entry = |x: &str| -> Interface {
            serde_json::from_value(json!({
                "on": { "skeleton": "ground" }, "at": ["wheelbase / 2", "0 mm"], "turn": "90 deg",
                "holes": [{ "id": "a", "at": [x, "0 mm"] }, { "id": "b", "at": ["15 mm", "0 mm"] }],
                "joint": { "kind": "screws", "size": "M3", "into": "tapped" }
            }))
            .unwrap()
        };
        let mount = json!({ "part": "mount", "features": [
            { "id": "threads", "type": "hole", "on": { "face": "base.start" },
              "at": { "interface": "seat", "item": "hole_points", "side": "attached" },
              "kind": "tapped", "size": "M3" }
        ] });
        let mut committed = car();
        committed
            .apply(
                &ChangeSet::default()
                    .set_interface("seat", entry("-15 mm"))
                    .set_part("mount", mount),
            )
            .unwrap();
        let shown = interfaces(&committed, &committed.params().evaluate());
        assert_eq!(shown.len(), 1);
        assert_eq!(
            shown[0].input["at_mm"][0],
            json!({ "expr": "wheelbase / 2" })
        );
        let a = &shown[0].holes[0];
        assert_eq!(a.id, "a");
        for (is, should) in a.at_mm.iter().zip([215.0, -15.0, 0.0]) {
            assert!((is - should).abs() < 1e-9, "{:?}", a.at_mm);
        }
        assert_eq!(
            json!(shown[0].taken),
            json!([{ "part": "mount", "feature": "threads", "side": "attached" }])
        );
        assert_eq!(shown[0].error, None);
        assert_eq!(a.toward, None, "a hole points nowhere");

        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_interface("seat", entry("-12 mm")))
            .unwrap();
        let changes = interface_changes(&committed, &staged);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].change, Change::Changed);
        let fields: Vec<&str> = changes[0].fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(fields, ["holes.a"]);

        // A tail that points another way is a field of its own.
        let tail = |hole: Value| -> Interface {
            serde_json::from_value(json!({
                "on": { "skeleton": "ground" }, "holes": [hole],
                "joint": { "kind": "dovetail", "length": "20 mm", "depth": "3 mm", "fit": "sliding" }
            }))
            .unwrap()
        };
        let mut railed = committed.clone();
        let rail = tail(json!({ "id": "a", "at": ["5 mm", "0 mm"] }));
        railed
            .apply(&ChangeSet::default().set_interface("rail", rail))
            .unwrap();
        let mut staged = railed.clone();
        let rail = tail(json!({ "id": "a", "at": ["5 mm", "0 mm"], "toward": "90 deg" }));
        staged
            .apply(&ChangeSet::default().set_interface("rail", rail))
            .unwrap();
        let values = staged.params().evaluate();
        let shown = interfaces(&staged, &values);
        let rail = shown.iter().find(|view| view.name == "rail").unwrap();
        assert_eq!(rail.holes[0].toward, Some([0.0, 1.0, 0.0]));
        let changes = interface_changes(&railed, &staged);
        assert_eq!(
            json!(changes[0].fields),
            json!([{ "field": "toward_deg.a", "before": null, "after": 90.0 }])
        );

        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_parameter("wheelbase", "460 mm"))
            .unwrap();
        assert!(interface_changes(&committed, &staged).is_empty());
        let mut gone = committed.clone();
        gone.apply(&ChangeSet::default().remove_parameter("wheelbase"))
            .unwrap();
        let shown = interfaces(&gone, &gone.params().evaluate());
        assert!(shown[0].holes.is_empty() && shown[0].error.is_some());
    }

    /// A joint that comes, goes or gets another range is listed, the last
    /// field by field as the tool names them (F-205). A new wheelbase moves
    /// its axis and alters none of its fields.
    #[test]
    fn a_changed_joint_lists_its_fields() {
        let joint = |lowest: &str| -> acw_core::MovingJoint {
            serde_json::from_value(json!({
                "kind": "revolute", "moves": "wheel_f", "at": { "skeleton": "axle" },
                "lowest": lowest, "highest": "20 deg"
            }))
            .unwrap()
        };
        let mut committed = car();
        committed
            .apply(&ChangeSet::default().set_joint("roll", joint("-20 deg")))
            .unwrap();
        let after = |change: ChangeSet| {
            let mut staged = committed.clone();
            staged.apply(&change).unwrap();
            joint_changes(&committed, &staged)
        };
        let changes = after(ChangeSet::default().set_joint("roll", joint("-10 deg")));
        assert_eq!(
            (changes[0].joint.as_str(), changes[0].change),
            ("roll", Change::Changed)
        );
        assert_eq!(
            changes[0].fields,
            [FieldChange {
                field: "range_deg".into(),
                before: Some(json!([-20.0, 20.0])),
                after: Some(json!([-10.0, 20.0])),
            }]
        );
        let changes = after(ChangeSet::default().remove_joint("roll"));
        assert_eq!(
            (changes[0].moves.as_str(), changes[0].change),
            ("wheel_f", Change::Removed)
        );
        let changes = after(ChangeSet::default().set_parameter("wheelbase", "460 mm"));
        assert_eq!(changes, []);
    }

    /// A place that was broken stands again once a change mends its part or
    /// its element. It is listed, though no part moved. A place that only
    /// waits is not: where it stood is not known yet.
    #[test]
    fn a_mended_place_is_listed() {
        let model = car();
        let nowhere = |waits| {
            let mut stood = at(0.0);
            stood[0].pose = None;
            stood[0].waits = waits;
            stood
        };
        let places = place_changes(&model, &model, &nowhere(false), &at(215.0));
        assert_eq!(places.len(), 1);
        assert_eq!(
            (places[0].change, places[0].moves),
            (Change::Changed, false)
        );
        assert_eq!(
            (places[0].before, places[0].after),
            (None, at(215.0)[0].pose)
        );
        assert!(place_changes(&model, &model, &nowhere(true), &at(215.0)).is_empty());
        assert!(place_changes(&model, &model, &nowhere(false), &nowhere(false)).is_empty());
    }

    /// What was written otherwise is listed field by field, as the tools
    /// name the fields.
    #[test]
    fn a_changed_element_and_place_list_their_fields() {
        let committed = car();
        let axle = json!({ "kind": "axis", "axis": "Y", "through": ["200 mm", "0 mm", "30 mm"] });
        let wheel = json!({ "part": "wheel", "on": { "skeleton": "axle" },
                            "offset": ["0 mm", "track / 2", "0 mm"] });
        let mut staged = committed.clone();
        staged
            .apply(
                &ChangeSet::default()
                    .set_element("axle", serde_json::from_value(axle).unwrap())
                    .remove_element("ground")
                    .set_placement("wheel_f", serde_json::from_value(wheel).unwrap()),
            )
            .unwrap();
        let elements = element_changes(&committed, &staged);
        let kinds: Vec<(&str, Change)> = elements
            .iter()
            .map(|e| (e.name.as_str(), e.change))
            .collect();
        assert_eq!(
            kinds,
            [("axle", Change::Changed), ("ground", Change::Removed)]
        );
        assert_eq!(elements[0].fields[0].field, "axis.through_mm");
        let places = place_changes(&committed, &staged, &at(215.0), &at(200.0));
        let fields: Vec<&str> = places[0].fields.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(fields, ["offset_mm"]);
        assert_eq!(places[0].fields[0].before, None);
    }

    /// A mirrored place says across what it stands, though `place_part@1`
    /// takes no such field.
    #[test]
    fn a_place_mirrored_across_another_plane_lists_that() {
        let across = |plane: &str| {
            let other = json!({ "part": "wheel",
                "on": { "mirrored": "wheel_f", "across": plane, "plane": "XZ" } });
            let mut state = car();
            let other = serde_json::from_value(other).unwrap();
            let change = ChangeSet::default().set_placement("wheel_r", other);
            state.apply(&change).unwrap();
            state
        };
        let places = place_changes(&across("XZ"), &across("YZ"), &[], &[]);
        assert_eq!(places.len(), 1);
        let [field] = &places[0].fields[..] else {
            panic!("{:?}", places[0].fields);
        };
        assert_eq!(field.field, "on.across");
        assert_eq!(
            (field.before.clone(), field.after.clone()),
            (Some(json!("XZ")), Some(json!("YZ")))
        );
        // On something of its own it mirrors nothing any longer.
        let places = place_changes(&across("XZ"), &car(), &[], &[]);
        assert_eq!(places[0].change, Change::Removed);
    }

    /// While a part waits for its rebuild, its place stays where it was. A
    /// rebuild that stopped leaves it nowhere.
    #[test]
    fn a_waiting_place_keeps_its_last_pose() {
        let state = car();
        let waits = || vec![("wheel_f".to_string(), Placed::Waits)];
        let none = BTreeMap::new();
        let held = stood(&state, waits(), &at(215.0), &none);
        assert_eq!((held[0].pose, held[0].waits), (at(215.0)[0].pose, true));
        assert_eq!(stood(&state, waits(), &[], &none)[0].pose, None);
        let stopped = BTreeMap::from([("wheel".to_string(), "it ran out of time".to_string())]);
        let gone = stood(&state, waits(), &at(215.0), &stopped);
        assert_eq!((gone[0].pose, gone[0].waits), (None, false));
        assert_eq!(gone[0].error.as_ref().unwrap().detail, "it ran out of time");
    }
}
