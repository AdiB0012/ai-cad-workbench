//! Whether the placed parts can be put together, and in which order (F-112,
//! F-708; architecture, "Putting the parts together").
//!
//! `acw_checks::apart` takes the assembly apart in thought and says what does
//! not come out. The gate tells it what stands in whose way: from the boxes
//! where they lie apart, else from the geometry worker, which is asked once
//! about two shapes, how the one stands to the other and a way. So a part
//! that moves asks only about itself, and an undo about nothing.
//!
//! - **After the collisions.** Two things that are in each other wherever
//!   they go are a collision and no second finding here.
//! - **Whole or not at all.** What comes out depends on everything in the
//!   car, so nothing shows before the last answer is there.
//!
//! Nothing here changes the model or holds a commit (AD-17).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acw_checks::apart::{self, Apart, Fastened, Item, Kind, Place, Seen, Step, Stuck, Ways};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::component;
use acw_rules::component::Category;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::answers::Answers;
use super::collisions::{Meets, NotCompared, Side, Solid, Standing, TURN_STEPS, near, settled};
use super::{Gate, Run, is_imported, point};
use crate::error::{ErrorCode, ToolError};

/// How many questions go to the worker in one go: few, since a print check
/// that a change asks for waits for them.
const BATCH: usize = 8;

/// After how many questions that came to nothing, each asked alone, no more
/// are asked for one caller.
const GIVES_UP: usize = 8;

/// The ways of the project that a part may go: up first, since most parts
/// are put in from above.
const COMMON: [[f64; 3]; 6] = [
    [0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0],
    [-1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, -1.0, 0.0],
    [0.0, 0.0, -1.0],
];

/// How many lines a part's own shape adds to those at most, each with its
/// two ends.
const OWN_LINES: usize = 8;

/// By how much two boxes have to cover each other, seen along a way, before
/// the one can stop the other (mm): less than the worker counts (`SPOTS` and
/// `STEP_MM` in `workers/acw_geometry/apart.py`).
const COVERS_MM: f64 = 0.4;

/// Two directions this near each other are one (a share of one).
const SAME_WAY: f64 = 1e-6;

/// What does not come out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoWay {
    /// No key reaches this screw, or it cannot come out.
    Screw,
    /// The soldering iron does not reach this heat insert.
    Insert,
    /// This bought part has no straight way out of its part.
    Bought,
    /// This part has no straight way out of the assembly.
    Part,
}

/// Something that cannot be put in, and what is in its way. Every point is in
/// the project's space.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Unreachable {
    pub kind: NoWay,
    /// What does not come out. A heat insert, a bought part or a screw that
    /// its own part is in the way of is so at every place of the part, and
    /// named at the first.
    pub what: Side,
    /// What is in its way, the nearest first for a tool.
    pub by: Vec<Side>,
    /// The way with the least in it, for a part.
    pub way: Option<[f64; 3]>,
    pub tool: Option<ToolWay>,
}

/// How far a key or an iron gets.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ToolWay {
    /// The middle of the screw's head or the insert's rim, and the middle of
    /// what is in the way there.
    pub from_mm: [f64; 3],
    pub at_mm: [f64; 3],
    pub free_mm: f64,
    pub needs_mm: f64,
}

/// A part at a place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AtPlace {
    pub place: String,
    pub part: String,
}

/// One step of taking the assembly apart.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OrderStep {
    /// These screws come out, one after the other.
    Screws { screws: Vec<Side> },
    /// These parts leave as one, with what is in them.
    Parts { parts: Vec<AtPlace>, way: [f64; 3] },
    /// This bought part leaves its part.
    Bought { item: Side, way: [f64; 3] },
}

/// Whether a battery comes out in one straight line with nothing else taken
/// off (F-406), as it has to when it is empty.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComesOut {
    pub what: Side,
    /// The way it goes, else the one with the least in it.
    pub way: Option<[f64; 3]>,
    /// What is in its way there. Nothing for one that comes out.
    pub by: Vec<Side>,
}

/// Whether the assembly goes together, as far as it was looked at.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct AssemblyOrder {
    pub findings: Vec<Unreachable>,
    /// How it comes apart. To put it together is the same backwards. Complete
    /// only without a finding.
    pub steps: Vec<OrderStep>,
    /// Every battery, in the order of the places.
    pub batteries: Vec<ComesOut>,
    /// How many screws, heat inserts and parts were looked at, at every
    /// place. A hole whose screw nobody drew is not among them.
    pub screw_count: usize,
    pub insert_count: usize,
    pub part_count: usize,
    pub not_looked_at: Vec<NotCompared>,
    /// The parts it was told not to wait for that have no rebuild. The caller
    /// knows why.
    #[serde(skip)]
    pub left_out: BTreeSet<String>,
    /// The rest is not known yet: the worker, a rebuild or the collisions are
    /// waited for.
    pub waits: bool,
    /// How many questions to the worker are open. Their answers may open
    /// more.
    pub open_count: usize,
}

/// What the gate remembers of taking the assembly apart.
#[derive(Default)]
pub(super) struct Dismantling {
    answers: Answers<Seen>,
    /// How many times the worker answered.
    told: u64,
    /// What came of the last look, for which assembly and after how many
    /// answers.
    last: Option<(String, u64, Arc<Looked>)>,
}

/// What a look at the assembly came to.
struct Looked {
    order: AssemblyOrder,
    open: Vec<Ask>,
    /// The parts the open questions are about, as the worker takes them.
    calls: BTreeMap<String, (String, Value)>,
}

/// One question about two shapes or one, by the key its answer is kept under.
#[derive(Debug, Clone, PartialEq)]
struct Ask {
    key: String,
    a: String,
    b: Option<(String, Pose)>,
    along: Option<[f64; 3]>,
}

/// What the worker was asked, to read its answer.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ApartQuestion {
    keys: Vec<String>,
    along: Vec<bool>,
}

type Corners = ([f64; 3], [f64; 3]);

/// Why the worker did not answer, for one caller: the gate keeps nothing of
/// it.
#[derive(Default)]
struct Trouble {
    /// By the question's key.
    of: BTreeMap<String, ToolError>,
    /// For every other question, once [`GIVES_UP`] of them failed: the worker
    /// is gone, or the user pressed Stop, and the rest would fail alike.
    rest: Option<ToolError>,
}

impl Trouble {
    fn with(&mut self, key: &str, err: ToolError) {
        if self.of.len() + 1 >= GIVES_UP {
            self.rest = Some(err.clone());
        }
        self.of.insert(key.to_string(), err);
    }

    fn at(&self, key: &str) -> Option<&ToolError> {
        self.of.get(key).or(self.rest.as_ref())
    }
}

/// One thing in a part.
struct Thing {
    /// Which bought part it is, or which body.
    item: Option<String>,
    body: Option<String>,
    kind: Kind,
    boxes: Vec<Corners>,
    tool: Option<Tool>,
}

/// The room a tool takes: from this point out this way, all in the part's
/// space.
struct Tool {
    from: [f64; 3],
    out: [f64; 3],
    d_mm: f64,
    length_mm: f64,
}

/// A part, as taking it apart needs it.
struct Taken {
    things: Vec<Thing>,
    volume_mm3: f64,
    /// The lines its own shape suggests to go along.
    lines: Vec<[f64; 3]>,
    call: Value,
}

impl Gate {
    /// How the parts of `state` go together, from what the worker said so
    /// far. It waits for the rebuild of every part but those in `left_out`,
    /// which it goes on without.
    pub fn assembly_order(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> AssemblyOrder {
        self.look_apart(state, left_out, &Trouble::default())
            .order
            .clone()
    }

    /// [`Gate::assembly_order`] with everything looked at that can be: what
    /// is not kept is worked out now, the collisions first. What the worker
    /// had trouble with, or the user's Stop cut short, is named under
    /// `not_looked_at` for this caller alone: whoever asks next asks again.
    /// Where it kept the whole from being looked at, the order still `waits`.
    pub fn taken_apart(&mut self, state: &ProjectState) -> AssemblyOrder {
        let clearance_mm = state.clearance_mm();
        let compared = self.collisions(state, clearance_mm, None, true);
        // A rebuild that came to nothing just now is not waited for.
        let left_out = self
            .collisions(state, clearance_mm, None, false)
            .waiting_parts;
        let mut trouble = Trouble::default();
        let looked = loop {
            let looked = self.look_apart(state, &left_out, &trouble);
            let Some((_, question, call)) = self.next_asks(&looked) else {
                break looked;
            };
            let answer = self.geometry.apart(&call);
            // What failed for several is asked again one by one.
            if let Err(err) = self.keep_apart(&question, answer, false)
                && let [key] = question.keys.as_slice()
            {
                trouble.with(key, err);
            }
        };
        let mut order = looked.order.clone();
        if order.waits {
            // Two places that nobody could compare hold up the whole.
            let why = (compared.not_compared.last())
                .map(|one| format!("{}: {}", one.places.join(" and "), one.message));
            order.not_looked_at = vec![NotCompared {
                places: state.placements().map(|(at, _)| at.to_string()).collect(),
                message: why.unwrap_or_else(|| "the parts could not be compared".into()),
            }];
            return order;
        }
        let of_left_out = |place: &String| {
            let at = state.placement(place);
            at.is_some_and(|at| order.left_out.contains(&at.part))
        };
        let missed: Vec<NotCompared> = (compared.not_compared.into_iter())
            .filter(|one| one.places.iter().any(of_left_out))
            .filter(|one| !order.not_looked_at.contains(one))
            .collect();
        order.not_looked_at.extend(missed);
        order
    }

    /// What the worker is to be asked next about it. None when nothing is
    /// open, also while a rebuild or the collisions are waited for.
    pub fn assembly_question(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> Option<super::Question> {
        let looked = self.look_apart(state, left_out, &Trouble::default());
        let (part, question, call) = self.next_asks(&looked)?;
        Some(super::Question::apart(&part, question, call))
    }

    /// The next questions that are open in `looked`, with the part the first
    /// is about, and the call that asks them.
    fn next_asks(&self, looked: &Looked) -> Option<(String, ApartQuestion, Value)> {
        let batch = (self.apart.answers).batch(&looked.open, |ask| ask.key.as_str(), BATCH);
        let first = batch.first()?;
        let mut parts = Map::new();
        for ask in &batch {
            for digest in [Some(&ask.a), ask.b.as_ref().map(|(digest, _)| digest)]
                .into_iter()
                .flatten()
            {
                if let Some((_, call)) = looked.calls.get(digest) {
                    parts.insert(digest.clone(), call.clone());
                }
            }
        }
        let asks: Vec<Value> = batch
            .iter()
            .map(|ask| {
                let mut out = json!({ "a": ask.a });
                if let Some((b, at)) = &ask.b {
                    out["b"] = json!(b);
                    out["at"] = json!(at);
                }
                if let Some(way) = &ask.along {
                    out["along"] = json!(way);
                }
                out
            })
            .collect();
        let question = ApartQuestion {
            keys: batch.iter().map(|ask| ask.key.clone()).collect(),
            along: batch.iter().map(|ask| ask.along.is_some()).collect(),
        };
        let part = looked.calls.get(&first.a)?.0.clone();
        Some((part, question, json!({ "parts": parts, "asks": asks })))
    }

    /// Asks the gate's own worker what [`Gate::assembly_question`] asks, and
    /// says whether there was anything to ask.
    pub fn look_apart_next(&mut self, state: &ProjectState, left_out: &BTreeSet<String>) -> bool {
        let Some(question) = self.assembly_question(state, left_out) else {
            return false;
        };
        let answer = self.geometry.apart(question.call());
        // Why a question has no answer shows with the order.
        let _ = self.answered(&question, answer);
        true
    }

    /// Whether an answer to `question` is still of use. It is one for these
    /// shapes whatever became of the model, and takes a moment, so only one
    /// that is there already is not.
    pub(super) fn still_asks_apart(&mut self, question: &ApartQuestion) -> bool {
        let answers = &mut self.apart.answers;
        question.keys.iter().any(|key| answers.get(key).is_none())
    }

    /// Keeps what the worker said to `question`.
    pub(super) fn apart_answered(
        &mut self,
        question: &ApartQuestion,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        self.keep_apart(question, answer, true)
    }

    /// Keeps the worker's answer to `question`
    /// ([`super::answers::Answers::keep`]).
    fn keep_apart(
        &mut self,
        question: &ApartQuestion,
        answer: Result<Value, ToolError>,
        keep_trouble: bool,
    ) -> Result<(), ToolError> {
        let seen = answer.and_then(|answer| {
            apart::read(&answer, &question.along)
                .map_err(|err| ToolError::new(ErrorCode::WorkerCrashed, err.to_string()))
        });
        self.apart.told += 1;
        self.apart.answers.keep(&question.keys, seen, keep_trouble)
    }

    /// Takes the assembly apart as far as the answers go. What the worker
    /// had `trouble` with is not asked again.
    fn look_apart(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
        trouble: &Trouble,
    ) -> Arc<Looked> {
        let collisions = self.collisions(state, state.clearance_mm(), None, false);
        let wanted = self.wanted_pairs(state, None, None, Run::Kept);
        let not_looked_at = wanted.not_compared;
        if collisions.waiting_count > 0 || !wanted.waiting_parts.is_subset(left_out) {
            return Arc::new(Looked {
                order: AssemblyOrder {
                    not_looked_at,
                    waits: true,
                    ..AssemblyOrder::default()
                },
                open: Vec::new(),
                calls: BTreeMap::new(),
            });
        }
        let overlaps: Vec<(&Side, &Side)> = (collisions.findings.iter())
            .filter(|found| matches!(found.how, Meets::Overlap { .. }))
            .map(|found| (&found.a, &found.b))
            // A hand swings the end of a drive shaft out of its cup, and
            // stretches a tyre over the lip of its rim.
            .chain(
                (collisions.touching.iter())
                    .filter(|touch| touch.taken_in.is_some())
                    .map(|touch| (&touch.a, &touch.b)),
            )
            .collect();
        let stands: Vec<Value> = (wanted.standing.iter())
            .map(|at| json!([at.place, at.solid, settled(&at.pose)]))
            .collect();
        let apart: Vec<Value> = overlaps
            .iter()
            .map(|(a, b)| json!([[a.place, a.item, a.body], [b.place, b.item, b.body]]))
            .collect();
        let failed: Vec<&String> = trouble.of.keys().collect();
        let key = json!([
            stands,
            apart,
            not_looked_at,
            wanted.waiting_parts,
            failed,
            trouble.rest.is_some()
        ])
        .to_string();
        if let Some((of, told, looked)) = &self.apart.last
            && *of == key
            && *told == self.apart.told
        {
            return looked.clone();
        }
        let taken: BTreeMap<&str, Taken> = (wanted.solids.iter())
            .map(|(digest, solid)| (digest.as_str(), Taken::of(solid)))
            .collect();
        let answers = &mut self.apart.answers;
        let mut look = Look::at(&wanted.standing, &taken, &overlaps, answers, trouble);
        let places = look.places();
        let items = look.items();
        let out = apart::take_apart(&items, &places, COMMON.len(), &mut look);
        let batteries = look.batteries(state);
        let alone: Result<Vec<_>, _> = (batteries.iter())
            .map(|item| apart::out_alone(*item, &items, &places, COMMON.len(), &mut look))
            .collect();
        let (open, asked) = (std::mem::take(&mut look.open), look.asked.len());
        let mut order = match out.and_then(|out| Ok((out, alone?))) {
            Ok((out, alone)) => AssemblyOrder {
                batteries: look.come_out(&batteries, &alone, &wanted.solids),
                ..look.order(&out, &wanted.solids)
            },
            Err(apart::Waits) => AssemblyOrder {
                waits: true,
                open_count: open.len(),
                ..AssemblyOrder::default()
            },
        };
        order.not_looked_at = not_looked_at;
        order.left_out = wanted.waiting_parts;
        if !order.waits {
            order.not_looked_at.extend(look.not_seen());
        }
        self.apart.answers.make_room(asked);
        let called = |digest: &String| {
            let part = wanted.solids.get(digest)?.part.clone();
            Some((
                digest.clone(),
                (part, taken.get(digest.as_str())?.call.clone()),
            ))
        };
        let of = open
            .iter()
            .flat_map(|ask| [Some(&ask.a), ask.b.as_ref().map(|(b, _)| b)]);
        let calls = of.flatten().filter_map(called).collect();
        let looked = Arc::new(Looked { order, open, calls });
        self.apart.last = Some((key, self.apart.told, looked.clone()));
        looked
    }
}

impl Taken {
    /// What there is in the part of `solid`, from its rebuild and its
    /// features.
    fn of(solid: &Solid) -> Self {
        let tools = apart::tools(&solid.call).unwrap_or_default();
        let entries = |group: &str| {
            let all = solid.rebuilt.get(group).and_then(Value::as_object);
            // A file brought in is something to design around (F-700).
            all.into_iter()
                .flatten()
                .filter(|(_, one)| !is_imported(one))
        };
        let boxed = |one: &Value| -> Vec<Corners> {
            let corner = |name: &str| point(one.get("bbox_mm")?.get(name)?);
            corner("min").zip(corner("max")).into_iter().collect()
        };
        let features = solid.call.get("features").and_then(Value::as_array);
        let made_by = |feature: &str| features?.iter().find(|one| one["id"] == *feature);
        let mut things = Vec::new();
        let (mut volume_mm3, mut lines) = (0.0, Lines::default());
        for (body, one) in entries("bodies") {
            volume_mm3 += one["volume_mm3"].as_f64().unwrap_or(0.0);
            things.push(Thing {
                item: None,
                body: Some(body.clone()),
                kind: Kind::Body,
                boxes: boxed(one),
                tool: None,
            });
        }
        for (feature, one) in entries("standard_parts") {
            let component = made_by(feature).is_some_and(|one| one["type"] == "component");
            for item in items_of(feature, one, component) {
                let placed = placed_by(&item);
                let kind = match made_by(placed).and_then(|one| one["kind"].as_str()) {
                    Some("screw") => Kind::Screw,
                    Some("heat_insert") => Kind::Insert,
                    _ => Kind::Loose,
                };
                let axis = axis_of(one, &item);
                lines.count(axis.map(|(_, way)| way), 1000);
                things.push(Thing {
                    kind,
                    boxes: boxed(one),
                    tool: tools
                        .get(placed)
                        .and_then(|bars| Tool::of(one, &item, bars)),
                    item: Some(item),
                    body: None,
                });
            }
        }
        for (_, one) in entries("bodies") {
            for frame in frames(one).map(|(_, frame)| frame) {
                lines.count(frame.get("direction").and_then(point), 1);
            }
        }
        let mut call = solid.call.clone();
        if let Some(fields) = call.as_object_mut() {
            fields.insert("tools".into(), Value::Object(tools));
        }
        Self {
            things,
            volume_mm3,
            lines: lines.most(),
            call,
        }
    }
}

impl Tool {
    /// The room for the round `bars` out of the top of `item`, which `one`
    /// describes with the rest of its feature.
    fn of(one: &Value, item: &str, bars: &Value) -> Option<Self> {
        let (from, out) = axis_of(one, item)?;
        let most = |name: &str| {
            let sizes = bars.as_array().into_iter().flatten();
            sizes
                .filter_map(|bar| bar[name].as_f64())
                .fold(0.0, f64::max)
        };
        Some(Self {
            from,
            out,
            d_mm: most("d_mm"),
            length_mm: most("length_mm"),
        })
    }

    /// The box around it, for a part that stands at `pose`.
    fn around(&self, pose: &Pose) -> Corners {
        let from = pose.apply(self.from);
        let out = turned(pose, self.out);
        let to: [f64; 3] = std::array::from_fn(|i| from[i] + out[i] * self.length_mm);
        let r = self.d_mm / 2.0;
        (
            std::array::from_fn(|i| from[i].min(to[i]) - r),
            std::array::from_fn(|i| from[i].max(to[i]) + r),
        )
    }
}

/// The features of `part` that hold a battery.
pub(super) fn batteries_in(state: &ProjectState, part: &str) -> Vec<String> {
    let features = state.part(part).and_then(|graph| graph.get("features"));
    let features = features.and_then(Value::as_array).into_iter().flatten();
    features
        .filter(|one| one["type"] == "component" && one["suppressed"] != true)
        .filter(|one| {
            let id = one["component"].as_str().unwrap_or_default();
            let spec = state.component(id).map(|spec| component::pinned(id, spec));
            matches!(spec, Some(Ok(spec)) if spec.category == Category::Battery)
        })
        .filter_map(|one| one["id"].as_str().map(str::to_string))
        .collect()
}

/// Each named face of `one` that lies on a plane or an axis.
fn frames(one: &Value) -> impl Iterator<Item = (&String, &Value)> {
    let all = one.get("frames").and_then(Value::as_object);
    all.into_iter().flatten()
}

/// The bought parts `one` describes, which `feature` placed, as the worker
/// calls them: `screws[a]` of the face `screws[a].top`. A component is one.
fn items_of(feature: &str, one: &Value, component: bool) -> BTreeSet<String> {
    let names = one.get("names").and_then(Value::as_object);
    let mut items: BTreeSet<String> = names
        .into_iter()
        .flat_map(Map::keys)
        .filter(|_| !component)
        .filter_map(|name| Some(name.split_once('.')?.0.to_string()))
        .collect();
    if items.is_empty() {
        items.insert(feature.to_string());
    }
    items
}

/// The feature that places the bought part `item`: `screws` for `screws[a]`
/// and for its copy `row[c1]/screws[a]`.
fn placed_by(item: &str) -> &str {
    let own = item.rsplit('/').next().unwrap_or(item);
    super::feature_of(own)
}

/// Where the axis of the bought part `item` leaves its top, and the way out
/// of it. One without a top gives a point on its axis.
fn axis_of(one: &Value, item: &str) -> Option<([f64; 3], [f64; 3])> {
    let own = |(name, _): &(&String, &Value)| {
        name.strip_prefix(item)
            .is_some_and(|face| face.starts_with('.'))
    };
    let placed =
        |frame: &Value| Some((point(frame.get("point")?)?, point(frame.get("direction")?)?));
    let axis = frames(one)
        .filter(own)
        .find(|(_, frame)| frame["kind"] == "axis")
        .and_then(|(_, frame)| placed(frame))?;
    let top = frames(one)
        .filter(own)
        .find(|(name, frame)| name.ends_with(".top") && frame["kind"] == "plane")
        .and_then(|(_, frame)| placed(frame));
    let Some((level, out)) = top else {
        return Some(axis);
    };
    let height: f64 = (0..3).map(|i| (level[i] - axis.0[i]) * out[i]).sum();
    Some((
        std::array::from_fn(|i| axis.0[i] + out[i] * height + 0.0),
        out,
    ))
}

/// The lines a part's faces and axes run along, and how often.
#[derive(Default)]
struct Lines(Vec<([f64; 3], usize)>);

impl Lines {
    fn count(&mut self, way: Option<[f64; 3]>, weight: usize) {
        let Some(way) = way.map(one_sided) else {
            return;
        };
        match self.0.iter_mut().find(|(line, _)| same(line, &way)) {
            Some((_, count)) => *count += weight,
            None => self.0.push((way, weight)),
        }
    }

    /// The part's own axes, then the lines most of its faces have.
    fn most(mut self) -> Vec<[f64; 3]> {
        // The order they came in decides between equals, and it is the same
        // for the same part.
        self.0.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let mut out = vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        for (line, _) in self.0 {
            if out.len() < OWN_LINES && !out.iter().any(|known| same(known, &line)) {
                out.push(line);
            }
        }
        out
    }
}

fn same(a: &[f64; 3], b: &[f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= SAME_WAY)
}

/// `way` or its reverse, whichever goes up its first axis.
fn one_sided(way: [f64; 3]) -> [f64; 3] {
    let first = way.iter().find(|c| c.abs() > SAME_WAY);
    if first.is_some_and(|c| *c < 0.0) {
        way.map(|c| 0.0 - c)
    } else {
        way
    }
}

/// The direction `way` of a part that stands at `pose`, in the project.
fn turned(pose: &Pose, way: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|j| pose.rotation[i][j] * way[j]).sum::<f64>() + 0.0)
}

/// The direction `way` of the project as seen from a part at `pose`, without
/// what the arithmetic left over.
fn seen_by(pose: &Pose, way: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| {
        let along: f64 = (0..3).map(|j| pose.rotation[j][i] * way[j]).sum();
        (along * TURN_STEPS).round() / TURN_STEPS + 0.0
    })
}

/// The assembly, with what the worker said of it.
struct Look<'a> {
    standing: &'a [Standing],
    taken: Vec<&'a Taken>,
    /// The number of the first thing at each place.
    first: Vec<usize>,
    ways: Vec<[f64; 3]>,
    /// Two things that are in each other already.
    overlaps: BTreeSet<(usize, usize)>,
    answers: &'a mut Answers<Seen>,
    trouble: &'a Trouble,
    open: Vec<Ask>,
    /// The key of every question this took, open or not.
    asked: BTreeSet<String>,
    /// Why two places could not be looked at.
    failed: BTreeMap<(usize, usize), String>,
}

impl<'a> Look<'a> {
    fn at(
        standing: &'a [Standing],
        taken: &'a BTreeMap<&str, Taken>,
        overlaps: &[(&Side, &Side)],
        answers: &'a mut Answers<Seen>,
        trouble: &'a Trouble,
    ) -> Self {
        let taken: Vec<&Taken> = (standing.iter())
            .filter_map(|at| taken.get(at.solid.as_str()))
            .collect();
        let mut first = Vec::new();
        let mut count = 0;
        for one in &taken {
            first.push(count);
            count += one.things.len();
        }
        let mut look = Self {
            standing,
            taken,
            first,
            ways: COMMON.to_vec(),
            overlaps: BTreeSet::new(),
            answers,
            trouble,
            open: Vec::new(),
            asked: BTreeSet::new(),
            failed: BTreeMap::new(),
        };
        for (a, b) in overlaps {
            // What is so inside a part is so at each of its places.
            let inside = a.place == b.place;
            for p in 0..standing.len() {
                let of = |side: &Side| {
                    if inside {
                        let part = &look.standing[p].solid;
                        let at = standing.iter().find(|at| at.place == side.place)?;
                        (at.solid == *part).then_some(p)
                    } else {
                        standing.iter().position(|at| at.place == side.place)
                    }
                };
                let number = |side: &Side| look.number(of(side)?, &side.item, &side.body);
                if let Some((a, b)) = number(a).zip(number(b)) {
                    look.overlaps.extend([(a, b), (b, a)]);
                }
            }
        }
        look
    }

    /// The number of a thing at the place `p`.
    fn number(&self, p: usize, item: &Option<String>, body: &Option<String>) -> Option<usize> {
        let things = &self.taken.get(p)?.things;
        let nth = (things.iter()).position(|one| one.item == *item && one.body == *body)?;
        Some(self.first[p] + nth)
    }

    /// The place of the thing `item`, and the thing.
    fn thing(&self, item: usize) -> (usize, &'a Thing) {
        let place = self.first.partition_point(|first| *first <= item) - 1;
        (place, &self.taken[place].things[item - self.first[place]])
    }

    fn items(&self) -> Vec<Item> {
        let of = |(place, one): (usize, &&Taken)| -> Vec<Item> {
            let kinds = one.things.iter().map(|thing| thing.kind);
            kinds.map(|kind| Item { place, kind }).collect()
        };
        self.taken.iter().enumerate().flat_map(of).collect()
    }

    /// The places, each with the ways its part suggests, which get their
    /// numbers here.
    fn places(&mut self) -> Vec<Place> {
        let mut parts: Vec<&str> = Vec::new();
        let mut places = Vec::new();
        for (at, taken) in self.standing.iter().zip(&self.taken) {
            let part = (parts.iter().position(|part| *part == at.solid)).unwrap_or(parts.len());
            if part == parts.len() {
                parts.push(&at.solid);
            }
            let mut own = Vec::new();
            for line in &taken.lines {
                let way = turned(&at.pose, *line);
                for way in [way, way.map(|c| 0.0 - c)] {
                    let known = self.ways.iter().position(|known| same(known, &way));
                    own.push(known.unwrap_or(self.ways.len()));
                    if known.is_none() {
                        self.ways.push(way);
                    }
                }
            }
            places.push(Place {
                part,
                size: taken.volume_mm3,
                ways: own,
            });
        }
        places
    }

    /// The boxes of everything at the place `p`.
    fn boxes(&self, p: usize) -> Vec<Corners> {
        let pose = &self.standing[p].pose;
        let things = self.taken[p].things.iter();
        things
            .flat_map(|one| &one.boxes)
            .map(|(min, max)| pose.box_of(*min, *max))
            .collect()
    }

    /// Whether something at `p` covers something at `q`, seen along `way`.
    fn covers(&self, way: [f64; 3], p: usize, q: usize) -> bool {
        // Two directions across the way, along the project's axes where they
        // can.
        let least = (0..3).min_by(|i, j| way[*i].abs().total_cmp(&way[*j].abs()));
        let mut u = [0.0; 3];
        u[least.unwrap_or(0)] = 1.0;
        let share: f64 = (0..3).map(|i| u[i] * way[i]).sum();
        let u: [f64; 3] = std::array::from_fn(|i| u[i] - share * way[i]);
        let long = u.iter().map(|c| c * c).sum::<f64>().sqrt();
        let u = u.map(|c| c / long);
        let v: [f64; 3] = std::array::from_fn(|i| {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            way[j] * u[k] - way[k] * u[j]
        });
        let spans = |p: usize| -> Vec<[(f64, f64); 2]> {
            let pose = &self.standing[p].pose;
            let boxes = self.taken[p].things.iter().flat_map(|one| &one.boxes);
            let span = |(min, max): &Corners, across: [f64; 3]| {
                let own = seen_by(pose, across);
                let start: f64 = (0..3).map(|i| pose.move_mm[i] * across[i]).sum();
                let ends = (0..3).map(|i| (own[i] * min[i], own[i] * max[i]));
                ends.fold((start, start), |(low, high), (a, b)| {
                    (low + a.min(b), high + a.max(b))
                })
            };
            boxes.map(|b| [span(b, u), span(b, v)]).collect()
        };
        let (ones, others) = (spans(p), spans(q));
        ones.iter().any(|one| {
            others.iter().any(|other| {
                (one.iter().zip(other)).all(|(a, b)| a.1.min(b.1) - a.0.max(b.0) > COVERS_MM)
            })
        })
    }

    /// Whether a tool or a screw at `p` comes near anything at `q`.
    fn fastens(&self, p: usize, q: usize) -> bool {
        let pose = &self.standing[p].pose;
        let mut rooms = Vec::new();
        for one in &self.taken[p].things {
            // An insert goes in before another part is there.
            if one.kind == Kind::Screw {
                rooms.extend(one.boxes.iter().map(|(min, max)| pose.box_of(*min, *max)));
                rooms.extend(one.tool.iter().map(|tool| tool.around(pose)));
            }
        }
        !rooms.is_empty() && near(&rooms, &self.boxes(q), 0.0)
    }

    /// The question about the places `p` and `q`, or about `p` alone when
    /// they are one.
    fn ask(&self, p: usize, q: usize, along: Option<[f64; 3]>) -> Ask {
        let (one, other) = (&self.standing[p], &self.standing[q]);
        let b = (p != q).then(|| {
            let at = settled(&other.pose.seen_from(&one.pose));
            (other.solid.clone(), at)
        });
        Ask {
            key: json!([one.solid, b, along]).to_string(),
            a: one.solid.clone(),
            b,
            along,
        }
    }

    /// What the worker said to `ask`: None when it was not asked yet. What it
    /// could not look at is noted, and nothing is in the way there.
    fn said(&mut self, ask: Ask, p: usize, q: usize) -> Option<Option<Seen>> {
        self.asked.insert(ask.key.clone());
        let said = match self.answers.get(&ask.key) {
            None => {
                let Some(err) = self.trouble.at(&ask.key) else {
                    self.open.push(ask);
                    return None;
                };
                self.failed.insert((p, q), err.message.clone());
                None
            }
            Some(Ok(seen)) => {
                if let Some(why) = seen.failed() {
                    self.failed.insert((p, q), why.to_string());
                }
                Some(seen)
            }
            Some(Err(failed)) => {
                self.failed.insert((p, q), failed.err.message.clone());
                None
            }
        };
        Some(said)
    }

    /// The batteries among the bought components, by number (F-406).
    fn batteries(&self, state: &ProjectState) -> Vec<usize> {
        let at = self.standing.iter().enumerate();
        at.flat_map(|(p, at)| {
            let part = state.placement(&at.place).map(|at| at.part.as_str());
            let own = part.into_iter().flat_map(|part| batteries_in(state, part));
            own.filter_map(move |feature| self.number(p, &Some(feature), &None))
        })
        .collect()
    }

    /// What became of each of the `batteries`.
    fn come_out(
        &self,
        batteries: &[usize],
        alone: &[apart::Alone],
        solids: &BTreeMap<String, Arc<Solid>>,
    ) -> Vec<ComesOut> {
        let each = batteries.iter().zip(alone);
        each.map(|(item, alone)| ComesOut {
            what: self.side(*item, solids),
            way: alone.way.map(|way| self.ways[way]),
            by: alone.by.iter().map(|by| self.side(*by, solids)).collect(),
        })
        .collect()
    }

    fn at_place(&self, place: usize, solids: &BTreeMap<String, Arc<Solid>>) -> AtPlace {
        let standing = &self.standing[place];
        AtPlace {
            place: standing.place.clone(),
            part: solids[&standing.solid].part.clone(),
        }
    }

    /// The thing `item` in the words of the project.
    fn side(&self, item: usize, solids: &BTreeMap<String, Arc<Solid>>) -> Side {
        let (place, thing) = self.thing(item);
        let AtPlace { place, part } = self.at_place(place, solids);
        Side {
            place,
            part,
            item: thing.item.clone(),
            body: thing.body.clone(),
            faces: Vec::new(),
        }
    }

    /// What the search came to, in the words of the project.
    fn order(&self, out: &Apart, solids: &BTreeMap<String, Arc<Solid>>) -> AssemblyOrder {
        let at = |place: usize| self.at_place(place, solids);
        let side = |item: usize| self.side(item, solids);
        let findings = out.findings.iter().map(|found| {
            let (kind, what) = match found.stuck {
                Stuck::Insert(item) => (NoWay::Insert, side(item)),
                Stuck::Screw(item) => (NoWay::Screw, side(item)),
                Stuck::Item(item) => (NoWay::Bought, side(item)),
                Stuck::Place(place) => {
                    let AtPlace { place, part } = at(place);
                    let whole = Side {
                        place,
                        part,
                        item: None,
                        body: None,
                        faces: Vec::new(),
                    };
                    (NoWay::Part, whole)
                }
            };
            let tool = match found.stuck {
                Stuck::Insert(item) | Stuck::Screw(item) => {
                    let (place, thing) = self.thing(item);
                    (thing.tool.as_ref().zip(found.blocked)).map(|(tool, blocked)| ToolWay {
                        from_mm: self.standing[place].pose.apply(tool.from),
                        at_mm: blocked.at_mm,
                        free_mm: blocked.free_mm,
                        needs_mm: tool.length_mm,
                    })
                }
                Stuck::Item(_) | Stuck::Place(_) => None,
            };
            Unreachable {
                kind,
                what,
                by: found.by.iter().map(|by| side(*by)).collect(),
                way: found.way.map(|way| self.ways[way]),
                tool,
            }
        });
        let steps = out.steps.iter().map(|step| match step {
            Step::Screws(screws) => OrderStep::Screws {
                screws: screws.iter().map(|screw| side(*screw)).collect(),
            },
            Step::Places(places, way) => OrderStep::Parts {
                parts: places.iter().map(|place| at(*place)).collect(),
                way: self.ways[*way],
            },
            Step::Item(item, way) => OrderStep::Bought {
                item: side(*item),
                way: self.ways[*way],
            },
        });
        let count = |kind: Kind| {
            let things = self.taken.iter().flat_map(|one| &one.things);
            things.filter(|thing| thing.kind == kind).count()
        };
        AssemblyOrder {
            findings: findings.collect(),
            steps: steps.collect(),
            screw_count: count(Kind::Screw),
            insert_count: count(Kind::Insert),
            // A part without a body or a bought part is nothing to put in.
            part_count: (self.taken.iter())
                .filter(|one| !one.things.is_empty())
                .count(),
            ..AssemblyOrder::default()
        }
    }

    /// The places that could not be looked at, and why.
    fn not_seen(&self) -> impl Iterator<Item = NotCompared> {
        self.failed.iter().map(|((p, q), why)| {
            let mut places = vec![
                self.standing[*p].place.clone(),
                self.standing[*q].place.clone(),
            ];
            places.dedup();
            NotCompared {
                places,
                message: why.clone(),
            }
        })
    }
}

/// Why an answer is of no use that names what the rebuild did not.
const UNKNOWN: &str = "the geometry worker names a thing the part does not have";

impl Ways for Look<'_> {
    fn stops(&mut self, way: usize, p: usize, q: usize) -> Option<Vec<(usize, usize)>> {
        let alone = p == q;
        if (alone && self.taken[p].things.len() < 2)
            || (!alone && !self.covers(self.ways[way], p, q))
        {
            return Some(Vec::new());
        }
        // What stops the one on its way is stopped by it on the way back, so
        // one question is enough for both.
        let seen = seen_by(&self.standing[p].pose, self.ways[way]);
        let along = one_sided(seen);
        let back = !same(&along, &seen);
        let ask = self.ask(p, q, Some(along));
        let Some(Seen::Along { found, .. }) = self.said(ask, p, q)? else {
            return Some(Vec::new());
        };
        let mut out = Vec::new();
        for one in found {
            let ends =
                (self.number(p, &one.a, &one.a_body)).zip(self.number(q, &one.b, &one.b_body));
            let Some((a, b)) = ends else {
                self.failed.insert((p, q), UNKNOWN.into());
                continue;
            };
            // A component of several solids is one thing.
            if a == b || self.overlaps.contains(&(a, b)) {
                continue;
            }
            let (stops_a, stops_b) = if back {
                (one.stops_b, one.stops_a)
            } else {
                (one.stops_a, one.stops_b)
            };
            out.extend(stops_a.then_some((a, b)));
            out.extend(stops_b.then_some((b, a)));
        }
        Some(out)
    }

    fn fastened(&mut self, p: usize, q: usize) -> Option<Fastened> {
        let asks = if p == q {
            self.taken[p].things.iter().any(|one| one.tool.is_some())
        } else {
            self.fastens(p, q) || self.fastens(q, p)
        };
        if !asks {
            return Some(Fastened::default());
        }
        let ask = self.ask(p, q, None);
        let Some(Seen::Tools { reach, holds, .. }) = self.said(ask, p, q)? else {
            return Some(Fastened::default());
        };
        let mut out = Fastened::default();
        let pose = &self.standing[p].pose;
        for one in reach {
            let mut blocked = one.blocked;
            blocked.at_mm = pose.apply(blocked.at_mm);
            match self.ends(p, q, one.of, one.item, &one.by, &one.by_body) {
                Some((tool, by)) if !self.overlaps.contains(&(tool, by)) => {
                    out.reach.push((tool, by, blocked));
                }
                Some(_) => {}
                None => {
                    self.failed.insert((p, q), UNKNOWN.into());
                }
            }
        }
        for one in holds {
            match self.ends(p, q, one.of, one.item, &one.by, &one.by_body) {
                Some(ends) => out.holds.push(ends),
                None => {
                    self.failed.insert((p, q), UNKNOWN.into());
                }
            }
        }
        Some(out)
    }
}

impl Look<'_> {
    /// The number of the bought part `item` of the one place, and that of
    /// what it meets, which is at the other or in the same part.
    fn ends(
        &self,
        p: usize,
        q: usize,
        of: apart::Of,
        item: String,
        by: &Option<String>,
        by_body: &Option<String>,
    ) -> Option<(usize, usize)> {
        let (own, other) = match of {
            apart::Of::A => (p, q),
            apart::Of::B => (q, p),
        };
        self.number(own, &Some(item), &None)
            .zip(self.number(other, by, by_body))
    }
}
