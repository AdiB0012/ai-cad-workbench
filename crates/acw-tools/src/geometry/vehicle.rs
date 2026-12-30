//! The vehicle's measures, on the gate (F-411; architecture, "The vehicle's
//! measures").
//!
//! The arithmetic is in [`acw_checks::vehicle`]. Here is what it works on: the
//! placed parts as their kept rebuilds and the components' specs have them,
//! and the parameters that hold the limits.
//!
//! - **A model without such a parameter is no vehicle** and costs nothing.
//! - **A box is exact where the part stands square.** A part that leans is
//!   lower in its box than in truth, so the worker is asked for its box as it
//!   stands, and only when nothing else is lower. The answer is kept by the
//!   shape and how it is turned: lifting the part asks nobody again.
//! - **A change that brings a measure out of its limit goes through, with a
//!   warning** (AD-17).

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::spaces::{Extent, extent};
use acw_checks::vehicle::{Axles, Lowest, Measure, Reach, Round, axles, lowest, off};
use acw_core::assembly::Pose;
use acw_core::component::{self, Spec};
use acw_core::rebuild::{Build, as_modeled};
use acw_core::skeleton::{Frame, FrameKind};
use acw_core::{Dimension, Evaluation, ProjectState, carried};
use acw_rules::component::Category;
use acw_rules::component::room::Takes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::answers::Answers;
use super::collisions::settled;
use super::places::Placed;
use super::{Gate, Question, Request, is_imported, part_size, point};
use crate::envelope::Warning;
use crate::error::{ErrorCode, ToolError};

/// The element of the skeleton that is the ground, and those that are the
/// front and the rear axle, as the layouts to start from name them (F-413).
const GROUND: &str = "ground";
const AXLES: [&str; 2] = ["rear_axle", "front_axle"];

/// The two sizes of a round thing across its axis are the same within this
/// share: a tyre's tread may leave the box a little off.
const ROUND: f64 = 0.01;

/// A disc fills this much of the box round it, and a square block all of it.
const DISC: f64 = 0.8;

/// A round face runs through the middle of its part within this (mm).
const IN_THE_MIDDLE_MM: f64 = 0.1;

/// A part stands square to the ground within this (a share of one).
const SQUARE: f64 = 1e-9;

/// One measure of the vehicle, beside its limit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measured {
    pub measure: Measure,
    /// The parameter that holds the limit.
    pub parameter: String,
    pub limit_mm: f64,
    #[serde(flatten)]
    pub is: Is,
}

/// How far a measure is known.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Is {
    Known {
        mm: f64,
        /// How far it is outside its limit, above zero for too much. None
        /// while it holds.
        off_mm: Option<f64>,
        /// The places it was measured at.
        places: Vec<String>,
        /// The bought part in the part at that place that reaches lowest.
        item: Option<String>,
    },
    /// A rebuild or the worker is waited for.
    Checking,
    /// The wheels it is measured between do not stand there yet.
    NoWheels,
    /// Nothing stands there yet.
    Nothing,
}

/// The vehicle's measures that have a limit.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Vehicle {
    pub measures: Vec<Measured>,
    /// The places that count in none, since their part does not rebuild or
    /// stands nowhere.
    pub left_out: Vec<String>,
    /// The worker has to measure a part that leans first.
    #[serde(skip)]
    pub open: bool,
}

impl Vehicle {
    /// Everything that can be measured was.
    pub fn done(&self) -> bool {
        !self.measures.iter().any(|one| one.is == Is::Checking)
    }
}

/// The bodies of a part and what was bought in it, each with its box.
type Boxed = Vec<(Option<String>, Extent)>;

/// The boxes of leaning parts that the worker measured, as [`Turned`] keys
/// them.
pub(super) type Boxes = Answers<Boxed>;

/// A part that leans, with the question for its box there.
#[derive(Debug, Clone, PartialEq)]
struct Turned {
    part: String,
    key: String,
    call: Value,
}

/// A body or a bought part where it stands.
struct Thing {
    place: String,
    item: Option<String>,
    extent: Extent,
    /// Its part leans, by its number among [`Standing::turned`].
    leans: Option<usize>,
}

/// What stands in the project.
#[derive(Default)]
struct Standing {
    things: Vec<Thing>,
    rounds: Vec<Round>,
    /// The leaning parts, each with where its origin stands.
    turned: Vec<(Turned, [f64; 3])>,
    left_out: Vec<String>,
    waits: bool,
}

impl Gate {
    /// The vehicle's measures in `state` that have a limit. It rebuilds
    /// nothing: with a part that waits for its rebuild, all of them wait, but
    /// not for the parts `never` that will have none. With `ask` the worker
    /// measures the leaning parts that have to be.
    pub fn vehicle(
        &mut self,
        state: &ProjectState,
        never: &BTreeSet<String>,
        ask: bool,
    ) -> Vehicle {
        self.vehicle_so_far(state, never, ask).0
    }

    /// What the worker is to be asked next for [`Gate::vehicle`]. None when
    /// nothing waits for it.
    pub fn vehicle_question(
        &mut self,
        state: &ProjectState,
        never: &BTreeSet<String>,
    ) -> Option<Question> {
        let turned = self.vehicle_so_far(state, never, false).1?;
        Some(Question::leaning(&turned.part, &turned.key, turned.call))
    }

    /// Whether the leaning part known as `key` stands in `state`, and nobody
    /// has measured it yet.
    pub(super) fn still_leans(&mut self, state: &ProjectState, key: &str) -> bool {
        let values = state.params().evaluate();
        let stands = self.all_that_stands(state, &values, &BTreeSet::new());
        stands.turned.iter().any(|(turned, _)| turned.key == key) && self.boxes.get(key).is_none()
    }

    /// Keeps the worker's answer about the leaning part known as `key`.
    pub(super) fn leaning_answered(
        &mut self,
        key: &str,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        let boxes = answer.and_then(|answer| {
            let boxes = boxes_of(&answer);
            if boxes.is_empty() {
                let none = "the worker's answer has no box";
                return Err(ToolError::new(ErrorCode::WorkerCrashed, none));
            }
            Ok(boxes)
        });
        self.boxes
            .keep(&[key.to_owned()], boxes.map(|b| vec![b]), true)
    }

    fn vehicle_so_far(
        &mut self,
        state: &ProjectState,
        never: &BTreeSet<String>,
        ask: bool,
    ) -> (Vehicle, Option<Turned>) {
        let values = state.params().evaluate();
        let limits: Vec<(Measure, &str, f64)> = Measure::ALL
            .into_iter()
            .filter_map(|measure| {
                let named = measure.limits().iter();
                let name = *named.clone().find(|n| state.params().source(n).is_some())?;
                let limit = values.resolve(name, Dimension::LENGTH).ok()?;
                Some((measure, name, limit))
            })
            .collect();
        if limits.is_empty() {
            return (Vehicle::default(), None);
        }
        let mut stands = self.all_that_stands(state, &values, never);
        let (ground, ends) = laid_out(state, &values);
        let wheels = axles(&stands.rounds, ground, ends);
        let mut asks = None;
        let mut measures = Vec::new();
        for (measure, name, limit_mm) in limits {
            let between = match measure {
                Measure::Wheelbase => wheels.wheelbase(),
                Measure::FrontTrack => wheels.track(true, ends.map(|[rear, front]| [front, rear])),
                Measure::RearTrack => wheels.track(false, ends),
                Measure::GroundClearance => None,
            };
            let is = if stands.waits {
                Is::Checking
            } else if measure == Measure::GroundClearance {
                stands.things.retain(|thing| thing.is_no_wheel(&wheels));
                match self.lowest_of(&mut stands, &wheels, ask) {
                    Ok(None) => Is::Nothing,
                    Ok(Some(thing)) => {
                        let mm = round(thing.extent[2][0] - ground);
                        Is::Known {
                            mm,
                            off_mm: off(measure, mm, limit_mm, 0.0).map(round),
                            places: vec![thing.place.clone()],
                            item: thing.item.clone(),
                        }
                    }
                    Err(turned) => {
                        asks = Some(turned);
                        Is::Checking
                    }
                }
            } else {
                match between {
                    None => Is::NoWheels,
                    Some(between) => {
                        let mm = round(between.mm);
                        Is::Known {
                            mm,
                            off_mm: off(measure, mm, limit_mm, between.off_mm).map(round),
                            places: between.places,
                            item: None,
                        }
                    }
                }
            };
            measures.push(Measured {
                measure,
                parameter: name.to_string(),
                limit_mm: round(limit_mm),
                is,
            });
        }
        let found = Vehicle {
            measures,
            left_out: stands.left_out,
            open: asks.is_some(),
        };
        (found, asks)
    }

    /// The thing that reaches lowest. The error is the leaning part whose box
    /// the worker has to measure first.
    fn lowest_of<'t>(
        &mut self,
        stands: &'t mut Standing,
        wheels: &Axles,
        ask: bool,
    ) -> Result<Option<&'t Thing>, Turned> {
        loop {
            let reaches: Vec<Reach> = stands
                .things
                .iter()
                .map(|thing| Reach {
                    low_mm: thing.extent[2][0],
                    exact: thing.leans.is_none(),
                })
                .collect();
            let at = match lowest(&reaches) {
                Lowest::Nothing => return Ok(None),
                Lowest::Is(at) => return Ok(stands.things.get(at)),
                Lowest::Measure(at) => at,
            };
            let leans = stands.things[at].leans;
            let Some((turned, origin)) = leans.and_then(|n| stands.turned.get(n)) else {
                return Ok(stands.things.get(at));
            };
            let mut known = self.boxes.get(&turned.key);
            if known.is_none() && ask {
                let answer = self.geometry.query(&turned.call);
                // Why there is no box shows with the part.
                let _ = self.leaning_answered(&turned.key, answer);
                known = self.boxes.get(&turned.key);
            }
            let place = stands.things[at].place.clone();
            match known {
                None => return Err(turned.clone()),
                Some(Ok(boxes)) => {
                    let measured = boxes.into_iter().map(|(item, reach)| Thing {
                        place: place.clone(),
                        item,
                        extent: std::array::from_fn(|i| reach[i].map(|c| c + origin[i])),
                        leans: None,
                    });
                    let measured = measured.filter(|thing| thing.is_no_wheel(wheels));
                    let measured: Vec<Thing> = measured.collect();
                    stands.things.retain(|thing| thing.leans != leans);
                    stands.things.extend(measured);
                }
                Some(Err(_)) => {
                    stands.things.retain(|thing| thing.leans != leans);
                    stands.left_out.push(place);
                }
            }
        }
    }

    /// The axles of the wheels in `state`, as far as the kept rebuilds say.
    pub(super) fn axles_of(
        &mut self,
        state: &ProjectState,
        values: &Evaluation,
        never: &BTreeSet<String>,
    ) -> Axles {
        let (ground, ends) = laid_out(state, values);
        axles(
            &self.all_that_stands(state, values, never).rounds,
            ground,
            ends,
        )
    }

    /// The boxes of all that stands in `state`, and what is round of it. The
    /// parts `never` have no rebuild to wait for.
    fn all_that_stands(
        &mut self,
        state: &ProjectState,
        values: &Evaluation,
        never: &BTreeSet<String>,
    ) -> Standing {
        let mut found = Standing::default();
        let mut builds: BTreeMap<&str, Request> = BTreeMap::new();
        for (place, placed) in self.places(state) {
            let Some(placement) = state.placement(&place) else {
                continue;
            };
            let pose = match placed {
                Placed::At(pose) => pose,
                Placed::Waits if !never.contains(&placement.part) => {
                    found.waits = true;
                    continue;
                }
                Placed::Waits | Placed::Nowhere(_) => {
                    found.left_out.push(place);
                    continue;
                }
            };
            if carried::carried(state, &placement.part).is_some() {
                match carried::set_at(state, values, &place) {
                    Ok(spec) => found.component(place, &pose, &spec),
                    Err(_) => found.left_out.push(place),
                }
                continue;
            }
            let part = placement.part.as_str();
            let build = builds
                .entry(part)
                .or_insert_with(|| Self::request(state, part, values));
            let Request::Made(build) = build else {
                found.left_out.push(place);
                continue;
            };
            match self.kept(build.key()) {
                None if !never.contains(part) => found.waits = true,
                None | Some(Err(_)) => found.left_out.push(place),
                Some(Ok(rebuilt)) => {
                    let wheels = wheels_in(state, part);
                    found.part(place, &pose, build, &rebuilt, &wheels);
                }
            }
        }
        self.boxes.make_room(found.turned.len());
        found
    }

    /// A warning for each measure that `after` has outside its limit and
    /// `before` had not, or not by as much. It rebuilds nothing, but asks the
    /// worker about a leaning part that may be the lowest.
    pub(crate) fn vehicle_off(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
    ) -> Vec<Warning> {
        let never = BTreeSet::new();
        let now = self.vehicle(after, &never, true);
        if !now.measures.iter().any(Measured::is_off) {
            return Vec::new();
        }
        let was = self.vehicle(before, &never, false);
        let as_much = |one: &&Measured| {
            let earlier = was.measures.iter().find(|w| w.measure == one.measure);
            let earlier = earlier.and_then(Measured::off_mm);
            // On the same side of its limit, and no further from it.
            matches!((earlier, one.off_mm()), (Some(was), Some(now))
                if was.signum() == now.signum() && now.abs() < was.abs() + 0.01)
        };
        let off = now.measures.iter().filter(|one| one.is_off());
        off.filter(|one| !as_much(one))
            .map(|one| {
                Warning::new("VEHICLE_SIZE")
                    .at_reference(&one.parameter)
                    .saying(one.to_string())
            })
            .collect()
    }
}

/// How high the ground lies, and where the rear and the front axle are, as the
/// skeleton of `state` has them.
pub(super) fn laid_out(state: &ProjectState, values: &Evaluation) -> (f64, Option<[[f64; 3]; 2]>) {
    let of_skeleton = |name: &str| -> Option<Frame> {
        let element = state.skeleton_element(name)?;
        element.resolve(name, values).ok()
    };
    let ground = of_skeleton(GROUND)
        .filter(|frame| {
            let level = frame.direction.is_some_and(|way| way[2].abs() > 0.5);
            frame.kind == FrameKind::Plane && level
        })
        .map_or(0.0, |frame| frame.point[2]);
    let ends = match AXLES.map(of_skeleton) {
        [Some(rear), Some(front)] => Some([rear.point, front.point]),
        _ => None,
    };
    (ground, ends)
}

impl Thing {
    /// It is none of the `wheels`, and lies in none.
    fn is_no_wheel(&self, wheels: &Axles) -> bool {
        !wheels.is_wheel(&self.place, self.item.as_deref()) && !wheels.holds(&self.extent)
    }
}

impl Standing {
    /// The part of `build` stands here. `wheels` were bought in it, each by
    /// the feature that puts it there, with its diameter.
    fn part(
        &mut self,
        place: String,
        pose: &Pose,
        build: &Build,
        rebuilt: &Value,
        wheels: &BTreeMap<String, f64>,
    ) {
        let up = pose.rotation[2];
        let square = up.iter().any(|c| c.abs() >= 1.0 - SQUARE);
        let leans = (!square).then(|| {
            let origin = pose.move_mm;
            let turned = settled(&Pose {
                move_mm: [0.0; 3],
                ..*pose
            });
            let mut call = as_modeled(&build.request);
            if let Some(fields) = call.as_object_mut() {
                let what = json!({ "what": "bbox", "bought": true, "at": turned });
                fields.insert("measure".into(), what);
            }
            let turned = Turned {
                part: build.request["part"].as_str().unwrap_or_default().into(),
                key: format!("{} {}", build.shape(), json!(turned.rotation)),
                call,
            };
            self.turned.push((turned, origin));
            self.turned.len() - 1
        });
        for (item, reach) in boxes_of(rebuilt) {
            self.things.push(Thing {
                place: place.clone(),
                item,
                extent: there(pose, &reach),
                leans,
            });
        }
        self.rounds
            .extend(bought_wheels(rebuilt, wheels, &place, pose));
        if let Some(round) = round_part(rebuilt) {
            self.rounds.push(round.at(place, pose, false));
        }
    }

    /// The component of `spec` stands here by itself.
    fn component(&mut self, place: String, pose: &Pose, spec: &Spec) {
        let takes = spec.takes();
        let blocks = takes.iter().map(|(_, block)| block);
        if let Some(extent) = extent(blocks, pose.rotation, pose.move_mm) {
            self.things.push(Thing {
                place: place.clone(),
                item: None,
                extent,
                leans: None,
            });
        }
        if let Some(reach) = tyre(spec) {
            let wheel = Disc { reach, along: 2 };
            self.rounds.push(wheel.at(place, pose, true));
        }
    }
}

/// How far the tyre of `spec` reaches, about the axis Z. None for a component
/// that is no wheel.
fn tyre(spec: &Spec) -> Option<Extent> {
    if spec.category != Category::Wheel {
        return None;
    }
    let takes = spec.takes();
    let (_, block) = takes.iter().find(|(what, _)| *what == Takes::Body)?;
    let as_it_is = Pose::AS_MODELED;
    extent([block], as_it_is.rotation, as_it_is.move_mm)
}

/// The wheels that were bought in `part`, by the feature that puts each
/// there, with their diameters.
fn wheels_in(state: &ProjectState, part: &str) -> BTreeMap<String, f64> {
    let features = state.part(part).and_then(|graph| graph.get("features"));
    let features = features.and_then(Value::as_array).into_iter().flatten();
    let wheels = features
        .filter(|one| one["type"] == "component")
        .filter_map(|one| {
            let id = one["component"].as_str()?;
            let spec = component::pinned(id, state.component(id)?).ok()?;
            let [across, ..] = tyre(&spec)?;
            Some((one["id"].as_str()?.to_string(), across[1] - across[0]))
        });
    wheels.collect()
}

/// Where the `wheels` bought in a part stand, and their copies. The round
/// face of each tyre says it, however the wheel lies in the part.
fn bought_wheels(
    rebuilt: &Value,
    wheels: &BTreeMap<String, f64>,
    place: &str,
    pose: &Pose,
) -> Vec<Round> {
    let entries = rebuilt.get("standard_parts").and_then(Value::as_object);
    let entries = entries.into_iter().flatten();
    let frames = entries.flat_map(|(item, one)| {
        let frames = one.get("frames").and_then(Value::as_object);
        let frames = frames.into_iter().flatten();
        frames.map(move |(name, frame)| (item, name, frame))
    });
    let rounds = frames.filter_map(|(item, name, frame)| {
        // `twin[1]/wheel.outer` is a copy of `wheel.outer`.
        let made = name.rsplit('/').next()?.strip_suffix(".outer")?;
        let d_mm = *wheels.get(made)?;
        let [low, high] = <[f64; 2]>::deserialize(frame.get("along_mm")?).ok()?;
        let frame = Frame::deserialize(frame).ok()?;
        let way = frame.direction?;
        let middle = std::array::from_fn(|i| frame.point[i] + way[i] * (low + high) / 2.0);
        let axis = pose
            .rotation
            .map(|row| (0..3).map(|i| row[i] * way[i]).sum());
        Some(Round {
            place: place.to_string(),
            item: Some(item.clone()),
            middle_mm: pose.apply(middle),
            axis,
            d_mm,
            width_mm: high - low,
            bought: true,
        })
    });
    rounds.collect()
}

/// Something round in its part's own space, about the axis `along`.
struct Disc {
    reach: Extent,
    along: usize,
}

impl Disc {
    fn at(&self, place: String, pose: &Pose, bought: bool) -> Round {
        let size = self.reach.map(|[low, high]| high - low);
        let across = [(self.along + 1) % 3, (self.along + 2) % 3];
        Round {
            place,
            item: None,
            middle_mm: pose.apply(self.reach.map(|[low, high]| (low + high) / 2.0)),
            axis: pose.rotation.map(|row| row[self.along]),
            d_mm: size[across[0]].max(size[across[1]]),
            width_mm: size[self.along],
            bought,
        }
    }
}

/// The part of `rebuilt` as a disc, when it is one: as high as it is wide, no
/// block, and with a round face about its middle.
fn round_part(rebuilt: &Value) -> Option<Disc> {
    let (volume_mm3, bbox) = part_size(rebuilt)?;
    let reach = corners(Some(&bbox))?;
    let size = reach.map(|[low, high]| high - low);
    let middle = reach.map(|[low, high]| (low + high) / 2.0);
    let bodies = rebuilt.get("bodies")?.as_object()?;
    let frames: Vec<Frame> = bodies
        .values()
        .filter_map(|body| body.get("frames")?.as_object())
        .flat_map(Map::values)
        .filter_map(|frame| Frame::deserialize(frame).ok())
        .filter(|frame| frame.kind == FrameKind::Axis)
        .collect();
    (0..3).find_map(|along| {
        let (a, b) = ((along + 1) % 3, (along + 2) % 3);
        let d = size[a].max(size[b]);
        let as_wide = (size[a] - size[b]).abs() <= ROUND * d;
        let no_block = volume_mm3 <= DISC * d * d * size[along];
        let about_it = |frame: &Frame| {
            let way = frame
                .direction
                .is_some_and(|way| way[along].abs() >= 1.0 - 1e-6);
            let near = |i: usize| (frame.point[i] - middle[i]).abs() <= IN_THE_MIDDLE_MM;
            way && near(a) && near(b)
        };
        (as_wide && no_block && frames.iter().any(about_it)).then_some(Disc { reach, along })
    })
}

/// The boxes of the bodies in `solids` and of what was bought in the part, as
/// a rebuild and the worker's answer have them.
fn boxes_of(solids: &Value) -> Boxed {
    let group = |name: &str| solids.get(name).and_then(Value::as_object);
    let bodies = group("bodies").into_iter().flatten();
    let bought = group("standard_parts").into_iter().flatten();
    // A file brought in is something to design around (F-700).
    let bought = bought.filter(|(_, one)| !is_imported(one));
    bodies
        .map(|(_, body)| (None, body))
        .chain(bought.map(|(feature, one)| (Some(feature.clone()), one)))
        .filter_map(|(item, one)| Some((item, corners(one.get("bbox_mm"))?)))
        .collect()
}

/// A `bbox_mm` of the worker's as how far it reaches along each axis.
fn corners(bbox: Option<&Value>) -> Option<Extent> {
    let bbox = bbox?;
    let (min, max) = (point(bbox.get("min")?)?, point(bbox.get("max")?)?);
    Some(std::array::from_fn(|i| [min[i], max[i]]))
}

/// The box around the box `reach` of a part once it stands at `pose`.
fn there(pose: &Pose, reach: &Extent) -> Extent {
    let (min, max) = pose.box_of(reach.map(|[low, _]| low), reach.map(|[_, high]| high));
    std::array::from_fn(|i| [min[i], max[i]])
}

/// Without the noise of the arithmetic.
fn round(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0 + 0.0
}

impl Measured {
    /// How far it is outside its limit, and `None` for one that holds or is
    /// not known.
    fn off_mm(&self) -> Option<f64> {
        match self.is {
            Is::Known { off_mm, .. } => off_mm,
            _ => None,
        }
    }

    /// Whether it is outside its limit.
    pub fn is_off(&self) -> bool {
        self.off_mm().is_some()
    }
}

/// What is wrong with a measure outside its limit, for the assistant.
impl std::fmt::Display for Measured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = self.measure.words();
        let Is::Known {
            mm,
            off_mm,
            places,
            item,
        } = &self.is
        else {
            return write!(f, "{what} is not known");
        };
        let off_mm = off_mm.unwrap_or_default();
        let more = if off_mm < 0.0 { "less" } else { "more" };
        write!(
            f,
            "{what} is {mm} mm, {} mm {more} than the {} mm of the parameter {}: ",
            off_mm.abs(),
            self.limit_mm,
            self.parameter
        )?;
        let places = places.join(", ");
        match (self.measure, item) {
            (Measure::GroundClearance, Some(item)) => {
                write!(f, "{item} of {places} reaches lowest")
            }
            (Measure::GroundClearance, None) => write!(f, "{places} reaches lowest"),
            _ => write!(f, "measured between {places}"),
        }
    }
}
