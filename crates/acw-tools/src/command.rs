//! One command path for every source of change (F-902, AC-05).
//!
//! A hand edit, an AI turn, a script and an MCP session all go the same
//! way: the registry checks the call and gates it, the executor proposes a
//! change against the model the caller sees, and the transaction manager
//! commits it. Every step lands in the action log. Nothing else changes
//! the model (architecture, rule 1).
//!
//! - A **hand edit** is one call, committed at once as one undo step. The
//!   user's own click is the approval. An edit that takes several calls,
//!   such as a shape and its extrusion, is one undo step too
//!   ([`CommandPath::hand_all`]).
//! - An **AI turn**, a script or an MCP session opens the staged workspace
//!   with [`CommandPath::begin`], makes its calls against it, and ends with
//!   [`CommandPath::accept`] (one undo step) or [`CommandPath::reject`].
//!   [`CommandPath::step_back`] drops the last call's change (F-214). A run
//!   of several stages ends with [`CommandPath::accept_stages`], one undo
//!   step for each stage the user keeps (F-215). Its changes can wait in a
//!   file while the project is closed: [`CommandPath::staged_calls`] gives
//!   them, and [`CommandPath::resume`] opens the workspace with them again.
//! - **Undo and redo** are commands too, for any source.
//! - **A change that breaks a part is refused** before it is committed or
//!   staged: the [`Gate`] rebuilds the parts it touches (F-104, AD-17). A
//!   change that passes carries a `REF_MOVED` warning for each reference
//!   that moved (F-106). One that leaves a placed part without what it
//!   stands on is refused too, and one that passes lists the places it
//!   moves (F-119).
//! - **A refused change starts guided recovery** (F-214). A hand edit
//!   leaves a [`Search`] for its fixes, which the app runs step by step
//!   ([`CommandPath::take_search`], [`CommandPath::search`]). A call of a
//!   turn answers with the fixes in its error. A fix the user picked runs
//!   in a workspace of its own ([`CommandPath::begin_recovery`]).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use acw_checks::orientation::Way;
use acw_checks::{Check, CheckResult};
use acw_core::prints::Cause;
use acw_core::{ChangeSet, Journal, ProjectState, Source, Transactions, transaction::Savepoint};
use acw_rules::Material;
use serde_json::Value;

use crate::advice;
use crate::core_executor::{CoreExecutor, from_core, no_executor};
use crate::edit::position;
use crate::envelope::{Envelope, Outcome, Warning};
use crate::error::ToolError;
use crate::explain::explain_value;
use crate::geometry::{Enough, Gate, Geometry, Jointed, NoWorker, Placed, Shown};
use crate::layout::Tried;
use crate::log::{
    AcceptedStage, ActionLog, Event, MemoryLog, holds_redacted, redact, was_redacted,
};
use crate::optimize::Optimization;
use crate::policy::{Actor, Confirm, Context};
use crate::print_failure::FailureSearch;
use crate::print_fixes::{self, FindingSearch};
use crate::print_sender::{NoSender, PrintSender};
use crate::project_plan::{self, PlanAnswer};
use crate::recovery::{Bench, FixCall, Search, Surroundings};
use crate::registry::{Checked, Confirmation, Executor, Registry};
use crate::slicer::{NoSlicer, SlicerOpener};
use crate::spec::Effect;
use crate::split;
use crate::story::{NoStory, Story};
use crate::ties::{Reach, Thing};
use crate::tools::submit_plan::SubmitPlanInput;
use crate::tools::{Call, open_in_slicer, start_print};
use crate::versions::{self, NoVersions, Versions};

/// One call as a caller makes it.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// `name` or `name@version`.
    pub tool: &'a str,
    pub input: &'a Value,
    /// The user's click on the confirmation dialog, for a tool that waits
    /// for one.
    pub confirmation: Option<&'a Confirmation>,
    /// When it happened, as RFC 3339, from the app's clock. It goes into
    /// the log and into intent records; no tool reads it (NF-09).
    pub at: &'a str,
}

/// Where a command's records go: the journal keeps the edits (NF-08), the
/// action log keeps their story (F-213).
pub struct Sinks<'a> {
    pub journal: &'a mut dyn Journal,
    pub log: &'a mut dyn ActionLog,
}

/// The source of change an actor is.
pub fn source_of(actor: Actor) -> Source {
    match actor {
        Actor::User => Source::Hand,
        Actor::Agent => Source::AiTurn,
        Actor::Script => Source::Script,
        Actor::McpClient => Source::McpClient,
    }
}

/// The open workspace's caller.
#[derive(Debug, Clone)]
struct Turn {
    actor: Actor,
    /// A savepoint before each call that staged a change.
    savepoints: Vec<Savepoint>,
    /// Those calls, as the log holds them.
    calls: Vec<Event>,
    /// The calls of an earlier session are staged as a file had them, and
    /// nothing has rebuilt them here yet.
    resumed: bool,
    /// Once a call of the turn has read outside text, the rest of the turn
    /// is held to NF-12, whatever later calls say.
    read_outside_text: bool,
}

/// A stage of a run in the open workspace (F-215): the calls between two of
/// its [`CommandPath::changes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stage {
    /// What its undo step is called.
    pub label: String,
    pub calls: Range<usize>,
    /// The answers to questions of the project plan it was built with. They
    /// go into the plan in the same undo step (F-901).
    pub answers: Vec<PlanAnswer>,
}

/// What a [`Stage`] came to.
pub struct Staged {
    /// Its net change.
    pub change: ChangeSet,
    /// The earlier stages it cannot stay without, by their place in the list,
    /// and what it takes from each.
    pub rests_on: Vec<(usize, Vec<Thing>)>,
    reach: Reach,
}

/// The model as the calls of [`CommandPath::preview_all`] would leave it,
/// for the viewport's ghost (F-205).
pub struct Previewed {
    pub model: ProjectState,
    /// Its parts, see [`Gate::shown`].
    pub shown: Vec<(String, Shown)>,
    /// Where they stand, see [`Gate::places`].
    pub placed: Vec<(String, Placed)>,
}

/// The registry, the executor and the transactions, joined. It is `Send`,
/// so the app can run commands off its async runtime (NF-05).
pub struct CommandPath {
    registry: Registry,
    executor: Box<dyn Executor + Send>,
    gate: Gate,
    /// Opens a part's file for `open_in_slicer` (F-509).
    slicer: Box<dyn SlicerOpener + Send>,
    /// Hands a sliced job on for `start_print` (F-807).
    sender: Box<dyn PrintSender + Send>,
    /// Who set a value, and when, for `explain_value` (F-208).
    story: Box<dyn Story + Send>,
    /// The kept versions of the project (F-114).
    versions: Box<dyn Versions + Send>,
    transactions: Transactions,
    turn: Option<Turn>,
    /// The search for the fixes of the last hand edit, when a part's
    /// failure refused it (F-214).
    search: Option<Search>,
}

/// A change a part's failure refused, before anything is done about it.
struct Refused {
    ctx: Context,
    call: FixCall,
    /// The change, when the executor could propose one.
    change: Option<ChangeSet>,
}

/// The trials of a search run as the calls of a turn do: checked, run and
/// gated one by one, on a copy of the model. Nothing is staged, journaled
/// or logged.
struct Trials<'a> {
    registry: &'a Registry,
    executor: &'a dyn Executor,
    gate: &'a mut Gate,
}

impl Bench for Trials<'_> {
    fn run(
        &mut self,
        ctx: &Context,
        state: &ProjectState,
        call: &FixCall,
    ) -> Result<ProjectState, ToolError> {
        let checked = self.registry.check(ctx, &call.tool, &call.input)?;
        let routed = Routed {
            registry: self.registry,
            core: self.executor,
            // A trial starts no program.
            slicer: &NoSlicer,
            sender: &NoSender,
            story: &NoStory,
            versions: &NoVersions,
            gate: RefCell::new(&mut *self.gate),
        };
        // What the window tries for the user needs no click yet, since the
        // copy is thrown away: another material, for one. Making the change
        // does (F-209).
        let user = ctx.actor == Actor::User;
        let tried = user.then(|| Confirmation::user_clicked(&checked));
        let mut envelope = self
            .registry
            .dispatch(&checked, ctx, tried.as_ref(), &routed, state);
        if let Some(err) = envelope.error {
            return Err(err);
        }
        // The copy is thrown away, so its records need no time (NF-09).
        let Some(change) = CommandPath::change_of(&mut envelope, "")? else {
            return Ok(state.clone());
        };
        let gate = &mut *self.gate;
        let change = CommandPath::followed(gate, [state; 2], ctx, change, "", &mut envelope)?;
        let mut after = state.clone();
        after.apply(&change).map_err(from_core)?;
        self.gate.check(state, &after)?;
        self.gate.check_places(state, &after)?;
        Ok(after)
    }

    fn rebuilt(
        &mut self,
        state: &ProjectState,
        part: &str,
    ) -> Result<Option<Arc<Value>>, ToolError> {
        self.gate.rebuilt(state, part)
    }

    fn query(
        &mut self,
        state: &ProjectState,
        part: &str,
        measure: Value,
    ) -> Result<Value, ToolError> {
        self.gate.query(state, part, measure)
    }

    fn checks(&mut self, state: &ProjectState, part: &str) -> Result<Vec<CheckResult>, ToolError> {
        let checked = self.gate.part_checks(state, part, &Check::ALL, true)?;
        match checked.failed {
            Some(err) => Err(err),
            None => Ok(checked.checks.results),
        }
    }

    fn ways(&mut self, state: &ProjectState, part: &str) -> Result<Vec<Way>, ToolError> {
        self.gate.part_orientations(state, part, true)?.ways()
    }
}

impl Surroundings for Trials<'_> {
    fn accepted(&mut self, state: &ProjectState, part: &str) -> Result<Vec<Check>, ToolError> {
        let checked = self.gate.part_checks(state, part, &Check::ALL, true)?;
        Ok(checked.accepted.iter().map(|one| one.check).collect())
    }

    fn nozzle_mm(&mut self, state: &ProjectState, part: &str) -> Result<f64, ToolError> {
        Gate::target_of(state, part).map(|(_, target)| target.nozzle.diameter_mm)
    }

    fn others(
        &mut self,
        before: &ProjectState,
        after: &ProjectState,
        part: &str,
    ) -> Result<Vec<String>, ToolError> {
        let mut found: BTreeSet<String> = after
            .part_ids()
            .filter(|&other| other != part && Gate::differs(before, after, other))
            .map(str::to_string)
            .collect();
        let moved = self.gate.check_places(before, after)?;
        // It keeps the place it was given, though its own face there moves.
        let others = moved.into_iter().map(|one| one.part);
        found.extend(others.filter(|other| other != part));
        Ok(found.into_iter().collect())
    }

    fn clashes(&mut self, before: &ProjectState, after: &ProjectState, part: &str) -> bool {
        crate::collisions::in_the_way(self.gate, before, after, part)
    }

    fn walls(
        &mut self,
        state: &ProjectState,
        part: &str,
        mm: f64,
    ) -> Result<CheckResult, ToolError> {
        self.gate.walls(state, part, mm)
    }

    fn materials(&self) -> Vec<Material> {
        self.executor.materials()
    }
}

impl CommandPath {
    pub fn new(
        registry: Registry,
        executor: Box<dyn Executor + Send>,
        geometry: Box<dyn Geometry + Send>,
        transactions: Transactions,
    ) -> Self {
        Self {
            registry,
            executor,
            gate: Gate::new(geometry),
            slicer: Box::new(NoSlicer),
            sender: Box::new(NoSender),
            story: Box::new(NoStory),
            versions: Box::new(NoVersions),
            transactions,
            turn: None,
            search: None,
        }
    }

    /// `open_in_slicer` starts a program through `slicer` from now on
    /// (F-509). Without one, it writes the file and opens nothing.
    #[must_use]
    pub fn with_slicer(mut self, slicer: Box<dyn SlicerOpener + Send>) -> Self {
        self.slicer = slicer;
        self
    }

    /// `start_print` hands the user's jobs to `sender` from now on (F-807).
    /// Without one, no print starts.
    #[must_use]
    pub fn with_sender(mut self, sender: Box<dyn PrintSender + Send>) -> Self {
        self.sender = sender;
        self
    }

    /// `explain_value` names who set a value as `story` knows it from now on
    /// (F-208). Without one, it names nobody.
    #[must_use]
    pub fn with_story(mut self, story: Box<dyn Story + Send>) -> Self {
        self.story = story;
        self
    }

    /// Going back to a version and changing over between variants read the
    /// project's kept versions from `versions` from now on (F-114). Without
    /// them, there is none to go back to.
    #[must_use]
    pub fn with_versions(mut self, versions: Box<dyn Versions + Send>) -> Self {
        self.versions = versions;
        self
    }

    /// The search for the fixes of the last hand edit, once, when a part's
    /// failure refused that edit (F-214).
    pub fn take_search(&mut self) -> Option<Search> {
        self.search.take()
    }

    /// The search for the fixes of a part of the committed model that does
    /// not rebuild, such as one that was broken when its project opened
    /// (F-104, F-214). `None` when the part rebuilds, or is not there.
    pub fn broken(&mut self, part: &str) -> Option<Search> {
        let state = self.transactions.state();
        let mut err = self.gate.rebuilt(state, part).err()?;
        err.part.get_or_insert_with(|| part.to_string());
        Some(Search::new(Context::user(), err, None, state.clone(), None))
    }

    /// Runs the next call of the fix `search` tries on a copy of the model,
    /// and says whether there is more to do. A trial changes nothing and
    /// lands in no log, like a preview.
    pub fn search(&mut self, search: &mut Search) -> bool {
        search.step(&mut self.trials());
        search.is_searching()
    }

    /// The search for the fixes of what `check` finds at `part` of the
    /// committed model (F-505). `None` when it finds nothing that can be
    /// fixed. A check that is not kept runs now.
    pub fn finding(
        &mut self,
        part: &str,
        check: Check,
    ) -> Result<Option<FindingSearch>, ToolError> {
        let state = self.transactions.state().clone();
        let before = self.trials().checks(&state, part)?;
        Ok(FindingSearch::new(state, part, check, before))
    }

    /// Runs the next step of the search for a finding's fixes, as
    /// [`CommandPath::search`] does for a failure's.
    pub fn search_finding(&mut self, search: &mut FindingSearch) -> bool {
        search.step(&mut self.trials());
        search.is_searching()
    }

    /// What does not go together of the components of `plan` in the committed
    /// model, where the plan puts them (F-407): what `submit_plan` refuses a
    /// plan for, for a user who edits one.
    pub fn try_plan(&mut self, plan: &SubmitPlanInput) -> Result<Tried, ToolError> {
        let library = self.executor.components();
        let model = self.transactions.state();
        crate::layout::tried(plan, &mut self.gate, model, &library)
    }

    /// The search for the best way to print `part` of the committed model,
    /// with every fix it needs (F-505, F-506).
    pub fn optimization(&self, part: &str) -> Optimization {
        Optimization::new(Context::user(), self.transactions.state().clone(), part)
    }

    /// Runs the next step of an optimization, as
    /// [`CommandPath::search_finding`] does.
    pub fn optimize(&mut self, search: &mut Optimization) -> bool {
        search.step(&mut self.trials());
        search.is_searching()
    }

    /// The search for the changes that answer a print of `part` that went
    /// wrong by `cause` (F-907), on the committed model.
    pub fn print_failure(&self, part: &str, cause: Cause) -> FailureSearch {
        FailureSearch::new(self.transactions.state().clone(), part, cause)
    }

    /// Runs the next step of that search, as [`CommandPath::search_finding`]
    /// does.
    pub fn search_print_failure(&mut self, search: &mut FailureSearch) -> bool {
        search.step(&mut self.trials());
        search.is_searching()
    }

    /// Where the calls of a fix are tried.
    fn trials(&mut self) -> Trials<'_> {
        Trials {
            registry: &self.registry,
            executor: self.executor.as_ref(),
            gate: &mut self.gate,
        }
    }

    /// The search a refused change starts, on `base`, the model it was
    /// refused on.
    fn search_for(refused: Refused, error: ToolError, base: &ProjectState) -> Search {
        let after = refused.change.and_then(|change| {
            let mut after = base.clone();
            after.apply(&change).ok()?;
            Some(after)
        });
        Search::new(refused.ctx, error, Some(refused.call), base.clone(), after)
    }

    /// Whether an executor's refusal is a part's failure at another
    /// feature than the call's own, as when a deletion would leave a later
    /// feature without its face (Appendix A, 2.7).
    fn elsewhere(err: &ToolError, input: &Value) -> bool {
        err.feature
            .as_deref()
            .is_some_and(|f| input.get("id").and_then(Value::as_str) != Some(f))
    }

    /// Whether the step from `before` to `after` wrote the value `err` is
    /// about: it changed what the failing feature takes, or a parameter. The
    /// feature can also go wrong by what is around it, as when the sketch it
    /// names is deleted or the material changes, and that is no slip.
    fn wrote(before: &ProjectState, after: &ProjectState, err: &ToolError) -> bool {
        let (Some(part), Some(feature)) = (err.part.as_deref(), err.feature.as_deref()) else {
            return true;
        };
        let written = |state: &ProjectState| {
            let features = state.part(part)?.get("features")?.as_array()?;
            let mut takes = features.get(position(features, feature)?)?.clone();
            // Switched on again, a feature takes what it took before.
            takes.as_object_mut()?.remove("suppressed");
            Some(takes)
        };
        before.params() != after.params() || written(before) != written(after)
    }

    /// Refuse `change` if it breaks a part: on top of the committed state
    /// for a hand edit, on top of the workspace for a call of a turn. A
    /// change that does not apply passes, so the transaction refuses it
    /// with its own error. A change that passes comes with a warning for
    /// each reference that moved (F-106).
    ///
    /// A tool whose measurements come from the rebuild gets them here, once
    /// the change has passed (`Outcome::measure_from`). Measurements that
    /// cannot be had leave a `MEASURE_MISSING` warning, which Verify treats
    /// as an unmet assertion (AD-18).
    fn gated(
        &mut self,
        staged: bool,
        actor: Actor,
        change: &ChangeSet,
        tool: &str,
        envelope: &mut Envelope,
    ) -> Result<Vec<Warning>, ToolError> {
        let before = if staged {
            self.transactions.view()
        } else {
            self.transactions.state()
        };
        let mut after = before.clone();
        if after.apply(change).is_err() {
            return Ok(Vec::new());
        }
        // F-413: before the rebuild, which a refused step does not need.
        let broken = crate::layouts::follows(before, &after, actor)?;
        // F-103: nor does one that would make a wall follow the scale.
        let scaled = crate::scale::keeps(before, &after, actor)?;
        let mut warnings = Self::gated_on(
            &self.registry,
            &mut self.gate,
            before,
            &after,
            tool,
            envelope,
        )
        .map_err(|mut err| {
            err.slip = err.slip && Self::wrote(before, &after, &err);
            crate::interfaces::names_another_part(err, &after)
        })?;
        warnings.extend(broken);
        warnings.extend(scaled);
        Ok(warnings)
    }

    /// [`CommandPath::gated`] for the step from `before` to `after`, any
    /// two models.
    fn gated_on(
        registry: &Registry,
        gate: &mut Gate,
        before: &ProjectState,
        after: &ProjectState,
        tool: &str,
        envelope: &mut Envelope,
    ) -> Result<Vec<Warning>, ToolError> {
        let (mut warnings, rebuilt) = if envelope.as_kept {
            gate.check_kept(before, after)?
        } else {
            gate.check(before, after)?
        };
        // F-119: every part the change rebuilds, beside those it names.
        envelope.affected.extend_from_slice(&rebuilt);
        envelope.affected.sort();
        envelope.affected.dedup();
        envelope.rebuilt = rebuilt;
        if let Some(part) = envelope.lays.take() {
            gate.lies_as_laid(after, &part)?;
        }
        // F-119: what the change moves without rebuilding it.
        envelope.moves = if envelope.as_kept {
            gate.check_places_kept(before, after)?
        } else {
            gate.check_places(before, after)?
        };
        warnings.extend(gate.loops_opened(before, after));
        // F-411: a vehicle's measure that is outside its limit now.
        warnings.extend(gate.vehicle_off(before, after));
        if let Some(at) = envelope.measure_from.take() {
            match gate.measure(before, after, &at) {
                Ok(measure) => {
                    // The executor's own measurements, such as a pattern's
                    // copies, stay beside the rebuild's.
                    envelope.measure.extend(measure);
                    registry.conform_measure(tool, envelope);
                }
                Err(why) => {
                    envelope.measure.clear();
                    warnings.push(
                        Warning::new("MEASURE_MISSING")
                            .in_part(at.part)
                            .at_feature(at.feature)
                            .saying(why),
                    );
                }
            }
        }
        let placed = envelope.measure_place.take();
        let joined = envelope.measure_joint.take();
        let stands = placed.map(|place| gate.measure_place(after, &place));
        if let Some(measured) =
            stands.or_else(|| joined.map(|joint| gate.measure_joint(after, &joint)))
        {
            match measured {
                Ok(measure) => {
                    envelope.measure.extend(measure);
                    registry.conform_measure(tool, envelope);
                }
                Err(why) => {
                    envelope.measure.clear();
                    warnings.push(Warning::new("MEASURE_MISSING").saying(why));
                }
            }
        }
        if let Some(at) = &envelope.swapped {
            warnings.extend(crate::swap::misfits(before, after, at, gate));
        }
        Ok(warnings)
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn transactions(&self) -> &Transactions {
        &self.transactions
    }

    /// Each part of the committed model as the viewport shows it (F-109):
    /// see [`Gate::shown`]. Only the parts `build` names may be rebuilt.
    pub fn shown(&mut self, build: &[&str]) -> Vec<(String, Shown)> {
        self.shown_until(build, &|| false)
    }

    /// As [`CommandPath::shown`], and begins with no other of the parts once
    /// `enough` says so.
    pub fn shown_until(&mut self, build: &[&str], enough: Enough<'_>) -> Vec<(String, Shown)> {
        self.gate.shown(self.transactions.state(), build, enough)
    }

    /// Each part of the staged workspace as the viewport's ghost shows it
    /// (F-205), like [`CommandPath::shown`]. `None` while no workspace is
    /// open. The parts a call changed were rebuilt when it was staged, so
    /// their results are kept.
    pub fn staged_shown(&mut self, build: &[&str]) -> Option<Vec<(String, Shown)>> {
        self.staged_shown_until(build, &|| false)
    }

    /// As [`CommandPath::staged_shown`], and begins with no other of the
    /// parts once `enough` says so.
    pub fn staged_shown_until(
        &mut self,
        build: &[&str],
        enough: Enough<'_>,
    ) -> Option<Vec<(String, Shown)>> {
        if !self.transactions.is_staging() {
            return None;
        }
        Some(self.gate.shown(self.transactions.view(), build, enough))
    }

    /// The parts of the model before the change number `call` of the open
    /// workspace, as [`CommandPath::staged_shown`] gives those of now, and
    /// without a rebuild (F-206).
    pub fn shown_before(&mut self, call: usize) -> Result<Vec<(String, Shown)>, ToolError> {
        let before = self.staged_before(call)?;
        Ok(self.gate.shown(&before, &[], &|| false))
    }

    /// Where the parts of the committed model stand (F-111): see
    /// [`Gate::places`].
    pub fn places(&mut self) -> Vec<(String, Placed)> {
        self.gate.places(self.transactions.state())
    }

    /// What the moving joints of the committed model come to, with the parts
    /// where `placed` says (F-111): see [`Gate::joints`].
    pub fn joints(&mut self, placed: &[(String, Placed)]) -> Vec<(String, Jointed)> {
        self.gate.joints(self.transactions.state(), placed)
    }

    /// Where the parts of the staged workspace stand, for the ghost
    /// (F-205). `None` while no workspace is open.
    pub fn staged_places(&mut self) -> Option<Vec<(String, Placed)>> {
        if !self.transactions.is_staging() {
            return None;
        }
        Some(self.gate.places(self.transactions.view()))
    }

    /// Measures `plan`'s assertions on the model a turn sees: the staged
    /// workspace while one is open (F-204, AD-18). With `parts`, only the
    /// assertions about those parts. It changes nothing, and no model can
    /// call it: it is no tool (see [`crate::verify`]).
    pub fn verify(
        &mut self,
        plan: &SubmitPlanInput,
        depth: crate::verify::Depth,
        parts: Option<&[String]>,
    ) -> crate::verify::Verdict {
        let committed = self.transactions.state();
        crate::verify::verify(
            plan,
            self.transactions.is_staging().then_some(committed),
            self.transactions.view(),
            &mut self.gate,
            depth,
            parts,
        )
    }

    /// Measures `assertions` alone on the model the turn sees, one check for
    /// each: what a correction of the plan's checks is held against (F-204,
    /// AD-18; [`crate::verify::measure`]).
    pub fn measure_checks(
        &mut self,
        assertions: &[crate::tools::submit_plan::Assertion],
    ) -> Vec<crate::verify::Check> {
        crate::verify::measure(assertions, self.transactions.view(), &mut self.gate)
    }

    /// Measures the key sizes `names` that earlier stages of a run set, on the
    /// model the turn sees (F-215; [`crate::verify::sizes`]).
    pub fn measure_sizes(
        &mut self,
        names: &[String],
        depth: crate::verify::Depth,
    ) -> Vec<crate::verify::Check> {
        crate::verify::sizes(names, self.transactions.view(), &mut self.gate, depth)
    }

    /// The print checks among `wanted` of `part` in the committed model,
    /// against its target (F-504, F-802): see [`Gate::part_checks`]. With
    /// `run`, a rebuild or a worker check that is not kept is made now.
    pub fn part_checks(
        &mut self,
        part: &str,
        wanted: &[acw_checks::Check],
        run: bool,
    ) -> Result<crate::geometry::PartChecked, ToolError> {
        self.gate
            .part_checks(self.transactions.state(), part, wanted, run)
    }

    /// [`CommandPath::part_checks`] on the model a turn sees: the staged
    /// workspace while one is open (F-205).
    pub fn staged_part_checks(
        &mut self,
        part: &str,
        wanted: &[acw_checks::Check],
        run: bool,
    ) -> Result<crate::geometry::PartChecked, ToolError> {
        self.gate
            .part_checks(self.transactions.view(), part, wanted, run)
    }

    /// The ways to lay `part` of the committed model on the plate, scored
    /// for its target (F-506): see [`Gate::part_orientations`]. With `run`,
    /// a rebuild or a measurement that is not kept is made now.
    pub fn part_orientations(
        &mut self,
        part: &str,
        run: bool,
    ) -> Result<crate::geometry::PartOrientations, ToolError> {
        self.gate
            .part_orientations(self.transactions.state(), part, run)
    }

    /// How the parts of the committed model go together where they stand
    /// (F-112), with the clearance the project asks for, as far as the gate
    /// knows: see [`Gate::collisions`].
    pub fn collisions(&mut self) -> crate::geometry::Collisions {
        let state = self.transactions.state();
        self.gate
            .collisions(state, state.clearance_mm(), None, false)
    }

    /// What of the committed model does not fit the space it stands in (F-407),
    /// as far as the gate knows: see [`crate::spaces::no_room`].
    pub fn no_room(&mut self) -> Vec<crate::spaces::NoRoom> {
        crate::spaces::no_room(&mut self.gate, self.transactions.state())
    }

    /// Compares some more pairs of parts of the committed model, and says
    /// whether any waited: see [`Gate::compare_next`].
    pub fn compare_next(&mut self) -> bool {
        self.gate.compare_next(self.transactions.state())
    }

    /// What the worker is to be asked next about the pairs of parts of the
    /// committed model: see [`Gate::collisions_question`].
    pub fn collisions_question(&mut self) -> Option<crate::geometry::Question> {
        self.gate.collisions_question(self.transactions.state())
    }

    /// Whether the parts of the committed model can be put together, and in
    /// which order (F-112, F-708), as far as the gate knows, without the
    /// parts `left_out` that never rebuild: see [`Gate::assembly_order`].
    pub fn assembly_order(
        &mut self,
        left_out: &BTreeSet<String>,
    ) -> crate::geometry::AssemblyOrder {
        self.gate
            .assembly_order(self.transactions.state(), left_out)
    }

    /// Asks the worker the next about it, and says whether there was anything
    /// to ask: see [`Gate::look_apart_next`].
    pub fn look_apart_next(&mut self, left_out: &BTreeSet<String>) -> bool {
        self.gate
            .look_apart_next(self.transactions.state(), left_out)
    }

    /// The measures of the committed vehicle beside their limits (F-411), as
    /// far as the gate knows, without the parts `left_out` that never rebuild.
    /// With `ask` the gate's own worker measures what is open: see
    /// [`Gate::vehicle`].
    pub fn vehicle(&mut self, left_out: &BTreeSet<String>, ask: bool) -> crate::geometry::Vehicle {
        self.gate.vehicle(self.transactions.state(), left_out, ask)
    }

    /// What the committed vehicle weighs and how it rests on its axles
    /// (F-406), as far as the gate knows, without the parts `left_out` that
    /// never rebuild: see [`Gate::balance`].
    pub fn balance(&mut self, left_out: &BTreeSet<String>) -> crate::geometry::Balance {
        self.gate.balance(self.transactions.state(), left_out)
    }

    /// The same for `model`, a change that nobody committed yet.
    pub fn balance_of(
        &mut self,
        model: &ProjectState,
        left_out: &BTreeSet<String>,
    ) -> crate::geometry::Balance {
        self.gate.balance(model, left_out)
    }

    /// What the worker is to be asked next for them: see
    /// [`Gate::vehicle_question`].
    pub fn vehicle_question(
        &mut self,
        left_out: &BTreeSet<String>,
    ) -> Option<crate::geometry::Question> {
        self.gate
            .vehicle_question(self.transactions.state(), left_out)
    }

    /// What the worker is to be asked next about it: see
    /// [`Gate::assembly_question`].
    pub fn assembly_question(
        &mut self,
        left_out: &BTreeSet<String>,
    ) -> Option<crate::geometry::Question> {
        self.gate
            .assembly_question(self.transactions.state(), left_out)
    }

    /// What the parts of the committed model run into while its joints move
    /// (F-113), as far as the gate knows, without the parts `left_out` that
    /// never rebuild: see [`Gate::on_the_way`].
    pub fn on_the_way(&mut self, left_out: &BTreeSet<String>) -> crate::geometry::OnTheWays {
        let state = self.transactions.state();
        self.gate
            .on_the_way(state, state.clearance_mm(), None, left_out, false)
    }

    /// The next step towards it, which may be a question for the worker: see
    /// [`Gate::on_the_way_next`].
    pub fn on_the_way_next(
        &mut self,
        left_out: &BTreeSet<String>,
    ) -> Option<Option<crate::geometry::Question>> {
        self.gate
            .on_the_way_next(self.transactions.state(), left_out)
    }

    /// Takes that step with the gate's own worker, and says whether there was
    /// one: see [`Gate::move_next`].
    pub fn move_next(&mut self, left_out: &BTreeSet<String>) -> bool {
        self.gate.move_next(self.transactions.state(), left_out)
    }

    /// Who answers a [`crate::geometry::Question`] while the model is let go
    /// of: see [`Gate::aside`].
    pub fn aside(&self) -> Option<std::sync::Arc<dyn crate::geometry::Aside>> {
        self.gate.aside()
    }

    /// What the worker is to be asked for the print checks among `wanted` of
    /// `part` in the committed model: see [`Gate::checks_question`].
    pub fn checks_question(
        &mut self,
        part: &str,
        wanted: &[acw_checks::Check],
    ) -> Option<crate::geometry::Question> {
        self.gate
            .checks_question(self.transactions.state(), part, wanted)
    }

    /// [`CommandPath::checks_question`] on the model a turn sees: the staged
    /// workspace while one is open (F-205).
    pub fn staged_checks_question(
        &mut self,
        part: &str,
        wanted: &[acw_checks::Check],
    ) -> Option<crate::geometry::Question> {
        self.gate
            .checks_question(self.transactions.view(), part, wanted)
    }

    /// What the worker is to be asked for the ways to lay `part` of the
    /// committed model down: see [`Gate::ways_question`].
    pub fn ways_question(&mut self, part: &str) -> Option<crate::geometry::Question> {
        self.gate.ways_question(self.transactions.state(), part)
    }

    /// `part` of the committed model as a slicer gets it (F-510): see
    /// [`Gate::to_slice`].
    pub fn to_slice(&mut self, part: &str) -> Option<crate::geometry::ToSlice> {
        self.gate.to_slice(self.transactions.state(), part)
    }

    /// [`CommandPath::to_slice`] on the model a turn sees: the staged
    /// workspace while one is open (F-205).
    pub fn staged_to_slice(&mut self, part: &str) -> Option<crate::geometry::ToSlice> {
        self.gate.to_slice(self.transactions.view(), part)
    }

    /// What the worker is to be asked for the file of `part` of the
    /// committed model for a slicer: see [`Gate::slicer_file_question`].
    pub fn slicer_file_question(&mut self, part: &str) -> Option<crate::geometry::Question> {
        self.gate
            .slicer_file_question(self.transactions.state(), part)
    }

    /// [`CommandPath::slicer_file_question`] on the model a turn sees.
    pub fn staged_slicer_file_question(&mut self, part: &str) -> Option<crate::geometry::Question> {
        self.gate
            .slicer_file_question(self.transactions.view(), part)
    }

    /// The build plates of the committed model: see [`Gate::plates_now`].
    pub fn plates_now(&mut self) -> Vec<crate::geometry::PlateNow> {
        self.gate.plates_now(self.transactions.state())
    }

    /// The build plate `number` of the committed model as a slicer gets it:
    /// see [`Gate::plate_to_slice`].
    pub fn plate_to_slice(&mut self, number: u32) -> Option<crate::geometry::PlateToSlice> {
        self.gate.plate_to_slice(self.transactions.state(), number)
    }

    /// What the worker is to be asked for the file of the build plate
    /// `number`: see [`Gate::plate_file_question`].
    pub fn plate_file_question(&mut self, number: u32) -> Option<crate::geometry::Question> {
        self.gate
            .plate_file_question(self.transactions.state(), number)
    }

    /// The test piece `asked` for, cut out of the committed model: see
    /// [`Gate::test_piece`].
    pub fn test_piece(
        &mut self,
        asked: &crate::test_piece::Asked,
    ) -> Result<crate::geometry::TestPiece, ToolError> {
        self.gate.test_piece(self.transactions.state(), asked)
    }

    /// That test piece as a slicer gets it, and whether it prints with
    /// supports: see [`Gate::test_piece_to_slice`].
    pub fn test_piece_to_slice(
        &mut self,
        asked: &crate::test_piece::Asked,
    ) -> Option<(crate::geometry::ToSlice, bool)> {
        self.gate
            .test_piece_to_slice(self.transactions.state(), asked)
    }

    /// What the worker is to be asked for its file: see
    /// [`Gate::test_piece_file_question`].
    pub fn test_piece_file_question(
        &mut self,
        asked: &crate::test_piece::Asked,
    ) -> Option<crate::geometry::Question> {
        self.gate
            .test_piece_file_question(self.transactions.state(), asked)
    }

    /// Lets go of the files for a slicer: see [`Gate::forget_slicer_files`].
    pub fn forget_slicer_files(&mut self) {
        self.gate.forget_slicer_files();
    }

    /// How long the parts of the committed model print: see
    /// [`Gate::set_print_times`].
    pub fn set_print_times(&mut self, times: crate::shopping::PrintTimes) {
        self.gate.set_print_times(times);
    }

    /// Lets go of one file for a slicer: see [`Gate::forget_slicer_file`].
    pub fn forget_slicer_file(&mut self, key: &str) {
        self.gate.forget_slicer_file(key);
    }

    /// Whether the committed model or an open staged workspace would still
    /// ask `question`: see [`Gate::still_asked`].
    pub fn still_asked(&mut self, question: &crate::geometry::Question) -> bool {
        self.gate.still_asked(self.transactions.state(), question)
            || self.transactions.is_staging()
                && self.gate.still_asked(self.transactions.view(), question)
    }

    /// Keeps the worker's answer to `question`: see [`Gate::answered`].
    pub fn answered(
        &mut self,
        question: &crate::geometry::Question,
        answer: Result<Value, ToolError>,
    ) -> Result<(), ToolError> {
        self.gate.answered(question, answer)
    }

    /// Lets the checks of `part` in the committed model run again where the
    /// worker's trouble stopped them: see [`Gate::retry_checks`].
    pub fn retry_checks(&mut self, part: &str) {
        self.gate.retry_checks(self.transactions.state(), part);
    }

    /// Lets go of the rebuild kept under `key` (see [`Gate::forget`]).
    pub fn forget_rebuild(&mut self, key: &str) {
        self.gate.forget(key);
    }

    /// A read tool the user's window calls, such as `measure` (F-109). It
    /// is checked and dispatched like every call, on the committed model,
    /// and changes nothing, so nothing is journaled; the action log keeps
    /// it with its answer (F-213). A tool the geometry worker runs goes to
    /// the gate's worker; the rest to the core.
    pub fn read(&mut self, request: Request<'_>, log: &mut dyn ActionLog) -> Envelope {
        let envelope = self.read_inner(request);
        log.record(&Event::Read {
            at: request.at.to_string(),
            tool: self.tool_id(request.tool),
            input: request.input.clone(),
            result: serde_json::to_value(&envelope).unwrap_or_default(),
        });
        envelope
    }

    /// A read of the core's own, such as the model summary the context
    /// builder puts at the start of each AI turn (F-307). It is checked
    /// and dispatched like the reads the user's window calls, but on the
    /// model a turn sees: the workspace while one is open. It is no one's
    /// call, so the action log does not keep it.
    pub fn core_read(&mut self, tool: &str, input: &Value) -> Envelope {
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: "",
        };
        self.read_on(request, true)
    }

    fn read_inner(&mut self, request: Request<'_>) -> Envelope {
        self.read_on(request, false)
    }

    /// Runs a read on the committed model, or with `workspace` on the
    /// model a turn sees.
    fn read_on(&mut self, request: Request<'_>, workspace: bool) -> Envelope {
        let ctx = Context::user();
        let checked = match self.registry.check(&ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return Envelope::from(Err(err)),
        };
        if checked.spec().effect != Effect::Read {
            return Self::failed(
                &checked.spec().id(),
                ToolError::denied(format!("{} is not a read", checked.spec().id())),
            );
        }
        let routed = Routed {
            registry: &self.registry,
            core: self.executor.as_ref(),
            slicer: self.slicer.as_ref(),
            sender: self.sender.as_ref(),
            story: self.story.as_ref(),
            versions: self.versions.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let model = if workspace {
            self.transactions.view()
        } else {
            self.transactions.state()
        };
        self.registry
            .dispatch(&checked, &ctx, request.confirmation, &routed, model)
    }

    /// The tool as the log names it: `name@version` when it exists.
    fn tool_id(&self, tool: &str) -> String {
        self.registry
            .find(tool)
            .map_or_else(|| tool.to_string(), |entry| entry.spec.id())
    }

    /// The change an envelope proposes, with every new intent record, print
    /// record, fit report and decision stamped with the time of the call. The
    /// envelope gets the stamped change too, so the caller, the log and the
    /// journal hold the same.
    fn change_of(envelope: &mut Envelope, at: &str) -> Result<Option<ChangeSet>, ToolError> {
        let Some(change) = &envelope.change else {
            return Ok(None);
        };
        let mut change: ChangeSet = serde_json::from_value(change.clone()).map_err(|e| {
            ToolError::denied(format!("the executor's change could not be read: {e}"))
        })?;
        for intent in change.intents.values_mut().flatten() {
            if intent.at.is_empty() {
                intent.at = at.to_string();
            }
        }
        for record in change.prints.values_mut().flatten() {
            if record.at.is_empty() {
                record.at = at.to_string();
            }
            // F-904: a report on a print, in the user's words now.
            if let Some(fit) = &mut record.fit
                && fit.at.is_empty()
            {
                fit.at = at.to_string();
            }
        }
        for decision in change.decisions.iter_mut().flatten() {
            if decision.made.is_empty() {
                decision.made = at.to_string();
            }
        }
        envelope.change = serde_json::to_value(&change).ok();
        Ok(Some(change))
    }

    /// `change` with what follows from it, as one step. The envelope gets the
    /// whole change and says what followed.
    ///
    /// - Where components stand: one that a part brings along takes the place
    ///   of the one by itself (F-407), and in the layout the project started
    ///   from, the sizes follow (F-413). `kept` is the project as the user has
    ///   it, without the build under way.
    /// - In the pieces of a split part (F-804): their joints are laid out
    ///   again where the cut is another one now.
    fn followed(
        gate: &mut Gate,
        [before, kept]: [&ProjectState; 2],
        ctx: &Context,
        change: ChangeSet,
        at: &str,
        envelope: &mut Envelope,
    ) -> Result<ChangeSet, ToolError> {
        // A kept version comes back as it was.
        if envelope.as_kept {
            return Ok(change);
        }
        let mut change = change;
        if let Some(followed) = crate::slots::follow(before, kept, &change, ctx)? {
            // A swap has said what it found before ([`crate::swap::follow`]).
            for note in followed.notes {
                if !envelope.warnings.contains(&note) {
                    envelope.warnings.push(note);
                }
            }
            envelope.affected.extend(followed.gone);
            envelope.change = serde_json::to_value(&followed.change).ok();
            change = Self::change_of(envelope, at)?.unwrap_or(change);
        }
        if !crate::split::any(before) {
            return Ok(change);
        }
        let mut after = before.clone();
        // The gate says what is wrong with a change that does not fit.
        if after.apply(&change).is_err() {
            return Ok(change);
        }
        let Some((followed, warnings)) = crate::split::renewed(gate, before, &after, ctx)? else {
            return Ok(change);
        };
        envelope.warnings.extend(warnings);
        envelope.change = serde_json::to_value(before.diff(&followed)).ok();
        Ok(Self::change_of(envelope, at)?.unwrap_or(change))
    }

    /// The open turn, if `ctx`'s actor may act on it: its own actor, or the
    /// user, who stands over every turn.
    fn turn_for(&self, ctx: &Context) -> Result<&Turn, ToolError> {
        let turn = self
            .turn
            .as_ref()
            .ok_or_else(|| ToolError::denied("no turn is open"))?;
        if ctx.actor != turn.actor && ctx.actor.is_model() {
            return Err(ToolError::denied("another caller's turn is open"));
        }
        Ok(turn)
    }

    fn failed(tool: &str, err: ToolError) -> Envelope {
        let mut err = err;
        err.tool.get_or_insert_with(|| tool.to_string());
        Envelope::from(Err(err))
    }

    /// A hand edit: one call, committed at once as one undo step (F-107,
    /// F-902). Refused while a workspace is open.
    pub fn hand(
        &mut self,
        request: Request<'_>,
        label: &str,
        based_on: u64,
        sinks: &mut Sinks<'_>,
    ) -> Envelope {
        self.search = None;
        let (envelope, revision) = match self.propose_hand(request) {
            (envelope, Proposed::Nothing) => (envelope, None),
            (envelope, Proposed::Refused(refused)) => {
                if let (Some(error), Ok(())) =
                    (envelope.error.clone(), self.transactions.can_edit(based_on))
                {
                    let base = self.transactions.state();
                    self.search = Some(Self::search_for(refused, error, base));
                }
                (envelope, None)
            }
            (mut envelope, Proposed::Change(change, warnings)) => {
                match self
                    .transactions
                    .edit(Source::Hand, label, change, based_on, sinks.journal)
                {
                    Ok(revision) => {
                        envelope.warnings.extend(warnings);
                        (envelope, revision)
                    }
                    Err(err) => (
                        Self::failed(&self.tool_id(request.tool), from_core(err)),
                        None,
                    ),
                }
            }
        };
        sinks.log.record(&Event::Edit {
            at: request.at.to_string(),
            tool: self.tool_id(request.tool),
            label: label.to_string(),
            input: request.input.clone(),
            confirmed: request.confirmation.is_some(),
            based_on,
            result: serde_json::to_value(&envelope).unwrap_or_default(),
            revision,
        });
        envelope
    }

    /// What a hand edit would do, without doing it: the registry checks the
    /// call, the executor proposes, and the gate rebuilds and measures, but
    /// nothing is committed, journaled or logged. A slider drag previews
    /// this way and commits once, on release, with [`CommandPath::hand`].
    /// The gate keeps the rebuild, so that commit costs none (architecture,
    /// "Live edits"). Refused, as the commit would be, while a workspace is
    /// open or when `based_on` is not the model's revision.
    pub fn preview(&mut self, request: Request<'_>, based_on: u64) -> Envelope {
        if let Err(err) = self.transactions.can_edit(based_on) {
            return Self::failed(&self.tool_id(request.tool), from_core(err));
        }
        match self.propose_hand(request) {
            (envelope, Proposed::Nothing | Proposed::Refused(_)) => envelope,
            (mut envelope, Proposed::Change(_, warnings)) => {
                envelope.warnings.extend(warnings);
                envelope
            }
        }
    }

    /// A hand edit that takes several calls, such as a sketch and the
    /// extrusion of it: the calls a model would make, each on what the ones
    /// before it made, committed together as one undo step (F-107, F-902).
    /// The log keeps each call, as it does for a turn.
    ///
    /// The answers are those of the calls made. The first refusal is the
    /// last answer, and nothing of the edit is kept. No search for fixes
    /// follows: the form that sent the calls still holds their values.
    pub fn hand_all(
        &mut self,
        requests: &[Request<'_>],
        label: &str,
        based_on: u64,
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Vec<Envelope> {
        self.search = None;
        let user = Context::user();
        if let Err(err) = self.open_workspace(&user, Source::Hand, based_on, at, sinks.log) {
            return vec![Envelope::from(Err(err))];
        }
        let mut answers = Vec::new();
        for request in requests {
            let answer = self.call(&user, *request, sinks.log);
            let refused = !answer.ok;
            answers.push(answer);
            if refused {
                break;
            }
        }
        if answers.iter().all(|answer| answer.ok) {
            match self.accept(&user, label, at, sinks) {
                Ok(_) => return answers,
                Err(err) => answers.push(Envelope::from(Err(err))),
            }
        }
        // The workspace opened above is the user's own, so it closes.
        let _ = self.reject(&user, at, sinks.log);
        answers
    }

    /// What [`CommandPath::hand_all`] would do, without doing it, as
    /// [`CommandPath::preview`] says it for one call, with the model it
    /// would leave. The parts are rebuilt once, with every call made.
    pub fn preview_all(
        &mut self,
        requests: &[Request<'_>],
        based_on: u64,
    ) -> (Vec<Envelope>, Option<Previewed>) {
        if let Err(err) = self.transactions.can_edit(based_on) {
            return (vec![Envelope::from(Err(from_core(err)))], None);
        }
        let mut model = self.transactions.state().clone();
        let mut answers: Vec<Envelope> = Vec::new();
        for (index, request) in requests.iter().enumerate() {
            let last = index + 1 == requests.len();
            let answer = self.preview_on(*request, &mut model, last);
            let refused = !answer.ok;
            answers.push(answer);
            if refused {
                return (answers, None);
            }
        }
        let previewed = Previewed {
            shown: self.gate.shown(&model, &[], &|| false),
            placed: self.gate.places(&model),
            model,
        };
        (answers, Some(previewed))
    }

    /// Every kind of joint for `cut` of `part`, once `requests` split it so:
    /// what the joint picker offers for a cut that nobody committed yet
    /// (F-803, F-507). It answers as `suggest_joints` does, with the two
    /// pieces in `between`, or with the first refusal of a call.
    pub fn joints_at_cut(
        &mut self,
        requests: &[Request<'_>],
        based_on: u64,
        (part, cut): (&str, &str),
        comes_apart: Option<bool>,
    ) -> Envelope {
        let (mut answers, previewed) = self.preview_all(requests, based_on);
        let Some(Previewed { model, .. }) = previewed else {
            return answers.pop().unwrap_or_else(|| {
                Envelope::from(Err(ToolError::denied("no call says how to split the part")))
            });
        };
        let found = split::joints_at(&mut self.gate, &model, part, cut, comes_apart);
        Envelope::from(found.map(|at| Outcome::measured(&at)))
    }

    /// One call of [`CommandPath::preview_all`] on `model`, which gets its
    /// change. The `last` one's answer covers all of them: it is gated
    /// against the committed model.
    fn preview_on(
        &mut self,
        request: Request<'_>,
        model: &mut ProjectState,
        last: bool,
    ) -> Envelope {
        let ctx = Context::user();
        let checked = match self.registry.check(&ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return Envelope::from(Err(err)),
        };
        let id = checked.spec().id();
        let routed = Routed {
            registry: &self.registry,
            core: self.executor.as_ref(),
            slicer: self.slicer.as_ref(),
            sender: self.sender.as_ref(),
            story: self.story.as_ref(),
            versions: self.versions.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let mut envelope = self.registry.dispatch(&checked, &ctx, None, &routed, model);
        if envelope.error.is_some() {
            return envelope;
        }
        let gate = &mut self.gate;
        let change = Self::change_of(&mut envelope, request.at).and_then(|change| match change {
            Some(change) => {
                Self::followed(gate, [model; 2], &ctx, change, request.at, &mut envelope).map(Some)
            }
            None => Ok(None),
        });
        match change {
            Ok(Some(change)) => {
                if let Err(err) = model.apply(&change) {
                    return Self::failed(&id, from_core(err));
                }
            }
            Ok(None) => {}
            Err(err) => return Self::failed(&id, err),
        }
        if last {
            let before = self.transactions.state();
            let gate = &mut self.gate;
            match Self::gated_on(&self.registry, gate, before, model, &id, &mut envelope) {
                Ok(warnings) => envelope.warnings.extend(warnings),
                Err(err) => return Self::failed(&id, err),
            }
            match crate::layouts::follows(before, model, ctx.actor) {
                Ok(broken) => envelope.warnings.extend(broken),
                Err(err) => return Self::failed(&id, err),
            }
            match crate::scale::keeps(before, model, ctx.actor) {
                Ok(scaled) => envelope.warnings.extend(scaled),
                Err(err) => return Self::failed(&id, err),
            }
        }
        envelope
    }

    /// A hand edit up to its commit: the user's call checked, run against
    /// the committed model and gated.
    fn propose_hand(&mut self, request: Request<'_>) -> (Envelope, Proposed) {
        let ctx = Context::user();
        let checked = match self.registry.check(&ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return (Envelope::from(Err(err)), Proposed::Nothing),
        };
        let id = checked.spec().id();
        let routed = Routed {
            registry: &self.registry,
            core: self.executor.as_ref(),
            slicer: self.slicer.as_ref(),
            sender: self.sender.as_ref(),
            story: self.story.as_ref(),
            versions: self.versions.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let mut envelope = self.registry.dispatch(
            &checked,
            &ctx,
            request.confirmation,
            &routed,
            self.transactions.state(),
        );
        let refused = |change| {
            Proposed::Refused(Refused {
                ctx,
                call: FixCall {
                    tool: request.tool.to_string(),
                    input: request.input.clone(),
                },
                change,
            })
        };
        if let Some(err) = &envelope.error {
            let proposed = if Self::elsewhere(err, request.input) {
                refused(None)
            } else {
                Proposed::Nothing
            };
            return (envelope, proposed);
        }
        let change = match Self::change_of(&mut envelope, request.at) {
            Err(err) => return (Self::failed(&id, err), Proposed::Nothing),
            Ok(None) => return (envelope, Proposed::Nothing),
            Ok(Some(change)) => change,
        };
        let model = self.transactions.state();
        let gate = &mut self.gate;
        let asked = change.clone();
        match Self::followed(gate, [model; 2], &ctx, change, request.at, &mut envelope) {
            Err(err) => (Self::failed(&id, err), refused(Some(asked))),
            Ok(change) => match self.gated(false, ctx.actor, &change, &id, &mut envelope) {
                // The user's own typing slip is told at the field and
                // starts no search (F-107).
                Err(err) if err.slip => (Self::failed(&id, err), Proposed::Nothing),
                Err(err) => (Self::failed(&id, err), refused(Some(change))),
                Ok(warnings) => (envelope, Proposed::Change(change, warnings)),
            },
        }
    }

    /// Open the staged workspace for an AI turn, a script or an MCP
    /// session. The user's own edits are hand edits and need none.
    pub fn begin(
        &mut self,
        ctx: &Context,
        based_on: u64,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        if !ctx.actor.is_model() {
            return Err(ToolError::denied(
                "the user's edits are hand edits; they open no workspace",
            ));
        }
        self.open_workspace(ctx, source_of(ctx.actor), based_on, at, log)
    }

    /// Open the staged workspace for a fix the user picked in guided
    /// recovery (F-214). The fix's calls run in it as the user's, each
    /// with [`CommandPath::call`]; the user then accepts the preview as one
    /// undo step, or rejects it and is back at the last good state.
    pub fn begin_recovery(
        &mut self,
        based_on: u64,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        self.open_workspace(&Context::user(), Source::Recovery, based_on, at, log)
    }

    /// Open the staged workspace to hold a kept version against the project
    /// (F-114): `open_version@1` runs in it as the user's call. The user then
    /// goes back to that version, as one undo step, or closes the comparison
    /// and nothing has changed.
    pub fn begin_comparison(
        &mut self,
        based_on: u64,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        self.open_workspace(&Context::user(), Source::Hand, based_on, at, log)
    }

    fn open_workspace(
        &mut self,
        ctx: &Context,
        source: Source,
        based_on: u64,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        self.transactions
            .begin(source, based_on)
            .map_err(from_core)?;
        self.turn = Some(Turn {
            actor: ctx.actor,
            savepoints: Vec::new(),
            calls: Vec::new(),
            resumed: false,
            read_outside_text: ctx.read_outside_text,
        });
        log.record(&Event::Begin {
            at: at.to_string(),
            source,
            based_on,
            read_outside_text: ctx.read_outside_text,
        });
        Ok(())
    }

    /// A call inside the open workspace. It runs against the workspace, so
    /// it sees the turn's earlier calls, and its change is staged, not
    /// committed. When a part's failure refuses a model's call, the error
    /// carries the fixes the core tried on the workspace (F-214), and a
    /// refused input what is right in its place (F-201).
    pub fn call(
        &mut self,
        ctx: &Context,
        request: Request<'_>,
        log: &mut dyn ActionLog,
    ) -> Envelope {
        let changes = self.changes();
        let mut envelope = self.call_inner(ctx, request);
        // A model that reads what is right sends that, where one that reads
        // only what is wrong sends the same call again (F-201).
        if let Some(err) = envelope.error.as_mut().filter(|_| ctx.actor.is_model()) {
            advice::advise(
                err,
                &self.registry,
                request.tool,
                request.input,
                self.transactions.view(),
            );
        }
        let event = Event::Call {
            at: request.at.to_string(),
            actor: ctx.actor,
            phase: ctx.phase,
            read_outside_text: ctx.read_outside_text,
            tool: self.tool_id(request.tool),
            input: request.input.clone(),
            confirmed: request.confirmation.is_some(),
            result: serde_json::to_value(&envelope).unwrap_or_default(),
        };
        log.record(&event);
        if let Some(turn) = self.turn.as_mut().filter(|t| t.savepoints.len() > changes) {
            turn.calls.push(event);
        }
        envelope
    }

    /// The calls of the open workspace that staged a change, in their order:
    /// as many as [`CommandPath::changes`]. With the model they were made on,
    /// they are all that [`CommandPath::resume`] needs.
    pub fn staged_calls(&self) -> &[Event] {
        self.turn.as_ref().map_or(&[], |turn| &turn.calls)
    }

    /// Open the staged workspace with the changes of `calls`, which
    /// [`CommandPath::staged_calls`] gave in an earlier session, on the same
    /// model (F-215). No tool runs: each change is staged as it was made. The
    /// log gets the workspace with those calls, so it can be replayed by
    /// itself (F-213). When a change does not fit, no workspace is open and
    /// the log is as before.
    pub fn resume(
        &mut self,
        ctx: &Context,
        based_on: u64,
        calls: &[Event],
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        let unread = || ToolError::denied("the kept calls could not be read");
        let mut changes = Vec::new();
        let mut outside = ctx.read_outside_text;
        for call in calls {
            let Event::Call {
                result,
                read_outside_text,
                ..
            } = call
            else {
                return Err(unread());
            };
            let change = result.get("change").filter(|change| !change.is_null());
            let change = change.ok_or_else(unread)?;
            changes.push(serde_json::from_value(change.clone()).map_err(|_| unread())?);
            outside |= read_outside_text;
        }
        let ctx = &Context {
            read_outside_text: outside,
            ..*ctx
        };
        let mut began = MemoryLog::default();
        self.begin(ctx, based_on, at, &mut began)?;
        let mut savepoints = Vec::new();
        for change in changes {
            let staged = self.transactions.savepoint().and_then(|savepoint| {
                savepoints.push(savepoint);
                self.transactions.stage(change)
            });
            if let Err(err) = staged {
                self.turn = None;
                self.transactions.reject().map_err(from_core)?;
                return Err(from_core(err));
            }
        }
        if let Some(turn) = &mut self.turn {
            turn.savepoints = savepoints;
            turn.calls = calls.to_vec();
            turn.resumed = true;
        }
        for event in began.events.iter().chain(calls) {
            log.record(event);
        }
        Ok(())
    }

    fn call_inner(&mut self, ctx: &Context, request: Request<'_>) -> Envelope {
        let Some(turn) = &mut self.turn else {
            return Self::failed(
                request.tool,
                ToolError::denied("no turn is open; begin one first"),
            );
        };
        if turn.actor != ctx.actor {
            return Self::failed(
                request.tool,
                ToolError::denied("another caller's turn is open"),
            );
        }
        // NF-12 holds for the rest of the turn once it has read outside
        // text: the gate sees the turn's flag, not only this call's.
        turn.read_outside_text |= ctx.read_outside_text;
        let ctx = &Context {
            read_outside_text: turn.read_outside_text,
            ..*ctx
        };
        let checked = match self.registry.check(ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return Envelope::from(Err(err)),
        };
        let id = checked.spec().id();
        let own = self.takes_back(&checked);
        let own = own.then(|| Confirmation::not_needed(&checked));
        let routed = Routed {
            registry: &self.registry,
            core: self.executor.as_ref(),
            slicer: self.slicer.as_ref(),
            sender: self.sender.as_ref(),
            story: self.story.as_ref(),
            versions: self.versions.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let mut envelope = self.registry.dispatch(
            &checked,
            ctx,
            request.confirmation.or(own.as_ref()),
            &routed,
            self.transactions.view(),
        );
        // NF-12: a result that quotes outside text, such as an imported
        // printer's name, holds the rest of the turn to the gate's rule for
        // outside text, as if the turn had started with it.
        if envelope.quotes_outside_text
            && let Some(turn) = self.turn.as_mut()
        {
            turn.read_outside_text = true;
        }
        if let Some(err) = &envelope.error {
            if Self::elsewhere(err, request.input) {
                self.offer_fixes(ctx, request, None, &mut envelope);
            }
            return envelope;
        }
        let change = match Self::change_of(&mut envelope, request.at) {
            Ok(Some(change)) => change,
            Ok(None) => return envelope,
            Err(err) => return Self::failed(&id, err),
        };
        let gate = &mut self.gate;
        let models = [self.transactions.view(), self.transactions.state()];
        let change = match Self::followed(gate, models, ctx, change, request.at, &mut envelope) {
            Ok(change) => change,
            Err(err) => return Self::failed(&id, err),
        };
        let warnings = match self.gated(true, ctx.actor, &change, &id, &mut envelope) {
            Ok(warnings) => warnings,
            Err(err) => {
                // A slip is mended by another value, never by a change of
                // the model.
                let slip = err.slip;
                let mut envelope = Self::failed(&id, err);
                if !slip {
                    self.offer_fixes(ctx, request, Some(change), &mut envelope);
                }
                return envelope;
            }
        };
        let savepoint = match self.transactions.savepoint() {
            Ok(savepoint) => savepoint,
            Err(err) => return Self::failed(&id, from_core(err)),
        };
        if let Err(err) = self.transactions.stage(change) {
            return Self::failed(&id, from_core(err));
        }
        if let Some(turn) = self.turn.as_mut() {
            turn.savepoints.push(savepoint);
        }
        envelope.warnings.extend(warnings);
        envelope
    }

    /// Puts the fixes for a refused call of a model into its error. The
    /// search runs to its end: the turn waits for the answer anyway. A
    /// stopped turn stops the worker, which ends the search too (F-209).
    fn offer_fixes(
        &mut self,
        ctx: &Context,
        request: Request<'_>,
        change: Option<ChangeSet>,
        envelope: &mut Envelope,
    ) {
        let Some(error) = envelope.error.as_mut().filter(|_| ctx.actor.is_model()) else {
            return;
        };
        let refused = Refused {
            ctx: *ctx,
            call: FixCall {
                tool: request.tool.to_string(),
                input: request.input.clone(),
            },
            change,
        };
        let mut search = Self::search_for(refused, error.clone(), self.transactions.view());
        while self.search(&mut search) {}
        error.fixes = search.fixes();
    }

    /// How many calls of the open turn staged a change: how often
    /// [`CommandPath::step_back`] can go back (F-206).
    pub fn changes(&self) -> usize {
        self.turn.as_ref().map_or(0, |turn| turn.savepoints.len())
    }

    /// Drop the change of the last call that staged one (F-214). The
    /// turn's own caller or the user may step back.
    pub fn step_back(
        &mut self,
        ctx: &Context,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        let savepoint = self
            .turn_for(ctx)?
            .savepoints
            .last()
            .copied()
            .ok_or_else(|| ToolError::denied("no call of this turn changed anything"))?;
        self.transactions
            .rollback_to(savepoint)
            .map_err(from_core)?;
        if let Some(turn) = self.turn.as_mut() {
            turn.savepoints.pop();
            turn.calls.pop();
        }
        log.record(&Event::StepBack {
            at: at.to_string(),
            by: ctx.actor,
        });
        Ok(())
    }

    /// Accept the turn: one transaction and one undo step. Only the user
    /// accepts: nothing reaches the saved model until the user accepts the
    /// preview (F-205, AC-05). A turn that changed nothing commits nothing.
    pub fn accept(
        &mut self,
        ctx: &Context,
        label: &str,
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Result<Option<u64>, ToolError> {
        self.turn_for(ctx)?;
        if ctx.actor.is_model() {
            return Err(ToolError::denied(
                "only the user accepts a preview; the turn waits for them",
            ));
        }
        let revision = self
            .transactions
            .accept(label, sinks.journal)
            .map_err(from_core)?;
        self.turn = None;
        sinks.log.record(&Event::Accept {
            at: at.to_string(),
            by: ctx.actor,
            label: label.to_string(),
            revision,
        });
        Ok(revision)
    }

    /// The model before the change number `call` of the open workspace, or
    /// with all of them.
    pub fn staged_before(&self, call: usize) -> Result<ProjectState, ToolError> {
        let turn = self.turn.as_ref();
        let savepoint = match turn.and_then(|turn| turn.savepoints.get(call)) {
            Some(savepoint) => *savepoint,
            None if call == self.changes() => self.transactions.savepoint().map_err(from_core)?,
            None => return Err(ToolError::denied("the turn has no such change")),
        };
        self.transactions.staged_at(savepoint).map_err(from_core)
    }

    /// What each of the `stages` changed, and which things of an earlier one
    /// it takes. They follow one another as they were built: out of order, an
    /// earlier one would seem to rest on nothing.
    pub fn stages(&self, stages: &[Range<usize>]) -> Result<Vec<Staged>, ToolError> {
        let mut found: Vec<Staged> = Vec::new();
        let mut from = 0;
        for calls in stages {
            if calls.start < from || calls.end < calls.start {
                return Err(ToolError::invalid(
                    "stages",
                    "the stages have to follow one another in the order they were built",
                ));
            }
            from = calls.end;
            let before = self.staged_before(calls.start)?;
            let after = self.staged_before(calls.end)?;
            let change = before.diff(&after);
            let reach = Reach::of(&change, &after);
            let rests_on = found
                .iter()
                .enumerate()
                .map(|(at, earlier)| (at, reach.takes_from(&earlier.reach)))
                .filter(|(_, things)| !things.is_empty())
                .collect();
            found.push(Staged {
                change,
                rests_on,
                reach,
            });
        }
        Ok(found)
    }

    /// Accept some stages of a run and drop the rest of the workspace: each
    /// stage is an undo step of its own, in the order they were built, as
    /// `stages` has to give them (F-215). A stage that stays can rest on none
    /// that goes, and what stays has to build. When it does not, nothing is
    /// accepted and the workspace stays as it was, for the user to choose
    /// again. The answers a stage was built with go into the project plan
    /// with it (F-901).
    pub fn accept_stages(
        &mut self,
        ctx: &Context,
        stages: &[Stage],
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Result<Vec<Option<u64>>, ToolError> {
        self.turn_for(ctx)?;
        if ctx.actor.is_model() {
            return Err(ToolError::denied(
                "only the user accepts a preview; the turn waits for them",
            ));
        }
        // The chosen stages, and what lies between them.
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut kept: Vec<Option<&Stage>> = Vec::new();
        let mut from = 0;
        for stage in stages {
            if from < stage.calls.start {
                ranges.push(from..stage.calls.start);
                kept.push(None);
            }
            ranges.push(stage.calls.clone());
            kept.push(Some(stage));
            from = stage.calls.end;
        }
        let mut steps: Vec<(String, ChangeSet)> = Vec::new();
        for (stage, staged) in kept.iter().zip(self.stages(&ranges)?) {
            let Some(stage) = stage else { continue };
            // A size that follows one left out breaks no part by itself, so
            // no rebuild below would see it.
            let without = staged.rests_on.iter().find(|(at, _)| kept[*at].is_none());
            if let Some(thing) = without.and_then(|(_, things)| things.first()) {
                return Err(ToolError::invalid(
                    "stages",
                    format!(
                        "{:?} rests on {:?} of a stage that is left out: accept that stage too, or \
                     leave both out",
                        stage.label, thing.name
                    ),
                ));
            }
            steps.push((stage.label.clone(), staged.change));
        }
        let before = self.transactions.state();
        let mut after = before.clone();
        for (_, change) in &steps {
            after.apply(change).map_err(from_core)?;
        }
        // Every call was built on all that came before it. With a stage left
        // out that says nothing any more, and nor does what a file says.
        let resumed = self.turn.as_ref().is_some_and(|turn| turn.resumed);
        if resumed || after != *self.transactions.view() {
            self.gate.check(before, &after)?;
            self.gate.check_places(before, &after)?;
        }
        // The answers change no shape, so what was built above still holds.
        let answers = kept.iter().flatten().map(|stage| stage.answers.as_slice());
        project_plan::answer_in(&mut steps, answers, before);
        let revisions = self
            .transactions
            .accept_steps(&steps, sinks.journal)
            .map_err(from_core)?;
        self.turn = None;
        let stages = stages.iter().zip(&revisions);
        sinks.log.record(&Event::AcceptStages {
            at: at.to_string(),
            by: ctx.actor,
            stages: stages
                .map(|(stage, revision)| AcceptedStage {
                    label: stage.label.clone(),
                    from: stage.calls.start,
                    to: stage.calls.end,
                    answers: stage.answers.clone(),
                    revision: *revision,
                })
                .collect(),
        });
        Ok(revisions)
    }

    /// Reject the turn: nothing it staged is kept. The turn's own caller or
    /// the user may reject it.
    pub fn reject(
        &mut self,
        ctx: &Context,
        at: &str,
        log: &mut dyn ActionLog,
    ) -> Result<(), ToolError> {
        self.turn_for(ctx)?;
        self.transactions.reject().map_err(from_core)?;
        self.turn = None;
        log.record(&Event::Reject {
            at: at.to_string(),
            by: ctx.actor,
        });
        Ok(())
    }

    pub fn undo(
        &mut self,
        by: Actor,
        based_on: u64,
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Result<u64, ToolError> {
        let by = source_of(by);
        let revision = self
            .transactions
            .undo(by, based_on, sinks.journal)
            .map_err(from_core)?;
        sinks.log.record(&Event::Undo {
            at: at.to_string(),
            by,
            based_on,
            revision,
        });
        Ok(revision)
    }

    pub fn redo(
        &mut self,
        by: Actor,
        based_on: u64,
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Result<u64, ToolError> {
        let by = source_of(by);
        let revision = self
            .transactions
            .redo(by, based_on, sinks.journal)
            .map_err(from_core)?;
        sinks.log.record(&Event::Redo {
            at: at.to_string(),
            by,
            based_on,
            revision,
        });
        Ok(revision)
    }

    /// Why `tool` with `input` waits for the user's click before it runs
    /// in the open workspace, if it does (F-209, NF-12). It goes by the
    /// turn's own record of outside text, as the call itself does. An input
    /// the registry refuses waits for nothing: the call fails on its own. Nor
    /// does one that takes back what the open build made.
    pub fn confirm_needed(&self, ctx: &Context, tool: &str, input: &Value) -> Option<Confirm> {
        let ctx = Context {
            read_outside_text: ctx.read_outside_text
                || self.turn.as_ref().is_some_and(|t| t.read_outside_text),
            ..*ctx
        };
        let checked = self.registry.check(&ctx, tool, input).ok()?;
        checked.confirm().filter(|_| !self.takes_back(&checked))
    }

    /// Whether the call deletes a part that the open workspace made and the
    /// user has not accepted. Nothing of theirs goes with it, so it needs no
    /// click (F-209).
    fn takes_back(&self, checked: &Checked) -> bool {
        let Call::DeletePart(input) = checked.call() else {
            return false;
        };
        let (kept, open) = (self.transactions.state(), self.transactions.view());
        self.turn.is_some() && crate::delete::only_in(open, input.part.as_str(), kept)
    }

    /// Whether the user's approval of `plan` is the click for `tool` with
    /// `input` (F-209): it sets a part that the open workspace made to the
    /// material the plan has for it, and changes nothing else. A part the user
    /// had before, a piece of one, the project's own target and any other
    /// choice wait.
    pub fn is_approved(&self, plan: &SubmitPlanInput, tool: &str, input: &Value) -> bool {
        let agent = Context::agent(crate::Phase::Act);
        let Ok(checked) = self.registry.check(&agent, tool, input) else {
            return false;
        };
        let Call::SetTarget(input) = checked.call() else {
            return false;
        };
        let (kept, open) = (self.transactions.state(), self.transactions.view());
        self.turn.is_some()
            && input.part.as_ref().is_some_and(|part| {
                let part = part.as_str();
                let whole = acw_core::pieces::whole(open, part);
                let made = |part| crate::delete::only_in(open, part, kept);
                made(part)
                    && whole.is_none_or(made)
                    && crate::target::sets_only(input, open, part, plan.material_of(part))
            })
    }

    /// The user's click on the confirmation of `tool` with `input`, for
    /// [`CommandPath::call`]: it unlocks that call alone (F-209). Only the
    /// app's confirmation asks for one, after the user clicked there.
    pub fn user_clicked(&self, ctx: &Context, tool: &str, input: &Value) -> Option<Confirmation> {
        self.confirmation_for(ctx, tool, input)
    }

    /// The user's click for a call, as the log says it was given.
    fn confirmation_for(&self, ctx: &Context, tool: &str, input: &Value) -> Option<Confirmation> {
        self.registry
            .check(ctx, tool, input)
            .ok()
            .map(|checked| Confirmation::user_clicked(&checked))
    }

    /// Replay a session's events on the state they started from (F-213).
    /// Every step runs the same way again, through the same registry and
    /// executor, and must come out as the log says: a call that worked
    /// works, a refused one is refused, and each commit, undo and redo
    /// makes the same revision. Replaying on the starting state therefore
    /// reproduces the model.
    pub fn replay(
        &mut self,
        events: &[Event],
        policy: ReplayPolicy,
        sinks: &mut Sinks<'_>,
    ) -> Result<(), Diverged> {
        for (index, event) in events.iter().enumerate() {
            let diverged = |message: String| Diverged { index, message };
            if let Event::Edit {
                tool,
                input,
                confirmed,
                ..
            }
            | Event::Call {
                tool,
                input,
                confirmed,
                ..
            } = event
            {
                if was_redacted(input) {
                    return Err(diverged(
                        "the input held a secret, which the log replaced; it cannot be replayed \
                         exactly"
                            .into(),
                    ));
                }
                if *confirmed && !policy.trust_confirmations {
                    return Err(diverged(
                        "the user confirmed this call; a replay repeats the click only when \
                         asked to trust the log's confirmations"
                            .into(),
                    ));
                }
                let io = self
                    .registry
                    .find(tool)
                    .is_some_and(|e| e.spec.effect == Effect::Io);
                if io && !policy.run_io {
                    // Exports and other outside actions change no model;
                    // the log keeps them, the replay does not repeat them.
                    sinks.log.record(event);
                    continue;
                }
            }
            match event {
                Event::Edit {
                    at,
                    tool,
                    label,
                    input,
                    confirmed,
                    based_on,
                    result,
                    revision,
                } => {
                    let confirmation = if *confirmed {
                        self.confirmation_for(&Context::user(), tool, input)
                    } else {
                        None
                    };
                    let request = Request {
                        tool,
                        input,
                        confirmation: confirmation.as_ref(),
                        at,
                    };
                    let envelope = self.hand(request, label, *based_on, sinks);
                    same_outcome(&envelope, result).map_err(diverged)?;
                    let now = revision.map(|_| self.transactions.revision());
                    if now != *revision {
                        return Err(diverged(format!(
                            "the edit made revision {now:?}, the log says {revision:?}"
                        )));
                    }
                }
                Event::Read {
                    at,
                    tool,
                    input,
                    result,
                } => {
                    if was_redacted(input) {
                        return Err(diverged(
                            "the input held a secret, which the log replaced; it cannot be \
                             replayed exactly"
                                .into(),
                        ));
                    }
                    let request = Request {
                        tool,
                        input,
                        confirmation: None,
                        at,
                    };
                    let envelope = self.read(request, sinks.log);
                    same_outcome(&envelope, result).map_err(diverged)?;
                }
                Event::Begin {
                    at,
                    source,
                    based_on,
                    read_outside_text,
                } => {
                    let ctx = Context {
                        actor: actor_of(*source),
                        phase: None,
                        read_outside_text: *read_outside_text,
                    };
                    // The user's workspaces: a fix, and an edit of several
                    // calls.
                    if matches!(source, Source::Recovery | Source::Hand) {
                        self.open_workspace(&Context::user(), *source, *based_on, at, sinks.log)
                    } else {
                        self.begin(&ctx, *based_on, at, sinks.log)
                    }
                    .map_err(|e| diverged(e.to_string()))?;
                }
                Event::Call {
                    at,
                    actor,
                    phase,
                    read_outside_text,
                    tool,
                    input,
                    confirmed,
                    result,
                } => {
                    let ctx = Context {
                        actor: *actor,
                        phase: *phase,
                        read_outside_text: *read_outside_text,
                    };
                    let confirmation = if *confirmed {
                        self.confirmation_for(&ctx, tool, input)
                    } else {
                        None
                    };
                    let request = Request {
                        tool,
                        input,
                        confirmation: confirmation.as_ref(),
                        at,
                    };
                    let envelope = self.call(&ctx, request, sinks.log);
                    same_outcome(&envelope, result).map_err(diverged)?;
                }
                Event::StepBack { at, by } => {
                    self.step_back(&by_actor(*by), at, sinks.log)
                        .map_err(|e| diverged(e.to_string()))?;
                }
                Event::Accept {
                    at,
                    by,
                    label,
                    revision,
                } => {
                    let now = self
                        .accept(&by_actor(*by), label, at, sinks)
                        .map_err(|e| diverged(e.to_string()))?;
                    if now != *revision {
                        return Err(diverged(format!(
                            "accept made revision {now:?}, the log says {revision:?}"
                        )));
                    }
                }
                Event::AcceptStages { at, by, stages } => {
                    let given = stages.iter().flat_map(|stage| &stage.answers);
                    let texts = given.flat_map(|given| [&given.question, &given.answer]);
                    if texts.into_iter().any(|text| holds_redacted(text)) {
                        return Err(diverged(
                            "an answer held a secret, which the log replaced; it cannot be \
                             replayed exactly"
                                .into(),
                        ));
                    }
                    let accepted: Vec<Stage> = stages
                        .iter()
                        .map(|stage| Stage {
                            label: stage.label.clone(),
                            calls: stage.from..stage.to,
                            answers: stage.answers.clone(),
                        })
                        .collect();
                    let now = self
                        .accept_stages(&by_actor(*by), &accepted, at, sinks)
                        .map_err(|e| diverged(e.to_string()))?;
                    let logged: Vec<Option<u64>> = stages.iter().map(|s| s.revision).collect();
                    if now != logged {
                        return Err(diverged(format!(
                            "accept made the revisions {now:?}, the log says {logged:?}"
                        )));
                    }
                }
                Event::Reject { at, by } => {
                    self.reject(&by_actor(*by), at, sinks.log)
                        .map_err(|e| diverged(e.to_string()))?;
                }
                Event::Undo {
                    at,
                    by,
                    based_on,
                    revision,
                } => {
                    let now = self
                        .undo(actor_of(*by), *based_on, at, sinks)
                        .map_err(|e| diverged(e.to_string()))?;
                    if now != *revision {
                        return Err(diverged(format!(
                            "undo made revision {now}, the log says {revision}"
                        )));
                    }
                }
                Event::Redo {
                    at,
                    by,
                    based_on,
                    revision,
                } => {
                    let now = self
                        .redo(actor_of(*by), *based_on, at, sinks)
                        .map_err(|e| diverged(e.to_string()))?;
                    if now != *revision {
                        return Err(diverged(format!(
                            "redo made revision {now}, the log says {revision}"
                        )));
                    }
                }
                // F-305: what a reply cost changes no model; the replay
                // keeps the record and spends nothing. What the session
                // before lost is not in the state this one started from.
                Event::Usage { .. } | Event::Dropped { .. } => sinks.log.record(event),
            }
        }
        Ok(())
    }
}

/// What a hand edit came to before its commit.
enum Proposed {
    /// No change: a refusal of the call itself, or a call without one.
    Nothing,
    /// A part's failure refused the change (F-214).
    Refused(Refused),
    /// A change that passed the gate, with its warnings.
    Change(ChangeSet, Vec<Warning>),
}

/// Where a replay stopped matching its log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diverged {
    /// The event's position in the log.
    pub index: usize,
    pub message: String,
}

/// The context of a step a logged actor took outside a call.
fn by_actor(actor: Actor) -> Context {
    Context {
        actor,
        phase: None,
        read_outside_text: false,
    }
}

/// The actor a source of change is, for replay.
fn actor_of(source: Source) -> Actor {
    match source {
        Source::Hand | Source::Recovery => Actor::User,
        Source::AiTurn => Actor::Agent,
        Source::Script => Actor::Script,
        Source::McpClient => Actor::McpClient,
    }
}

/// A replayed call must give the result the log holds: the same `ok`, the
/// same change, measurements, warnings, affected parts and error. Both
/// sides are compared with secrets replaced, as the log stores them. The
/// fixes an error offers are left out: they are what the core proposed
/// next, not what the call did, and a search that a crash or a stop ended
/// early found fewer (F-214).
/// Who set a value is left out too: it comes from the project's history,
/// which a replay does not read (F-208).
fn same_outcome(envelope: &Envelope, logged: &Value) -> Result<(), String> {
    let mut now = serde_json::to_value(envelope).unwrap_or_default();
    redact(&mut now);
    let mut then = logged.clone();
    redact(&mut then);
    for side in [&mut now, &mut then] {
        if let Some(error) = side.get_mut("error").and_then(Value::as_object_mut) {
            // Advice, not the outcome: another version words it otherwise.
            error.remove("fixes");
            error.remove("example");
        }
        if let Some(measure) = side.get_mut("measure") {
            forget_who(measure);
        }
    }
    if now == then {
        return Ok(());
    }
    let keys = ["ok", "error", "change", "measure", "warnings", "affected"];
    let differs: Vec<&str> = keys
        .into_iter()
        .filter(|k| now.get(*k) != then.get(*k))
        .collect();
    Err(format!(
        "the call's {} differ from the log",
        if differs.is_empty() {
            "results".to_string()
        } else {
            differs.join(", ")
        }
    ))
}

/// Takes who set a value, and its parameters, out of an `explain_value`
/// answer.
fn forget_who(measure: &mut Value) {
    let Some(measure) = measure.as_object_mut() else {
        return;
    };
    measure.remove("set_by");
    let parameters = measure.get_mut("parameters").and_then(Value::as_array_mut);
    for parameter in parameters.into_iter().flatten() {
        if let Some(parameter) = parameter.as_object_mut() {
            parameter.remove("set_by");
        }
    }
}

/// What a replay may do that the log alone cannot prove.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReplayPolicy {
    /// Repeat the user's click for a call the log says was confirmed. Off,
    /// a confirmed call stops the replay: a log is a file, and a file is
    /// not the user's click.
    pub trust_confirmations: bool,
    /// Run `io` tools, such as an export, again. Off, they are kept in the
    /// log and not repeated; they change no model.
    pub run_io: bool,
}

/// Whether this build runs `call`, and does not refuse its tool for want of
/// an executor. The call is tried on an empty project without a worker,
/// where a tool that runs fails on its input at the latest; nothing is kept.
pub(crate) fn runs(registry: &Registry, call: &Call) -> bool {
    let mut gate = Gate::new(Box::new(NoWorker));
    let routed = Routed {
        registry,
        core: &CoreExecutor,
        slicer: &NoSlicer,
        sender: &NoSender,
        story: &NoStory,
        versions: &NoVersions,
        gate: RefCell::new(&mut gate),
    };
    let tried = routed.run(call, &Context::user(), &ProjectState::new());
    tried.err() != Some(no_executor(call))
}

/// The executor of every call on the command path: the tools that read the
/// kernel's shapes, `measure`, `find_faces`, the exports,
/// `check_printability`, `check_collisions`, `score_orientations`,
/// `mass_properties`, the shopping list, `accept_warning`, the joints
/// between two pieces and the build plates, run
/// on the gate's worker (Appendix A: executor `worker`), for the user's
/// window and for a turn alike; every other tool goes to the core's executor. `record_print` and `record_plate` ask the gate
/// first whether each part rebuilds with a body, and `open_in_slicer` hands the exported
/// file to the user's slicer. `start_print` hands on a job that the app sliced. A check that lists `fixes` tries them as the
/// window does, with the registry's tools, and so does `optimize_part`.
/// `explain_value` asks the project's history who set a value, `submit_plan`
/// compares the components it puts in place first, and `open_version`,
/// `start_variant` and `open_variant` read the project's kept versions.
struct Routed<'a> {
    registry: &'a Registry,
    core: &'a dyn Executor,
    slicer: &'a dyn SlicerOpener,
    sender: &'a dyn PrintSender,
    story: &'a dyn Story,
    versions: &'a dyn Versions,
    gate: RefCell<&'a mut Gate>,
}

impl Executor for Routed<'_> {
    fn run(&self, call: &Call, ctx: &Context, model: &ProjectState) -> Result<Outcome, ToolError> {
        // F-101: a part that follows another one has the other's features.
        crate::mirrored::leaves_alone(call, model)?;
        crate::split::stands_for_itself(call, model)?;
        crate::split::lies_on_the_plate(call, model)?;
        match call {
            Call::Measure(input) => self.gate.borrow_mut().measure_part(model, input),
            Call::MeasureCut(input) => self.gate.borrow_mut().measure_cut(model, input),
            Call::FindFaces(input) => self.gate.borrow_mut().find_faces(model, input),
            Call::Export(input) => self.gate.borrow_mut().export_part(model, input),
            Call::ExportSlicer3mf(input) => self.gate.borrow_mut().export_slicer_part(model, input),
            // F-509: the same file, then the user's slicer with it.
            Call::OpenInSlicer(input) => {
                let exported = self
                    .gate
                    .borrow_mut()
                    .export_slicer_part(model, &input.export())?;
                Ok(open_in_slicer::open(
                    exported,
                    Some(input.part.as_str()),
                    self.slicer,
                ))
            }
            // F-810: the job the user looks at, and no other.
            Call::StartPrint(input) => {
                let (stem, name) = self.gate.borrow_mut().print_name(model, &input.of())?;
                start_print::start(input, &stem, &name, self.sender)
            }
            // The list has the grams of each part, which come from its rebuild
            // (F-706).
            Call::GetShoppingList(_) => {
                let known = |named: &_| self.core.knows_component(named);
                Ok(self.gate.borrow_mut().read_shopping_list(model, &known))
            }
            // What a car weighs comes from the rebuilds as well (F-406).
            Call::CheckBalance(_) => {
                let known = |named: &_| self.core.knows_component(named);
                crate::balance::check_balance(&mut self.gate.borrow_mut(), model, &known)
            }
            Call::ExportShoppingList(input) => {
                self.gate.borrow_mut().export_shopping_list(model, input)
            }
            Call::CheckPrintability(input) => {
                let gate = &mut **self.gate.borrow_mut();
                let answer = gate.check_printability(model, input)?;
                if !input.fixes {
                    return Ok(answer);
                }
                // F-505: the same fixes the window offers.
                let mut trials = Trials {
                    registry: self.registry,
                    executor: self.core,
                    gate,
                };
                print_fixes::listed(&mut trials, model, input, answer)
            }
            // The parts of the project around it say what may change (F-505).
            Call::OptimizePart(input) => {
                let gate = &mut **self.gate.borrow_mut();
                let mut trials = Trials {
                    registry: self.registry,
                    executor: self.core,
                    gate,
                };
                crate::optimize::optimize(&mut trials, ctx, model, input.part.as_str())
            }
            Call::CheckCollisions(input) => {
                crate::collisions::check_collisions(&mut self.gate.borrow_mut(), model, input)
            }
            // What a plan is built around has to go together (F-407).
            Call::SubmitPlan(input) => {
                let library = self.core.components();
                let gate = &mut self.gate.borrow_mut();
                crate::verify::there_to_measure(input, model)?;
                crate::target::known_materials(input, model, &self.core.materials())?;
                let unknown = crate::layout::go_together(input, gate, model, &library)?;
                let mut outcome = self.core.run(call, ctx, model)?;
                outcome.warnings.extend(unknown);
                Ok(outcome)
            }
            Call::ScoreOrientations(input) => {
                self.gate.borrow_mut().score_orientations(model, input)
            }
            Call::MassProperties(input) => self.gate.borrow_mut().mass_properties(model, input),
            // A joint is planned on the cut the worker measures (F-507).
            Call::SuggestJoints(input) => {
                crate::joints::suggest(&mut self.gate.borrow_mut(), model, input)
            }
            Call::AddJoint(input) => {
                crate::joints::add(&mut self.gate.borrow_mut(), model, ctx, input)
            }
            // The body follows outlines the worker reads off the model (F-704).
            Call::AddBodyOver(input) => {
                crate::body_over::add(&mut self.gate.borrow_mut(), model, ctx, input)
            }
            // The worker reads the outlines from the user's file (F-701).
            Call::AddDrawing(input) => {
                crate::drawing::add(&mut self.gate.borrow_mut(), model, ctx, input)
            }
            // Where the image of a part stands follows from where the part does
            // (F-111).
            Call::MirrorPart(input) => {
                crate::mirrored::mirror(&mut self.gate.borrow_mut(), model, ctx, input)
            }
            // Where a part is cut, and what joins its pieces, follows from what
            // the worker measures on it (F-803).
            Call::SplitPart(input) => {
                crate::split::split(&mut self.gate.borrow_mut(), model, ctx, input)
            }
            // What the user accepts is what the check finds now (F-900).
            Call::AcceptWarning(input) => {
                crate::acceptance::accept_warning(&mut self.gate.borrow_mut(), model, input)
            }
            // A print is recorded only of a part that rebuilds with a body
            // (F-903); the record itself is the core's.
            Call::RecordPrint(input) => {
                self.gate
                    .borrow_mut()
                    .printable(model, input.part.as_str())?;
                self.core.run(call, ctx, model)
            }
            // What lies on a plate follows from how each part lies and prints
            // (F-511).
            Call::ArrangePlates(input) => {
                crate::plates::arrange(&mut self.gate.borrow_mut(), model, input)
            }
            Call::ChangePlates(input) => {
                crate::plates::change(&mut self.gate.borrow_mut(), model, input)
            }
            Call::ExportPlate(input) => {
                let exported = self.gate.borrow_mut().export_plate(model, input.plate)?;
                Ok(if input.open {
                    open_in_slicer::open(exported, None, self.slicer)
                } else {
                    exported
                })
            }
            Call::ExportTestPiece(input) => {
                let exported = self
                    .gate
                    .borrow_mut()
                    .export_test_piece(model, &input.asked())?;
                Ok(if input.open {
                    open_in_slicer::open(exported, None, self.slicer)
                } else {
                    exported
                })
            }
            // A block is cut out of a part that rebuilds with a body (F-513).
            Call::RecordTestPiece(input) => {
                for side in crate::test_piece::trial(model, &input.asked())?.sides {
                    self.gate.borrow_mut().printable(model, &side.part)?;
                }
                self.core.run(call, ctx, model)
            }
            Call::RecordPlate(input) => {
                for part in crate::plates::parts_on(model, input.plate) {
                    self.gate.borrow_mut().printable(model, &part)?;
                }
                self.core.run(call, ctx, model)
            }
            // Who set the value is in no model, only in its history (F-208).
            Call::ExplainValue(input) => explain_value(input, model, self.story),
            // A kept version is a file beside the model (F-114).
            Call::OpenVersion(input) => versions::open(input, model, self.versions),
            Call::StartVariant(input) => versions::start(input, model, self.versions),
            Call::OpenVariant(input) => versions::change_over(input, model, self.versions),
            other => self.core.run(other, ctx, model),
        }
    }
}
