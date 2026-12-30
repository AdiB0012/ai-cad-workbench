//! Guided recovery: the fixes the app offers when a rebuild fails (F-214,
//! UC-11, AC-18; architecture, "Guided recovery").
//!
//! A [`Search`] starts from a change the rebuild gate refused, or from a
//! part that did not rebuild when its project opened. It builds candidate
//! fixes by rules, tries each one on a copy of the model, and offers only
//! those that rebuild, [`MAX_FIXES`] at most. No language model takes part.
//!
//! - **A fix is a list of ordinary tool calls.** Each call passes the
//!   registry, the executor and the rebuild gate on its own, in order, as
//!   it will again when the user or the model picks the fix. So a picked
//!   fix needs no path of its own (architecture, rule 1).
//! - **The refused change stays in a fix** where it can: a smaller fillet
//!   comes first, then the change that made the old one fail.
//! - **One fix of each kind**, in this order: another size, another face
//!   for a broken reference, another feature order, and removing the
//!   feature. Within a kind the first that rebuilds is taken.
//! - **A smooth loft that fails gets straight sides** where those work, such
//!   as one that runs through itself.
//! - **Two sides that meet only along an edge** get a joint as wide as the
//!   thinnest wall that prints, by one size that decides where the edge lies.
//!   So do two shapes of one sketch that touch.
//! - **Removing something is never the only fix while another works.** When no
//!   other was found, the parameter the change sets goes part of the way.
//! - **A fix grows when it has to.** When a change makes a second feature
//!   fail, the fix takes that one in too, [`MAX_GROWN`] times at most.
//! - **A geometric signature only proposes** (Appendix B, 5.1, rule 6). A
//!   face like the lost one, by kind, normal and nearness, is offered to
//!   the user; it never resolves a reference during a rebuild.
//!
//! The last good state needs no fix: the refused change was never applied,
//! so the model still is in it.
//!
//! The search runs in steps of one call each, so a window's command never
//! waits for more than that call's rebuild (NF-05). The same failure of the same model
//! gives the same fixes (NF-09), unless the worker dies on the way: that
//! ends the search with the fixes found so far.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use acw_checks::orientation::Way as Lay;
use acw_checks::{Check, CheckResult};
use acw_core::graph::RoofShape;
use acw_core::{ChangeSet, Dimension, ProjectState, Quantity};
use acw_rules::Material;
use acw_rules::filament::Care;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::core_executor::features_using;
use crate::edit::{START, to_input};
use crate::error::{ErrorCode, MAX_FIXES, ToolError};
use crate::numbers::Numbers;
use crate::policy::Context;

mod corner;
mod touch;

/// The factors a size is made smaller by, the mildest first.
const SMALLER: [f64; 3] = [0.5, 0.25, 0.1];

/// How many more features a fix takes in when the change makes them fail
/// too.
pub const MAX_GROWN: usize = 4;

/// How many earlier features a failed one is tried before.
const PLACES: usize = 3;

/// How many faces like the lost one are tried.
const FACES: usize = 2;

/// How far a planar face may turn from the lost one and still count as
/// like it (radians). It only ranks proposals; the user decides.
const ALIKE_RAD: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// One tool call of a fix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct FixCall {
    /// `name` or `name@version`.
    pub tool: String,
    pub input: Value,
}

/// A feature, by its part and id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub part: String,
    pub feature: String,
}

/// A size a fix changes: a feature's own, or the parameter it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Size {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameter: Option<String>,
    /// `radius`, `distance`, `distance2` or `thickness`, a text's `height` or
    /// `depth`, or of a sketch's shape `width`, `length`, `d`,
    /// `across_flats` or `corner_radius`; `value` for a parameter.
    pub field: &'static str,
    pub was_mm: f64,
    pub value_mm: f64,
    /// The expression the number takes the place of, such as `wall / 2`,
    /// when the size followed parameters: it no longer does (F-102).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expression: Option<String>,
}

/// What a fix does, as data: the window words it in the user's language
/// (NF-19), and [`Fix::label`] says the same in English.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FixAction {
    /// Smaller sizes.
    Smaller { sizes: Vec<Size> },
    /// The parameter the change sets goes only a part of the way, from the
    /// value that worked to the refused one. It may be a count or an angle.
    Nearer {
        parameter: String,
        was: f64,
        value: f64,
        /// `mm` or `deg`; left out for a plain number.
        #[serde(skip_serializing_if = "str::is_empty")]
        unit: String,
    },
    /// `features` refer to `face` instead of `reference`.
    Repick {
        features: Vec<String>,
        reference: String,
        face: String,
    },
    /// `feature` takes every piece of the split `reference`.
    AllPieces { feature: String, reference: String },
    /// `feature` is built right before `other`, or right after it.
    Order {
        feature: String,
        place: Side,
        other: String,
    },
    /// The features go.
    Remove { features: Vec<Place> },
    /// The holes that `holes` make get a roof, so they print on their side
    /// (F-505).
    Roof {
        holes: Vec<String>,
        shape: RoofShape,
    },
    /// The fillets become chamfers of the same size, where they hang over
    /// (F-505).
    Chamfer { fillets: Vec<String> },
    /// Other sizes, so that two sides of the part that met only along an
    /// edge hold together (F-101).
    Join { sizes: Vec<Size> },
    /// The part gets `by_mm` more material at `face`, one side of a drawn
    /// rectangle, for the same reason. The other sides stay.
    Grow { face: String, by_mm: f64 },
    /// The smooth loft `feature` gets straight sides from each profile to the
    /// next (F-101).
    Straighten { feature: String },
    /// Thin walls as thick as they print (F-505).
    Thicker { sizes: Vec<Size> },
    /// A layer closes the narrower hole over a counterbore, and a bearing
    /// seat's shoulder is built in steps (F-505).
    Bridge {
        /// The holes that a layer closes.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        holes: Vec<String>,
        /// The bearing seats that get steps: nobody has to drill them out.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        seats: Vec<String>,
    },
    /// Sharp inside corners get rounded, or bevelled where a rounding would
    /// hang over (F-505).
    Round {
        /// How many edges.
        corners: usize,
        /// The radius, or the chamfer's distance.
        mm: f64,
        bevel: bool,
    },
    /// The outer edges the part stands on get a small chamfer, which takes up
    /// the squash of the first layer (F-505).
    Foot { edges: usize, mm: f64 },
    /// The part lies on another face, or with another direction up (F-505,
    /// F-506).
    Turn {
        #[serde(skip_serializing_if = "Option::is_none")]
        face: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        up: Option<String>,
    },
    /// The part is made of another material (F-907).
    Material(Box<OtherMaterial>),
    /// Several of the above, one after the other (F-907).
    Together { actions: Vec<FixAction> },
}

/// The material a part gets in place of its own, and what that changes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OtherMaterial {
    /// Its id in the library.
    pub id: String,
    /// The name of the part's material now.
    pub was: String,
    pub name: String,
    /// The heat each stands, where its maker says (F-502): the part may need
    /// what it had.
    pub was_heat_c: Option<f64>,
    pub heat_c: Option<f64>,
    /// What each holds across its layers, in MPa, the less of dry and damp.
    pub was_z_mpa: f64,
    pub z_mpa: f64,
    /// What the filament asks of the printer.
    pub care: Vec<Care>,
}

/// On which side of another feature a feature moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Before,
    After,
}

/// What a fix makes of the refused change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeFate {
    /// The fix is the change itself, with a better value or face.
    Corrected,
    /// The fix comes first, or comes with it, and the change is made.
    Kept,
    /// The fix takes its place.
    Dropped,
}

/// A fix the core tried on a copy of the model, which then rebuilt
/// (F-214), or passed the print check it is for (F-505).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fix {
    /// What it does, in one plain English sentence.
    pub label: String,
    #[serde(flatten)]
    pub action: FixAction,
    /// What becomes of the refused change. `None` for a part that failed
    /// without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<ChangeFate>,
    /// What the print check that found something says after it (F-505).
    /// `None` for the fix of a rebuild that failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<CheckResult>,
    /// The calls that make it, in order. Each passes the rebuild gate on
    /// its own.
    pub calls: Vec<FixCall>,
}

/// What a search asks of the command path.
pub(crate) trait Bench {
    /// `state` after `call`, checked, run and gated as a call of a turn
    /// is. Nothing is kept or logged.
    fn run(
        &mut self,
        ctx: &Context,
        state: &ProjectState,
        call: &FixCall,
    ) -> Result<ProjectState, ToolError>;
    /// The rebuild of `part` in `state`; `None` without such a part.
    fn rebuilt(
        &mut self,
        state: &ProjectState,
        part: &str,
    ) -> Result<Option<Arc<Value>>, ToolError>;
    /// The worker's `query` on `part` of `state`.
    fn query(
        &mut self,
        state: &ProjectState,
        part: &str,
        measure: Value,
    ) -> Result<Value, ToolError>;
    /// What every print check says of `part` in `state` (F-504). The error
    /// says why one could not run.
    fn checks(&mut self, state: &ProjectState, part: &str) -> Result<Vec<CheckResult>, ToolError>;
    /// The ways to lay `part` of `state` on the plate, the best first
    /// (F-506).
    fn ways(&mut self, state: &ProjectState, part: &str) -> Result<Vec<Lay>, ToolError>;
}

/// What an [`crate::optimize::Optimization`] asks beside that: whether a
/// change of one part leaves the rest of the project alone.
pub(crate) trait Surroundings: Bench {
    /// The checks whose warning on `part` of `state` the user accepted
    /// (F-900).
    fn accepted(&mut self, state: &ProjectState, part: &str) -> Result<Vec<Check>, ToolError>;
    /// What `part` of `state` is made for, or why it cannot be checked.
    fn nozzle_mm(&mut self, state: &ProjectState, part: &str) -> Result<f64, ToolError>;
    /// The parts but `part` that a change from `before` to `after` changes or
    /// moves, by id.
    fn others(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        part: &str,
    ) -> Result<Vec<String>, ToolError>;
    /// Whether `part` stands in the way of something in `after` that it did
    /// not in `before`: of another part, or of a bought part in it (F-112).
    fn clashes(&mut self, before: &ProjectState, after: &ProjectState, part: &str) -> bool;
    /// What the check of thin walls says of `part` when a wall has to be
    /// `mm` thick (F-907).
    fn walls(
        &mut self,
        state: &ProjectState,
        part: &str,
        mm: f64,
    ) -> Result<CheckResult, ToolError>;
    /// The materials of the user's library.
    fn materials(&self) -> Vec<Material>;
}

/// How the refused change stands to a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    /// The change adds the feature.
    New,
    /// The change is a `set_feature` of it.
    Edited,
    /// The change is about something else, or there is none.
    Other,
}

/// The kinds of fix, in the order they are offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Size,
    Reference,
    Order,
    Remove,
}

/// A fix to try.
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    way: Way,
    grown: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Way {
    Smaller {
        factor: f64,
        sizes: Vec<Size>,
    },
    /// The parameter `size` takes a value worked out for the failure. Where
    /// it `joins`, it moves one of two sides that meet only along an edge, or
    /// both.
    Set {
        size: Size,
        joins: bool,
    },
    /// Shapes of sketches get other fields, and `parameters` other values.
    Redraw {
        shapes: Vec<Drawn>,
        parameters: Vec<Size>,
        action: FixAction,
    },
    /// The parameter `name`, which the change sets, takes `value`, between the
    /// one that worked and `was`, the refused one.
    Nearer {
        name: String,
        was: Quantity,
        value: Quantity,
    },
    /// The failed smooth loft gets straight sides.
    Straighten,
    AllPieces,
    /// Ask the worker which faces are like the lost one, then try them.
    LookForFaces,
    /// `aside` are suppressed while the change is made, and come back
    /// after it: a face the change makes exists only then.
    Repick {
        face: String,
        aside: Vec<String>,
    },
    /// The failed feature moves before `other`.
    Before {
        other: String,
    },
    /// The failed feature is new, so it stays last: the first of `aside`
    /// is built after it instead, and the rest after that.
    Aside {
        aside: Vec<String>,
    },
    Remove {
        features: Vec<Place>,
    },
}

/// The rectangle, circle or other `shape` that `entity` of `sketch` draws,
/// with the fields it gets.
#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    part: String,
    sketch: String,
    entity: String,
    shape: String,
    set: Vec<(&'static str, Value)>,
}

impl Candidate {
    fn new(way: Way) -> Self {
        Self { way, grown: 0 }
    }

    /// Whether it is only tried when no other fix was found.
    fn is_last_resort(&self) -> bool {
        matches!(self.way, Way::Nearer { .. })
    }

    fn group(&self) -> Group {
        match self.way {
            Way::Smaller { .. }
            | Way::Set { .. }
            | Way::Redraw { .. }
            | Way::Nearer { .. }
            | Way::Straighten => Group::Size,
            Way::AllPieces | Way::LookForFaces | Way::Repick { .. } => Group::Reference,
            Way::Before { .. } | Way::Aside { .. } => Group::Order,
            Way::Remove { .. } => Group::Remove,
        }
    }
}

/// The search for the fixes of one failure.
pub struct Search {
    ctx: Context,
    error: ToolError,
    /// Where the rebuild stopped, when the failure is a part's own.
    at: Option<Place>,
    change: Option<FixCall>,
    /// The model without the refused change: the last good state.
    base: ProjectState,
    /// The model with it, as far as the core could make it.
    after: ProjectState,
    waiting: VecDeque<Candidate>,
    /// The candidate being tried.
    trial: Option<Trial>,
    found: Vec<(Group, Fix)>,
}

/// A candidate whose calls run one after another on a copy of the model.
struct Trial {
    candidate: Candidate,
    calls: Vec<FixCall>,
    keeps_change: bool,
    /// How many of the calls ran.
    ran: usize,
    /// The copy, after them.
    state: ProjectState,
}

impl Search {
    /// The search for the fixes of `error`. `change` is the refused call
    /// and `after` the model with it; without them, `base` itself holds a
    /// part that does not rebuild.
    pub(crate) fn new(
        ctx: Context,
        error: ToolError,
        change: Option<FixCall>,
        base: ProjectState,
        after: Option<ProjectState>,
    ) -> Self {
        let at = match (&error.part, &error.feature) {
            (Some(part), Some(feature)) => Some(Place {
                part: part.clone(),
                feature: feature.clone(),
            }),
            _ => None,
        };
        let after = after.unwrap_or_else(|| base.clone());
        let mut search = Self {
            ctx,
            error,
            at,
            change,
            base,
            after,
            waiting: VecDeque::new(),
            trial: None,
            found: Vec::new(),
        };
        search.waiting = search.candidates().into();
        search
    }

    /// The failure, without fixes.
    pub fn error(&self) -> &ToolError {
        &self.error
    }

    /// The fixes found so far, in the order they are offered.
    pub fn fixes(&self) -> Vec<Fix> {
        self.found.iter().map(|(_, fix)| fix.clone()).collect()
    }

    /// Whether there is something left to try.
    pub fn is_searching(&self) -> bool {
        self.trial.is_some() || (self.found.len() < MAX_FIXES && !self.waiting.is_empty())
    }

    /// Runs the next call of the candidate being tried, or starts the next
    /// candidate.
    pub(crate) fn step(&mut self, bench: &mut dyn Bench) {
        let Some(mut trial) = self.trial.take().or_else(|| self.next_trial(bench)) else {
            return;
        };
        match self.run_on(bench, &mut trial) {
            Ok(false) => self.trial = Some(trial),
            // A fix that ends in the last good state offers nothing new.
            Ok(true) if self.change.is_some() && same_model(&trial.state, &self.base) => {}
            Ok(true) => self.keep(trial),
            // The worker says nothing about the fix, and would not about
            // the next one either.
            Err(err) if !about_the_part(&err) => self.waiting.clear(),
            Err(err) => {
                if let Some(grown) = self.grown(trial.candidate, &err) {
                    self.waiting.push_front(grown);
                }
            }
        }
    }

    /// The next candidate that can be written as calls. Looking for faces
    /// is a step of its own: it puts what it found in front.
    fn next_trial(&mut self, bench: &mut dyn Bench) -> Option<Trial> {
        while self.is_searching() {
            let candidate = self.waiting.pop_front()?;
            if candidate.is_last_resort() && !self.found.is_empty() {
                continue;
            }
            if candidate.way == Way::LookForFaces {
                let Ok(faces) = self.faces_like_the_lost_one(bench) else {
                    // As in a trial: a worker that dies ends the search.
                    self.waiting.clear();
                    return None;
                };
                for face in faces.into_iter().rev() {
                    self.waiting.push_front(Candidate::new(Way::Repick {
                        face,
                        aside: Vec::new(),
                    }));
                }
                return None;
            }
            if let Some((calls, keeps_change)) = self.calls(&candidate.way) {
                return Some(Trial {
                    candidate,
                    calls,
                    keeps_change,
                    ran: 0,
                    state: self.base.clone(),
                });
            }
        }
        None
    }

    /// Runs the trial's next call, and says whether it was the last one
    /// and the fix works: every part that worked still does, and the part
    /// that failed rebuilds.
    fn run_on(&self, bench: &mut dyn Bench, trial: &mut Trial) -> Result<bool, ToolError> {
        if let Some(call) = trial.calls.get(trial.ran) {
            trial.state = bench.run(&self.ctx, &trial.state, call)?;
            trial.ran += 1;
        }
        if trial.ran < trial.calls.len() {
            return Ok(false);
        }
        if let Some(at) = &self.at {
            bench.rebuilt(&trial.state, &at.part).map_err(|mut err| {
                err.part.get_or_insert_with(|| at.part.clone());
                err
            })?;
        }
        Ok(true)
    }

    /// Offers the fix of a trial that worked, and tries no other of its
    /// kind.
    fn keep(&mut self, trial: Trial) {
        let group = trial.candidate.group();
        self.waiting.retain(|c| c.group() != group);
        let Some(action) = self.action(&trial.candidate.way) else {
            return;
        };
        let change = self.change.as_ref().map(|_| match group {
            _ if !trial.keeps_change => ChangeFate::Dropped,
            Group::Size | Group::Reference if trial.calls.len() == 1 => ChangeFate::Corrected,
            _ => ChangeFate::Kept,
        });
        let fix = Fix {
            label: label(&action, change),
            action,
            change,
            result: None,
            calls: trial.calls,
        };
        self.found.push((group, fix));
        self.found.sort_by_key(|(group, _)| *group);
    }

    /// What to try, by the kind of failure (architecture, "Error codes").
    fn candidates(&self) -> Vec<Candidate> {
        let Some(at) = &self.at else {
            return Vec::new();
        };
        let mut ways = Vec::new();
        match self.error.code {
            // Another order of features would change what a cut takes away,
            // and a shallower cut leaves the edge above its floor.
            ErrorCode::KernelFailed if self.edge().is_some() => ways.extend(self.joints(at)),
            ErrorCode::KernelFailed => {
                if self.is_smooth_loft(at) {
                    ways.push(Way::Straighten);
                }
                for factor in SMALLER {
                    let sizes = self.sizes(at, factor);
                    if !sizes.is_empty() {
                        ways.push(Way::Smaller { factor, sizes });
                    }
                }
                ways.extend(self.places(at));
            }
            ErrorCode::RefNotFound => {
                ways.push(Way::LookForFaces);
                ways.extend(self.places(at));
            }
            ErrorCode::RefAmbiguous => {
                ways.push(Way::AllPieces);
                ways.push(Way::LookForFaces);
                ways.extend(self.places(at));
            }
            ErrorCode::InvalidInput => {
                ways.extend(self.radii(at));
                // A text longer than its face fits on it when it is
                // smaller, and one deeper than its part when it is
                // shallower.
                for field in ["height", "depth"] {
                    for factor in SMALLER {
                        let sizes = self.text_size(at, field, factor);
                        if !sizes.is_empty() {
                            ways.push(Way::Smaller { factor, sizes });
                        }
                    }
                }
                // The core's own check of a reference names no reference,
                // only its field.
                ways.push(Way::LookForFaces);
            }
            _ => return Vec::new(),
        }
        ways.extend(self.nearer());
        let mut candidates: Vec<Candidate> = ways.into_iter().map(Candidate::new).collect();
        // A new feature that fails is not in the model: the last good
        // state is the one without it.
        if self.relation(at) != Relation::New {
            candidates.push(Candidate::new(Way::Remove {
                features: vec![at.clone()],
            }));
        }
        candidates
    }

    /// Whether the feature at `place` is a loft with a smooth surface: through
    /// three or more profiles, and not `ruled`.
    fn is_smooth_loft(&self, place: &Place) -> bool {
        let features = features_of(&self.after, &place.part);
        position(features, &place.feature).is_some_and(|index| {
            let feature = &features[index];
            let profiles = feature.get("profiles").and_then(Value::as_array);
            text(feature, "type") == Some("loft")
                && profiles.is_some_and(|profiles| profiles.len() > 2)
                && feature.get("ruled") != Some(&Value::Bool(true))
                // Straight sides follow no lines.
                && feature.get("guides").is_none()
        })
    }

    /// The parameter the change sets, at values between the one that worked
    /// and the refused one, the nearest to the refused one first. It may have
    /// grown or shrunk, and may be a length, an angle or a plain number.
    fn nearer(&self) -> Vec<Way> {
        let refused = || {
            let name = self.parameter_set()?;
            let value = |state: &ProjectState| state.params().evaluate().value(name);
            let (worked, was) = (value(&self.base)?, value(&self.after)?);
            // An expression can write no other unit.
            let known = [Dimension::LENGTH, Dimension::ANGLE, Dimension::NONE];
            (worked.dimension == was.dimension && known.contains(&was.dimension)).then_some((
                name,
                worked.value,
                was,
            ))
        };
        let Some((name, worked, was)) = refused() else {
            return Vec::new();
        };
        // Whole hundredths, as values show (NF-21), toward what worked. A
        // plain number may be a count: a whole one is tried first.
        let whole = |value: f64| value.fract() == 0.0;
        let counts = was.dimension == Dimension::NONE && whole(worked) && whole(was.value);
        let steps: &[f64] = if counts { &[1.0, 100.0] } else { &[100.0] };
        let mut values: Vec<f64> = Vec::new();
        for factor in SMALLER {
            let value = worked + (was.value - worked) * factor;
            for step in steps {
                let value = if was.value > worked {
                    (value * step + 1e-6).floor() / step
                } else {
                    (value * step - 1e-6).ceil() / step
                };
                if value != worked && value != was.value && !values.contains(&value) {
                    values.push(value);
                }
            }
        }
        let way = |value| Way::Nearer {
            name: name.to_string(),
            was,
            value: Quantity::new(value, was.dimension),
        };
        values.into_iter().map(way).collect()
    }

    /// How the change stands to the feature at `place`.
    fn relation(&self, place: &Place) -> Relation {
        let Some(change) = &self.change else {
            return Relation::Other;
        };
        let names =
            |key: &str, name: &str| change.input.get(key).and_then(Value::as_str) == Some(name);
        if !names("part", &place.part) || !names("id", &place.feature) {
            return Relation::Other;
        }
        match change.name() {
            "set_feature" => Relation::Edited,
            tool if tool.starts_with("add_") => Relation::New,
            _ => Relation::Other,
        }
    }

    /// The sizes behind the failure at `place`, each made smaller: to
    /// `factor` of the way up from the size that worked, or of the whole
    /// size when it did not grow. They are a blend's, a shell's wall, the
    /// depth of a cut, or that of the helper body a boolean cuts with.
    /// Empty when the feature has none, or one would vanish.
    fn sizes(&self, place: &Place, factor: f64) -> Vec<Size> {
        let features = features_of(&self.after, &place.part);
        let Some(index) = position(features, &place.feature) else {
            return Vec::new();
        };
        let feature = &features[index];
        let cuts = text(feature, "operation") == Some("cut");
        let (owner, fields): (&Value, &[&'static str]) = match text(feature, "type") {
            Some("fillet") => (feature, &["radius"]),
            Some("chamfer") => (feature, &["distance", "distance2"]),
            Some("shell") => (feature, &["thickness"]),
            Some("extrude") if cuts => (feature, &["distance"]),
            Some("boolean") if cuts => {
                let tool = text(feature, "tool");
                let maker = features[..index].iter().rev().find(|f| {
                    text(f, "type") == Some("extrude")
                        && text(f, "operation") == Some("new")
                        && tool.is_some()
                        && text(f, "body") == tool
                });
                match maker {
                    Some(maker) => (maker, &["distance"]),
                    None => return Vec::new(),
                }
            }
            _ => return Vec::new(),
        };
        self.made_smaller(place, owner, fields, factor)
    }

    /// The size `field` of the text that failed at `place`, made smaller as
    /// [`Self::sizes`] makes one. Empty for any other feature.
    fn text_size(&self, place: &Place, field: &'static str, factor: f64) -> Vec<Size> {
        let features = features_of(&self.after, &place.part);
        position(features, &place.feature)
            .map(|index| &features[index])
            .filter(|feature| text(feature, "type") == Some("text"))
            .map(|feature| self.made_smaller(place, feature, &[field], factor))
            .unwrap_or_default()
    }

    /// The `fields` of the feature `owner`, each made smaller by `factor`,
    /// or by the parameter it is. Empty when one would vanish.
    fn made_smaller(
        &self,
        place: &Place,
        owner: &Value,
        fields: &[&'static str],
        factor: f64,
    ) -> Vec<Size> {
        let earlier = features_of(&self.base, &place.part);
        let before = text(owner, "id")
            .and_then(|id| position(earlier, id))
            .map(|index| &earlier[index]);
        let mut sizes = Vec::new();
        for field in fields {
            let Some(source) = text(owner, field) else {
                continue;
            };
            let size = match self.sized_parameter(source, &place.part, owner, factor) {
                Some(size) => size,
                None => {
                    let worked = before.and_then(|f| text(f, field));
                    let Some((was_mm, value_mm)) = self.smaller(source, worked, factor) else {
                        return Vec::new();
                    };
                    Size {
                        part: Some(place.part.clone()),
                        feature: Some(text(owner, "id").unwrap_or_default().to_string()),
                        parameter: None,
                        field,
                        was_mm,
                        value_mm,
                        expression: expression(source),
                    }
                }
            };
            if !sizes.contains(&size) {
                sizes.push(size);
            }
        }
        sizes
    }

    /// The length `source` gives in the failed model, and the smaller one
    /// to try. `worked` is the source it had in the last good state: a size
    /// that worked and grew stays above the one that worked.
    fn smaller(&self, source: &str, worked: Option<&str>, factor: f64) -> Option<(f64, f64)> {
        let length = |state: &ProjectState, source: &str| {
            let values = state.params().evaluate();
            values.resolve(source, Dimension::LENGTH).ok()
        };
        let was = length(&self.after, source)?;
        let worked = worked
            .and_then(|source| length(&self.base, source))
            .filter(|worked| *worked < was)
            .unwrap_or(0.0);
        // Whole hundredths, as values show (NF-21).
        let value = worked + (was - worked) * factor;
        let value = (value * 100.0 + 1e-6).floor() / 100.0;
        (value > 0.0 && value < was).then_some((was, value))
    }

    /// The smaller size of a parameter, where that says it best, so the
    /// size stays tied to its parameters (F-102): the one the change sets,
    /// when it grew and `source` follows it, or one that is the whole size
    /// and that only `feature` uses. A parameter that others use too keeps
    /// its value.
    fn sized_parameter(
        &self,
        source: &str,
        part: &str,
        feature: &Value,
        factor: f64,
    ) -> Option<Size> {
        let params = self.after.params();
        let sized = |name: &str, expression: Option<String>| {
            let worked = self.base.params().source(name).map(|_| name);
            let (was_mm, value_mm) = self.smaller(name, worked, factor)?;
            Some(Size {
                part: None,
                feature: None,
                parameter: Some(name.to_string()),
                field: "value",
                was_mm,
                value_mm,
                expression,
            })
        };
        let whole = params.source(source.trim()).map(|_| source.trim());
        if let Some(set) = self.parameter_set() {
            if whole == Some(set) {
                return sized(set, None);
            }
            let follows = params.dependents(set);
            let used = acw_core::expr::parse(source).ok()?.names();
            if !used.is_disjoint(&follows) && self.grew(set) {
                return sized(set, None);
            }
        }
        let name = whole?;
        let used = params.dependents(name);
        let users = features_using(&self.after, &used);
        let only = format!("{part}/{}", text(feature, "id")?);
        if used == BTreeSet::from([name.to_string()]) && users == [only] {
            return sized(name, expression(params.source(name)?));
        }
        None
    }

    /// Whether the length `name` is larger with the change than before it.
    fn grew(&self, name: &str) -> bool {
        let length = |state: &ProjectState| {
            let values = state.params().evaluate();
            values.resolve(name, Dimension::LENGTH).ok()
        };
        matches!((length(&self.base), length(&self.after)), (Some(a), Some(b)) if a < b)
    }

    /// The parameter the refused change sets, if it sets one.
    fn parameter_set(&self) -> Option<&str> {
        self.change
            .as_ref()
            .filter(|change| change.name() == "set_parameter")?
            .input
            .get("name")?
            .as_str()
    }

    /// Whether the refused change sets the parameter `name`.
    fn sets_parameter(&self, name: &str) -> bool {
        self.parameter_set() == Some(name)
    }

    /// Other places for the failed feature. It moves before a feature that
    /// comes earlier, the nearest first. A new one is always added last, so
    /// there the earlier feature moves after it instead.
    fn places(&self, at: &Place) -> Vec<Way> {
        let features = features_of(&self.base, &at.part);
        let relation = self.relation(at);
        if relation == Relation::Edited
            && self
                .change
                .as_ref()
                .is_some_and(|c| c.input.get("move_after").is_some_and(|m| !m.is_null()))
        {
            return Vec::new();
        }
        let end = match relation {
            Relation::New => features.len(),
            _ => position(features, &at.feature).unwrap_or(0),
        };
        features[..end]
            .iter()
            .rev()
            // A sketch makes no solid, so its place decides nothing.
            .filter(|f| text(f, "type") != Some("sketch") && !suppressed(f))
            .filter_map(|f| text(f, "id"))
            .take(PLACES)
            .map(|other| match relation {
                Relation::New => Way::Aside {
                    aside: vec![other.to_string()],
                },
                _ => Way::Before {
                    other: other.to_string(),
                },
            })
            .collect()
    }

    /// The calls that make a fix, and whether the refused change is among
    /// them. `None` when the fix cannot be written as calls.
    fn calls(&self, way: &Way) -> Option<(Vec<FixCall>, bool)> {
        let at = self.at.as_ref()?;
        let relation = self.relation(at);
        let mut change = self.change.clone();
        let mut calls = Vec::new();
        match way {
            Way::LookForFaces => return None,
            Way::Smaller { sizes, .. } => {
                for size in sizes {
                    self.set_size(size, &mut change, &mut calls)?;
                }
            }
            Way::Set { size, .. } => self.set_size(size, &mut change, &mut calls)?,
            Way::Straighten => self.set_field(at, "ruled", json!(true), &mut change, &mut calls)?,
            Way::Redraw {
                shapes, parameters, ..
            } => {
                for size in parameters {
                    self.set_size(size, &mut change, &mut calls)?;
                }
                for shape in shapes {
                    self.draw(shape, &mut change, &mut calls)?;
                }
            }
            Way::Nearer { value, .. } => {
                let unit = value.dimension.unit_symbol();
                let value = format!("{} {unit}", value.value);
                change.as_mut()?.input["value"] = json!(value.trim_end());
            }
            Way::AllPieces | Way::Repick { .. } => {
                let fields = self.rewritten(at, &at.feature, way)?;
                if fields.is_empty() {
                    return None;
                }
                let aside: &[String] = match way {
                    Way::Repick { aside, .. } => aside,
                    _ => &[],
                };
                match relation {
                    Relation::New => {
                        let change = change.as_mut()?;
                        for (key, value) in fields {
                            change.input[key] = value;
                        }
                    }
                    Relation::Edited => {
                        let change = change.as_mut()?;
                        for (key, value) in fields {
                            change.set(&key, value);
                        }
                    }
                    Relation::Other => {
                        let mut mend = FixCall::set_feature(&at.part, &at.feature);
                        for (key, value) in fields {
                            mend.set(&key, value);
                        }
                        if aside.is_empty() {
                            calls.push(mend);
                        } else {
                            let order = self.in_order(&at.part, aside);
                            for id in order.iter().rev() {
                                calls.push(FixCall::suppress(&at.part, id, true));
                            }
                            calls.push(change.take()?);
                            for id in order {
                                let mut back = FixCall::suppress(&at.part, &id, false);
                                for (key, value) in self.rewritten(at, &id, way)? {
                                    back.set(&key, value);
                                }
                                calls.push(back);
                            }
                            return Some((calls, true));
                        }
                    }
                }
            }
            Way::Before { other } => {
                let features = features_of(&self.base, &at.part);
                let to = match position(features, other)? {
                    0 => START,
                    index => text(&features[index - 1], "id")?,
                };
                if relation == Relation::Edited {
                    change.as_mut()?.input["move_after"] = json!(to);
                } else {
                    let mut call = FixCall::set_feature(&at.part, &at.feature);
                    call.input["move_after"] = json!(to);
                    calls.push(call);
                }
            }
            Way::Aside { aside } => {
                let order = self.in_order(&at.part, aside);
                for id in order.iter().rev() {
                    calls.push(FixCall::suppress(&at.part, id, true));
                }
                calls.push(change.take()?);
                let mut after = at.feature.clone();
                for id in order {
                    let mut call = FixCall::suppress(&at.part, &id, false);
                    call.input["move_after"] = json!(after);
                    calls.push(call);
                    after = id;
                }
                return Some((calls, true));
            }
            Way::Remove { features: gone } => {
                // The last ones first, so none goes while a later one that
                // is going too still uses it.
                let mut gone = gone.clone();
                gone.sort_by_key(|p| {
                    let index = position(features_of(&self.base, &p.part), &p.feature);
                    (p.part.clone(), std::cmp::Reverse(index))
                });
                for place in &gone {
                    calls.push(FixCall {
                        tool: "delete_feature".into(),
                        input: json!({ "part": place.part, "id": place.feature }),
                    });
                }
                // An edit of a feature that goes has nothing left to edit.
                if gone.iter().any(|p| self.relation(p) == Relation::Edited) {
                    change = None;
                }
            }
        }
        let keeps_change = change.is_some();
        calls.extend(change);
        Some((calls, keeps_change))
    }

    /// Sets `size` in the refused change where that sets it, or else in
    /// `calls`, which come before the change.
    fn set_size(
        &self,
        size: &Size,
        change: &mut Option<FixCall>,
        calls: &mut Vec<FixCall>,
    ) -> Option<()> {
        if let Some(name) = &size.parameter {
            let value = json!(format!("{} mm", size.value_mm));
            if self.sets_parameter(name) {
                change.as_mut()?.input["value"] = value;
            } else {
                calls.push(FixCall {
                    tool: "set_parameter".into(),
                    input: json!({ "name": name, "value": value }),
                });
            }
            return Some(());
        }
        let place = Place {
            part: size.part.clone()?,
            feature: size.feature.clone()?,
        };
        let key = format!("{}_mm", size.field);
        self.set_field(&place, &key, json!(size.value_mm), change, calls)
    }

    /// Sets the input `key` of the feature at `place` in the refused change
    /// where that makes or edits it, or else in `calls`, which come before the
    /// change.
    fn set_field(
        &self,
        place: &Place,
        key: &str,
        value: Value,
        change: &mut Option<FixCall>,
        calls: &mut Vec<FixCall>,
    ) -> Option<()> {
        let Place { part, feature } = place;
        match self.relation(place) {
            Relation::New => change.as_mut()?.input[key] = value,
            Relation::Edited => change.as_mut()?.set(key, value),
            Relation::Other => {
                let known = calls.iter_mut().find(|c: &&mut FixCall| {
                    c.input["part"] == json!(part) && c.input["id"] == json!(feature)
                });
                match known {
                    Some(call) => call.set(key, value),
                    None => {
                        let mut call = FixCall::set_feature(part, feature);
                        call.set(key, value);
                        calls.push(call);
                    }
                }
            }
        }
        Some(())
    }

    /// Draws `shape` with its new fields in the refused change where that
    /// draws it, or else in `calls`, which come before the change: one call
    /// for each sketch.
    fn draw(
        &self,
        shape: &Drawn,
        change: &mut Option<FixCall>,
        calls: &mut Vec<FixCall>,
    ) -> Option<()> {
        let Drawn {
            part,
            sketch,
            entity,
            ..
        } = shape;
        let redraw = |drawn: &mut Value| {
            for (key, value) in &shape.set {
                drawn[shape.shape.as_str()][*key] = value.clone();
            }
        };
        let in_change = change.as_mut();
        if let Some(drawn) = in_change.and_then(|change| change.drawn(part, sketch, entity)) {
            redraw(drawn);
            return Some(());
        }
        let numbers = Numbers {
            state: &self.after,
            part,
        };
        let mut drawn = numbers.entity_input(sketch, entity)?;
        redraw(&mut drawn);
        let known = calls.iter_mut().find(|call| {
            call.name() == "edit_sketch"
                && call.input["part"] == json!(part)
                && call.input["id"] == json!(sketch)
        });
        match known.and_then(|call| call.input["upsert"].as_array_mut()) {
            Some(upsert) => upsert.push(drawn),
            None => calls.push(FixCall {
                tool: "edit_sketch".into(),
                input: json!({ "part": part, "id": sketch, "upsert": [drawn] }),
            }),
        }
        Some(())
    }

    /// `ids` in the part's order of features.
    fn in_order(&self, part: &str, ids: &[String]) -> Vec<String> {
        features_of(&self.base, part)
            .iter()
            .filter_map(|f| text(f, "id"))
            .filter(|id| ids.iter().any(|i| i == id))
            .map(str::to_string)
            .collect()
    }

    /// What a fix does, as the window shows it.
    fn action(&self, way: &Way) -> Option<FixAction> {
        let feature = self.at.as_ref()?.feature.clone();
        let reference = || self.reference().or_else(|| self.error.reference.clone());
        Some(match way {
            Way::Smaller { sizes, .. } => FixAction::Smaller {
                sizes: sizes.clone(),
            },
            Way::Set { size, joins } => {
                let sizes = vec![size.clone()];
                match joins {
                    true => FixAction::Join { sizes },
                    false => FixAction::Smaller { sizes },
                }
            }
            Way::Redraw { action, .. } => action.clone(),
            Way::Nearer { name, was, value } => FixAction::Nearer {
                parameter: name.clone(),
                was: was.value,
                value: value.value,
                unit: was.dimension.unit_symbol(),
            },
            Way::Straighten => FixAction::Straighten { feature },
            Way::AllPieces => FixAction::AllPieces {
                feature,
                reference: reference()?,
            },
            Way::Repick { face, aside } => {
                let at = self.at.as_ref()?;
                let mut features = self.in_order(&at.part, aside);
                features.retain(|id| self.rewritten(at, id, way).is_some_and(|m| !m.is_empty()));
                if features.is_empty() {
                    features.push(feature);
                }
                FixAction::Repick {
                    features,
                    reference: reference()?,
                    face: face.clone(),
                }
            }
            Way::Before { other } => FixAction::Order {
                feature,
                place: Side::Before,
                other: other.clone(),
            },
            Way::Aside { aside } => FixAction::Order {
                feature: aside.first()?.clone(),
                place: Side::After,
                other: feature,
            },
            Way::Remove { features } => FixAction::Remove {
                features: features.clone(),
            },
            Way::LookForFaces => return None,
        })
    }

    /// The fix with the feature that failed next taken in, if it can be.
    fn grown(&self, candidate: Candidate, err: &ToolError) -> Option<Candidate> {
        let at = self.at.as_ref()?;
        let grown = candidate.grown + 1;
        if grown > MAX_GROWN {
            return None;
        }
        let place = Place {
            part: err.part.clone()?,
            feature: err.feature.clone()?,
        };
        let here = place.part == at.part;
        let way = match candidate.way {
            Way::Smaller { factor, mut sizes } if err.code == ErrorCode::KernelFailed => {
                let more = self.sizes(&place, factor);
                if more.is_empty() || more.iter().any(|size| sizes.contains(size)) {
                    return None;
                }
                sizes.extend(more);
                Way::Smaller { factor, sizes }
            }
            Way::Repick { face, aside } if self.relation(at) == Relation::Other => {
                self.change.as_ref()?;
                let next = if aside.is_empty() {
                    at.feature.clone()
                } else {
                    place.feature
                };
                Way::Repick {
                    face,
                    aside: taken_in(aside, next).filter(|_| here)?,
                }
            }
            Way::Aside { aside } => Way::Aside {
                aside: taken_in(aside, place.feature).filter(|_| here)?,
            },
            Way::Remove { mut features } => {
                if features.contains(&place) || self.relation(&place) != Relation::Other {
                    return None;
                }
                features.push(place);
                Way::Remove { features }
            }
            _ => return None,
        };
        Some(Candidate { way, grown })
    }

    /// The name of the face the failed reference means: from the error, or
    /// from the field it names.
    fn reference(&self) -> Option<String> {
        let at = self.at.as_ref()?;
        if let Some(name) = &self.error.reference {
            return (!name.starts_with("edge(")).then(|| name.clone());
        }
        let field = self.error.field.as_deref()?;
        if !(field == "face" || field.ends_with(".face") || field.contains("edge[")) {
            return None;
        }
        let features = features_of(&self.after, &at.part);
        let feature = &features[position(features, &at.feature)?];
        field_at(feature, field)?.as_str().map(str::to_string)
    }

    /// `name`, or the face name it is an alias for, in the failed part.
    fn resolved(&self, name: &str) -> String {
        self.at
            .as_ref()
            .and_then(|at| {
                self.base
                    .part(&at.part)
                    .or_else(|| self.after.part(&at.part))
            })
            .and_then(|graph| graph.get("aliases")?.get(name)?.as_str())
            .unwrap_or(name)
            .to_string()
    }

    /// The inputs of the feature `id` that hold the broken reference, with
    /// it mended, by their names in the add tool. A feature that came along
    /// because the change made it fail too may hold none.
    fn rewritten(&self, at: &Place, id: &str, way: &Way) -> Option<Map<String, Value>> {
        let features = features_of(&self.after, &at.part);
        let feature = &features[position(features, id)?];
        let input = to_input(feature);
        let mut out = Map::new();
        for (key, value) in input.as_object()? {
            let mut value = value.clone();
            let mended = match way {
                Way::Repick { face, .. } => {
                    let lost = self.resolved(&self.reference()?);
                    each_reference(&mut value, &mut |fields| {
                        let mut hit = false;
                        let single = fields.get_mut("face").into_iter();
                        let named =
                            |v: &Value| v.as_str().is_some_and(|name| self.resolved(name) == lost);
                        for name in single.filter(|v| named(v)) {
                            *name = json!(face);
                            hit = true;
                        }
                        let pair = fields.get_mut("edge").and_then(Value::as_array_mut);
                        for name in pair.into_iter().flatten().filter(|v| named(v)) {
                            *name = json!(face);
                            hit = true;
                        }
                        hit
                    })
                }
                Way::AllPieces => {
                    let split = self.error.reference.as_deref()?;
                    each_reference(&mut value, &mut |fields| {
                        let name = |v: &Value| v.as_str().map(|name| self.resolved(name));
                        let is_it = match (fields.get("face"), fields.get("edge")) {
                            (Some(face), _) => name(face).as_deref() == Some(split),
                            (None, Some(Value::Array(pair))) => {
                                let pair: Vec<String> = pair.iter().filter_map(name).collect();
                                format!("edge({})", pair.join(", ")) == split
                            }
                            _ => false,
                        };
                        if is_it {
                            fields.insert("expect".into(), json!("all"));
                        }
                        is_it
                    })
                }
                _ => false,
            };
            if mended {
                out.insert(key.clone(), value);
            }
        }
        Some(out)
    }

    /// Faces the failed feature could refer to instead of the lost one: of
    /// the same kind, for planar faces facing the same way, the nearest to
    /// where the lost one lay first (Appendix B, 5.1, rule 6). What the
    /// lost one was comes from the last good state, so a part that has none
    /// gets no proposal. A worker that dies or runs out of time is an error.
    fn faces_like_the_lost_one(&self, bench: &mut dyn Bench) -> Result<Vec<String>, ToolError> {
        let (Some(at), Some(lost)) = (&self.at, self.reference()) else {
            return Ok(Vec::new());
        };
        let lost = self.resolved(&lost);
        let faces = json!({ "what": "faces" });
        let Some(listed) = answered(bench.query(&self.base, &at.part, faces))? else {
            return Ok(Vec::new());
        };
        let report = answered(bench.rebuilt(&self.base, &at.part))?.flatten();
        let reported = report.as_ref().and_then(|r| {
            let entries = r.get("references")?.as_array()?;
            let names = |e: &&Value| text(e, "reference") == Some(lost.as_str());
            entries
                .iter()
                .filter(names)
                .find(|e| text(e, "feature") == Some(at.feature.as_str()))
                .or_else(|| entries.iter().find(names))
        });
        let entries = |listed: &Value| -> Vec<Value> {
            listed
                .get("faces")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let known = entries(&listed);
        let Some(was) = reported.or_else(|| {
            known
                .iter()
                .find(|e| text(e, "name") == Some(lost.as_str()))
        }) else {
            return Ok(Vec::new());
        };
        let around = json!({ "what": "bbox", "refs": [{ "face": lost, "expect": "all" }] });
        let centre = answered(bench.query(&self.base, &at.part, around))?.and_then(|m| {
            let bbox = m.get("bbox_mm")?;
            let (min, max) = (vector(bbox.get("min")?)?, vector(bbox.get("max")?)?);
            Some([0, 1, 2].map(|i| (min[i] + max[i]) / 2.0))
        });
        // The part as the failed feature meets it: that feature and all
        // after it left out.
        let Some(probe) = self.up_to(at) else {
            return Ok(Vec::new());
        };
        let mut what = json!({ "what": "faces" });
        if let Some(centre) = centre {
            what["near_mm"] = json!(centre);
        }
        let Some(listed) = answered(bench.query(&probe, &at.part, what))? else {
            return Ok(Vec::new());
        };
        let mut alike: Vec<(f64, String)> = entries(&listed)
            .iter()
            .filter(|face| text(face, "kind") == text(was, "kind"))
            .filter(|face| {
                let facing = |v: &Value| v.get("facing").and_then(vector);
                match (facing(was), facing(face)) {
                    (Some(a), Some(b)) => angle(a, b) <= ALIKE_RAD,
                    (None, None) => true,
                    _ => false,
                }
            })
            .filter_map(|face| {
                let distance = face.get("distance_mm").and_then(Value::as_f64);
                Some((distance.unwrap_or(0.0), text(face, "name")?.to_string()))
            })
            .filter(|(_, name)| *name != lost)
            .collect();
        alike.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        Ok(alike.into_iter().take(FACES).map(|(_, n)| n).collect())
    }

    /// The model with the change, and the failed part only up to the
    /// feature before `at`.
    fn up_to(&self, at: &Place) -> Option<ProjectState> {
        let mut graph = self.after.part(&at.part)?.clone();
        let list = graph.get_mut("features")?.as_array_mut()?;
        let index = position(list, &at.feature)?;
        for feature in &mut list[index..] {
            feature
                .as_object_mut()?
                .insert("suppressed".into(), json!(true));
        }
        let mut state = self.after.clone();
        state
            .apply(&ChangeSet::default().set_part(&at.part, graph))
            .ok()?;
        Some(state)
    }
}

impl FixCall {
    /// The tool's name without its version.
    fn name(&self) -> &str {
        self.tool.split('@').next().unwrap_or_default()
    }

    pub(crate) fn set_feature(part: &str, id: &str) -> Self {
        Self {
            tool: "set_feature".into(),
            input: json!({ "part": part, "id": id }),
        }
    }

    fn suppress(part: &str, id: &str, suppressed: bool) -> Self {
        let mut call = Self::set_feature(part, id);
        call.input["suppressed"] = json!(suppressed);
        call
    }

    /// The `entity` this call draws in `sketch` of `part`, if it does.
    fn drawn(&mut self, part: &str, sketch: &str, entity: &str) -> Option<&mut Value> {
        let edits = |key: &str, name: &str| text(&self.input, key) == Some(name);
        if !edits("part", part) || !edits("id", sketch) {
            return None;
        }
        let list = match self.name() {
            "add_sketch" => self.input.get_mut("entities")?,
            "edit_sketch" => self.input.get_mut("upsert")?,
            "set_feature" => self.input.get_mut("set")?.get_mut("entities")?,
            _ => return None,
        };
        let entities = list.as_array_mut()?;
        entities.iter_mut().find(|e| text(e, "id") == Some(entity))
    }

    /// Adds a field to a `set_feature`'s `set`.
    pub(crate) fn set(&mut self, key: &str, value: Value) {
        if !self.input["set"].is_object() {
            self.input["set"] = json!({});
        }
        self.input["set"][key] = value;
    }
}

/// `aside` with `next`, unless it is there already.
fn taken_in(mut aside: Vec<String>, next: String) -> Option<Vec<String>> {
    if aside.contains(&next) {
        return None;
    }
    aside.push(next);
    Some(aside)
}

/// Whether a failure says something about the part: a crash, a time limit
/// or a kernel that did not load does not.
pub(crate) fn about_the_part(err: &ToolError) -> bool {
    match err.code {
        ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded => false,
        ErrorCode::KernelFailed => err.feature.is_some(),
        _ => true,
    }
}

/// The answer to a question about the part, or `None` when the part has
/// none. Only a worker that died or ran out of time is an error: asked
/// again, it might have answered (NF-09).
fn answered<T>(asked: Result<T, ToolError>) -> Result<Option<T>, ToolError> {
    match asked {
        Ok(answer) => Ok(Some(answer)),
        Err(err)
            if matches!(
                err.code,
                ErrorCode::WorkerCrashed | ErrorCode::LimitExceeded
            ) =>
        {
            Err(err)
        }
        Err(_) => Ok(None),
    }
}

/// `source` when it is an expression of parameters, not a plain size.
pub(crate) fn expression(source: &str) -> Option<String> {
    let names = acw_core::expr::parse(source).ok()?.names();
    (!names.is_empty()).then(|| source.trim().to_string())
}

/// Whether two states hold the same parts and parameters, whatever their
/// records of why.
fn same_model(a: &ProjectState, b: &ProjectState) -> bool {
    a.params() == b.params()
        && a.part_ids().eq(b.part_ids())
        && a.part_ids().all(|id| a.part(id) == b.part(id))
}

pub(crate) fn features_of<'s>(state: &'s ProjectState, part: &str) -> &'s [Value] {
    state
        .part(part)
        .and_then(|graph| graph.get("features")?.as_array())
        .map_or(&[], Vec::as_slice)
}

pub(crate) fn position(features: &[Value], id: &str) -> Option<usize> {
    crate::edit::position(features, id)
}

pub(crate) fn text<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key)?.as_str()
}

pub(crate) fn suppressed(feature: &Value) -> bool {
    feature.get("suppressed") == Some(&Value::Bool(true))
}

/// The value at a field path as errors write it, such as
/// `edges[0].edge[1]`.
fn field_at<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    path.split(['.', '['])
        .filter(|step| !step.is_empty())
        .try_fold(value, |at, step| match step.strip_suffix(']') {
            Some(index) => at.get(index.parse::<usize>().ok()?),
            None => at.get(step),
        })
}

/// Runs `mend` on every face or edge reference in `value` (Appendix B,
/// 5.2), and says whether it mended one.
fn each_reference(
    value: &mut Value,
    mend: &mut dyn FnMut(&mut Map<String, Value>) -> bool,
) -> bool {
    match value {
        Value::Object(fields) => {
            let mut hit = false;
            if fields.contains_key("face") || fields.contains_key("edge") {
                hit = mend(fields);
            }
            for field in fields.values_mut() {
                hit |= each_reference(field, mend);
            }
            hit
        }
        Value::Array(items) => {
            let mut hit = false;
            for item in items {
                hit |= each_reference(item, mend);
            }
            hit
        }
        _ => false,
    }
}

pub(crate) fn vector(value: &Value) -> Option<[f64; 3]> {
    let numbers: Option<Vec<f64>> = value.as_array()?.iter().map(Value::as_f64).collect();
    numbers?.try_into().ok()
}

/// The angle between two unit vectors.
fn angle(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dot: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    dot.clamp(-1.0, 1.0).acos()
}

/// A fix in one plain sentence, with what becomes of the refused change.
pub(crate) fn label(action: &FixAction, change: Option<ChangeFate>) -> String {
    let joined = |items: Vec<String>| match items.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    let set = |sizes: &[Size]| {
        let each = sizes.iter().map(|s| {
            let name = match (&s.feature, &s.parameter) {
                (Some(feature), _) => format!("{feature}'s {}", s.field.replace('_', " ")),
                (None, parameter) => parameter.clone().unwrap_or_default(),
            };
            match &s.expression {
                None => format!("{name} to {} mm instead of {} mm", s.value_mm, s.was_mm),
                Some(expression) => format!(
                    "{name} to {} mm instead of {expression} ({} mm)",
                    s.value_mm, s.was_mm
                ),
            }
        });
        format!("Set {}", joined(each.collect()))
    };
    let what = match action {
        FixAction::Smaller { sizes } | FixAction::Thicker { sizes } => set(sizes),
        FixAction::Nearer {
            parameter,
            was,
            value,
            unit,
        } => {
            let [value, was] = [value, was].map(|n| format!("{n} {unit}").trim_end().to_string());
            format!("Set {parameter} to {value} instead of {was}")
        }
        FixAction::Join { sizes } => {
            format!("{}, so that the two sides hold together", set(sizes))
        }
        FixAction::Grow { face, by_mm } => {
            format!("Add {by_mm} mm of material at {face}, so that the two sides hold together")
        }
        FixAction::Straighten { feature } => {
            format!("Give {feature} straight sides from each profile to the next")
        }
        FixAction::Repick {
            features,
            reference,
            face,
        } => format!(
            "Put {} on {face} instead of {reference}",
            joined(features.clone())
        ),
        FixAction::AllPieces { feature, reference } => {
            format!("Let {feature} take every piece of {reference}")
        }
        FixAction::Order {
            feature,
            place,
            other,
        } => {
            let place = match place {
                Side::Before => "before",
                Side::After => "after",
            };
            format!("Build {feature} {place} {other}")
        }
        FixAction::Remove { features } => format!(
            "Remove {}",
            joined(features.iter().map(|p| p.feature.clone()).collect())
        ),
        FixAction::Roof { holes, shape } => {
            let shape = match shape {
                RoofShape::Teardrop => "teardrop",
                RoofShape::Flat => "flat",
            };
            format!("Give {} a {shape} top", joined(holes.clone()))
        }
        FixAction::Chamfer { fillets } => format!(
            "Make {} a chamfer of the same size instead of a fillet",
            joined(fillets.clone())
        ),
        FixAction::Bridge { holes, seats } => {
            let closed = format!(
                "Close {} with one layer, to be drilled out after the print",
                joined(holes.clone())
            );
            let seat = joined(seats.clone());
            match (holes.is_empty(), seats.is_empty()) {
                (_, true) => closed,
                (true, false) => format!("Build the shoulder of {seat} in steps"),
                (false, false) => format!("{closed}, and build the shoulder of {seat} in steps"),
            }
        }
        FixAction::Round { corners, mm, bevel } => {
            let what = if *bevel { "Bevel" } else { "Round" };
            let by = if *bevel { "a chamfer" } else { "a radius" };
            match corners {
                1 => format!("{what} one inside corner with {by} of {mm} mm"),
                n => format!("{what} {n} inside corners with {by} of {mm} mm"),
            }
        }
        FixAction::Foot { edges, mm } => match edges {
            1 => format!("Give the edge the part stands on a chamfer of {mm} mm"),
            n => format!("Give the {n} edges the part stands on a chamfer of {mm} mm"),
        },
        FixAction::Turn { face, up } => match (face, up) {
            (Some(face), _) => format!("Turn the part: lay it on {face}"),
            (None, up) => format!(
                "Turn the part: {} points up",
                up.as_deref().unwrap_or_default()
            ),
        },
        FixAction::Material(other) => {
            format!("Print it in {} instead of {}", other.name, other.was)
        }
        FixAction::Together { actions } => {
            // Two walls of one sketch get thicker by the same words.
            let mut each: Vec<String> = Vec::new();
            for action in actions {
                let text = label(action, None);
                if !each.contains(&text) {
                    each.push(text);
                }
            }
            each.join("; ")
        }
    };
    match change {
        Some(ChangeFate::Kept) => format!("{what}, and make the change"),
        Some(ChangeFate::Dropped) => format!("{what}, and leave the change out"),
        Some(ChangeFate::Corrected) | None => what,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_changes_twice_alike_is_said_once() {
        let turn = |to: &str| FixAction::Material(Box::new(material(to)));
        let actions = vec![turn("PETG"), turn("PETG"), turn("ABS")];
        assert_eq!(
            label(&FixAction::Together { actions }, None),
            "Print it in PETG instead of PLA; Print it in ABS instead of PLA"
        );
    }

    fn material(name: &str) -> OtherMaterial {
        OtherMaterial {
            id: name.to_lowercase(),
            was: "PLA".into(),
            name: name.into(),
            was_heat_c: None,
            heat_c: None,
            was_z_mpa: 1.0,
            z_mpa: 2.0,
            care: vec![],
        }
    }

    #[test]
    fn a_field_path_leads_to_its_value() {
        let feature =
            json!({ "on": { "face": "a.end" }, "edges": [{ "edge": ["a.end", "b.end"] }] });
        let at = |path| field_at(&feature, path).and_then(Value::as_str);
        assert_eq!(at("on.face"), Some("a.end"));
        assert_eq!(at("edges[0].edge[1]"), Some("b.end"));
        assert_eq!(at("edges[1].edge[1]"), None);
        assert_eq!(at("edges[x]"), None);
    }

    #[test]
    fn a_label_says_what_the_fix_does_and_what_becomes_of_the_change() {
        let size = |feature: &str, value_mm| Size {
            part: Some("plate".into()),
            feature: Some(feature.into()),
            parameter: None,
            field: "radius",
            was_mm: 3.0,
            value_mm,
            expression: None,
        };
        let smaller = FixAction::Smaller {
            sizes: vec![size("rim", 1.5), size("foot", 0.75)],
        };
        assert_eq!(
            label(&smaller, Some(ChangeFate::Kept)),
            "Set rim's radius to 1.5 mm instead of 3 mm and foot's radius to 0.75 mm instead \
             of 3 mm, and make the change"
        );
        let remove = FixAction::Remove {
            features: vec![Place {
                part: "plate".into(),
                feature: "rim".into(),
            }],
        };
        assert_eq!(
            label(&remove, Some(ChangeFate::Dropped)),
            "Remove rim, and leave the change out"
        );
        assert_eq!(label(&remove, None), "Remove rim");
    }
}
