//! Which placed parts run into each other, or come too near (F-112;
//! architecture, "Collisions between placed parts").
//!
//! The parts stand where the skeleton puts them ([`Gate::places`]). Two of
//! them are compared by the geometry worker, once, and the answer is kept by
//! the two shapes, how the one stands to the other and the clearance asked
//! for:
//!
//! - **Boxes first.** Two parts whose boxes lie further apart than the
//!   clearance are never compared.
//! - **A change asks only about the pairs it can affect.** Every other pair
//!   finds its answer, also when both parts moved together, and so does every
//!   pair once the change is undone.
//! - **A part is also looked at by itself**, once for all its places: its
//!   bought parts against its body and against each other, such as a screw
//!   that is longer than its hole.
//! - **The room a component keeps free goes along with the question**
//!   (F-404), with the fits and not with the rebuild: another reach of a zone
//!   asks its pairs again and gives no part another version (AD-14).
//!
//! Nothing here changes the model or holds a commit (AD-17).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use acw_checks::collisions::{self, Compared, Counts, How, Met};
use acw_checks::spaces::{Free, Of, Remedy, remedy};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::rebuild::as_modeled;
use acw_print::Target;
use acw_rules::Material;
use acw_rules::component::{Category, Component, ZoneKind};
use acw_rules::filament::FilamentRules;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::checks::Failed;
use super::places::Placed;
use super::{Gate, Request, Run, is_imported, point};
use crate::error::{ErrorCode, ToolError};

/// Parts this near each other touch (mm), as the worker sees it
/// (`TOUCH_MM` in `workers/acw_geometry/collide.py`).
const TOUCH_MM: f64 = 0.01;

/// How many pairs one question asks about at most: few, so that the first
/// answers show soon, and one the model no longer asks ends soon.
const BATCH: usize = 16;

/// How exactly two parts stand to each other (mm, and a share of one): far
/// below what a kernel or a printer resolves. Two parts that moved together
/// then stand to each other as before, whatever the arithmetic left over.
const MOVE_STEPS: f64 = 1e6;
pub(super) const TURN_STEPS: f64 = 1e12;

/// One of two things that meet: a placed part's body, or a bought part in
/// it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Side {
    pub place: String,
    pub part: String,
    /// The bought part, such as `screws[a]`; none for the part's body.
    pub item: Option<String>,
    /// The body, by its id: a part may hold several, and each may be in the
    /// way of the other thing. None for a bought part.
    pub body: Option<String>,
    /// Its faces there, the one with the most to do with it first.
    pub faces: Vec<String>,
}

/// The shape of an overlap: a display mesh, and where it stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shape {
    pub mesh: String,
    pub pose: Pose,
}

/// How two things meet. Every point is in the project's space.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Meets {
    Overlap {
        /// How much they share in all, which may be several pieces.
        volume_mm3: f64,
        /// The length, width and height of the largest piece, the longest
        /// first, how deep the one is in the other there, and its middle.
        size_mm: [f64; 3],
        deep_mm: f64,
        at_mm: [f64; 3],
        shape: Option<Shape>,
        /// What would make room for a component that runs into a body, all
        /// the bodies it runs into taken together (F-407).
        remedy: Option<Remedy>,
    },
    /// The second thing lies in the room that the first, a component, keeps
    /// free (F-404).
    KeepOut {
        zone: ZoneKind,
        /// The zone by its place in the component's spec: two may be for the
        /// same thing, such as cables at both ends.
        number: usize,
        /// As for an overlap: what lies in the zone.
        volume_mm3: f64,
        size_mm: [f64; 3],
        deep_mm: f64,
        at_mm: [f64; 3],
        shape: Option<Shape>,
    },
    Close {
        gap_mm: f64,
        from_mm: [f64; 3],
        to_mm: [f64; 3],
    },
}

/// A place where the assembly does not go together as it should. The two
/// sides stand at one place when a part's own bought part is in its way:
/// then it is so at every place of the part.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Collision {
    pub a: Side,
    pub b: Side,
    #[serde(flatten)]
    pub how: Meets,
}

/// Two things that touch, and nothing is wrong with that.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Touch {
    pub a: Side,
    pub b: Side,
    /// They share room, as they are made to.
    #[serde(skip)]
    pub taken_in: Option<TakenIn>,
}

/// How one thing takes another in that it shares room with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TakenIn {
    /// The end of a drive shaft is in a differential.
    Cup,
    /// A soft ring is stretched over what is in it, about the line through
    /// these two points of the project.
    Ring([[f64; 3]; 2]),
}

/// A place, or two, that could not be compared, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotCompared {
    pub places: Vec<String>,
    pub message: String,
}

/// How the assembly goes together, as far as it was looked at.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Collisions {
    /// The air asked for between two parts. None asks only that no two
    /// overlap.
    pub clearance_mm: Option<f64>,
    /// The overlaps, the largest first, then what lies in a keep-out zone,
    /// then what comes too near, the nearest first.
    pub findings: Vec<Collision>,
    pub touching: Vec<Touch>,
    pub not_compared: Vec<NotCompared>,
    /// How many pairs are near enough to be compared, a part with bought
    /// parts in it counted as one more.
    pub pair_count: usize,
    /// How many of them wait for the worker.
    pub waiting_count: usize,
    /// The placed parts that wait for their rebuild, so that their pairs are
    /// not known yet.
    pub waiting_parts: BTreeSet<String>,
}

impl Collisions {
    /// Everything that can be compared was.
    pub fn done(&self) -> bool {
        self.waiting_count == 0 && self.waiting_parts.is_empty()
    }
}

/// What the gate remembers of the pairs it asked about.
pub(super) type Pairs = super::answers::Answers<Compared>;

/// One pair of a question, by the key its answer is kept under.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    key: String,
    /// The digest of each part's shape, and how the second stands to the
    /// first. No second one looks inside the first.
    a: String,
    b: Option<(String, Pose)>,
}

/// A part's shape as the worker takes it.
pub(super) struct Solid {
    pub(super) part: String,
    digest: String,
    pub(super) call: Value,
    /// What its rebuild came to.
    pub(super) rebuilt: Arc<Value>,
    /// The box of each body and of the bought parts of each feature.
    pub(super) boxes: Vec<([f64; 3], [f64; 3])>,
    /// A box round each component with zones and the room it keeps free.
    reaches: Vec<([f64; 3], [f64; 3])>,
    /// What each zone is for, by the feature of its component.
    zones: BTreeMap<String, Vec<ZoneKind>>,
    /// It holds bought parts.
    bought: bool,
}

/// A part at a place.
pub(super) struct Standing {
    pub(super) place: String,
    pub(super) pose: Pose,
    /// The digest of its shape.
    pub(super) solid: String,
    boxes: Vec<([f64; 3], [f64; 3])>,
    /// The same with the room its components keep free.
    reaches: Vec<([f64; 3], [f64; 3])>,
    /// The differentials and drive shafts in it, by the feature of each.
    turns: BTreeMap<String, Turning>,
}

/// The pairs to compare in one state of the model.
#[derive(Default)]
pub(super) struct Wanted {
    pub(super) solids: BTreeMap<String, Arc<Solid>>,
    pub(super) standing: Vec<Standing>,
    /// The two places of each pair, one twice for a look inside its part.
    pairs: Vec<(usize, usize, Asked)>,
    pub(super) not_compared: Vec<NotCompared>,
    pub(super) waiting_parts: BTreeSet<String>,
}

/// What the worker is to be asked about some pairs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PairsQuestion {
    keys: Vec<String>,
}

impl Gate {
    /// How the parts of `state` go together where they stand, with
    /// `clearance_mm` of air asked for between them. With `places`, only the
    /// pairs one of these stands in. With `run`, what is not kept is worked
    /// out now; without, it waits.
    pub fn collisions(
        &mut self,
        state: &ProjectState,
        clearance_mm: Option<f64>,
        places: Option<&BTreeSet<String>>,
        run: bool,
    ) -> Collisions {
        let run = if run { Run::All } else { Run::Kept };
        let wanted = self.wanted_pairs(state, clearance_mm, places, run);
        // The worker's own trouble with a pair, or the user's Stop, is this
        // caller's alone: whoever asks next tries the pair again.
        let mut trouble: BTreeMap<String, ToolError> = BTreeMap::new();
        if run == Run::All {
            let mut open: Vec<Asked> = wanted
                .pairs
                .iter()
                .filter(|(_, _, asked)| {
                    !matches!(
                        self.pairs.get(&asked.key),
                        Some(Ok(_) | Err(Failed { lasting: true, .. }))
                    )
                })
                .map(|(_, _, asked)| asked.clone())
                .collect();
            while !open.is_empty() {
                let batch = self.batch(&open);
                let call = question_call(&wanted.solids, &batch, clearance_mm);
                let answer = self.geometry.collide(&call);
                let keys = keys_of(&batch);
                let kept = self.keep_pairs(&keys, answer, false);
                match (keys.as_slice(), kept) {
                    ([key], Err(err)) => {
                        trouble.insert(key.clone(), err);
                        open.retain(|asked| asked.key != *key);
                    }
                    // They came to nothing together: now one by one.
                    (_, Err(_)) => {}
                    (_, Ok(())) => open.retain(|asked| !keys.contains(&asked.key)),
                }
            }
        }
        self.read_pairs(state, wanted, clearance_mm, &trouble)
    }

    /// What the worker is to be asked next, for the clearance the project
    /// asks for. None when every pair has its answer.
    pub fn collisions_question(&mut self, state: &ProjectState) -> Option<super::Question> {
        let clearance_mm = state.clearance_mm();
        let wanted = self.wanted_pairs(state, clearance_mm, None, Run::Kept);
        let open = self.open_pairs(&wanted);
        let batch = self.batch(&open);
        let first = batch.first()?;
        let call = question_call(&wanted.solids, &batch, clearance_mm);
        let part = wanted.solids.get(&first.a)?.part.clone();
        let keys = keys_of(&batch);
        Some(super::Question::collisions(
            &part,
            PairsQuestion { keys },
            call,
        ))
    }

    /// Asks the gate's own worker what [`Gate::collisions_question`] asks,
    /// and says whether there was anything to ask.
    pub fn compare_next(&mut self, state: &ProjectState) -> bool {
        let Some(question) = self.collisions_question(state) else {
            return false;
        };
        let answer = self.geometry.collide(question.call());
        // Why a pair has no answer shows with the pair.
        let _ = self.answered(&question, answer);
        true
    }

    /// Whether `state` still asks for one of the pairs in `question`.
    pub(super) fn still_asks_pairs(
        &mut self,
        state: &ProjectState,
        question: &PairsQuestion,
    ) -> bool {
        let wanted = self.wanted_pairs(state, state.clearance_mm(), None, Run::Kept);
        self.open_pairs(&wanted)
            .iter()
            .any(|asked| question.keys.contains(&asked.key))
    }

    /// Keeps what the worker said about the pairs of `question`.
    pub(super) fn pairs_answered(
        &mut self,
        question: &PairsQuestion,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        self.keep_pairs(&question.keys, answer, true)
    }

    /// The pairs of `wanted` without an answer, a failure being one.
    fn open_pairs(&mut self, wanted: &Wanted) -> Vec<Asked> {
        let kept = &mut self.pairs;
        wanted
            .pairs
            .iter()
            .filter(|(_, _, asked)| kept.get(&asked.key).is_none())
            .map(|(_, _, asked)| asked.clone())
            .collect()
    }

    /// The next pairs to ask about in one go, each once.
    fn batch(&self, open: &[Asked]) -> Vec<Asked> {
        self.pairs.batch(open, |asked| asked.key.as_str(), BATCH)
    }

    /// Keeps the worker's answer about the pairs `keys`
    /// ([`super::answers::Answers::keep`]).
    fn keep_pairs(
        &mut self,
        keys: &[String],
        answer: Result<Value, ToolError>,
        keep_trouble: bool,
    ) -> Result<(), ToolError> {
        let compared = answer.and_then(|answer| {
            collisions::read(&answer, keys.len())
                .map_err(|err| ToolError::new(ErrorCode::WorkerCrashed, err.to_string()))
        });
        self.pairs.keep(keys, compared, keep_trouble)
    }

    /// The pairs of `state` that are near enough to be compared.
    pub(super) fn wanted_pairs(
        &mut self,
        state: &ProjectState,
        clearance_mm: Option<f64>,
        places: Option<&BTreeSet<String>>,
        run: Run,
    ) -> Wanted {
        let mut wanted = Wanted::default();
        self.solids.retain(|part, _| state.part(part).is_some());
        // One part stands nowhere near another, but may hold bought parts.
        let parts: BTreeSet<&str> = state.placements().map(|(_, p)| p.part.as_str()).collect();
        let values = state.params().evaluate();
        let mut digests: BTreeMap<&str, Result<Option<String>, String>> = BTreeMap::new();
        for part in parts {
            let digest = self.solid(state, part, &values, run).map(|solid| {
                solid.map(|solid| {
                    let digest = solid.digest.clone();
                    wanted.solids.insert(digest.clone(), solid);
                    digest
                })
            });
            digests.insert(part, digest);
        }
        for (place, placed) in self.places(state) {
            let Some(placement) = state.placement(&place) else {
                continue;
            };
            let digest = digests.get(placement.part.as_str());
            let why = match (placed, digest) {
                (Placed::At(pose), Some(Ok(Some(digest)))) => {
                    let there = |boxes: &[([f64; 3], [f64; 3])]| {
                        boxes.iter().map(|b| pose.box_of(b.0, b.1)).collect()
                    };
                    let solid = &wanted.solids[digest];
                    let (boxes, reaches) = (there(&solid.boxes), there(&solid.reaches));
                    wanted.standing.push(Standing {
                        place,
                        pose,
                        solid: digest.clone(),
                        boxes,
                        reaches,
                        turns: turning(state, &placement.part, &solid.rebuilt),
                    });
                    continue;
                }
                (Placed::Nowhere(err), _) => err.message.clone(),
                (_, Some(Err(why))) => why.clone(),
                (Placed::Waits, _) | (_, Some(Ok(None)) | None) => {
                    wanted.waiting_parts.insert(placement.part.clone());
                    continue;
                }
            };
            wanted.not_compared.push(NotCompared {
                places: vec![place],
                message: why,
            });
        }
        let counts = |at: &Standing| places.is_none_or(|places| places.contains(&at.place));
        let reach = clearance_mm.unwrap_or(0.0).max(TOUCH_MM);
        let mut looked_inside: BTreeSet<&str> = BTreeSet::new();
        for (i, one) in wanted.standing.iter().enumerate() {
            if wanted.solids[&one.solid].bought
                && counts(one)
                && looked_inside.insert(one.solid.as_str())
            {
                let asked = Asked {
                    key: one.solid.clone(),
                    a: one.solid.clone(),
                    b: None,
                };
                wanted.pairs.push((i, i, asked));
            }
            for (j, other) in wanted.standing.iter().enumerate().skip(i + 1) {
                if !(counts(one) || counts(other))
                    || !(near(&one.boxes, &other.boxes, reach)
                        || near(&one.reaches, &other.boxes, 0.0)
                        || near(&one.boxes, &other.reaches, 0.0))
                {
                    continue;
                }
                let at = settled(&other.pose.seen_from(&one.pose));
                let asked = Asked {
                    key: format!(
                        "{} {} {} {reach}",
                        one.solid,
                        other.solid,
                        json!([at.rotation, at.move_mm])
                    ),
                    a: one.solid.clone(),
                    b: Some((other.solid.clone(), at)),
                };
                wanted.pairs.push((i, j, asked));
            }
        }
        self.pairs.make_room(wanted.pairs.len());
        wanted
    }

    /// The shape of `part` as the worker takes it, under its digest. None
    /// while the part waits for its rebuild; the error says why the part has
    /// no shape.
    fn solid(
        &mut self,
        state: &ProjectState,
        part: &str,
        values: &acw_core::Evaluation,
        run: Run,
    ) -> Result<Option<Arc<Solid>>, String> {
        let request = match Self::request(state, part, values) {
            Request::Made(request) => request,
            Request::Absent => return Err(format!("there is no part {part:?}")),
            Request::Refused(err) => return Err(err.message.clone()),
        };
        let rebuilt = match run {
            Run::Kept => self.kept(request.key()),
            Run::Rebuild | Run::All => Some(self.rebuild(&request)),
        };
        let rebuilt = match rebuilt {
            None => return Ok(None),
            Some(Ok(rebuilt)) => rebuilt,
            Some(Err(err)) => {
                return Err(format!("{part} does not rebuild: {}", err.message));
            }
        };
        let free = kept_free(state, part);
        let zones = (!free.is_empty()).then(|| {
            let blocks = free.iter().map(|(feature, zones)| {
                let blocks: Vec<_> = zones.iter().map(|zone| &zone.blocks).collect();
                (feature.clone(), json!(blocks))
            });
            Value::Object(blocks.collect())
        });
        let of_zones = zones
            .as_ref()
            .map_or_else(String::new, |zones| format!(" {zones}"));
        let known_as = format!("{}{of_zones}", request.key());
        if let Some((key, solid)) = self.solids.get(part)
            && *key == known_as
            && Arc::ptr_eq(&solid.rebuilt, &rebuilt)
        {
            return Ok(Some(solid.clone()));
        }
        let mut call = as_modeled(&request.request);
        let fits = collisions::fits(&request.request).map_err(|err| err.to_string())?;
        if let Some(fields) = call.as_object_mut() {
            fields.insert("fits_mm".into(), Value::Object(fits));
            if let Some(zones) = zones {
                fields.insert("keep_out".into(), zones);
            }
        }
        let boxes_of = |group: &str| -> Vec<([f64; 3], [f64; 3])> {
            rebuilt
                .get(group)
                .and_then(Value::as_object)
                .into_iter()
                .flat_map(Map::values)
                // A file brought in is something to design around, and no
                // thing that stands there (F-700).
                .filter(|one| !is_imported(one))
                .filter_map(|one| {
                    let bbox = one.get("bbox_mm")?;
                    Some((point(bbox.get("min")?)?, point(bbox.get("max")?)?))
                })
                .collect()
        };
        let mut boxes = boxes_of("bodies");
        let of_bought = boxes_of("standard_parts");
        let bought = !of_bought.is_empty();
        boxes.extend(of_bought);
        // However the component lies in the part, no zone goes further from it
        // than it reaches.
        let reaches = free.iter().filter_map(|(feature, zones)| {
            let bbox = rebuilt
                .get("standard_parts")?
                .get(feature)?
                .get("bbox_mm")?;
            let (min, max) = (point(bbox.get("min")?)?, point(bbox.get("max")?)?);
            let most = zones.iter().map(|zone| zone.reach_mm).reduce(f64::max)?;
            Some((min.map(|c| c - most), max.map(|c| c + most)))
        });
        let reaches = reaches.collect();
        let zones = free
            .into_iter()
            .map(|(feature, zones)| (feature, zones.iter().map(|zone| zone.zone).collect()));
        let solid = Arc::new(Solid {
            part: part.to_string(),
            digest: format!("{}{of_zones}", request.shape()),
            call,
            rebuilt,
            boxes,
            reaches,
            zones: zones.collect(),
            bought,
        });
        let known = (known_as, solid.clone());
        self.solids.insert(part.to_string(), known);
        Ok(Some(solid))
    }

    /// The answers there are to `wanted`, where the parts stand. `trouble`
    /// says why some have none.
    fn read_pairs(
        &mut self,
        state: &ProjectState,
        wanted: Wanted,
        clearance_mm: Option<f64>,
        trouble: &BTreeMap<String, ToolError>,
    ) -> Collisions {
        let mut out = Collisions {
            clearance_mm,
            pair_count: wanted.pairs.len(),
            waiting_parts: wanted.waiting_parts,
            not_compared: wanted.not_compared,
            ..Collisions::default()
        };
        let mut rooms = Rooms::new();
        for (i, j, asked) in &wanted.pairs {
            let (one, other) = (&wanted.standing[*i], &wanted.standing[*j]);
            let zone = |at: &Standing, item: &Option<String>, zone: usize| {
                let zones = wanted.solids[&at.solid].zones.get(item.as_deref()?)?;
                zones.get(zone).copied()
            };
            let side = |at: &Standing, item: &Item, faces: &[String]| Side {
                place: at.place.clone(),
                part: wanted.solids[&at.solid].part.clone(),
                item: item.0.clone(),
                body: item.1.clone(),
                faces: faces.to_vec(),
            };
            let mut places = vec![one.place.clone(), other.place.clone()];
            places.dedup();
            let answer = match trouble.get(&asked.key) {
                Some(err) => Some(Err(err.clone())),
                None => self
                    .pairs
                    .get(&asked.key)
                    .map(|kept| kept.map_err(|failed| failed.err)),
            };
            match answer {
                None => out.waiting_count += 1,
                Some(Err(err)) => out.not_compared.push(NotCompared {
                    places,
                    message: err.message.clone(),
                }),
                Some(Ok(compared)) => {
                    for met in &compared.found {
                        let taken_in = in_its_cup(met, one, other)
                            .then_some(TakenIn::Cup)
                            .or_else(|| stretched_on(state, met, one, other));
                        if taken_in.is_some() {
                            out.touching.push(Touch {
                                a: side(one, &(met.a.clone(), met.a_body.clone()), &[]),
                                b: side(other, &(met.b.clone(), met.b_body.clone()), &[]),
                                taken_in,
                            });
                            continue;
                        }
                        place_met(met, one, other, &side, &zone, &mut out);
                        if let Some((place, item, free)) = room_of(met, one, other) {
                            rooms
                                .entry((place, item))
                                .and_modify(|known| *known = known.and(&free))
                                .or_insert(free);
                        }
                    }
                    // The two places are listed once, whatever the kernel
                    // could not do with how many of their screws.
                    out.not_compared
                        .extend(compared.failed.first().map(|failed| NotCompared {
                            places,
                            message: failed.message.clone(),
                        }));
                }
            }
        }
        say_what_helps(&mut out.findings, &rooms);
        // The worst first, whatever order the places are in.
        out.findings.sort_by(|x, y| {
            let rank = |c: &Collision| match c.how {
                Meets::Overlap { volume_mm3, .. } => (0, -volume_mm3),
                Meets::KeepOut { volume_mm3, .. } => (1, -volume_mm3),
                Meets::Close { gap_mm, .. } => (2, gap_mm),
            };
            let ((kind, amount), (other, than)) = (rank(x), rank(y));
            kind.cmp(&other)
                .then(amount.total_cmp(&than))
                .then_with(|| (&x.a, &x.b).cmp(&(&y.a, &y.b)))
        });
        out
    }
}

/// The bought part an item is, or the body.
type Item = (Option<String>, Option<String>);

/// Names one of the two items of a finding: where it stands, what it is, and
/// its faces there.
type NameSide<'a> = &'a dyn Fn(&Standing, &Item, &[String]) -> Side;

/// What a zone is for: where its component stands, the feature that holds it,
/// and the zone's place in its spec.
type NameZone<'a> = &'a dyn Fn(&Standing, &Option<String>, usize) -> Option<ZoneKind>;

/// The room that all bodies together leave each component, by its place and
/// its feature.
type Rooms = BTreeMap<(String, Option<String>), Free>;

/// Tells each component that runs into a body what would help it (F-407). One
/// between two walls is too long; each wall by itself would only push it
/// away. Between two components the room says nothing: it is what bodies
/// leave, and no move by it takes one out of the other.
fn say_what_helps(findings: &mut [Collision], rooms: &Rooms) {
    for found in findings {
        let Meets::Overlap { remedy: told, .. } = &mut found.how else {
            continue;
        };
        let component = match (&found.a.item, &found.b.item) {
            (Some(_), None) => &found.a,
            (None, Some(_)) => &found.b,
            _ => continue,
        };
        let free = rooms.get(&(component.place.clone(), component.item.clone()));
        *told = free.and_then(remedy);
    }
}

/// The room a component has at a body it runs into, in the project's space,
/// with the place and the item it is.
fn room_of(met: &Met, one: &Standing, other: &Standing) -> Option<(String, Option<String>, Free)> {
    let How::Overlap {
        room: Some(room), ..
    } = &met.how
    else {
        return None;
    };
    if met.counts() != Counts::Overlap {
        return None;
    }
    let (at, item) = match room.of {
        Of::A => (one, &met.a),
        Of::B => (other, &met.b),
    };
    let turned = |way: [f64; 3]| {
        let foot = one.pose.apply([0.0; 3]);
        let tip = one.pose.apply(way);
        std::array::from_fn(|i| tip[i] - foot[i])
    };
    let free = Free {
        axes: room.axes.map(turned),
        ..Free::clone(room)
    };
    Some((at.place.clone(), item.clone(), free))
}

/// The components that `part` holds, by the feature that holds each: also the
/// one it is, when it stands in the project by itself. One that cannot be read
/// is left out: the rebuild says so.
pub(crate) fn components_in(state: &ProjectState, part: &str) -> Vec<(String, Component)> {
    let placed = placed_in(state, part).into_iter();
    placed.map(|(feature, _, set)| (feature, set)).collect()
}

/// The same, each as the project has it and then at the length it has there.
fn placed_in(state: &ProjectState, part: &str) -> Vec<(String, Component, Component)> {
    let features = state.part(part).and_then(|graph| graph.get("features"));
    let placed = features.and_then(Value::as_array).into_iter().flatten();
    let values = state.params().evaluate();
    placed
        .filter(|feature| feature["type"] == "component" && feature["suppressed"] != true)
        .filter_map(|feature| {
            let id = feature["component"].as_str()?;
            let spec = acw_core::component::pinned(id, state.component(id)?).ok()?;
            let length = feature["length"].as_str();
            let set = acw_core::component::at_length(spec.clone(), length, &values).ok()?;
            Some((feature["id"].as_str()?.to_string(), spec, set))
        })
        .collect()
}

/// The zones that the components of `part` keep free, by the feature that
/// holds each.
fn kept_free(
    state: &ProjectState,
    part: &str,
) -> BTreeMap<String, Vec<acw_rules::component::room::Free>> {
    components_in(state, part)
        .into_iter()
        .map(|(feature, spec)| (feature, spec.keeps_free()))
        .filter(|(_, zones)| !zones.is_empty())
        .collect()
}

/// A differential or a drive shaft, and how it lies in the part that holds it.
struct Turning {
    spec: Component,
    /// The middle of its near end: the face it is mounted by, or before that
    /// the end of an output that nobody has measured.
    foot: [f64; 3],
    /// Along its axis, from there into it.
    way: [f64; 3],
}

impl Turning {
    /// A point of the part in the component's own space, but for how far
    /// round its axis it lies.
    fn seen(&self, at_mm: [f64; 3]) -> [f64; 3] {
        let from: [f64; 3] = std::array::from_fn(|i| at_mm[i] - self.foot[i]);
        let z = dot(from, self.way);
        let aside: [f64; 3] = std::array::from_fn(|i| from[i] - z * self.way[i]);
        [dot(aside, aside).sqrt(), 0.0, z]
    }
}

/// The differentials and drive shafts in `part`, by the feature that holds
/// each, where its rebuild `rebuilt` has them.
fn turning(state: &ProjectState, part: &str, rebuilt: &Value) -> BTreeMap<String, Turning> {
    let kinds = [Category::Differential, Category::DriveShaft];
    placed_in(state, part)
        .into_iter()
        .filter(|(_, spec, _)| kinds.contains(&spec.category))
        .filter_map(|(feature, spec, set)| {
            let frames = rebuilt
                .get("standard_parts")?
                .get(&feature)?
                .get("frames")?;
            let frame = |face: &str| {
                let frame = frames.get(format!("{feature}.{face}"))?;
                Some((point(frame.get("point")?)?, point(frame.get("direction")?)?))
            };
            // The seat looks out of the component, and its axis goes through
            // the wall anywhere along it. A shaft whose rod is known has no
            // wall from end to end, but one at each end.
            let (seat, out) = frame("seat")?;
            let (axis, _) = frame("outer").or_else(|| frame("side[near]"))?;
            let way = out.map(|c| -c);
            let up = dot(std::array::from_fn(|i| seat[i] - axis[i]), way);
            // A part that holds a differential nobody has measured draws its
            // case alone, and the outputs are there all the same.
            let up = up - spec.ends_before_mm(&set);
            let foot = std::array::from_fn(|i| axis[i] + up * way[i]);
            let spec = if spec.hides_its_case() { spec } else { set };
            Some((feature, Turning { spec, foot, way }))
        })
        .collect()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Whether two items share no more than the end of a drive shaft in an output
/// of a differential, which is what the output is for.
fn in_its_cup(met: &Met, one: &Standing, other: &Standing) -> bool {
    let How::Overlap { at_mm, .. } = &met.how else {
        return false;
    };
    let a = met.a.as_ref().and_then(|item| one.turns.get(item));
    let b = met.b.as_ref().and_then(|item| other.turns.get(item));
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    let in_a = a.seen(*at_mm);
    let in_b = b.seen(one.pose.seen_from(&other.pose).apply(*at_mm));
    a.spec.takes_end_of(&b.spec, in_a, in_b) || b.spec.takes_end_of(&a.spec, in_b, in_a)
}

/// The ring that two items share room in, when it is a soft one that is
/// stretched over what is in it, such as a tyre on its rim, and they share no
/// more than that.
fn stretched_on(
    state: &ProjectState,
    met: &Met,
    one: &Standing,
    other: &Standing,
) -> Option<TakenIn> {
    let found = met.stretched()?;
    let ring = match found.of {
        Of::A => one,
        Of::B => other,
    };
    let (rules, material) = made_of(state, &state.placement(&ring.place)?.part)?;
    rules
        .holds_stretched(&material, found.round_mm, found.tight_mm)
        .then(|| TakenIn::Ring(found.axis_mm.map(|end| one.pose.apply(end))))
}

/// Whether `part` is made for a filament that bends, such as TPU, so that it
/// may be stretched over another.
pub(crate) fn bends(state: &ProjectState, part: &str) -> bool {
    made_of(state, part).is_some_and(|(rules, material)| rules.is_flexible(&material))
}

/// The material that `part` is made for, with the rules that know it: a part's
/// shape does not say it (F-800). None for a part without a target.
fn made_of(state: &ProjectState, part: &str) -> Option<(&'static FilamentRules, Material)> {
    static RULES: OnceLock<Option<FilamentRules>> = OnceLock::new();
    let name = state.target_of(part)?;
    let target = Target::read(name, state.target(name)?).ok()?;
    let rules = RULES.get_or_init(|| FilamentRules::builtin().ok());
    Some((rules.as_ref()?, target.material))
}

/// Lists what two items come to, in the project's space.
fn place_met(
    met: &Met,
    one: &Standing,
    other: &Standing,
    side: NameSide,
    zone_of: NameZone,
    out: &mut Collisions,
) {
    let counts = met.counts();
    let pose = &one.pose;
    let a = (met.a.clone(), met.a_body.clone());
    let b = (met.b.clone(), met.b_body.clone());
    match &met.how {
        _ if counts == Counts::Meant => {}
        How::Overlap {
            volume_mm3,
            at_mm,
            size_mm,
            deep_mm,
            a_faces,
            b_faces,
            mesh,
            ..
        } => out.findings.push(Collision {
            a: side(one, &a, a_faces),
            b: side(other, &b, b_faces),
            how: Meets::Overlap {
                volume_mm3: *volume_mm3,
                size_mm: *size_mm,
                deep_mm: *deep_mm,
                at_mm: pose.apply(*at_mm),
                shape: mesh.clone().map(|mesh| Shape { mesh, pose: *pose }),
                remedy: None,
            },
        }),
        How::KeepOut {
            of,
            zone,
            volume_mm3,
            at_mm,
            size_mm,
            deep_mm,
            a_faces,
            b_faces,
            mesh,
        } => {
            let sides = [(one, &a, a_faces), (other, &b, b_faces)];
            let (owner, guest) = match of {
                Of::A => (sides[0], sides[1]),
                Of::B => (sides[1], sides[0]),
            };
            // An answer that names a zone the spec does not have says nothing.
            let number = *zone;
            let Some(zone) = zone_of(owner.0, &owner.1.0, number) else {
                return;
            };
            out.findings.push(Collision {
                a: side(owner.0, owner.1, owner.2),
                b: side(guest.0, guest.1, guest.2),
                how: Meets::KeepOut {
                    zone,
                    number,
                    volume_mm3: *volume_mm3,
                    size_mm: *size_mm,
                    deep_mm: *deep_mm,
                    at_mm: pose.apply(*at_mm),
                    shape: mesh.clone().map(|mesh| Shape { mesh, pose: *pose }),
                },
            });
        }
        How::Gap {
            gap_mm,
            from_mm: Some(from),
            to_mm: Some(to),
            a_faces,
            b_faces,
            ..
        } if counts == Counts::Close => out.findings.push(Collision {
            a: side(one, &a, a_faces),
            b: side(other, &b, b_faces),
            how: Meets::Close {
                gap_mm: *gap_mm,
                from_mm: pose.apply(*from),
                to_mm: pose.apply(*to),
            },
        }),
        How::Gap { .. } => out.touching.push(Touch {
            a: side(one, &a, &[]),
            b: side(other, &b, &[]),
            taken_in: None,
        }),
    }
}

/// Whether a box of the one lies within `reach` of a box of the other.
pub(super) fn near(
    one: &[([f64; 3], [f64; 3])],
    other: &[([f64; 3], [f64; 3])],
    reach: f64,
) -> bool {
    one.iter().any(|(min, max)| {
        other.iter().any(|(low, high)| {
            (0..3).all(|i| min[i] <= high[i] + reach && low[i] <= max[i] + reach)
        })
    })
}

/// `pose` without what the arithmetic left over.
pub(super) fn settled(pose: &Pose) -> Pose {
    let to = |steps: f64| move |c: f64| (c * steps).round() / steps + 0.0;
    Pose {
        rotation: pose.rotation.map(|row| row.map(to(TURN_STEPS))),
        move_mm: pose.move_mm.map(to(MOVE_STEPS)),
    }
}

fn keys_of(batch: &[Asked]) -> Vec<String> {
    batch.iter().map(|asked| asked.key.clone()).collect()
}

/// The worker's `collide` request for the pairs of `batch`.
fn question_call(
    solids: &BTreeMap<String, Arc<Solid>>,
    batch: &[Asked],
    clearance_mm: Option<f64>,
) -> Value {
    let mut parts = Map::new();
    let mut pairs = Vec::new();
    for asked in batch {
        for digest in [Some(&asked.a), asked.b.as_ref().map(|(digest, _)| digest)]
            .into_iter()
            .flatten()
        {
            if let Some(solid) = solids.get(digest) {
                parts
                    .entry(digest.clone())
                    .or_insert_with(|| solid.call.clone());
            }
        }
        pairs.push(match &asked.b {
            None => json!({ "a": asked.a }),
            Some((b, at)) => json!({
                "a": asked.a, "b": b, "at": at, "clearance_mm": clearance_mm.unwrap_or(0.0),
            }),
        });
    }
    json!({ "parts": parts, "pairs": pairs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(place: &str, item: Option<&str>) -> Side {
        Side {
            place: place.into(),
            part: place.into(),
            item: item.map(str::to_string),
            body: item.is_none().then(|| "main".to_string()),
            faces: vec![],
        }
    }

    fn overlap(a: Side, b: Side) -> Collision {
        Collision {
            a,
            b,
            how: Meets::Overlap {
                volume_mm3: 100.0,
                size_mm: [5.0; 3],
                deep_mm: 5.0,
                at_mm: [0.0; 3],
                shape: None,
                remedy: None,
            },
        }
    }

    /// F-407: what the wall leaves the motor is no help for the battery that
    /// the motor also runs into.
    #[test]
    fn only_a_component_in_a_body_is_told_what_helps() {
        let motor = || side("motor", Some("motor"));
        let free = Free {
            of: Of::A,
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            size_mm: [40.0, 30.0, 30.0],
            free_mm: [Some([Some(30.0), Some(15.0)]), None, None],
        };
        let rooms = Rooms::from([(("motor".to_string(), Some("motor".to_string())), free)]);
        let mut found = [
            overlap(side("battery", Some("battery")), motor()),
            overlap(motor(), side("wheel", Some("wheel"))),
            overlap(side("chassis", None), motor()),
            overlap(motor(), side("chassis", None)),
        ];
        say_what_helps(&mut found, &rooms);
        let told = found.each_ref().map(|one| match &one.how {
            Meets::Overlap { remedy, .. } => remedy.is_some(),
            _ => false,
        });
        assert_eq!(told, [false, false, true, true]);
    }

    /// ACW-272: where a differential or a drive shaft lies is read off the
    /// faces that it has, and a shaft whose rod is known has others.
    #[test]
    fn every_differential_and_drive_shaft_is_known_by_its_faces() {
        let kinds = [Category::Differential, Category::DriveShaft];
        let library = acw_rules::component::builtin().unwrap();
        // Each with its length in the part, where that is set, and how far its
        // near end is before its seat.
        let mut specs: Vec<(Component, Option<&str>, f64)> = library
            .into_iter()
            .filter(|spec| kinds.contains(&spec.category))
            .map(|spec| (spec, None, 0.0))
            .collect();
        for (mut bare, ..) in specs.clone() {
            if bare.hides_its_case() {
                // 47 mm over its outputs.
                assert_eq!(bare.id, "hsp-02024-differential");
                specs.push((bare.clone(), Some("30 mm"), 8.5));
            }
            if bare.category == Category::DriveShaft && bare.rod.is_none() {
                let rod = json!({ "diameter_mm": 3.0, "measured": true });
                bare.rod = Some(serde_json::from_value(rod).unwrap());
                bare.unknown.clear();
                bare.id = format!("{}-with-its-rod", bare.id);
                specs.push((bare, None, 0.0));
            }
        }
        assert!(specs.iter().any(|(spec, ..)| spec.rod.is_some()));
        assert!(specs.iter().any(|(_, length, _)| length.is_some()));
        for (spec, length, before) in specs {
            // Its foot is at [5, 6, 7], and it lies along X.
            let frames = acw_core::component::faces(&spec.solid().unwrap())
                .into_iter()
                .map(|face| {
                    let frame = if face == ".seat" {
                        json!({ "kind": "plane", "point": [5, 9, 9], "direction": [-1, 0, 0] })
                    } else {
                        json!({ "kind": "axis", "point": [31, 6, 7], "direction": [1, 0, 0] })
                    };
                    (format!("it{face}"), frame)
                });
            let frames = Value::Object(frames.collect());
            let rebuilt = json!({ "standard_parts": { "it": { "frames": frames } } });
            let mut graph = acw_core::carried::graph("it", &spec.id, "why");
            if let Some(length) = length {
                graph["features"][0]["length"] = json!(length);
            }
            let change = acw_core::ChangeSet::default()
                .set_component(&spec.id, serde_json::to_value(&spec).unwrap())
                .set_part("it", graph)
                .add_intent(
                    "why",
                    acw_core::Intent {
                        part: None,
                        feature: None,
                        text: "It drives a wheel".into(),
                        author: acw_core::Author::User,
                        at: "2027-01-01T18:00:00Z".into(),
                    },
                );
            let mut state = ProjectState::new();
            state.apply(&change).unwrap();
            let turns = turning(&state, "it", &rebuilt);
            let known = turns.get("it").map(|turning| (turning.foot, turning.way));
            let lies = Some(([5.0 - before, 6.0, 7.0], [1.0, 0.0, 0.0]));
            assert_eq!(known, lies, "{} {length:?}", spec.id);
            assert_eq!(turns["it"].spec, spec, "{length:?}");
        }
    }
}
