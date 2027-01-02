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
//! - **Once for an assembly.** The search stands still while it waits for
//!   answers and goes on with them. It never starts anew for the same parts
//!   at the same places: a car of a hundred parts waits hundreds of times.
//!
//! Nothing here changes the model or holds a commit (AD-17).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use acw_checks::apart::{self, Apart, Fastened, Item, Kind, Known, Place, Seen, Step, Stuck, Ways};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::component;
use acw_rules::component::Category;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::answers::Answers;
use super::collisions::{
    Meets, NotCompared, Side, Solid, Standing, TURN_STEPS, Wanted, near, settled,
};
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
    /// The assemblies looked at last, the newest first.
    looks: Vec<Looking>,
}

/// How many assemblies are remembered: the one of the project, and the one
/// before the change that is being looked at (`crate::apart::of_build`).
const LOOKS: usize = 2;

/// An assembly, and how far it is taken apart.
struct Looking {
    assembly: Assembly,
    known: Known,
    /// The questions the search waits for.
    open: Vec<Ask>,
    /// The key of every question this took, open or not.
    asked: BTreeSet<String>,
    /// Why two places could not be looked at.
    failed: BTreeMap<(usize, usize), String>,
    order: AssemblyOrder,
}

/// The parts at their places, as the search takes them. All of it follows
/// from `key`.
struct Assembly {
    key: String,
    standing: Vec<Standing>,
    solids: BTreeMap<String, Arc<Solid>>,
    /// What stands at each place.
    taken: Vec<Arc<Taken>>,
    /// The number of the first thing at each place.
    first: Vec<usize>,
    items: Vec<Item>,
    places: Vec<Place>,
    ways: Vec<[f64; 3]>,
    /// Two things that are in each other already.
    overlaps: BTreeSet<(usize, usize)>,
    /// The batteries among the bought components, by number (F-406).
    batteries: Vec<usize>,
    not_looked_at: Vec<NotCompared>,
    left_out: BTreeSet<String>,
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

    fn is_empty(&self) -> bool {
        self.of.is_empty() && self.rest.is_none()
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
        match self.looking(state, left_out) {
            Err(waits) => *waits,
            Ok(mut looking) => {
                self.look_on(&mut looking, &Trouble::default());
                let order = looking.order.clone();
                self.apart.remember(looking);
                order
            }
        }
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
        let mut order = match self.looking(state, &left_out) {
            Err(waits) => *waits,
            Ok(looking) => self.look_through(looking),
        };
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

    /// Takes the assembly apart to the end, with what the worker says now.
    fn look_through(&mut self, mut looking: Looking) -> AssemblyOrder {
        let mut trouble = Trouble::default();
        loop {
            self.look_on(&mut looking, &trouble);
            let Some((_, question, call)) = self.next_asks(&looking) else {
                break;
            };
            let answer = self.geometry.apart(&call);
            // What failed for several is asked again one by one.
            if let Err(err) = self.keep_apart(&question, answer, false)
                && let [key] = question.keys.as_slice()
            {
                trouble.with(key, err);
            }
        }
        let order = looking.order.clone();
        // The trouble is this caller's alone, and so is what came of it.
        if trouble.is_empty() {
            self.apart.remember(looking);
        }
        order
    }

    /// What the worker is to be asked next about it. None when nothing is
    /// open, also while a rebuild or the collisions are waited for.
    pub fn assembly_question(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> Option<super::Question> {
        let mut looking = self.looking(state, left_out).ok()?;
        self.look_on(&mut looking, &Trouble::default());
        let next = self.next_asks(&looking);
        self.apart.remember(looking);
        let (part, question, call) = next?;
        Some(super::Question::apart(&part, question, call))
    }

    /// The next questions that are open in `looking`, with the part the first
    /// is about, and the call that asks them.
    fn next_asks(&self, looking: &Looking) -> Option<(String, ApartQuestion, Value)> {
        let batch = (self.apart.answers).batch(&looking.open, |ask| ask.key.as_str(), BATCH);
        let assembly = &looking.assembly;
        let first = batch.first()?;
        let mut parts = Map::new();
        for ask in &batch {
            for digest in [Some(&ask.a), ask.b.as_ref().map(|(digest, _)| digest)]
                .into_iter()
                .flatten()
            {
                if let Some(taken) = assembly.part(digest) {
                    parts.insert(digest.clone(), taken.call.clone());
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
        let part = assembly.solids.get(&first.a)?.part.clone();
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
        let answers = &self.apart.answers;
        question.keys.iter().any(|key| !answers.has(key))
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
        self.apart.answers.keep(&question.keys, seen, keep_trouble)
    }

    /// The assembly of `state`, and how far it is taken apart already. While
    /// a rebuild or the collisions are waited for, the order that says so.
    fn looking(
        &mut self,
        state: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> Result<Looking, Box<AssemblyOrder>> {
        let collisions = self.collisions(state, state.clearance_mm(), None, false);
        let wanted = self.wanted_pairs(state, None, None, Run::Kept);
        if collisions.waiting_count > 0 || !wanted.waiting_parts.is_subset(left_out) {
            return Err(Box::new(AssemblyOrder {
                not_looked_at: wanted.not_compared,
                waits: true,
                ..AssemblyOrder::default()
            }));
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
        let batteries: Vec<(&str, String)> = (wanted.standing.iter())
            .flat_map(|at| {
                let part = state.placement(&at.place).map(|at| at.part.as_str());
                let own = part.into_iter().flat_map(|part| batteries_in(state, part));
                own.map(|feature| (at.place.as_str(), feature))
            })
            .collect();
        let key = json!([
            stands,
            apart,
            batteries,
            wanted.not_compared,
            wanted.waiting_parts
        ])
        .to_string();
        let looks = &mut self.apart.looks;
        if let Some(n) = looks.iter().position(|look| look.assembly.key == key) {
            return Ok(looks.remove(n));
        }
        let batteries = batteries
            .into_iter()
            .map(|(place, feature)| (place.to_string(), feature))
            .collect();
        let assembly = Assembly::of(key, wanted, &overlaps, batteries);
        Ok(Looking::new(assembly))
    }

    /// Goes on with what the worker said since. What it had `trouble` with is
    /// not asked again.
    fn look_on(&mut self, looking: &mut Looking, trouble: &Trouble) {
        if !looking.order.waits {
            return;
        }
        let answers = &mut self.apart.answers;
        (looking.open).retain(|ask| !answers.has(&ask.key) && trouble.at(&ask.key).is_none());
        // It gets no further before the last of them is there.
        if looking.open.is_empty() {
            looking.search(answers, trouble);
            answers.make_room(looking.asked.len());
        }
        if looking.order.waits {
            looking.order.open_count = looking.open.len();
        }
    }
}

impl Dismantling {
    fn remember(&mut self, looking: Looking) {
        self.looks.insert(0, looking);
        self.looks.truncate(LOOKS);
    }
}

impl Looking {
    fn new(assembly: Assembly) -> Self {
        Self {
            order: AssemblyOrder {
                not_looked_at: assembly.not_looked_at.clone(),
                left_out: assembly.left_out.clone(),
                waits: true,
                ..AssemblyOrder::default()
            },
            assembly,
            known: Known::default(),
            open: Vec::new(),
            asked: BTreeSet::new(),
            failed: BTreeMap::new(),
        }
    }

    /// Takes the assembly apart as far as the answers go.
    fn search(&mut self, answers: &mut Answers<Seen>, trouble: &Trouble) {
        let Self {
            assembly,
            known,
            open,
            asked,
            failed,
            order,
        } = self;
        let mut look = Look {
            at: assembly,
            answers,
            trouble,
            open,
            asked,
            failed,
            seen_along: None,
        };
        let (items, places) = (&assembly.items, &assembly.places);
        let out = apart::take_apart(items, places, COMMON.len(), &mut look, known);
        let alone: Result<Vec<_>, _> = (assembly.batteries.iter())
            .map(|item| apart::out_alone(*item, items, places, COMMON.len(), &mut look, known))
            .collect();
        if let Ok((out, alone)) = out.and_then(|out| Ok((out, alone?))) {
            *order = assembly.order(&out, &alone);
            order.not_looked_at.extend(assembly.not_seen(failed));
        }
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

impl Assembly {
    /// The parts that `wanted` found, with the things of each that are in
    /// each other, and the batteries by place and feature.
    fn of(
        key: String,
        wanted: Wanted,
        overlaps: &[(&Side, &Side)],
        batteries: Vec<(String, String)>,
    ) -> Self {
        let parts: BTreeMap<&String, Arc<Taken>> = (wanted.solids.iter())
            .map(|(digest, solid)| (digest, Arc::new(Taken::of(solid))))
            .collect();
        let taken: Vec<Arc<Taken>> = (wanted.standing.iter())
            .map(|at| parts[&at.solid].clone())
            .collect();
        let mut out = Self {
            key,
            first: Vec::new(),
            items: Vec::new(),
            places: Vec::new(),
            ways: COMMON.to_vec(),
            overlaps: BTreeSet::new(),
            batteries: Vec::new(),
            not_looked_at: wanted.not_compared,
            left_out: wanted.waiting_parts,
            standing: wanted.standing,
            taken,
            solids: wanted.solids,
        };
        for (place, one) in out.taken.iter().enumerate() {
            out.first.push(out.items.len());
            let kinds = one.things.iter().map(|thing| thing.kind);
            out.items.extend(kinds.map(|kind| Item { place, kind }));
        }
        out.number_ways();
        let at: BTreeMap<&str, usize> = (out.standing.iter().enumerate())
            .map(|(p, at)| (at.place.as_str(), p))
            .collect();
        for (a, b) in overlaps {
            let Some((p, q)) =
                (at.get(a.place.as_str()).copied()).zip(at.get(b.place.as_str()).copied())
            else {
                continue;
            };
            // What is so inside a part is so at each of its places.
            let all: Vec<(usize, usize)> = if p == q {
                let solid = &out.standing[p].solid;
                let every = 0..out.standing.len();
                every
                    .filter(|p| out.standing[*p].solid == *solid)
                    .map(|p| (p, p))
                    .collect()
            } else {
                vec![(p, q)]
            };
            for (p, q) in all {
                let ends = out
                    .number(p, &a.item, &a.body)
                    .zip(out.number(q, &b.item, &b.body));
                if let Some((a, b)) = ends {
                    out.overlaps.extend([(a, b), (b, a)]);
                }
            }
        }
        out.batteries = batteries
            .into_iter()
            .filter_map(|(place, feature)| {
                out.number(*at.get(place.as_str())?, &Some(feature), &None)
            })
            .collect();
        out
    }

    /// The places, each with the ways its part suggests, which get their
    /// numbers here.
    fn number_ways(&mut self) {
        let mut parts: Vec<&str> = Vec::new();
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
            self.places.push(Place {
                part,
                size: taken.volume_mm3,
                ways: own,
            });
        }
    }

    /// The part with the shape `digest`.
    fn part(&self, digest: &str) -> Option<&Taken> {
        let p = self.standing.iter().position(|at| at.solid == *digest)?;
        Some(&self.taken[p])
    }

    /// The number of a thing at the place `p`.
    fn number(&self, p: usize, item: &Option<String>, body: &Option<String>) -> Option<usize> {
        let things = &self.taken.get(p)?.things;
        let nth = (things.iter()).position(|one| one.item == *item && one.body == *body)?;
        Some(self.first[p] + nth)
    }

    /// The place of the thing `item`, and the thing.
    fn thing(&self, item: usize) -> (usize, &Thing) {
        let place = self.first.partition_point(|first| *first <= item) - 1;
        (place, &self.taken[place].things[item - self.first[place]])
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

    /// How wide everything at each place is across `way`.
    fn across(&self, way: [f64; 3]) -> Vec<Across> {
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
        let places = self.standing.iter().zip(&self.taken);
        places
            .map(|(at, taken)| {
                let own = [u, v].map(|across| {
                    let start: f64 = (0..3).map(|i| at.pose.move_mm[i] * across[i]).sum();
                    (start, seen_by(&at.pose, across))
                });
                let boxes = taken.things.iter().flat_map(|one| &one.boxes);
                Across::of(boxes.map(|(min, max)| {
                    own.map(|(start, own)| {
                        let ends = (0..3).map(|i| (own[i] * min[i], own[i] * max[i]));
                        ends.fold((start, start), |(low, high), (a, b)| {
                            (low + a.min(b), high + a.max(b))
                        })
                    })
                }))
            })
            .collect()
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

    /// What became of each battery.
    fn come_out(&self, alone: &[apart::Alone]) -> Vec<ComesOut> {
        let each = self.batteries.iter().zip(alone);
        each.map(|(item, alone)| ComesOut {
            what: self.side(*item),
            way: alone.way.map(|way| self.ways[way]),
            by: alone.by.iter().map(|by| self.side(*by)).collect(),
        })
        .collect()
    }

    fn at_place(&self, place: usize) -> AtPlace {
        let standing = &self.standing[place];
        AtPlace {
            place: standing.place.clone(),
            part: self.solids[&standing.solid].part.clone(),
        }
    }

    /// The thing `item` in the words of the project.
    fn side(&self, item: usize) -> Side {
        let (place, thing) = self.thing(item);
        let AtPlace { place, part } = self.at_place(place);
        Side {
            place,
            part,
            item: thing.item.clone(),
            body: thing.body.clone(),
            faces: Vec::new(),
        }
    }

    /// What the search came to, in the words of the project.
    fn order(&self, out: &Apart, alone: &[apart::Alone]) -> AssemblyOrder {
        let at = |place: usize| self.at_place(place);
        let side = |item: usize| self.side(item);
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
            batteries: self.come_out(alone),
            not_looked_at: self.not_looked_at.clone(),
            left_out: self.left_out.clone(),
            waits: false,
            open_count: 0,
        }
    }

    /// The places that could not be looked at, and why.
    fn not_seen(
        &self,
        failed: &BTreeMap<(usize, usize), String>,
    ) -> impl Iterator<Item = NotCompared> {
        failed.iter().map(|((p, q), why)| {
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

/// From where to where something reaches, in two directions across a way.
type Span = [(f64, f64); 2];

/// How wide what stands at a place is across a way: each box, and all of
/// them together.
struct Across {
    boxes: Vec<Span>,
    whole: Option<Span>,
}

impl Across {
    fn of(boxes: impl Iterator<Item = Span>) -> Self {
        let boxes: Vec<Span> = boxes.collect();
        let whole = boxes
            .iter()
            .copied()
            .reduce(|a, b| std::array::from_fn(|i| (a[i].0.min(b[i].0), a[i].1.max(b[i].1))));
        Self { boxes, whole }
    }

    /// Whether something of this covers something of `other`, seen along the
    /// way.
    fn covers(&self, other: &Self) -> bool {
        let over = |one: &Span, other: &Span| {
            (one.iter().zip(other)).all(|(a, b)| a.1.min(b.1) - a.0.max(b.0) > COVERS_MM)
        };
        let whole = self.whole.zip(other.whole);
        whole.is_some_and(|(one, all)| {
            let near = |one: &&Span| over(one, &all);
            over(&one, &all)
                && (self.boxes.iter().filter(near))
                    .any(|one| other.boxes.iter().any(|other| over(one, other)))
        })
    }
}

/// The assembly, with what the worker said of it.
struct Look<'a> {
    at: &'a Assembly,
    answers: &'a mut Answers<Seen>,
    trouble: &'a Trouble,
    open: &'a mut Vec<Ask>,
    asked: &'a mut BTreeSet<String>,
    failed: &'a mut BTreeMap<(usize, usize), String>,
    /// What is how wide across the way asked about last.
    seen_along: Option<(usize, Vec<Across>)>,
}

impl Look<'_> {
    /// Whether something at `p` covers something at `q`, seen along `way`.
    fn covers(&mut self, way: usize, p: usize, q: usize) -> bool {
        let across = match self.seen_along.take() {
            Some((of, across)) if of == way => across,
            _ => self.at.across(self.at.ways[way]),
        };
        let (_, across) = self.seen_along.insert((way, across));
        across[p].covers(&across[q])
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
}

/// Why an answer is of no use that names what the rebuild did not.
const UNKNOWN: &str = "the geometry worker names a thing the part does not have";

impl Ways for Look<'_> {
    fn stops(&mut self, way: usize, p: usize, q: usize) -> Option<Vec<(usize, usize)>> {
        let alone = p == q;
        if (alone && self.at.taken[p].things.len() < 2) || (!alone && !self.covers(way, p, q)) {
            return Some(Vec::new());
        }
        // What stops the one on its way is stopped by it on the way back, so
        // one question is enough for both.
        let seen = seen_by(&self.at.standing[p].pose, self.at.ways[way]);
        let along = one_sided(seen);
        let back = !same(&along, &seen);
        let ask = self.at.ask(p, q, Some(along));
        let Some(Seen::Along { found, .. }) = self.said(ask, p, q)? else {
            return Some(Vec::new());
        };
        let mut out = Vec::new();
        for one in found {
            let ends = (self.at.number(p, &one.a, &one.a_body)).zip(self.at.number(
                q,
                &one.b,
                &one.b_body,
            ));
            let Some((a, b)) = ends else {
                self.failed.insert((p, q), UNKNOWN.into());
                continue;
            };
            // A component of several solids is one thing.
            if a == b || self.at.overlaps.contains(&(a, b)) {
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
            self.at.taken[p].things.iter().any(|one| one.tool.is_some())
        } else {
            self.at.fastens(p, q) || self.at.fastens(q, p)
        };
        if !asks {
            return Some(Fastened::default());
        }
        let ask = self.at.ask(p, q, None);
        let Some(Seen::Tools { reach, holds, .. }) = self.said(ask, p, q)? else {
            return Some(Fastened::default());
        };
        let mut out = Fastened::default();
        let pose = &self.at.standing[p].pose;
        for one in reach {
            let mut blocked = one.blocked;
            blocked.at_mm = pose.apply(blocked.at_mm);
            match self.ends(p, q, one.of, one.item, &one.by, &one.by_body) {
                Some((tool, by)) if !self.at.overlaps.contains(&(tool, by)) => {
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
        self.at
            .number(own, &Some(item), &None)
            .zip(self.at.number(other, by, by_body))
    }
}
