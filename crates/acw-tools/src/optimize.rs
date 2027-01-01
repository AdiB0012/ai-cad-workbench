//! "Optimize for printing" (F-505, F-506; architecture, "Optimize for
//! printing"): the best way to lay a part down first, then every print fix it
//! still needs, as one list.
//!
//! A user who fixes one finding after the other fixes what a better way to
//! lie would have made needless. An [`Optimization`] looks at both together.
//! It tries the way the part lies now and the best-scored others, gives each
//! the fixes that way needs, and scores the part again with them. Every
//! [`Choice`] holds one way with its changes, and [`Optimization::best`] says
//! which one to take. No language model takes part, and every number comes
//! from the rules engine or from the part (AD-04).
//!
//! - **The fixes** are those of [`crate::print_fixes`], one after the other,
//!   each on the part as the ones before it left it, until no finding has one.
//! - **Sharp inside corners** across the main load the user named get a radius
//!   of half the thinner wall, or a chamfer where that would hang over
//!   ([`acw_rules::printability::CornerRounding`]). A screw's washer keeps
//!   its room.
//! - **The outer edges on the plate** get a small chamfer for the squash of
//!   the first layer ([`acw_rules::printability::FootChamfer`]).
//! - **Nothing else changes.** A size that another part depends on, a change
//!   that moves another part or gets in its way (F-112), and what a fit rests
//!   on are left alone, and [`Choice::left`] says so.
//! - **A part that is good stays.** The way it lies wins over one that scores
//!   less than [`BETTER_BY`] higher. The corners and the edges on the plate
//!   are no findings, so without anything else they are only offered
//!   ([`Choice::needed`]).
//!
//! Like the search for the fixes of one finding, it runs step by step: the
//! window goes on between two of them, and nothing changes until the user
//! accepts.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use acw_checks::acceptance::is_new;
use acw_checks::orientation::{BETTER_BY, Way};
use acw_checks::{Check, CheckResult, Status};
use acw_core::ProjectState;
use acw_rules::orientation::Axis;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::numbers::Numbers;
use crate::policy::Context;
use crate::print_fixes::{FindingSearch, Shared, fixable, keeps_faces, lay};
use crate::recovery::{FixAction, FixCall, Surroundings, about_the_part, label, text};
use crate::tools::optimize_part::{Optimized, OptimizedChange, Scores};

/// How many other ways to lie are tried, the best-scored first. Each takes
/// the checks and all the fixes it needs.
const WAYS: usize = 3;

/// The most changes one way gets: far more than a part of one screen needs.
const CHANGES: usize = 12;

/// How finely a radius is picked, in mm.
const RADIUS_STEP_MM: f64 = 0.1;

/// A change that is part of an optimization, which the user may leave out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Change {
    /// What it does, in one plain English sentence.
    pub label: String,
    #[serde(flatten)]
    pub action: FixAction,
    /// The check whose finding it is for. `None` for the chamfer at the foot,
    /// which no check asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
    /// Which of the changes before it, by place, it cannot do without.
    pub needs: Vec<usize>,
    #[serde(skip)]
    pub calls: Vec<FixCall>,
}

impl Change {
    /// Whether it is for a finding that holds the part back, rather than good
    /// practice for one that prints as it is.
    pub fn cures(&self) -> bool {
        self.check.is_some_and(|check| !check.only_notes())
    }
}

/// What an optimization leaves alone, and why.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Left {
    /// A size that other parts depend on.
    Shared(Shared),
    /// A change that would change or move other parts.
    Moves {
        change: FixAction,
        parts: Vec<String>,
    },
    /// A change that would put the part in the way of another.
    Clashes { change: FixAction },
    /// The corners and the edges on the plate of features whose size is a
    /// fit, and of teeth and letters.
    Fitted { features: Vec<String> },
    /// An inside corner between two faces.
    Corner {
        faces: [String; 2],
        /// Whether a screw's washer needs the room. Else no rounding fits.
        washer: bool,
    },
    /// The edges on the plate: a chamfer would take too much of what holds
    /// the part there.
    Foot,
}

impl Left {
    /// The same in one plain English sentence.
    pub fn label(&self) -> String {
        let listed = |names: &[String]| names.join(", ");
        match self {
            Self::Shared(size) => {
                let who = match (size.parts.as_slice(), size.layout) {
                    ([], _) => "the places of the parts depend".to_string(),
                    ([one], _) => format!("{one} depends"),
                    (many, _) => format!("{} depend", listed(many)),
                };
                format!(
                    "{}'s {} stays {} mm: {who} on {} too",
                    size.feature,
                    size.field.replace('_', " "),
                    size.mm,
                    size.expression
                )
            }
            Self::Moves { change, parts } => format!(
                "Not done: {}. It would change or move {}",
                lowered(&label(change, None)),
                listed(parts)
            ),
            Self::Clashes { change } => format!(
                "Not done: {}. The part would get in the way of another",
                lowered(&label(change, None))
            ),
            Self::Fitted { features } => format!(
                "The edges of {} stay: their size is what they fit",
                listed(features)
            ),
            Self::Corner { faces, washer } => {
                let why = if *washer {
                    "a screw's washer needs the room"
                } else {
                    "no rounding fits there"
                };
                format!(
                    "The corner between {} and {} stays: {why}",
                    faces[0], faces[1]
                )
            }
            Self::Foot => "The edges on the plate stay: a chamfer would leave too little of the \
                           part on it"
                .into(),
        }
    }
}

fn lowered(sentence: &str) -> String {
    let mut chars = sentence.chars();
    let first = chars.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(chars).collect()
}

/// One way to lay the part down, with every change it needs there.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// How the part scores as it is, laid this way.
    pub way: Way,
    /// The call that lays it so. `None` when it lies so now.
    pub turn: Option<FixCall>,
    pub changes: Vec<Change>,
    pub left: Vec<Left>,
    /// What the checks find with every change, but what the user accepted.
    pub open: Vec<CheckResult>,
    /// How it scores with every change.
    pub after: Way,
    /// The model with every change.
    pub state: ProjectState,
}

impl Choice {
    /// Whether anything here is needed: another way to lie, or a change for a
    /// finding. Without that, its changes are only good practice.
    pub fn needed(&self) -> bool {
        self.turn.is_some() || self.changes.iter().any(Change::cures)
    }

    /// The calls that lay the part this way and make the changes `kept`, by
    /// place.
    pub fn calls(&self, kept: &BTreeSet<usize>) -> Vec<FixCall> {
        let kept = self
            .changes
            .iter()
            .enumerate()
            .filter(|(at, _)| kept.contains(at))
            .flat_map(|(_, change)| change.calls.clone());
        self.turn.iter().cloned().chain(kept).collect()
    }

    /// How many checks fail, and whether it holds on the plate and fits the
    /// printer at all.
    fn trouble(&self) -> (bool, usize) {
        let fails = self.open.iter().filter(|r| r.status == Status::Fail);
        (!self.after.prints(), fails.count())
    }

    /// Whether it is worth taking instead of `other`.
    fn beats(&self, other: &Self) -> bool {
        if self.trouble() != other.trouble() {
            return self.trouble() < other.trouble();
        }
        let ahead = self.after.score - other.after.score;
        if ahead.abs() >= BETTER_BY {
            return ahead > 0.0;
        }
        let less = |choice: &Self| {
            (
                choice.open.len(),
                choice.turn.is_some(),
                choice.changes.len(),
            )
        };
        less(self) < less(other)
    }
}

/// The search for the best way to print a part, with every change it needs.
pub struct Optimization {
    ctx: Context,
    part: String,
    base: ProjectState,
    looked: Looked,
    waiting: VecDeque<Start>,
    work: Option<Work>,
    choices: Vec<Choice>,
    best: usize,
    stopped: Option<ToolError>,
}

/// What the part is before anything changes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Looked {
    /// What the checks find of the part as it lies. `None` until they said
    /// so, and for a part that cannot lie as it was laid.
    pub results: Option<Vec<CheckResult>>,
    /// The checks whose warning the user accepted.
    pub accepted: Vec<Check>,
    /// How it lies now; `None` for a part that cannot lie as it was laid.
    pub way: Option<Way>,
    /// How many ways to lie were compared by their score.
    pub ways: usize,
}

/// A way to lie that waits to be tried.
struct Start {
    way: Way,
    turn: Option<FixCall>,
}

/// The one thing a [`Work`] does for a print that went wrong (F-907).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Only {
    /// The fixes of the part's shape for what these checks find.
    Findings(&'static [Check]),
    /// The sharp inside corners across this load, whether or not the user
    /// named it.
    Corners(Axis),
    Foot,
}

/// One kind of change alone, on the part as it lies: what a print that went
/// wrong asks for (F-907). It keeps the rules of an optimization: each change
/// is tried through the rebuild and every check, and nothing else changes.
pub(crate) struct Alone(Work);

impl Alone {
    /// The fixes of the part's shape for what `checks` find among `results`.
    pub(crate) fn findings(
        state: &ProjectState,
        way: &Way,
        results: Vec<CheckResult>,
        checks: &'static [Check],
    ) -> Self {
        Self::new(state, way, results, Only::Findings(checks))
    }

    /// The sharp inside corners across `load`, rounded.
    pub(crate) fn corners(
        state: &ProjectState,
        way: &Way,
        results: Vec<CheckResult>,
        load: Axis,
    ) -> Self {
        Self::new(state, way, results, Only::Corners(load))
    }

    /// The edges on the plate, with a chamfer.
    pub(crate) fn foot(state: &ProjectState, way: &Way, results: Vec<CheckResult>) -> Self {
        Self::new(state, way, results, Only::Foot)
    }

    fn new(state: &ProjectState, way: &Way, results: Vec<CheckResult>, only: Only) -> Self {
        let start = Start {
            way: way.clone(),
            turn: None,
        };
        Self(Work {
            results,
            only: Some(only),
            step: match only {
                Only::Findings(_) => Step::Next,
                Only::Corners(_) => Step::Ask(Extras::Corners),
                Only::Foot => Step::Ask(Extras::Foot),
            },
            ..Work::new(start, state)
        })
    }

    pub(crate) fn is_done(&self) -> bool {
        matches!(self.0.step, Step::Done)
    }

    /// One rebuild, one round of checks or one question to the worker.
    pub(crate) fn step(
        &mut self,
        bench: &mut dyn Surroundings,
        ctx: &Context,
        part: &str,
    ) -> Result<(), ToolError> {
        self.0.go_on(bench, ctx, part)
    }

    /// The changes that work, one after the other, and what was left alone.
    pub(crate) fn found(self) -> (Vec<Change>, Vec<Left>) {
        (self.0.changes, self.0.left)
    }
}

/// One way being tried.
struct Work {
    start: Start,
    state: ProjectState,
    results: Vec<CheckResult>,
    accepted: Vec<Check>,
    changes: Vec<Change>,
    left: Vec<Left>,
    /// The checks whose finding no fix helps.
    tried: BTreeSet<Check>,
    /// How it scores with the changes.
    after: Option<Way>,
    /// All it does, when it is no optimization.
    only: Option<Only>,
    step: Step,
}

/// What is done next of a way.
enum Step {
    /// Lay the part down.
    Lay,
    /// Run the checks.
    Check,
    /// Look for a fix of the next finding.
    Next,
    Fix(Box<FindingSearch>),
    /// Ask where a rounding or a chamfer goes that no finding calls for.
    Ask(Extras),
    /// Try them, the one that runs first.
    Extras(Extras, VecDeque<Extra>, Option<Box<Running>>),
    /// Score the part with every change.
    Score,
    Done,
}

/// What is good practice for a part that prints as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extras {
    /// The sharp inside corners across the main load.
    Corners,
    /// The outer edges on the plate.
    Foot,
}

/// A rounding or a chamfer to try.
struct Extra {
    edges: Vec<Edge>,
    mm: f64,
    /// A chamfer rather than a rounding.
    bevel: bool,
}

struct Running {
    extra: Extra,
    action: FixAction,
    call: FixCall,
    /// The part with it.
    state: ProjectState,
}

/// An edge as the worker's `foot` and `corners` give it: by the two faces
/// beside it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Edge {
    body: String,
    faces: [String; 2],
    /// Whether the two faces share more than one.
    several: bool,
}

#[derive(Deserialize)]
struct FootEdge {
    #[serde(flatten)]
    edge: Edge,
    length_mm: f64,
}

#[derive(Deserialize)]
struct Foot {
    edges: Vec<FootEdge>,
    kept: Vec<String>,
    contact_mm2: f64,
}

#[derive(Deserialize)]
struct Corner {
    #[serde(flatten)]
    edge: Edge,
    wall_mm: Option<f64>,
    holes: Vec<Opening>,
    /// A rounding there would hang over.
    under: bool,
}

/// A round opening in a face beside a corner.
#[derive(Deserialize)]
struct Opening {
    /// The face behind it, such as the hole's wall.
    face: Option<String>,
    d_mm: f64,
    /// From its rim to the corner.
    gap_mm: f64,
}

#[derive(Deserialize)]
struct Corners {
    corners: Vec<Corner>,
    kept: Vec<String>,
}

impl Optimization {
    /// The search for `part` of `base`, whose changes `ctx` asks for.
    pub(crate) fn new(ctx: Context, base: ProjectState, part: &str) -> Self {
        Self {
            ctx,
            part: part.to_string(),
            base,
            looked: Looked::default(),
            waiting: VecDeque::new(),
            work: None,
            choices: Vec::new(),
            best: 0,
            stopped: None,
        }
    }

    pub fn part(&self) -> &str {
        &self.part
    }

    /// The part before anything changes.
    pub fn looked(&self) -> &Looked {
        &self.looked
    }

    /// The ways that were tried, in the order they were: the one the part
    /// lies in now first, if it lies in one.
    pub fn choices(&self) -> &[Choice] {
        &self.choices
    }

    /// The place in [`Optimization::choices`] of the one to take.
    pub fn best(&self) -> usize {
        self.best
    }

    /// Why it ended before it had tried everything: the part cannot be
    /// checked, or the worker crashed or took too long.
    pub fn stopped(&self) -> Option<&ToolError> {
        self.stopped.as_ref()
    }

    pub fn is_searching(&self) -> bool {
        self.stopped.is_none()
            && (self.looked.ways == 0 || self.work.is_some() || !self.waiting.is_empty())
    }

    /// How many of the ways to try were tried, and how many there are. The
    /// second is 0 until that is known.
    pub fn progress(&self) -> (usize, usize) {
        let tried = self.choices.len();
        let left = self.waiting.len() + usize::from(self.work.is_some());
        (tried, tried + left)
    }

    /// One rebuild, one round of checks or one question to the worker.
    pub(crate) fn step(&mut self, bench: &mut dyn Surroundings) {
        if !self.is_searching() {
            return;
        }
        let done = if self.looked.ways == 0 {
            self.look(bench)
        } else {
            self.go_on(bench)
        };
        if let Err(err) = done {
            self.work = None;
            self.waiting.clear();
            self.stopped = Some(err);
        }
    }

    /// How the part is now, and which ways are worth a try.
    fn look(&mut self, bench: &mut dyn Surroundings) -> Result<(), ToolError> {
        let mut ways = bench.ways(&self.base, &self.part)?;
        self.looked.ways = ways.len().max(1);
        if let Some(at) = ways.iter().position(|way| way.chosen) {
            let now = ways.remove(at);
            self.looked.way = Some(now.clone());
            self.waiting.push_back(Start {
                way: now,
                turn: None,
            });
        }
        let others = ways.into_iter().filter(Way::prints).filter_map(|way| {
            let turn = Some(lay(&self.part, &way)?);
            Some(Start { way, turn })
        });
        self.waiting.extend(others.take(WAYS));
        if self.waiting.is_empty() {
            return Err(ToolError::invalid(
                "part",
                "no way to lay the part down holds on the plate and fits the printer",
            )
            .in_part(&self.part));
        }
        Ok(())
    }

    fn go_on(&mut self, bench: &mut dyn Surroundings) -> Result<(), ToolError> {
        let Some(mut work) = self.work.take() else {
            while let Some(start) = self.waiting.pop_front() {
                if self.could_win(&start.way) {
                    self.work = Some(Work::new(start, &self.base));
                    return Ok(());
                }
            }
            return Ok(());
        };
        match work.go_on(bench, &self.ctx, &self.part) {
            Ok(()) => {}
            // The part cannot lie this way after all, or a fix cannot be
            // tried: the others may still.
            Err(err) if about_the_part(&err) && work.start.turn.is_some() => return Ok(()),
            Err(err) => return Err(err),
        }
        if work.start.turn.is_none() && self.looked.results.is_none() && work.checked() {
            self.looked.results = Some(work.results.clone());
            self.looked.accepted.clone_from(&work.accepted);
        }
        match work.done() {
            Ok(choice) => {
                if self.choices.is_empty() || choice.beats(&self.choices[self.best]) {
                    self.best = self.choices.len();
                }
                self.choices.push(*choice);
            }
            Err(open) => self.work = Some(*open),
        }
        Ok(())
    }

    /// Whether `way` may still beat the best one found, if its fixes took all
    /// its support away.
    fn could_win(&self, way: &Way) -> bool {
        let Some(best) = self.choices.get(self.best) else {
            return true;
        };
        let weight = acw_checks::rules().map_or(1.0, |rules| rules.orientation.support_weight);
        let most = way.score + weight * (100.0 - way.support_score);
        let clean = best.open.is_empty() && best.after.prints();
        let margin = if clean { BETTER_BY } else { -BETTER_BY };
        !best.after.prints() || most >= best.after.score + margin
    }
}

impl Work {
    fn new(start: Start, base: &ProjectState) -> Self {
        let step = if start.turn.is_some() {
            Step::Lay
        } else {
            Step::Check
        };
        Self {
            start,
            state: base.clone(),
            results: Vec::new(),
            accepted: Vec::new(),
            changes: Vec::new(),
            left: Vec::new(),
            tried: BTreeSet::new(),
            after: None,
            only: None,
            step,
        }
    }

    fn checked(&self) -> bool {
        !matches!(self.step, Step::Lay | Step::Check)
    }

    /// The findings nobody accepted.
    fn open(&self) -> impl Iterator<Item = &CheckResult> {
        self.results
            .iter()
            .filter(|r| fixable(r) && !self.accepted.contains(&r.check))
    }

    /// The choice it came to, or the work itself while there is more to do.
    fn done(self) -> Result<Box<Choice>, Box<Self>> {
        if !matches!(self.step, Step::Done) {
            return Err(Box::new(self));
        }
        let open = self.open().cloned().collect();
        Ok(Box::new(Choice {
            after: self.after.unwrap_or_else(|| self.start.way.clone()),
            way: self.start.way,
            turn: self.start.turn,
            changes: self.changes,
            left: self.left,
            open,
            state: self.state,
        }))
    }

    fn go_on(
        &mut self,
        bench: &mut dyn Surroundings,
        ctx: &Context,
        part: &str,
    ) -> Result<(), ToolError> {
        self.step = match std::mem::replace(&mut self.step, Step::Done) {
            Step::Lay => {
                if let Some(turn) = &self.start.turn {
                    self.state = bench.run(ctx, &self.state, turn)?;
                }
                Step::Check
            }
            Step::Check => {
                self.results = bench.checks(&self.state, part)?;
                self.accepted = bench.accepted(&self.state, part)?;
                Step::Next
            }
            Step::Next => self.next_finding(part),
            Step::Fix(search) => self.fix(bench, ctx, part, search)?,
            Step::Ask(extras) => {
                let found = match extras {
                    Extras::Corners => self.corners(bench, part)?,
                    Extras::Foot => self.foot(bench, part)?,
                };
                Step::Extras(extras, found, None)
            }
            Step::Extras(_, waiting, None) if waiting.is_empty() && self.only.is_some() => {
                Step::Done
            }
            Step::Extras(Extras::Corners, waiting, None) if waiting.is_empty() => {
                Step::Ask(Extras::Foot)
            }
            Step::Extras(Extras::Foot, waiting, None) if waiting.is_empty() => Step::Score,
            Step::Extras(extras, mut waiting, None) => {
                let running = self.try_next(bench, ctx, part, extras, &mut waiting)?;
                Step::Extras(extras, waiting, running)
            }
            Step::Extras(extras, mut waiting, Some(running)) => {
                self.judge(bench, part, extras, &mut waiting, *running)?;
                Step::Extras(extras, waiting, None)
            }
            Step::Score => {
                self.score(bench, part)?;
                Step::Done
            }
            Step::Done => Step::Done,
        };
        Ok(())
    }

    // ---- Findings ----------------------------------------------------------

    fn next_finding(&self, part: &str) -> Step {
        let asked = |check: Check| match self.only {
            Some(Only::Findings(checks)) => checks.contains(&check),
            _ => true,
        };
        let next = self
            .open()
            .find(|r| asked(r.check) && !self.tried.contains(&r.check));
        let search = next.filter(|_| self.changes.len() < CHANGES).and_then(|r| {
            FindingSearch::of_shape(self.state.clone(), part, r.check, self.results.clone())
        });
        match search {
            Some(search) => Step::Fix(Box::new(search)),
            None if self.only.is_some() => Step::Done,
            None => Step::Ask(Extras::Corners),
        }
    }

    fn fix(
        &mut self,
        bench: &mut dyn Surroundings,
        ctx: &Context,
        part: &str,
        mut search: Box<FindingSearch>,
    ) -> Result<Step, ToolError> {
        search.step(bench);
        if let Some(err) = search.stopped() {
            return Err(err.clone());
        }
        let check = search.finding().check;
        let Some(fix) = search.fixes().into_iter().next() else {
            if search.is_searching() {
                return Ok(Step::Fix(search));
            }
            for shared in search.shared() {
                self.leave(Left::Shared(shared.clone()));
            }
            self.tried.insert(check);
            return Ok(Step::Next);
        };
        let mut state = self.state.clone();
        for call in &fix.calls {
            state = bench.run(ctx, &state, call)?;
        }
        if let Some(left) = self.disturbs(bench, part, &state, &fix.action)? {
            self.leave(left);
            search.refuse();
            return Ok(Step::Fix(search));
        }
        for shared in search.shared() {
            self.leave(Left::Shared(shared.clone()));
        }
        let results = bench.checks(&state, part)?;
        self.keep(fix.action, Some(check), fix.calls, state, results);
        self.accepted = bench.accepted(&self.state, part)?;
        Ok(Step::Next)
    }

    /// What of the project around the part the change to `after` would
    /// disturb.
    fn disturbs(
        &self,
        bench: &mut dyn Surroundings,
        part: &str,
        after: &ProjectState,
        action: &FixAction,
    ) -> Result<Option<Left>, ToolError> {
        let parts = bench.others(&self.state, after, part)?;
        let change = action.clone();
        if !parts.is_empty() {
            return Ok(Some(Left::Moves { change, parts }));
        }
        // A roof, a bridge and a chamfer at an outer edge add nothing outside
        // the holes and the body as they are.
        let adds = matches!(action, FixAction::Thicker { .. } | FixAction::Round { .. });
        let clashes = adds && bench.clashes(&self.state, after, part);
        Ok(clashes.then_some(Left::Clashes { change }))
    }

    fn leave(&mut self, left: Left) {
        if !self.left.contains(&left) {
            self.left.push(left);
        }
    }

    fn keep(
        &mut self,
        action: FixAction,
        check: Option<Check>,
        calls: Vec<FixCall>,
        state: ProjectState,
        results: Vec<CheckResult>,
    ) {
        let needs = needs(&self.changes, &calls);
        self.changes.push(Change {
            label: label(&action, None),
            action,
            check,
            needs,
            calls,
        });
        self.state = state;
        self.results = results;
    }

    // ---- Corners and the foot ----------------------------------------------

    /// The sharp inside corners the check notes, each with the radius it
    /// takes. Those with the same one are one change.
    fn corners(
        &mut self,
        bench: &mut dyn Surroundings,
        part: &str,
    ) -> Result<VecDeque<Extra>, ToolError> {
        let noted = self.results.iter().find(|r| {
            r.check == Check::SharpCorner
                && r.status == Status::Note
                && !self.accepted.contains(&r.check)
        });
        let named = || crate::orientation::of(&self.state, part).and_then(|o| o.load);
        let load = match self.only {
            // It broke, so its corners are looked at whatever was noted.
            Some(Only::Corners(load)) => Some(load),
            _ => noted.and_then(|_| named()),
        };
        let Some(load) = load else {
            return Ok(VecDeque::new());
        };
        let rules = rules(part)?;
        let least = rules.corner_rounding.least_nozzles * bench.nozzle_mm(&self.state, part)?;
        let asked = json!({
            "what": "corners",
            "load": load.name(),
            "max_turn_deg": rules.sharp_corner.max_turn_deg,
            "max_deg": rules.overhang.max_deg,
        });
        let answer: Corners = read(bench.query(&self.state, part, asked)?, "corners", part)?;
        self.leave_fitted(answer.kept);
        let mut groups: BTreeMap<(String, bool, i64), Vec<Edge>> = BTreeMap::new();
        for corner in answer.corners {
            let wanted = corner.wall_mm.map(|wall| {
                (rules.corner_rounding.wall_share * wall / RADIUS_STEP_MM - 1e-6).ceil()
            });
            let room = corner
                .holes
                .iter()
                .map(|hole| hole.gap_mm - self.ring(part, hole, rules.corner_rounding.washer_share))
                .fold(f64::INFINITY, f64::min);
            let steps = wanted
                .unwrap_or(0.0)
                .min((room / RADIUS_STEP_MM + 1e-6).floor());
            if steps * RADIUS_STEP_MM + 1e-9 < least {
                self.leave(Left::Corner {
                    faces: corner.edge.faces,
                    washer: room < least,
                });
                continue;
            }
            let steps = i64::from(steps.min(1e6) as i32);
            groups
                .entry((corner.edge.body.clone(), corner.under, steps))
                .or_default()
                .push(corner.edge);
        }
        Ok(groups
            .into_iter()
            .map(|((_, bevel, steps), edges)| Extra {
                edges,
                mm: rounded(steps as f64 * RADIUS_STEP_MM),
                bevel,
            })
            .collect())
    }

    /// How wide a ring round `hole` a washer needs beside it. An opening that
    /// no screw goes through, such as a counterbore, needs none.
    fn ring(&self, part: &str, hole: &Opening, washer_share: f64) -> f64 {
        let numbers = Numbers {
            state: &self.state,
            part,
        };
        let made_by = hole
            .face
            .as_deref()
            .and_then(|face| acw_core::names::FaceName::parse(face).ok())
            .map(|face| crate::numbers::copied(face).feature);
        let screwed = made_by
            .and_then(|id| numbers.feature(&id, "hole"))
            .is_some_and(takes_screw);
        if screwed {
            hole.d_mm * (washer_share - 1.0) / 2.0
        } else {
            0.0
        }
    }

    /// The outer edges on the plate, as one chamfer for each body.
    fn foot(
        &mut self,
        bench: &mut dyn Surroundings,
        part: &str,
    ) -> Result<VecDeque<Extra>, ToolError> {
        let rules = &rules(part)?.foot_chamfer;
        let mm = rounded(rules.nozzles * bench.nozzle_mm(&self.state, part)?);
        let asked = json!({
            "what": "foot",
            "max_lean_deg": rules.max_lean_deg,
            "distance_mm": mm,
        });
        let answer: Foot = read(bench.query(&self.state, part, asked)?, "foot", part)?;
        self.leave_fitted(answer.kept);
        let taken: f64 = answer.edges.iter().map(|edge| edge.length_mm * mm).sum();
        if answer.edges.is_empty() {
            return Ok(VecDeque::new());
        }
        if taken > rules.max_contact_share * answer.contact_mm2 {
            self.leave(Left::Foot);
            return Ok(VecDeque::new());
        }
        let mut bodies: BTreeMap<String, Vec<Edge>> = BTreeMap::new();
        for FootEdge { edge, .. } in answer.edges {
            bodies.entry(edge.body.clone()).or_default().push(edge);
        }
        let extra = |edges| Extra {
            edges,
            mm,
            bevel: true,
        };
        Ok(bodies.into_values().map(extra).collect())
    }

    fn leave_fitted(&mut self, kept: Vec<String>) {
        if kept.is_empty() {
            return;
        }
        let known = self.left.iter_mut().find_map(|left| match left {
            Left::Fitted { features } => Some(features),
            _ => None,
        });
        match known {
            Some(features) => {
                features.extend(kept);
                features.sort();
                features.dedup();
            }
            None => self.left.push(Left::Fitted { features: kept }),
        }
    }

    /// Makes the next rounding or chamfer on a copy of the part.
    fn try_next(
        &mut self,
        bench: &mut dyn Surroundings,
        ctx: &Context,
        part: &str,
        extras: Extras,
        waiting: &mut VecDeque<Extra>,
    ) -> Result<Option<Box<Running>>, ToolError> {
        let Some(extra) = waiting.pop_front() else {
            return Ok(None);
        };
        let Some((action, call)) = self.written(part, extras, &extra) else {
            return Ok(None);
        };
        match bench.run(ctx, &self.state, &call) {
            Ok(state) => Ok(Some(Box::new(Running {
                extra,
                action,
                call,
                state,
            }))),
            Err(err) if about_the_part(&err) => {
                self.one_by_one(extras, waiting, extra, None);
                Ok(None)
            }
            Err(err) => Err(err),
        }
    }

    /// Keeps the rounding or chamfer that was made, if the part is as good
    /// with it.
    fn judge(
        &mut self,
        bench: &mut dyn Surroundings,
        part: &str,
        extras: Extras,
        waiting: &mut VecDeque<Extra>,
        running: Running,
    ) -> Result<(), ToolError> {
        let Running {
            extra,
            action,
            call,
            state,
        } = running;
        let results = bench.checks(&state, part)?;
        let known = |now: &CheckResult| {
            let was = self.results.iter().find(|was| was.check == now.check);
            !is_new(was, now)
        };
        let sound =
            results.iter().all(known) && keeps_faces(bench, part, &self.state, &state, &[])?;
        let left = if sound {
            self.disturbs(bench, part, &state, &action)?
        } else {
            None
        };
        if sound && left.is_none() {
            if extras == Extras::Foot && !self.still_holds(bench, part, &state)? {
                self.leave(Left::Foot);
                return Ok(());
            }
            let check = (extras == Extras::Corners).then_some(Check::SharpCorner);
            self.keep(action, check, vec![call], state, results);
        } else {
            self.one_by_one(extras, waiting, extra, left);
        }
        Ok(())
    }

    /// Whether the plate holds the part with what is left of its foot in
    /// `state`, as it did before.
    fn still_holds(
        &self,
        bench: &mut dyn Surroundings,
        part: &str,
        state: &ProjectState,
    ) -> Result<bool, ToolError> {
        if !self.start.way.holds {
            return Ok(true);
        }
        let ways = bench.ways(state, part)?;
        Ok(ways.iter().find(|way| way.chosen).is_none_or(|w| w.holds))
    }

    /// Where several edges do not take `extra` together, each is tried by
    /// itself. One that does not take it alone stays, for the reason `left`.
    fn one_by_one(
        &mut self,
        extras: Extras,
        waiting: &mut VecDeque<Extra>,
        extra: Extra,
        left: Option<Left>,
    ) {
        let Extra { edges, mm, bevel } = extra;
        if edges.len() > 1 {
            for edge in edges.into_iter().rev() {
                waiting.push_front(Extra {
                    edges: vec![edge],
                    mm,
                    bevel,
                });
            }
            return;
        }
        let corner = edges.into_iter().next().map(|edge| Left::Corner {
            faces: edge.faces,
            washer: false,
        });
        // A foot without its chamfer is nothing to tell.
        if let Some(left) = left.or(corner.filter(|_| extras == Extras::Corners)) {
            self.leave(left);
        }
    }

    /// The call that rounds or bevels the edges of `extra`.
    fn written(&self, part: &str, extras: Extras, extra: &Extra) -> Option<(FixAction, FixCall)> {
        let numbers = Numbers {
            state: &self.state,
            part,
        };
        let (name, why, action) = match extras {
            Extras::Corners => (
                if extra.bevel {
                    "corner_chamfer"
                } else {
                    "corner_round"
                },
                "Spreads the load where it turns the corner, so the part does not crack there",
                FixAction::Round {
                    corners: extra.edges.len(),
                    mm: extra.mm,
                    bevel: extra.bevel,
                },
            ),
            Extras::Foot => (
                "foot_chamfer",
                "Takes up the squash of the first layer, so the part keeps its size at the plate",
                FixAction::Foot {
                    edges: extra.edges.len(),
                    mm: extra.mm,
                },
            ),
        };
        let edges: Vec<Value> = extra
            .edges
            .iter()
            .enumerate()
            .map(|(at, edge)| {
                let mut named = json!({ "id": format!("e{}", at + 1), "edge": edge.faces });
                if edge.several {
                    named["expect"] = json!("all");
                }
                named
            })
            .collect();
        let mut input = json!({
            "part": part,
            "id": numbers.free_id(name)?,
            "intent": why,
            "body": extra.edges.first()?.body,
            "edges": edges,
        });
        let (tool, size) = if extra.bevel {
            ("add_chamfer", "distance_mm")
        } else {
            ("add_fillet", "radius_mm")
        };
        input[size] = json!(extra.mm);
        let tool = tool.to_string();
        Some((action, FixCall { tool, input }))
    }

    // ---- The end -----------------------------------------------------------

    /// How the part scores with every change, laid as it lies now.
    fn score(&mut self, bench: &mut dyn Surroundings, part: &str) -> Result<(), ToolError> {
        if self.changes.is_empty() {
            return Ok(());
        }
        let ways = bench.ways(&self.state, part)?;
        self.after = ways.into_iter().find(|way| way.chosen);
        Ok(())
    }
}

/// Which of the changes `before` the `calls` cannot do without: those that
/// made what the calls name, or that set the same thing.
fn needs(before: &[Change], calls: &[FixCall]) -> Vec<usize> {
    let mut words = BTreeSet::new();
    for call in calls {
        names(&call.input, &mut words);
    }
    let touched: BTreeSet<String> = calls.iter().flat_map(sets).collect();
    let needed = |change: &Change| {
        let made = change.calls.iter().filter_map(|call| {
            let adds = call.tool.starts_with("add_") || call.tool.starts_with("delete_");
            text(&call.input, "id").filter(|_| adds)
        });
        made.into_iter().any(|id| words.contains(id))
            || change
                .calls
                .iter()
                .flat_map(sets)
                .any(|one| touched.contains(&one))
    };
    (0..before.len())
        .filter(|&at| needed(&before[at]))
        .collect()
}

/// Every name in the texts of `value`: `foot_round` of `foot_round.face[e1]`.
fn names(value: &Value, into: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => into.extend(
            text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|word| !word.is_empty())
                .map(str::to_string),
        ),
        Value::Array(items) => items.iter().for_each(|item| names(item, into)),
        Value::Object(fields) => fields.values().for_each(|item| names(item, into)),
        _ => {}
    }
}

/// What a call sets that is there already: a parameter, an alias, the fields
/// of a feature or the entities of a sketch.
fn sets(call: &FixCall) -> Vec<String> {
    let of = |key: &str| text(&call.input, key).unwrap_or_default();
    match call.tool.as_str() {
        "set_parameter" => vec![format!("parameter {}", of("name"))],
        "set_alias" => vec![format!("alias {}", of("alias"))],
        "set_feature" => {
            let fields = call.input.get("set").and_then(Value::as_object);
            let fields = fields.into_iter().flat_map(|fields| fields.keys());
            fields
                .map(|field| format!("{} {field}", of("id")))
                .collect()
        }
        "edit_sketch" => {
            let entities = call.input.get("upsert").and_then(Value::as_array);
            let entities = entities.into_iter().flatten();
            entities
                .filter_map(|entity| Some(format!("{} {}", of("id"), text(entity, "id")?)))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Whole hundredths, as values show (NF-21).
fn rounded(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0
}

fn rules(part: &str) -> Result<&'static acw_rules::printability::Printability, ToolError> {
    crate::geometry::rules(part)
}

/// The worker's answer to a query for `what`.
fn read<T: serde::de::DeserializeOwned>(
    mut answer: Value,
    what: &str,
    part: &str,
) -> Result<T, ToolError> {
    let given = answer.get_mut(what).map(Value::take).unwrap_or_default();
    serde_json::from_value(given).map_err(|err| {
        ToolError::new(
            ErrorCode::WorkerCrashed,
            format!("the worker's {what} does not read: {err}"),
        )
        .in_part(part)
    })
}

/// `optimize_part@1` on `part` of `model`: the best way to lie with all its
/// changes, as one change of the model. The caller waits for it, as for the
/// fixes of a check.
pub(crate) fn optimize(
    bench: &mut dyn Surroundings,
    ctx: &Context,
    model: &ProjectState,
    part: &str,
) -> Result<Outcome, ToolError> {
    let mut search = Optimization::new(*ctx, model.clone(), part);
    while search.is_searching() {
        search.step(bench);
    }
    if let Some(err) = search.stopped {
        return Err(err);
    }
    let was = search.looked.way;
    let best = search.choices.into_iter().nth(search.best).ok_or_else(|| {
        ToolError::invalid("part", "there is no way to lay the part down").in_part(part)
    })?;
    let needed = best.needed();
    let of = |way: &Way| Scores {
        lies: way.face.clone().or(way.up.clone()).unwrap_or_default(),
        score: way.score,
        support_mm3: way.support_mm3,
    };
    let changes = best.changes.iter().filter(|_| needed);
    let mut outcome = Outcome::measured(&Optimized {
        already_good: !needed && best.open.is_empty(),
        before: was.as_ref().map(of),
        after: of(if needed { &best.after } else { &best.way }),
        changes: changes
            .map(|change| OptimizedChange {
                label: change.label.clone(),
                check: change.check,
            })
            .collect(),
        left_alone: best.left.iter().map(Left::label).collect(),
        findings: best.open.clone(),
    });
    outcome.affected = vec![part.to_string()];
    if needed {
        outcome.change = serde_json::to_value(model.diff(&best.state)).ok();
        let on_face = best
            .turn
            .as_ref()
            .is_some_and(|turn| turn.input.get("face").is_some());
        outcome.lays = on_face.then(|| part.to_string());
    }
    Ok(outcome)
}

/// Whether the head of a screw, with its washer, sits on the round opening of
/// `hole`: a clearance hole, a plain one that runs through, and the end of a
/// captive nut's hole that is not the nut's pocket.
fn takes_screw(hole: &Value) -> bool {
    match text(hole, "kind") {
        Some("clearance" | "captive_nut") => true,
        Some("plain") => hole.get("depth").is_none(),
        _ => false,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use acw_core::ChangeSet;

    use super::*;
    use crate::recovery::{Bench, Size};

    /// A part that can be laid down in `ways`, each with a warning of its
    /// overhang where it needs support. Nothing mends one.
    struct Shop {
        ways: Vec<Way>,
        /// The faces a call laid the part on.
        laid: Vec<String>,
        /// What the worker says of the next thing it is asked.
        fails: Option<ToolError>,
        /// Whether the plate still holds the part once its foot, 64 mm2 with
        /// an edge of 32 mm, has its chamfer. `None` when it can have none.
        holds_bevelled: Option<bool>,
        bevelled: bool,
    }

    impl Shop {
        fn new(ways: Vec<Way>) -> Self {
            Self {
                ways,
                laid: Vec::new(),
                fails: None,
                holds_bevelled: None,
                bevelled: false,
            }
        }

        fn lies(&self) -> &Way {
            let on = |face: &String| self.ways.iter().find(|w| w.face.as_ref() == Some(face));
            let laid = self.laid.last().and_then(on);
            laid.or(self.ways.iter().find(|w| w.chosen)).unwrap()
        }

        fn answer<T>(&mut self, value: T) -> Result<T, ToolError> {
            self.fails.take().map_or(Ok(value), Err)
        }
    }

    impl Bench for Shop {
        fn run(
            &mut self,
            _: &Context,
            state: &ProjectState,
            call: &FixCall,
        ) -> Result<ProjectState, ToolError> {
            self.laid
                .extend(text(&call.input, "face").map(str::to_string));
            self.bevelled |= call.tool == "add_chamfer";
            self.answer(state.clone())
        }
        fn rebuilt(&mut self, _: &ProjectState, _: &str) -> Result<Option<Arc<Value>>, ToolError> {
            self.answer(None)
        }
        fn query(&mut self, _: &ProjectState, _: &str, asked: Value) -> Result<Value, ToolError> {
            assert_eq!(asked["what"], "foot");
            let edge = json!({ "body": "main", "faces": ["leg.start", "leg.side[a]"],
                               "several": false, "length_mm": 32.0 });
            let edges: Vec<Value> = self.holds_bevelled.map(|_| edge).into_iter().collect();
            self.answer(json!({ "foot": { "edges": edges, "kept": [], "contact_mm2": 64.0 } }))
        }
        fn checks(&mut self, _: &ProjectState, _: &str) -> Result<Vec<CheckResult>, ToolError> {
            let hangs = self.lies().support_mm3 > 0.0;
            self.answer(if hangs { vec![overhang()] } else { Vec::new() })
        }
        fn ways(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Way>, ToolError> {
            let mut ways = self.ways.clone();
            if let (true, Some(holds)) = (self.bevelled, self.holds_bevelled) {
                ways.iter_mut().for_each(|way| way.holds = holds);
            }
            self.answer(ways)
        }
    }

    impl Surroundings for Shop {
        fn accepted(&mut self, _: &ProjectState, _: &str) -> Result<Vec<Check>, ToolError> {
            self.answer(Vec::new())
        }
        fn nozzle_mm(&mut self, _: &ProjectState, _: &str) -> Result<f64, ToolError> {
            self.answer(0.4)
        }
        fn others(
            &mut self,
            _: &ProjectState,
            _: &ProjectState,
            _: &str,
        ) -> Result<Vec<String>, ToolError> {
            self.answer(Vec::new())
        }
        fn clashes(&mut self, _: &ProjectState, _: &ProjectState, _: &str) -> bool {
            false
        }
        fn walls(&mut self, _: &ProjectState, _: &str, _: f64) -> Result<CheckResult, ToolError> {
            Err(ToolError::new(ErrorCode::CheckFailed, "no walls here"))
        }
        fn materials(&self) -> Vec<acw_rules::Material> {
            Vec::new()
        }
    }

    fn overhang() -> CheckResult {
        serde_json::from_value(json!({
            "check": "overhang", "status": "warn", "angle_deg": 90.0, "limit_deg": 45.0,
            "faces": ["arm.side[e2]"]
        }))
        .unwrap()
    }

    /// A way to lie on `face` with `score` points; a third of the support's
    /// points are lost where it `hangs`.
    fn way(face: &str, score: f64, hangs: bool, chosen: bool) -> Way {
        serde_json::from_value(json!({
            "face": face, "score": score, "support_score": if hangs { 67.0 } else { 100.0 },
            "strength_score": 100.0, "surface_score": 100.0, "bed_score": 100.0,
            "overhang_deg": if hangs { 90.0 } else { 0.0 },
            "support_mm3": if hangs { 500.0 } else { 0.0 },
            "contact_mm2": 100.0, "holds": true, "size_mm": [10.0, 10.0, 10.0], "fits": true,
            "chosen": chosen
        }))
        .unwrap()
    }

    fn run(shop: &mut Shop) -> Optimization {
        let mut search = Optimization::new(Context::user(), ProjectState::default(), "arm");
        while search.is_searching() {
            search.step(shop);
        }
        search
    }

    fn faces(search: &Optimization) -> Vec<&str> {
        let choices = search.choices().iter();
        choices.map(|c| c.way.face.as_deref().unwrap()).collect()
    }

    fn size(feature: &str, value_mm: f64) -> Size {
        Size {
            part: None,
            feature: Some(feature.into()),
            parameter: None,
            field: "thickness",
            was_mm: 0.6,
            value_mm,
            expression: None,
        }
    }

    /// A change that makes `calls`.
    fn change(calls: Vec<FixCall>) -> Change {
        Change {
            label: String::new(),
            action: FixAction::Foot { edges: 4, mm: 0.4 },
            check: None,
            needs: Vec::new(),
            calls,
        }
    }

    fn call(tool: &str, input: Value) -> FixCall {
        let tool = tool.to_string();
        FixCall { tool, input }
    }

    #[test]
    fn the_way_without_a_finding_wins_and_hopeless_ones_are_not_tried() {
        // Turned over it needs no support. On its side it could not get that
        // many points with any fix.
        let mut shop = Shop::new(vec![
            way("bottom", 80.0, true, true),
            way("top", 95.0, false, false),
            way("side", 70.0, true, false),
        ]);
        let search = run(&mut shop);
        assert_eq!(faces(&search), ["bottom", "top"]);
        assert_eq!(search.progress(), (2, 2));
        let best = &search.choices()[search.best()];
        assert!(best.needed() && best.open.is_empty());
        assert_eq!(best.calls(&BTreeSet::new())[0].input["face"], "top");
        // What the part was before stays known.
        assert_eq!(search.looked().results, Some(vec![overhang()]));
        assert_eq!(search.looked().ways, 3);
        assert_eq!(search.choices()[0].open, [overhang()]);
    }

    #[test]
    fn a_part_that_lies_well_stays_as_it_lies() {
        // Under one point more is not worth turning it.
        let mut shop = Shop::new(vec![
            way("top", 95.9, false, false),
            way("bottom", 95.0, false, true),
        ]);
        let search = run(&mut shop);
        assert_eq!((search.best(), faces(&search)), (0, vec!["bottom"]));
        let best = &search.choices()[0];
        assert!(!best.needed() && best.calls(&BTreeSet::new()).is_empty());
    }

    #[test]
    fn a_part_that_cannot_lie_as_it_was_laid_is_laid_down_anew() {
        let mut shop = Shop::new(vec![way("top", 90.0, false, false)]);
        let search = run(&mut shop);
        assert_eq!(
            (search.looked().way.as_ref(), faces(&search)),
            (None, vec!["top"])
        );
        assert!(search.choices()[0].needed());

        // Nothing holds it on the plate.
        let mut round = way("top", 90.0, false, true);
        round.holds = false;
        round.chosen = false;
        let search = run(&mut Shop::new(vec![round]));
        let why = search.stopped().unwrap();
        assert!(why.message.contains("no way to lay the part down"), "{why}");
        assert_eq!(why.part.as_deref(), Some("arm"));
    }

    /// The chamfer at the plate is good practice, and not worth the hold
    /// (ACW-278).
    #[test]
    fn a_chamfer_that_loosens_the_foot_is_left_out() {
        let arm = json!({ "schema_version": 1, "part": "arm", "bodies": ["main"],
                          "aliases": {}, "features": [] });
        let mut state = ProjectState::default();
        state
            .apply(&ChangeSet::default().set_part("arm", arm))
            .unwrap();
        for holds in [true, false] {
            let mut shop = Shop::new(vec![way("leg.start", 90.0, false, true)]);
            shop.holds_bevelled = Some(holds);
            let mut search = Optimization::new(Context::user(), state.clone(), "arm");
            while search.is_searching() {
                search.step(&mut shop);
            }
            let choice = &search.choices()[0];
            assert!(shop.bevelled && choice.after.holds);
            assert_eq!(choice.changes.len(), usize::from(holds));
            let left: &[Left] = if holds { &[] } else { &[Left::Foot] };
            assert_eq!(choice.left, left);
        }
    }

    /// A way that does not work out is no reason to stop; a worker that died
    /// is.
    #[test]
    fn a_way_that_fails_is_left_out_and_a_crash_ends_the_search() {
        let ways = vec![
            way("bottom", 80.0, true, true),
            way("top", 95.0, false, false),
            way("side", 94.5, false, false),
        ];
        let failing = |code: ErrorCode| {
            let mut shop = Shop::new(ways.clone());
            let mut search = Optimization::new(Context::user(), ProjectState::default(), "arm");
            while search.choices().is_empty() {
                search.step(&mut shop);
            }
            // The next step takes the way up, the one after it lays the part so.
            search.step(&mut shop);
            shop.fails = Some(ToolError::new(code, "it does not go"));
            while search.is_searching() {
                search.step(&mut shop);
            }
            search
        };
        let search = failing(ErrorCode::RefNotFound);
        assert!(search.stopped().is_none());
        assert_eq!((search.best(), faces(&search)), (1, vec!["bottom", "side"]));

        let search = failing(ErrorCode::WorkerCrashed);
        assert_eq!(search.stopped().unwrap().code, ErrorCode::WorkerCrashed);
        assert_eq!(faces(&search), ["bottom"]);
    }

    #[test]
    fn a_change_needs_the_ones_whose_work_it_takes_up() {
        let round = change(vec![call(
            "add_fillet",
            json!({ "part": "arm", "id": "corner_round", "radius_mm": 2 }),
        )]);
        let wall = change(vec![call(
            "set_parameter",
            json!({ "name": "wall", "value": "1.2 mm" }),
        )]);
        let before = [round, wall];
        // A name inside a face's counts, one that only begins the same not.
        let on = |face: &str| {
            let edge = json!({ "id": "e1", "edge": [face, "plate.start"] });
            [call(
                "add_chamfer",
                json!({ "id": "foot", "edges": [edge] }),
            )]
        };
        assert_eq!(needs(&before, &on("corner_round.face[e1]")), [0]);
        assert!(needs(&before, &on("corner_round_2.face[e1]")).is_empty());
        // The later of two sizes for one parameter is worked out from the
        // first.
        let again = [call(
            "set_parameter",
            json!({ "name": "wall", "value": "1.6 mm" }),
        )];
        assert_eq!(needs(&before, &again), [1]);

        let set = |id: &str, field: &str| {
            let fields = Value::Object([(field.to_string(), json!(2))].into_iter().collect());
            call(
                "set_feature",
                json!({ "part": "arm", "id": id, "set": fields }),
            )
        };
        let before = [change(vec![set("bore", "roof")])];
        assert_eq!(needs(&before, &[set("bore", "roof")]), [0]);
        assert!(needs(&before, &[set("bore", "depth_mm")]).is_empty());
        let circle = |id: &str| {
            let input = json!({ "id": "outline", "upsert": [{ "id": id, "circle": {} }] });
            call("edit_sketch", input)
        };
        let before = [change(vec![circle("a")])];
        assert_eq!(needs(&before, &[circle("a")]), [0]);
        assert!(needs(&before, &[circle("b")]).is_empty());
    }

    #[test]
    fn a_washer_needs_room_where_a_screw_goes_through() {
        for (hole, screw) in [
            (json!({ "kind": "clearance", "depth": 8 }), true),
            (json!({ "kind": "captive_nut" }), true),
            (json!({ "kind": "plain" }), true),
            (json!({ "kind": "plain", "depth": 8 }), false),
            (json!({ "kind": "heat_insert" }), false),
            (json!({ "kind": "tapped" }), false),
            (json!({ "kind": "bearing_seat" }), false),
        ] {
            assert_eq!(takes_screw(&hole), screw, "{hole}");
        }
    }

    #[test]
    fn what_stays_says_why() {
        let shared = |parts: &[&str], layout| {
            Left::Shared(Shared {
                feature: "rib_sketch".into(),
                field: "width",
                mm: 0.6,
                expression: "wall / 2".into(),
                parts: parts.iter().map(ToString::to_string).collect(),
                layout,
            })
        };
        let change = FixAction::Thicker {
            sizes: vec![size("rib", 0.84)],
        };
        let faces = ["post.side[a]".to_string(), "plate.end".to_string()];
        let corner = |washer| Left::Corner {
            faces: faces.clone(),
            washer,
        };
        let labels: Vec<String> = [
            shared(&["lid"], false),
            shared(&["lid", "tray"], true),
            shared(&[], true),
            Left::Moves {
                change: change.clone(),
                parts: vec!["lid".into()],
            },
            Left::Clashes { change },
            Left::Fitted {
                features: vec!["gear".into()],
            },
            corner(true),
            corner(false),
            Left::Foot,
        ]
        .iter()
        .map(Left::label)
        .collect();
        assert_eq!(
            labels,
            [
                "rib_sketch's width stays 0.6 mm: lid depends on wall / 2 too",
                "rib_sketch's width stays 0.6 mm: lid, tray depend on wall / 2 too",
                "rib_sketch's width stays 0.6 mm: the places of the parts depend on wall / 2 too",
                "Not done: set rib's thickness to 0.84 mm instead of 0.6 mm. It would change or \
                 move lid",
                "Not done: set rib's thickness to 0.84 mm instead of 0.6 mm. The part would get in \
                 the way of another",
                "The edges of gear stay: their size is what they fit",
                "The corner between post.side[a] and plate.end stays: a screw's washer needs the \
                 room",
                "The corner between post.side[a] and plate.end stays: no rounding fits there",
                "The edges on the plate stay: a chamfer would leave too little of the part on it",
            ]
        );
    }
}
