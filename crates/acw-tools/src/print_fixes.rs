//! One-click fixes for what a print check finds (F-505; architecture,
//! "Fixes for print findings").
//!
//! A [`FindingSearch`] starts from a finding, such as a wide hole on its
//! side. As guided recovery does for a feature that fails
//! ([`crate::recovery`]), it writes candidate fixes by rules, tries each on a
//! copy of the model, and offers those that work, [`MAX_FIXES`] at most. No
//! language model takes part, and every number comes from the rules engine
//! or from the part (AD-04).
//!
//! - **A fix works** when the finding goes, or some of its places do, and no
//!   check of the part finds anything it did not find before
//!   ([`acw_checks::acceptance`]). So every fix has been through the rebuild
//!   and through all the print checks before anybody sees it.
//! - **A fix takes nothing away** that no check misses: every face of the
//!   part is still there, but for those of a fillet that became a chamfer.
//! - **One fix of each kind**, in the order of [`Kind`]. Where a finding has
//!   several places, one fix for all of them is tried first, then one for
//!   each.
//! - **A fix is a list of ordinary tool calls**, as in guided recovery. When
//!   the user takes it, they run again as one undo step (F-205).
//!
//! The kinds, and the published practice behind them:
//!
//! - A wide hole on its side gets a roof: a teardrop, or the same with a
//!   level top ([`acw_rules::hole::ROOF_LEAN_DEG`]). Its fit stays. A roof
//!   that would come out of the part, or run into another hole, is not
//!   offered, whether it is the hole's own or a copy's.
//! - A fillet that hangs over the plate becomes a chamfer of the same size,
//!   which leans at 45 degrees and prints without support.
//! - A wall that is too thin grows to what the material and the nozzle need,
//!   where one number is that wall's thickness, and a text that is too small to
//!   the height its letters need.
//! - A counterbore that opens downward gets a sacrificial bridge
//!   ([`acw_rules::hole::sacrificial_mm`]), and a bearing's seat a shoulder in
//!   steps ([`acw_rules::hole::ShoulderSteps`]).
//! - The part is turned: the best-scored way to lie that has no such finding
//!   (F-506).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use acw_checks::acceptance::{SAME_DEG, SAME_MM, helps, is_new};
use acw_checks::orientation::{Lying, Way};
use acw_checks::{Check, CheckResult, Status};
use acw_core::graph::RoofShape;
use acw_core::names::{FaceName, Role, Tail};
use acw_core::{Dimension, ProjectState};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::core_executor::{features_using, layout_using};
use crate::edit::{START, to_input};
use crate::envelope::Outcome;
use crate::error::{ErrorCode, MAX_FIXES, ToolError};
use crate::policy::Context;
use crate::recovery::{
    Bench, Fix, FixAction, FixCall, Size, about_the_part, expression, features_of, label, position,
    suppressed, text, vector,
};
use crate::tools::check_printability::{CheckPrintabilityInput, PrintFix, Printability};

/// How many ways to lay the part down are tried. They come best first, and
/// each takes a rebuild and all the checks.
const WAYS: usize = 6;

/// How many places of a finding get a fix of their own, when one for all of
/// them does not work.
const EACH: usize = 3;

/// How many holes that come later a counterbore is tried after.
const LATER: usize = 2;

/// Below this, a direction lies along a plane's normal: a hole there stands
/// upright, and a roof has no way to point.
const FLAT: f64 = 1e-6;

/// The kinds of fix, in the order they are offered. The part's shape comes
/// before the way it lies, which changes how strong it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Teardrop,
    FlatTop,
    Chamfer,
    Bridge,
    Thicker,
    Turn,
}

/// A fix to try.
struct Candidate {
    kind: Kind,
    action: FixAction,
    calls: Vec<FixCall>,
}

/// What the search does next.
enum Next {
    /// Write the candidates: the first step.
    Look,
    Try(Candidate),
    /// Ask for the ways the part could lie, then try them.
    Ways,
}

/// A candidate whose calls run one after another on a copy of the model.
struct Trial {
    candidate: Candidate,
    /// How many of the calls ran.
    ran: usize,
    /// The copy, after them.
    state: ProjectState,
}

/// The search for the fixes of one finding of a part.
pub struct FindingSearch {
    part: String,
    /// The model the finding is about.
    base: ProjectState,
    /// What every check says of the part now.
    before: Vec<CheckResult>,
    finding: CheckResult,
    waiting: VecDeque<Next>,
    trial: Option<Trial>,
    found: Vec<(Kind, Fix)>,
    /// Why it ended before it had tried everything.
    stopped: Option<ToolError>,
}

/// How a hole meets the rest of the part, as the worker's `beside` says it.
#[derive(Deserialize)]
struct Meets {
    /// What shares an edge with it.
    faces: BTreeSet<String>,
    /// How many closed borders it has with the rest.
    borders: usize,
}

/// Whether the app looks for fixes of what `result` finds. A pass has
/// nothing to fix, and a sharp corner is a note about strength: rounding it
/// is a choice of the design.
pub fn fixable(result: &CheckResult) -> bool {
    result.status > Status::Note && !result.check.only_notes()
}

/// `answer`, that of `check_printability` on `input`'s part of `model`, with
/// the fixes for every finding the user did not accept. Each search runs to
/// its end: the caller waits for the answer, and a turn that stops ends the
/// search with the worker (F-209). A search the worker did not let finish is
/// an error: a short list would say that nothing else helps.
pub(crate) fn listed(
    bench: &mut dyn Bench,
    model: &ProjectState,
    input: &CheckPrintabilityInput,
    mut answer: Outcome,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let mut measure: Printability =
        serde_json::from_value(Value::Object(answer.measure)).map_err(|err| {
            ToolError::new(
                ErrorCode::CheckFailed,
                format!("the checks do not read: {err}"),
            )
            .in_part(part)
        })?;
    let open: Vec<Check> = measure
        .results
        .iter()
        .filter(|result| fixable(result) && !measure.accepted.contains(&result.check))
        .map(|result| result.check)
        .collect();
    let mut fixes = Vec::new();
    if !open.is_empty() {
        // A fix may bring no finding of any check, asked for or not.
        let before = bench.checks(model, part)?;
        for check in open {
            let search = FindingSearch::new(model.clone(), part, check, before.clone());
            let Some(mut search) = search else {
                continue;
            };
            while search.is_searching() {
                search.step(bench);
            }
            if let Some(err) = search.stopped {
                return Err(err);
            }
            fixes.extend(search.fixes().into_iter().map(|fix| PrintFix {
                check,
                label: fix.label,
                left: fix.result.filter(|result| result.status != Status::Pass),
                calls: fix.calls,
            }));
        }
    }
    measure.fixes = Some(fixes);
    answer.measure = Outcome::measured(&measure).measure;
    Ok(answer)
}

impl FindingSearch {
    /// The search for the fixes of what `check` finds at `part` of `base`,
    /// with `before`, the results of all its checks. `None` when that check
    /// finds nothing to fix.
    pub(crate) fn new(
        base: ProjectState,
        part: &str,
        check: Check,
        before: Vec<CheckResult>,
    ) -> Option<Self> {
        let finding = before.iter().find(|r| r.check == check)?.clone();
        fixable(&finding).then(|| Self {
            part: part.to_string(),
            base,
            before,
            finding,
            waiting: VecDeque::from([Next::Look]),
            trial: None,
            found: Vec::new(),
            stopped: None,
        })
    }

    pub fn part(&self) -> &str {
        &self.part
    }

    /// What the search is for.
    pub fn finding(&self) -> &CheckResult {
        &self.finding
    }

    /// The fixes found so far, in the order they are offered.
    pub fn fixes(&self) -> Vec<Fix> {
        self.found.iter().map(|(_, fix)| fix.clone()).collect()
    }

    /// Why the search ended before it had tried everything: the worker
    /// crashed, or took too long.
    pub fn stopped(&self) -> Option<&ToolError> {
        self.stopped.as_ref()
    }

    /// Whether there is something left to try.
    pub fn is_searching(&self) -> bool {
        self.trial.is_some() || (self.found.len() < MAX_FIXES && !self.waiting.is_empty())
    }

    /// Runs the next call of the candidate being tried, checks the part after
    /// its last one, or starts the next candidate: one rebuild or one round
    /// of checks a step.
    pub(crate) fn step(&mut self, bench: &mut dyn Bench) {
        let done = match self.trial.take() {
            Some(trial) => self.run_on(bench, trial),
            None => self.start_next(bench),
        };
        // The worker says nothing about this fix, and would not about the
        // next one either.
        if let Err(err) = done
            && !about_the_part(&err)
        {
            self.waiting.clear();
            self.stopped = Some(err);
        }
    }

    fn start_next(&mut self, bench: &mut dyn Bench) -> Result<(), ToolError> {
        if !self.is_searching() {
            return Ok(());
        }
        match self.waiting.pop_front() {
            Some(Next::Look) => self.look(bench),
            Some(Next::Ways) => {
                let ways = bench.ways(&self.base, &self.part)?;
                let turns = self.turns(&ways);
                self.waiting.extend(turns.into_iter().map(Next::Try));
                Ok(())
            }
            Some(Next::Try(candidate)) => {
                let state = self.base.clone();
                self.run_on(
                    bench,
                    Trial {
                        candidate,
                        ran: 0,
                        state,
                    },
                )
            }
            None => Ok(()),
        }
    }

    fn run_on(&mut self, bench: &mut dyn Bench, mut trial: Trial) -> Result<(), ToolError> {
        if let Some(call) = trial.candidate.calls.get(trial.ran) {
            trial.state = bench.run(&Context::user(), &trial.state, call)?;
            trial.ran += 1;
            self.trial = Some(trial);
            return Ok(());
        }
        let after = bench.checks(&trial.state, &self.part)?;
        if let Some(result) = self.judged(trial.candidate.kind, &after)
            && self.takes_nothing(bench, &trial)?
            && self.stays_inside(bench, &trial)?
        {
            self.keep(trial.candidate, result);
        }
        Ok(())
    }

    /// What the finding's check says after a fix that works. `None` when the
    /// fix does not help, or brings a finding of its own.
    fn judged(&self, kind: Kind, after: &[CheckResult]) -> Option<CheckResult> {
        let was = |check: Check| self.before.iter().find(|r| r.check == check);
        if after.iter().any(|now| is_new(was(now.check), now)) {
            return None;
        }
        let now = after.iter().find(|r| r.check == self.finding.check)?;
        let works = match kind {
            // Turning the whole part is worth it only when the finding goes.
            Kind::Turn => !fixable(now),
            _ => helps(&self.finding, now),
        };
        works.then(|| now.clone())
    }

    /// Whether the part has every face it had, but for those of the fillets
    /// the fix replaces. A wall that grows over a gap, or a hole that another
    /// one swallows, is nothing a print check would miss.
    fn takes_nothing(&self, bench: &mut dyn Bench, trial: &Trial) -> Result<bool, ToolError> {
        let replaced: &[String] = match &trial.candidate.action {
            FixAction::Chamfer { fillets } => fillets,
            _ => &[],
        };
        let mut names = |state: &ProjectState| -> Result<BTreeSet<String>, ToolError> {
            Ok(named(bench.rebuilt(state, &self.part)?.as_ref()))
        };
        let after = names(&trial.state)?;
        Ok(names(&self.base)?
            .difference(&after)
            // A shell's inner face holds the name of the one it lies behind.
            .all(|name| {
                name.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .any(|word| replaced.iter().any(|fillet| fillet == word))
            }))
    }

    /// Whether the roofs of a fix stay inside the part, at every hole and at
    /// every copy of it. One that comes out at the top, or runs into another
    /// hole, meets something its hole did not meet before, or cuts open the
    /// face its hole runs through. The checks see nothing wrong with the slit
    /// it leaves.
    fn stays_inside(&self, bench: &mut dyn Bench, trial: &Trial) -> Result<bool, ToolError> {
        let FixAction::Roof { holes, .. } = &trial.candidate.action else {
            return Ok(true);
        };
        for hole in holes {
            let mut meets = |state: &ProjectState| -> Result<BTreeMap<String, Meets>, ToolError> {
                let asked = json!({ "what": "beside", "feature": hole });
                let mut answer = bench.query(state, &self.part, asked)?;
                let beside = answer.get_mut("beside").map(Value::take);
                serde_json::from_value(beside.unwrap_or_default()).map_err(|err| {
                    ToolError::new(
                        ErrorCode::KernelFailed,
                        format!("what the hole meets does not read: {err}"),
                    )
                    .in_part(&self.part)
                })
            };
            let (before, after) = (meets(&self.base)?, meets(&trial.state)?);
            let stays = before.len() == after.len()
                && before.iter().all(|(piece, was)| {
                    after.get(piece).is_some_and(|now| {
                        now.faces.is_subset(&was.faces) && now.borders == was.borders
                    })
                });
            if !stays {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Offers a fix that works, and tries no other of its kind.
    fn keep(&mut self, candidate: Candidate, result: CheckResult) {
        let Candidate {
            kind,
            action,
            calls,
        } = candidate;
        self.waiting
            .retain(|next| !matches!(next, Next::Try(other) if other.kind == kind));
        let fix = Fix {
            label: label(&action, None),
            action,
            change: None,
            result: Some(result),
            calls,
        };
        self.found.push((kind, fix));
        self.found.sort_by_key(|(kind, _)| *kind);
    }

    /// Writes the candidates, by the faces the finding names. A copy of a
    /// feature is fixed at the feature it copies.
    fn look(&mut self, bench: &mut dyn Bench) -> Result<(), ToolError> {
        let Some(rebuilt) = bench.rebuilt(&self.base, &self.part)? else {
            return Ok(());
        };
        let faces: Vec<FaceName> = self
            .finding
            .faces
            .iter()
            .flatten()
            .filter_map(|name| FaceName::parse(name).ok())
            .map(copied)
            .collect();
        let mut candidates = Vec::new();
        match self.finding.check {
            Check::HorizontalHole => candidates.extend(self.roofs(&faces, &rebuilt)),
            // A roof that points another way than up hangs over too.
            Check::Overhang | Check::Bridge => {
                candidates.extend(self.roofs(&faces, &rebuilt));
                candidates.extend(self.chamfers(&faces));
                candidates.extend(self.bridges(&faces));
            }
            Check::MinWall | Check::SmallestFeature | Check::TextSize => {
                candidates.extend(self.thicker(&faces));
            }
            Check::Island | Check::TrappedVolume | Check::BuildVolume | Check::SharpCorner => {}
        }
        candidates.sort_by_key(|c| c.kind);
        self.waiting = candidates.into_iter().map(Next::Try).collect();
        // A text is as small whichever way it lies.
        if self.finding.check != Check::TextSize {
            self.waiting.push_back(Next::Ways);
        }
        Ok(())
    }

    fn features(&self) -> &[Value] {
        features_of(&self.base, &self.part)
    }

    /// The feature `id`, when it is of type `kind`.
    fn feature(&self, id: &str, kind: &str) -> Option<&Value> {
        let features = self.features();
        let feature = &features[position(features, id)?];
        (text(feature, "type") == Some(kind)).then_some(feature)
    }

    /// The sketch `feature` alone draws its profile from: a change of a
    /// sketch that others use too would change them.
    fn own_sketch(&self, feature: &Value) -> Option<&Value> {
        let sketch = self.feature(text(feature, "profile")?, "sketch")?;
        let (id, user) = (text(sketch, "id")?, text(feature, "id")?);
        let shared = self
            .features()
            .iter()
            .any(|f| text(f, "id") != Some(user) && draws_from(f, id));
        (!shared).then_some(sketch)
    }

    // ---- Roofs -------------------------------------------------------------

    /// A teardrop, and a flat top, for the round holes among `faces`.
    fn roofs(&self, faces: &[FaceName], rebuilt: &Value) -> Vec<Candidate> {
        let Ok(lying) = Lying::of(rebuilt) else {
            return Vec::new();
        };
        let mut holes: Vec<Round> = Vec::new();
        for face in faces {
            if let Some(hole) = self.round(face, rebuilt, lying.up)
                && !holes.contains(&hole)
            {
                holes.push(hole);
            }
        }
        let mut out = Vec::new();
        for (kind, shape) in [
            (Kind::Teardrop, RoofShape::Teardrop),
            (Kind::FlatTop, RoofShape::Flat),
        ] {
            out.extend(all_then_each(&holes, |holes| {
                self.roof_calls(holes, shape).map(|calls| Candidate {
                    kind,
                    action: FixAction::Roof {
                        holes: ids(holes.iter().map(|h| &h.feature)),
                        shape,
                    },
                    calls,
                })
            }));
        }
        out
    }

    /// The round hole whose wall or roof `face` is, when it may have a roof.
    fn round(&self, face: &FaceName, rebuilt: &Value, up: [f64; 3]) -> Option<Round> {
        let Tail::Role(role) = &face.tail else {
            return None;
        };
        // Any other finding than a wide hole's may be about a round body,
        // or about a hole that has a roof already, which then points wrong.
        let roofed_only = self.finding.check != Check::HorizontalHole;
        let id = face.feature.as_str();
        if let Some(hole) = self.feature(id, "hole") {
            let takes = matches!(role, Role::Wall | Role::Roof)
                && matches!(
                    text(hole, "kind"),
                    Some("plain" | "clearance" | "captive_nut")
                );
            return (takes && !(roofed_only && hole.get("roof").is_none())).then(|| {
                Some(Round {
                    feature: id.to_string(),
                    circle: None,
                    was: hole.get("roof").cloned(),
                    toward: toward(normal_of(hole, rebuilt)?, up)?,
                })
            })?;
        }
        let Role::Side(side) = role else {
            return None;
        };
        let sketch = self.own_sketch(self.feature(id, "extrude")?)?;
        let name = side.split('.').next()?;
        let entities = sketch.get("entities")?.as_array()?;
        let circle = entities[position(entities, name)?].get("circle")?;
        (!(roofed_only && circle.get("roof").is_none())).then(|| {
            Some(Round {
                feature: id.to_string(),
                circle: Some((text(sketch, "id")?.to_string(), name.to_string())),
                was: circle.get("roof").cloned(),
                toward: toward(normal_of(sketch, rebuilt)?, up)?,
            })
        })?
    }

    /// The calls that give `holes` a roof of `shape`; `None` when they have
    /// it as it is.
    fn roof_calls(&self, holes: &[Round], shape: RoofShape) -> Option<Vec<FixCall>> {
        let mut calls: Vec<FixCall> = Vec::new();
        for hole in holes {
            let roof = json!({ "shape": shape, "toward_deg": hole.toward });
            if hole
                .was
                .as_ref()
                .is_some_and(|was| to_input(&json!({ "roof": was }))["roof"] == roof)
            {
                continue;
            }
            match &hole.circle {
                None => {
                    let mut call = FixCall::set_feature(&self.part, &hole.feature);
                    call.set("roof", roof);
                    calls.push(call);
                }
                Some((sketch, circle)) => {
                    self.in_entity(&mut calls, sketch, circle, |entity| {
                        entity["circle"]["roof"] = roof;
                    })?;
                }
            }
        }
        (!calls.is_empty()).then_some(calls)
    }

    /// Adds a change of one entity of a sketch to `calls`: to the edit of
    /// that sketch, if there is one.
    fn in_entity(
        &self,
        calls: &mut Vec<FixCall>,
        sketch: &str,
        entity: &str,
        change: impl FnOnce(&mut Value),
    ) -> Option<()> {
        let edits = |call: &FixCall| call.tool == "edit_sketch" && call.input["id"] == sketch;
        let at = match calls.iter().position(edits) {
            Some(at) => at,
            None => {
                calls.push(FixCall {
                    tool: "edit_sketch".into(),
                    input: json!({ "part": self.part, "id": sketch, "upsert": [] }),
                });
                calls.len() - 1
            }
        };
        let edited = calls[at].input["upsert"].as_array_mut()?;
        let index = match position(edited, entity) {
            Some(index) => index,
            None => {
                let input = to_input(self.feature(sketch, "sketch")?);
                let entities = input.get("entities")?.as_array()?;
                edited.push(entities[position(entities, entity)?].clone());
                edited.len() - 1
            }
        };
        change(&mut edited[index]);
        Some(())
    }

    // ---- Chamfers ----------------------------------------------------------

    /// A chamfer in place of the fillets among `faces`: along the edges that
    /// hang over, or else along all of a fillet's.
    fn chamfers(&self, faces: &[FaceName]) -> Vec<Candidate> {
        let mut rounds: Vec<Blend> = Vec::new();
        for face in faces {
            let id = face.feature.as_str();
            let Some(fillet) = self.feature(id, "fillet") else {
                continue;
            };
            let all = edge_ids(fillet);
            let edges = match &face.tail {
                Tail::Role(Role::Face) => all.clone(),
                Tail::Role(Role::FaceOf(edge)) => BTreeSet::from([edge.clone()]),
                _ => continue,
            };
            match rounds.iter_mut().find(|b| b.fillet == id) {
                Some(known) => known.edges.extend(edges),
                None => rounds.push(Blend {
                    fillet: id.to_string(),
                    edges,
                    all,
                }),
            }
        }
        let candidate = |blends: &[Blend]| {
            let mut calls = Vec::new();
            for blend in blends {
                calls.extend(self.chamfer_calls(blend)?);
            }
            Some(Candidate {
                kind: Kind::Chamfer,
                action: FixAction::Chamfer {
                    fillets: ids(blends.iter().map(|b| &b.fillet)),
                },
                calls,
            })
        };
        let mut out = all_then_each(&rounds, candidate);
        // Where a fillet cannot end beside a chamfer, all of it becomes one.
        let whole: Vec<Blend> = rounds
            .iter()
            .filter(|b| b.edges != b.all)
            .map(|b| Blend {
                edges: b.all.clone(),
                ..b.clone()
            })
            .collect();
        out.extend(all_then_each(&whole, candidate));
        out
    }

    /// The calls that make a chamfer of the same size out of a fillet's
    /// edges. A chamfer that takes the whole fillet's place takes its id too
    /// (F-106), and its aliases stay. A fillet that a later feature refers to
    /// cannot be deleted, so it gets no such fix.
    fn chamfer_calls(&self, blend: &Blend) -> Option<Vec<FixCall>> {
        let features = self.features();
        let index = position(features, &blend.fillet)?;
        let fillet = &features[index];
        let input = to_input(fillet);
        let whole = blend.edges == blend.all;
        let (gone, kept): (Vec<Value>, Vec<Value>) = input
            .get("edges")?
            .as_array()?
            .iter()
            .cloned()
            .partition(|edge| text(edge, "id").is_some_and(|id| blend.edges.contains(id)));
        let mut calls = Vec::new();
        let (id, after) = if whole {
            calls.push(FixCall {
                tool: "delete_feature".into(),
                input: json!({ "part": self.part, "id": blend.fillet }),
            });
            let after = match index {
                0 => START,
                index => text(&features[index - 1], "id")?,
            };
            (blend.fillet.clone(), after)
        } else {
            // No alias may point at a face that is gone, not even between two
            // calls. A deleted fillet takes its aliases with it.
            calls.extend(self.aliases(blend, None));
            let mut call = FixCall::set_feature(&self.part, &blend.fillet);
            call.set("edges", json!(kept));
            calls.push(call);
            (
                self.free_id(&format!("{}_chamfer", blend.fillet))?,
                blend.fillet.as_str(),
            )
        };
        let mut chamfer = json!({
            "part": self.part,
            "id": id,
            "intent": self.reason(fillet),
            "edges": gone,
            "distance_mm": input.get("radius_mm")?,
        });
        if let Some(body) = input.get("body") {
            chamfer["body"] = body.clone();
        }
        calls.push(FixCall {
            tool: "add_chamfer".into(),
            input: chamfer,
        });
        calls.extend(self.aliases(blend, Some(&id)));
        // A new feature comes last, and what came after the fillet may need
        // the edge as it was cut.
        if index + 1 < features.len() {
            let mut call = FixCall::set_feature(&self.part, &id);
            call.input["move_after"] = json!(after);
            calls.push(call);
        }
        Some(calls)
    }

    /// The calls that point the aliases of the edges' faces at those of the
    /// chamfer `id`, or that take them away without one.
    fn aliases(&self, blend: &Blend, id: Option<&str>) -> Vec<FixCall> {
        let graph = self.base.part(&self.part);
        let aliases = graph.and_then(|graph| graph.get("aliases")?.as_object());
        aliases
            .into_iter()
            .flatten()
            .filter_map(|(alias, face)| {
                let mut face = FaceName::parse(face.as_str()?).ok()?;
                let moves = match &face.tail {
                    Tail::Role(Role::FaceOf(edge)) => blend.edges.contains(edge),
                    _ => blend.edges == blend.all,
                };
                (face.feature == blend.fillet && moves).then(|| {
                    let mut input = json!({ "part": self.part, "alias": alias });
                    if let Some(id) = id {
                        face.feature = id.to_string();
                        input["face"] = json!(face.to_string());
                    }
                    FixCall {
                        tool: "set_alias".into(),
                        input,
                    }
                })
            })
            .collect()
    }

    /// Why the chamfer is there: for what the fillet was, in the words of
    /// its record.
    fn reason(&self, fillet: &Value) -> String {
        text(fillet, "intent")
            .and_then(|id| self.base.intent(id))
            .map(|intent| intent.text.clone())
            .filter(|text| (3..=300).contains(&text.chars().count()))
            .unwrap_or_else(|| "Prints without support, as a fillet there would not".into())
    }

    /// `wanted`, or `wanted_2` and so on when the part has that name.
    fn free_id(&self, wanted: &str) -> Option<String> {
        let graph = self.base.part(&self.part)?;
        let bodies = graph.get("bodies").and_then(Value::as_array);
        let taken = |id: &str| {
            position(self.features(), id).is_some()
                || graph.get("aliases").is_some_and(|a| a.get(id).is_some())
                || bodies.is_some_and(|b| b.iter().any(|body| body.as_str() == Some(id)))
        };
        std::iter::once(wanted.to_string())
            .chain((2..100).map(|n| format!("{wanted}_{n}")))
            .find(|id| !taken(id))
    }

    // ---- Bridges -----------------------------------------------------------

    /// A sacrificial bridge over the counterbores and nut pockets whose
    /// ceiling is among `faces`, and steps for the seats whose shoulder is.
    fn bridges(&self, faces: &[FaceName]) -> Vec<Candidate> {
        let mut first: Vec<Closed> = Vec::new();
        let mut then: Vec<Closed> = Vec::new();
        let add = |list: &mut Vec<Closed>, closed: Closed| {
            if !list.contains(&closed) {
                list.push(closed);
            }
        };
        for face in faces {
            let Tail::Role(role) = &face.tail else {
                continue;
            };
            let id = face.feature.as_str();
            let own = Closed {
                hole: id.to_string(),
                after: None,
            };
            match role {
                Role::Nut | Role::Seat => add(&mut first, own),
                Role::Floor | Role::End => {
                    // The narrower hole starts at this floor: its first layer
                    // is left standing.
                    let into = self.drilled_into(id, face);
                    if into.is_empty() && *role == Role::Floor {
                        // Or it was there before the counterbore, or it comes
                        // later and the counterbore moves behind it.
                        add(&mut first, own);
                        for later in self.later_holes(id).into_iter().take(LATER) {
                            add(
                                &mut then,
                                Closed {
                                    hole: id.to_string(),
                                    after: Some(later),
                                },
                            );
                        }
                    }
                    for hole in into {
                        add(&mut first, Closed { hole, after: None });
                    }
                }
                _ => {}
            }
        }
        // Only a hole has one, and one that has it needs another fix.
        let open = |closed: &Closed| {
            self.feature(&closed.hole, "hole").is_some_and(|hole| {
                hole.get("bridge") != Some(&json!(true))
                    && !matches!(text(hole, "kind"), Some("heat_insert" | "tapped"))
            })
        };
        first.retain(open);
        then.retain(open);
        let candidate = |holes: &[Closed]| {
            let calls = holes
                .iter()
                .map(|closed| {
                    let mut call = FixCall::set_feature(&self.part, &closed.hole);
                    call.set("bridge", json!(true));
                    if let Some(after) = &closed.after {
                        call.input["move_after"] = json!(after);
                    }
                    call
                })
                .collect();
            let (seats, holes) = ids(holes.iter().map(|c| &c.hole))
                .into_iter()
                .partition(|id| {
                    self.feature(id, "hole")
                        .is_some_and(|hole| text(hole, "kind") == Some("bearing_seat"))
                });
            Some(Candidate {
                kind: Kind::Bridge,
                action: FixAction::Bridge { holes, seats },
                calls,
            })
        };
        let mut out = all_then_each(&first, candidate);
        out.extend(
            then.iter()
                .filter_map(|c| candidate(std::slice::from_ref(c))),
        );
        out
    }

    /// The holes after `id` that start on its face `floor`.
    fn drilled_into(&self, id: &str, floor: &FaceName) -> Vec<String> {
        let aliases = self.base.part(&self.part).and_then(|g| g.get("aliases"));
        let named = |face: &str| {
            let face = aliases.and_then(|a| text(a, face)).unwrap_or(face);
            FaceName::parse(face).is_ok_and(|face| face == *floor)
        };
        self.holes_after(id)
            .filter(|hole| {
                hole.pointer("/on/face")
                    .and_then(Value::as_str)
                    .is_some_and(named)
            })
            .filter_map(|hole| text(hole, "id").map(str::to_string))
            .collect()
    }

    fn later_holes(&self, id: &str) -> Vec<String> {
        self.holes_after(id)
            .filter_map(|hole| text(hole, "id").map(str::to_string))
            .collect()
    }

    fn holes_after(&self, id: &str) -> impl Iterator<Item = &Value> {
        let features = self.features();
        let from = position(features, id).map_or(features.len(), |index| index + 1);
        features[from..]
            .iter()
            .filter(|f| text(f, "type") == Some("hole") && !suppressed(f))
    }

    // ---- Thicker walls -----------------------------------------------------

    /// Thin walls as thick as the material and the nozzle need them, where
    /// one number is the wall's thickness, or a text as high as it must be to
    /// be read.
    fn thicker(&self, faces: &[FaceName]) -> Vec<Candidate> {
        let Some(measured) = self.finding.value_mm else {
            return Vec::new();
        };
        // One fix clears both checks of the same wall.
        let same: &[Check] = match self.finding.check {
            Check::TextSize => &[Check::TextSize],
            _ => &[Check::MinWall, Check::SmallestFeature],
        };
        let wanted = self
            .before
            .iter()
            .filter(|r| same.contains(&r.check))
            .filter_map(|r| r.limit_mm)
            .fold(0.0, f64::max);
        let mut numbers: Vec<Number> = Vec::new();
        for face in faces {
            for number in self.numbers(face) {
                if !numbers.contains(&number) {
                    numbers.push(number);
                }
            }
        }
        let owners: BTreeSet<String> = numbers
            .iter()
            .map(|n| format!("{}/{}", self.part, n.owner))
            .collect();
        let mut sizes: Vec<(Number, Size)> = Vec::new();
        for number in numbers {
            let Some(was_mm) = self.length(&number.source) else {
                continue;
            };
            if (was_mm - measured).abs() > SAME_MM {
                continue;
            }
            // Whole hundredths, as values show (NF-21), and never below what
            // is needed.
            let value_mm = ((wanted + (was_mm - measured).max(0.0)) * 100.0 - 1e-6).ceil() / 100.0;
            if let Some(size) = self.sized(&number, &owners, was_mm, value_mm)
                && !sizes.iter().any(|(_, known)| *known == size)
            {
                sizes.push((number, size));
            }
        }
        all_then_each(&sizes, |sizes| {
            Some(Candidate {
                kind: Kind::Thicker,
                action: FixAction::Thicker {
                    sizes: sizes.iter().map(|(_, size)| size.clone()).collect(),
                },
                calls: self.size_calls(sizes)?,
            })
        })
    }

    /// The numbers that may be the thickness of the wall `face` belongs to, or
    /// the height of its text.
    fn numbers(&self, face: &FaceName) -> Vec<Number> {
        let Tail::Role(role) = &face.tail else {
            return Vec::new();
        };
        let id = face.feature.as_str();
        let own = |kind: &str, field: &'static str| -> Vec<Number> {
            self.feature(id, kind)
                .and_then(|feature| Number::of(feature, None, field))
                .into_iter()
                .collect()
        };
        if self.finding.check == Check::TextSize {
            return own("text", "height");
        }
        match role {
            Role::Inner(_) => own("shell", "thickness"),
            Role::Start | Role::End => own("extrude", "distance"),
            Role::Side(side) => {
                let sketch = ["extrude", "revolve"]
                    .into_iter()
                    .find_map(|kind| self.feature(id, kind))
                    .and_then(|feature| self.own_sketch(feature));
                sketch.map_or_else(Vec::new, |sketch| self.drawn(sketch, side))
            }
            _ => Vec::new(),
        }
    }

    /// The numbers of `sketch` that may be the width of what `side`, an
    /// entity or a side of a shape, bounds.
    fn drawn(&self, sketch: &Value, side: &str) -> Vec<Number> {
        let (id, side) = side.split_once('.').unwrap_or((side, ""));
        let entities = sketch.get("entities").and_then(Value::as_array);
        let Some(entity) = entities.and_then(|list| Some(&list[position(list, id)?])) else {
            return Vec::new();
        };
        let across: &[&'static str] = match side {
            "south" | "north" => &["width"],
            "east" | "west" => &["length"],
            _ => &["width", "length"],
        };
        let of = |shape: &str, fields: &[&'static str]| -> Vec<Number> {
            fields
                .iter()
                .filter_map(|&field| Number::of(sketch, Some((id, shape, entity)), field))
                .collect()
        };
        for (shape, fields) in [
            ("rect", across),
            ("slot", &["width"][..]),
            ("circle", &["d"][..]),
            ("polygon", &["across_flats"][..]),
        ] {
            if entity.get(shape).is_some() {
                return of(shape, fields);
            }
        }
        // Lines have no width of their own. A parameter in their points may
        // be it.
        let mut names = BTreeSet::new();
        crate::core_executor::rewrite_quantities(&mut entity.clone(), &mut |source| {
            if let Ok(parsed) = acw_core::expr::parse(source) {
                names.extend(parsed.names());
            }
            None
        });
        let owner = text(sketch, "id").unwrap_or_default();
        names
            .into_iter()
            .map(|name| Number {
                owner: owner.to_string(),
                entity: None,
                field: "value",
                source: name,
            })
            .collect()
    }

    /// The length an expression of the part gives, in mm.
    fn length(&self, source: &str) -> Option<f64> {
        let values = self.base.params().evaluate();
        values.resolve(source, Dimension::LENGTH).ok()
    }

    /// `number` as a size to set: the parameter it is, when only the walls
    /// that are too thin use it, so they stay tied to it (F-102); else the
    /// number itself. `owners` are the features of those walls.
    fn sized(
        &self,
        number: &Number,
        owners: &BTreeSet<String>,
        was_mm: f64,
        value_mm: f64,
    ) -> Option<Size> {
        let params = self.base.params();
        let name = number.source.trim();
        if let Some(source) = params.source(name) {
            let used = params.dependents(name);
            let (elements, places) = layout_using(&self.base, &used);
            let users = features_using(&self.base, &used);
            if used == BTreeSet::from([name.to_string()])
                && elements.is_empty()
                && places.is_empty()
                && users.iter().all(|user| owners.contains(user))
            {
                return Some(Size {
                    part: None,
                    feature: None,
                    parameter: Some(name.to_string()),
                    field: "value",
                    was_mm,
                    value_mm,
                    expression: expression(source),
                });
            }
        }
        // Lines have no number to set in the parameter's place.
        if number.field == "value" {
            return None;
        }
        Some(Size {
            part: Some(self.part.clone()),
            feature: Some(number.owner.clone()),
            parameter: None,
            field: number.field,
            was_mm,
            value_mm,
            expression: expression(&number.source),
        })
    }

    fn size_calls(&self, sizes: &[(Number, Size)]) -> Option<Vec<FixCall>> {
        let mut calls: Vec<FixCall> = Vec::new();
        for (number, size) in sizes {
            if let Some(name) = &size.parameter {
                calls.push(FixCall {
                    tool: "set_parameter".into(),
                    input: json!({ "name": name, "value": format!("{} mm", size.value_mm) }),
                });
                continue;
            }
            let field = format!("{}_mm", number.field);
            match &number.entity {
                None => {
                    let mut call = FixCall::set_feature(&self.part, &number.owner);
                    call.set(&field, json!(size.value_mm));
                    calls.push(call);
                }
                Some((entity, shape)) => {
                    self.in_entity(&mut calls, &number.owner, entity, |entity| {
                        entity[shape.as_str()][field] = json!(size.value_mm);
                    })?;
                }
            }
        }
        Some(calls)
    }

    // ---- Turning the part --------------------------------------------------

    /// The other ways the part could lie, the best-scored first. Each is
    /// checked like any fix.
    fn turns(&self, ways: &[Way]) -> Vec<Candidate> {
        let steep = self
            .finding
            .limit_deg
            .filter(|_| self.finding.check == Check::Overhang);
        ways.iter()
            .filter(|way| !way.chosen && way.fits && way.contact_mm2 > 0.0)
            .filter(|way| steep.is_none_or(|limit| way.overhang_deg <= limit + SAME_DEG))
            .take(WAYS)
            .filter_map(|way| {
                let mut input = json!({ "part": self.part });
                match (&way.face, &way.up) {
                    (Some(face), _) => input["face"] = json!(face),
                    (None, up) => input["up"] = json!(up.as_ref()?),
                }
                Some(Candidate {
                    kind: Kind::Turn,
                    action: FixAction::Turn {
                        face: way.face.clone(),
                        up: way.up.clone(),
                    },
                    calls: vec![FixCall {
                        tool: "set_orientation".into(),
                        input,
                    }],
                })
            })
            .collect()
    }
}

/// A round hole a roof can close.
#[derive(Debug, Clone, PartialEq)]
struct Round {
    /// The feature that makes the hole, as a finding names it.
    feature: String,
    /// The sketch and the circle it is cut from; `None` for a hole feature.
    circle: Option<(String, String)>,
    /// The roof it has, in the graph.
    was: Option<Value>,
    /// The way up in the frame of the hole's plane, in degrees.
    toward: f64,
}

/// Edges of a fillet that become a chamfer.
#[derive(Debug, Clone, PartialEq)]
struct Blend {
    fillet: String,
    edges: BTreeSet<String>,
    /// Every edge the fillet rounds.
    all: BTreeSet<String>,
}

/// A hole that gets a bridge, right after another feature if it has to move.
#[derive(Debug, Clone, PartialEq)]
struct Closed {
    hole: String,
    after: Option<String>,
}

/// A number of the part that may be a wall's thickness.
#[derive(Debug, Clone, PartialEq)]
struct Number {
    /// The feature, or the sketch, that holds it.
    owner: String,
    /// The entity of the sketch and its shape.
    entity: Option<(String, String)>,
    field: &'static str,
    /// The expression it is.
    source: String,
}

impl Number {
    /// `field` of `feature`, or of a shape in it: an entity's id, its shape
    /// and the entity.
    fn of(feature: &Value, at: Option<(&str, &str, &Value)>, field: &'static str) -> Option<Self> {
        let holder = match at {
            Some((_, shape, entity)) => entity.get(shape)?,
            None => feature,
        };
        Some(Self {
            owner: text(feature, "id")?.to_string(),
            entity: at.map(|(id, shape, _)| (id.to_string(), shape.to_string())),
            field,
            source: text(holder, field)?.to_string(),
        })
    }
}

/// One candidate for all of `items`, then one for each of the first
/// [`EACH`] when there are several.
fn all_then_each<T>(items: &[T], make: impl Fn(&[T]) -> Option<Candidate>) -> Vec<Candidate> {
    if items.is_empty() {
        return Vec::new();
    }
    let each = items
        .iter()
        .take(if items.len() > 1 { EACH } else { 0 })
        .map(std::slice::from_ref);
    std::iter::once(items)
        .chain(each)
        .filter_map(make)
        .collect()
}

/// The names once each, in order.
fn ids<'a>(names: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        if !out.contains(name) {
            out.push(name.clone());
        }
    }
    out
}

/// The names of the faces of a part's bodies.
fn named(rebuilt: Option<&Value>) -> BTreeSet<String> {
    let bodies = rebuilt.and_then(|part| part.get("bodies")?.as_object());
    bodies
        .into_iter()
        .flat_map(|bodies| bodies.values())
        .filter_map(|body| body.get("names")?.as_object())
        .flat_map(|names| names.keys().cloned())
        .collect()
}

/// The face a copy was made of: `row[1]/bore[a].wall` is `bore[a].wall`.
fn copied(name: FaceName) -> FaceName {
    match name.tail {
        Tail::Copy(inner) => copied(*inner),
        _ => name,
    }
}

fn edge_ids(fillet: &Value) -> BTreeSet<String> {
    let edges = fillet.get("edges").and_then(Value::as_array);
    edges
        .into_iter()
        .flatten()
        .filter_map(|edge| text(edge, "id").map(str::to_string))
        .collect()
}

/// Whether `value`, a feature or a piece of one, uses the sketch `id`.
fn draws_from(value: &Value, id: &str) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| match key.as_str() {
            "profile" | "path" | "sketch" => value.as_str() == Some(id),
            "profiles" => value.as_array().is_some_and(|all| {
                all.iter()
                    .any(|one| one.as_str() == Some(id) || draws_from(one, id))
            }),
            "sketch_line" => value
                .as_str()
                .and_then(|line| line.split_once('.'))
                .is_some_and(|(sketch, _)| sketch == id),
            _ => draws_from(value, id),
        }),
        Value::Array(items) => items.iter().any(|item| draws_from(item, id)),
        _ => false,
    }
}

/// The normal of the plane `feature` stands on: a base plane's, or the way
/// its face looked when the rebuild took it.
fn normal_of(feature: &Value, rebuilt: &Value) -> Option<[f64; 3]> {
    let on = feature.get("on")?;
    match text(on, "plane") {
        // Appendix B, 4.2: the second axis is the normal times the first.
        Some("XY") => return Some([0.0, 0.0, 1.0]),
        Some("XZ") => return Some([0.0, -1.0, 0.0]),
        Some("YZ") => return Some([1.0, 0.0, 0.0]),
        _ => {}
    }
    let id = text(feature, "id")?;
    let references = rebuilt.get("references")?.as_array()?;
    let own = references.iter().filter(|r| text(r, "feature") == Some(id));
    own.filter_map(|r| r.get("facing").and_then(vector)).next()
}

/// Where `up` points in the frame of a plane with `normal`, as an angle from
/// its first axis in degrees: X projected on the plane, or Y where X stands
/// on it (Appendix B, 4.2). `None` when the plane lies level.
fn toward(normal: [f64; 3], up: [f64; 3]) -> Option<f64> {
    let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let along = |axis: [f64; 3]| {
        let out = std::array::from_fn(|i| axis[i] - normal[i] * dot(axis, normal));
        let length = dot(out, out).sqrt();
        (length > 1e-9).then(|| out.map(|c| c / length))
    };
    let x = along([1.0, 0.0, 0.0]).or_else(|| along([0.0, 1.0, 0.0]))?;
    let y = [
        normal[1] * x[2] - normal[2] * x[1],
        normal[2] * x[0] - normal[0] * x[2],
        normal[0] * x[1] - normal[1] * x[0],
    ];
    let (u, v) = (dot(up, x), dot(up, y));
    if u.hypot(v) < FLAT {
        return None;
    }
    // Far finer than the checks' slack on an angle, and 90 stays 90.
    let degrees = (v.atan2(u).to_degrees() * 1e7).round() / 1e7;
    Some(if degrees <= -180.0 {
        180.0
    } else {
        degrees + 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A worker that crashes at the first question.
    struct Crashes;

    fn crashed<T>() -> Result<T, ToolError> {
        Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"))
    }

    impl Bench for Crashes {
        fn run(
            &mut self,
            _: &Context,
            _: &ProjectState,
            _: &FixCall,
        ) -> Result<ProjectState, ToolError> {
            crashed()
        }
        fn rebuilt(&mut self, _: &ProjectState, _: &str) -> Result<Option<Value>, ToolError> {
            crashed()
        }
        fn query(&mut self, _: &ProjectState, _: &str, _: Value) -> Result<Value, ToolError> {
            crashed()
        }
        fn checks(&mut self, _: &ProjectState, _: &str) -> Result<Vec<CheckResult>, ToolError> {
            Ok(vec![wide_hole()])
        }
        fn ways(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Way>, ToolError> {
            crashed()
        }
    }

    fn wide_hole() -> CheckResult {
        serde_json::from_value(json!({
            "check": "horizontal_hole", "status": "warn", "value_mm": 13.0, "limit_mm": 6.35,
            "faces": ["bore[a].wall"]
        }))
        .unwrap()
    }

    /// "Nothing helps" and "the search broke off" are two answers.
    #[test]
    fn a_search_the_worker_does_not_let_finish_says_so() {
        let model = ProjectState::default();
        let check = Check::HorizontalHole;
        let mut search =
            FindingSearch::new(model.clone(), "bracket", check, vec![wide_hole()]).unwrap();
        assert!(search.stopped().is_none());
        search.step(&mut Crashes);
        assert!(!search.is_searching() && search.fixes().is_empty());
        assert_eq!(search.stopped().unwrap().code, ErrorCode::WorkerCrashed);

        let input: CheckPrintabilityInput =
            serde_json::from_value(json!({ "part": "bracket", "fixes": true })).unwrap();
        let answer = Outcome::measured(&Printability {
            target: "p1s-pla".into(),
            version: "0".into(),
            results: vec![wide_hole()],
            accepted: Vec::new(),
            not_checked: Vec::new(),
            fixes: None,
        });
        let refused = listed(&mut Crashes, &model, &input, answer).unwrap_err();
        assert_eq!(refused.code, ErrorCode::WorkerCrashed);
    }
}
