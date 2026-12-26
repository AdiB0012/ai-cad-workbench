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
//!
//! Nothing here changes the model or holds a commit (AD-17).

use std::collections::{BTreeMap, BTreeSet};

use acw_checks::collisions::{self, Compared, Counts, How, Met};
use acw_core::ProjectState;
use acw_core::assembly::Pose;
use acw_core::rebuild::{as_modeled, request_key, shape_key};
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
const TURN_STEPS: f64 = 1e12;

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Touch {
    pub a: Side,
    pub b: Side,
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
    /// The overlaps, the largest first, then what comes too near, the
    /// nearest first.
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
#[derive(Default)]
pub(super) struct Pairs {
    kept: acw_checks::Kept<Failed, Compared>,
    /// Pairs from a question that came to nothing as a whole. Each is asked
    /// alone, so that the one that stops the worker takes no other with it.
    alone: BTreeSet<String>,
    /// How many answers stay at least: a few times the pairs there are, so
    /// that an undo finds those of the model as it was.
    room: usize,
}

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
struct Solid {
    part: String,
    call: Value,
    /// The box of each body and of the bought parts of each feature.
    boxes: Vec<([f64; 3], [f64; 3])>,
    /// It holds bought parts.
    bought: bool,
}

/// A part at a place.
struct Standing {
    place: String,
    pose: Pose,
    /// The digest of its shape.
    solid: String,
    boxes: Vec<([f64; 3], [f64; 3])>,
}

/// The pairs to compare in one state of the model.
#[derive(Default)]
struct Wanted {
    solids: BTreeMap<String, Solid>,
    standing: Vec<Standing>,
    /// The two places of each pair, one twice for a look inside its part.
    pairs: Vec<(usize, usize, Asked)>,
    not_compared: Vec<NotCompared>,
    waiting_parts: BTreeSet<String>,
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
                        self.pairs.kept.get(&asked.key),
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
        self.read_pairs(wanted, clearance_mm, &trouble)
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
        let kept = &mut self.pairs.kept;
        wanted
            .pairs
            .iter()
            .filter(|(_, _, asked)| kept.get(&asked.key).is_none())
            .map(|(_, _, asked)| asked.clone())
            .collect()
    }

    /// The next pairs to ask about in one go, each once.
    fn batch(&self, open: &[Asked]) -> Vec<Asked> {
        let alone = &self.pairs.alone;
        let Some(first) = open.first() else {
            return Vec::new();
        };
        if alone.contains(&first.key) {
            return vec![first.clone()];
        }
        let mut batch: Vec<Asked> = Vec::new();
        for asked in open {
            if batch.len() == BATCH {
                break;
            }
            if !alone.contains(&asked.key) && !batch.iter().any(|b| b.key == asked.key) {
                batch.push(asked.clone());
            }
        }
        batch
    }

    /// Keeps the worker's answer about the pairs `keys`. What failed for one
    /// pair is kept as its answer; with `keep_trouble`, also when it is the
    /// worker's trouble and not the pair's. What failed for several says
    /// nothing about any one of them.
    fn keep_pairs(
        &mut self,
        keys: &[String],
        answer: Result<Value, ToolError>,
        keep_trouble: bool,
    ) -> Result<(), ToolError> {
        let answer = answer.and_then(|answer| {
            collisions::read(&answer, keys.len())
                .map_err(|err| ToolError::new(ErrorCode::WorkerCrashed, err.to_string()))
        });
        let room = self.pairs.room;
        match answer {
            Ok(compared) => {
                for (key, compared) in keys.iter().zip(compared) {
                    self.pairs.alone.remove(key);
                    self.pairs.kept.put(key.clone(), Ok(compared), room);
                }
                Ok(())
            }
            Err(err) => {
                if let [key] = keys {
                    let failed = Failed::of(err.clone());
                    if failed.lasting || keep_trouble {
                        self.pairs.alone.remove(key);
                        self.pairs.kept.put(key.clone(), Err(failed), room);
                    }
                } else {
                    self.pairs.alone.extend(keys.iter().cloned());
                }
                Err(err)
            }
        }
    }

    /// The pairs of `state` that are near enough to be compared.
    fn wanted_pairs(
        &mut self,
        state: &ProjectState,
        clearance_mm: Option<f64>,
        places: Option<&BTreeSet<String>>,
        run: Run,
    ) -> Wanted {
        let mut wanted = Wanted::default();
        // One part stands nowhere near another, but may hold bought parts.
        let parts: BTreeSet<&str> = state.placements().map(|(_, p)| p.part.as_str()).collect();
        let values = state.params().evaluate();
        let mut digests: BTreeMap<&str, Result<Option<String>, String>> = BTreeMap::new();
        for part in parts {
            let digest = self.solid(state, part, &values, run).map(|solid| {
                solid.map(|(digest, solid)| {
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
                    let boxes = &wanted.solids[digest].boxes;
                    wanted.standing.push(Standing {
                        place,
                        pose,
                        solid: digest.clone(),
                        boxes: boxes.iter().map(|b| pose.box_of(b.0, b.1)).collect(),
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
                if !(counts(one) || counts(other)) || !near(&one.boxes, &other.boxes, reach) {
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
        self.pairs.room = self.pairs.room.max(4 * wanted.pairs.len());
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
    ) -> Result<Option<(String, Solid)>, String> {
        let request = match Self::request(state, part, values) {
            Request::Made(request) => request,
            Request::Absent => return Err(format!("there is no part {part:?}")),
            Request::Refused(err) => return Err(err.message.clone()),
        };
        let rebuilt = match run {
            Run::Kept => self.kept(&request_key(&request)),
            Run::Rebuild | Run::All => Some(self.rebuild(&request)),
        };
        let rebuilt = match rebuilt {
            None => return Ok(None),
            Some(Ok(rebuilt)) => rebuilt,
            Some(Err(err)) => {
                return Err(format!("{part} does not rebuild: {}", err.message));
            }
        };
        let mut call = as_modeled(&request);
        let digest = shape_key(&request);
        let fits = collisions::fits(&request).map_err(|err| err.to_string())?;
        if let Some(fields) = call.as_object_mut() {
            fields.insert("fits_mm".into(), Value::Object(fits));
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
        let part = part.to_string();
        Ok(Some((
            digest,
            Solid {
                part,
                call,
                boxes,
                bought,
            },
        )))
    }

    /// The answers there are to `wanted`, where the parts stand. `trouble`
    /// says why some have none.
    fn read_pairs(
        &mut self,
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
        for (i, j, asked) in &wanted.pairs {
            let (one, other) = (&wanted.standing[*i], &wanted.standing[*j]);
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
                    .kept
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
                        place_met(met, one, other, &side, &mut out);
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
        // The worst first, whatever order the places are in.
        out.findings.sort_by(|x, y| {
            let rank = |c: &Collision| match c.how {
                Meets::Overlap { volume_mm3, .. } => (0, -volume_mm3),
                Meets::Close { gap_mm, .. } => (1, gap_mm),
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

/// Lists what two items come to, in the project's space.
fn place_met(met: &Met, one: &Standing, other: &Standing, side: NameSide, out: &mut Collisions) {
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
            },
        }),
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
        }),
    }
}

/// Whether a box of the one lies within `reach` of a box of the other.
fn near(one: &[([f64; 3], [f64; 3])], other: &[([f64; 3], [f64; 3])], reach: f64) -> bool {
    one.iter().any(|(min, max)| {
        other.iter().any(|(low, high)| {
            (0..3).all(|i| min[i] <= high[i] + reach && low[i] <= max[i] + reach)
        })
    })
}

/// `pose` without what the arithmetic left over.
fn settled(pose: &Pose) -> Pose {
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
    solids: &BTreeMap<String, Solid>,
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
