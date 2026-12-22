//! One command path for every source of change (F-902, AC-05).
//!
//! A hand edit, an AI turn, a script and an MCP session all go the same
//! way: the registry checks the call and gates it, the executor proposes a
//! change against the model the caller sees, and the transaction manager
//! commits it. Every step lands in the action log. Nothing else changes
//! the model (architecture, rule 1).
//!
//! - A **hand edit** is one call, committed at once as one undo step. The
//!   user's own click is the approval.
//! - An **AI turn**, a script or an MCP session opens the staged workspace
//!   with [`CommandPath::begin`], makes its calls against it, and ends with
//!   [`CommandPath::accept`] (one undo step) or [`CommandPath::reject`].
//!   [`CommandPath::step_back`] drops the last call's change (F-214).
//! - **Undo and redo** are commands too, for any source.
//! - **A change that breaks a part is refused** before it is committed or
//!   staged: the [`Gate`] rebuilds the parts it touches (F-104, AD-17). A
//!   change that passes carries a `REF_MOVED` warning for each reference
//!   that moved (F-106).

use std::cell::RefCell;

use acw_core::{ChangeSet, Journal, ProjectState, Source, Transactions, transaction::Savepoint};
use serde_json::Value;

use crate::core_executor::{CoreExecutor, from_core, no_executor};
use crate::envelope::{Envelope, Outcome, Warning};
use crate::error::ToolError;
use crate::geometry::{Gate, Geometry, NoWorker, Shown};
use crate::log::{ActionLog, Event, redact, was_redacted};
use crate::policy::{Actor, Confirm, Context};
use crate::registry::{Confirmation, Executor, Registry};
use crate::spec::Effect;
use crate::tools::Call;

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
    /// Once a call of the turn has read outside text, the rest of the turn
    /// is held to NF-12, whatever later calls say.
    read_outside_text: bool,
}

/// The registry, the executor and the transactions, joined. It is `Send`,
/// so the app can run commands off its async runtime (NF-05).
pub struct CommandPath {
    registry: Registry,
    executor: Box<dyn Executor + Send>,
    gate: Gate,
    transactions: Transactions,
    turn: Option<Turn>,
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
            transactions,
            turn: None,
        }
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
        let mut warnings = self.gate.check(before, &after)?;
        if let Some(at) = envelope.measure_from.take() {
            match self.gate.measure(before, &after, &at) {
                Ok(measure) => {
                    // The executor's own measurements, such as a pattern's
                    // copies, stay beside the rebuild's.
                    envelope.measure.extend(measure);
                    self.registry.conform_measure(tool, envelope);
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
        Ok(warnings)
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn transactions(&self) -> &Transactions {
        &self.transactions
    }

    /// Each part of the committed model as the viewport shows it (F-109):
    /// see [`Gate::shown`]. Only the part `build` names may be rebuilt.
    pub fn shown(&mut self, build: Option<&str>) -> Vec<(String, Shown)> {
        self.gate.shown(self.transactions.state(), build)
    }

    /// Each part of the staged workspace as the viewport's ghost shows it
    /// (F-205), like [`CommandPath::shown`]. `None` while no workspace is
    /// open. The parts a call changed were rebuilt when it was staged, so
    /// their results are kept.
    pub fn staged_shown(&mut self, build: Option<&str>) -> Option<Vec<(String, Shown)>> {
        if !self.transactions.is_staging() {
            return None;
        }
        Some(self.gate.shown(self.transactions.view(), build))
    }

    /// Measures `plan`'s assertions on the model a turn sees: the staged
    /// workspace while one is open (F-204, AD-18). With `parts`, only the
    /// assertions about those parts. It changes nothing, and no model can
    /// call it: it is no tool (see [`crate::verify`]).
    pub fn verify(
        &mut self,
        plan: &crate::tools::submit_plan::SubmitPlanInput,
        depth: crate::verify::Depth,
        parts: Option<&[String]>,
    ) -> crate::verify::Verdict {
        crate::verify::verify(plan, self.transactions.view(), &mut self.gate, depth, parts)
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
            core: self.executor.as_ref(),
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

    /// The change an envelope proposes, with every new intent record
    /// stamped with the time of the call. The envelope gets the stamped
    /// change too, so the caller, the log and the journal hold the same.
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
        envelope.change = serde_json::to_value(&change).ok();
        Ok(Some(change))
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
        let (envelope, revision) = match self.propose_hand(request) {
            (envelope, None) => (envelope, None),
            (mut envelope, Some((change, warnings))) => {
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
            (envelope, None) => envelope,
            (mut envelope, Some((_, warnings))) => {
                envelope.warnings.extend(warnings);
                envelope
            }
        }
    }

    /// A hand edit up to its commit: the user's call checked, run against
    /// the committed model and gated. The change and its warnings come back
    /// when the call proposes one that passes.
    fn propose_hand(
        &mut self,
        request: Request<'_>,
    ) -> (Envelope, Option<(ChangeSet, Vec<Warning>)>) {
        let ctx = Context::user();
        let checked = match self.registry.check(&ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return (Envelope::from(Err(err)), None),
        };
        let id = checked.spec().id();
        let routed = Routed {
            core: self.executor.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let mut envelope = self.registry.dispatch(
            &checked,
            &ctx,
            request.confirmation,
            &routed,
            self.transactions.state(),
        );
        if !envelope.ok {
            return (envelope, None);
        }
        match Self::change_of(&mut envelope, request.at) {
            Err(err) => (Self::failed(&id, err), None),
            Ok(None) => (envelope, None),
            Ok(Some(change)) => match self.gated(false, &change, &id, &mut envelope) {
                Err(err) => (Self::failed(&id, err), None),
                Ok(warnings) => (envelope, Some((change, warnings))),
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
        let source = source_of(ctx.actor);
        self.transactions
            .begin(source, based_on)
            .map_err(from_core)?;
        self.turn = Some(Turn {
            actor: ctx.actor,
            savepoints: Vec::new(),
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
    /// committed.
    pub fn call(
        &mut self,
        ctx: &Context,
        request: Request<'_>,
        log: &mut dyn ActionLog,
    ) -> Envelope {
        let envelope = self.call_inner(ctx, request);
        log.record(&Event::Call {
            at: request.at.to_string(),
            actor: ctx.actor,
            phase: ctx.phase,
            read_outside_text: ctx.read_outside_text,
            tool: self.tool_id(request.tool),
            input: request.input.clone(),
            confirmed: request.confirmation.is_some(),
            result: serde_json::to_value(&envelope).unwrap_or_default(),
        });
        envelope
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
        let routed = Routed {
            core: self.executor.as_ref(),
            gate: RefCell::new(&mut self.gate),
        };
        let mut envelope = self.registry.dispatch(
            &checked,
            ctx,
            request.confirmation,
            &routed,
            self.transactions.view(),
        );
        if !envelope.ok {
            return envelope;
        }
        let change = match Self::change_of(&mut envelope, request.at) {
            Ok(Some(change)) => change,
            Ok(None) => return envelope,
            Err(err) => return Self::failed(&id, err),
        };
        let warnings = match self.gated(true, &change, &id, &mut envelope) {
            Ok(warnings) => warnings,
            Err(err) => return Self::failed(&id, err),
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
    /// the registry refuses waits for nothing: the call fails on its own.
    pub fn confirm_needed(&self, ctx: &Context, tool: &str, input: &Value) -> Option<Confirm> {
        let ctx = Context {
            read_outside_text: ctx.read_outside_text
                || self.turn.as_ref().is_some_and(|t| t.read_outside_text),
            ..*ctx
        };
        self.registry.check(&ctx, tool, input).ok()?.confirm()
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
                    self.begin(&ctx, *based_on, at, sinks.log)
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
                // keeps the record and spends nothing.
                Event::Usage { .. } => sinks.log.record(event),
            }
        }
        Ok(())
    }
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
/// sides are compared with secrets replaced, as the log stores them.
fn same_outcome(envelope: &Envelope, logged: &Value) -> Result<(), String> {
    let mut now = serde_json::to_value(envelope).unwrap_or_default();
    redact(&mut now);
    let mut then = logged.clone();
    redact(&mut then);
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
pub(crate) fn runs(call: &Call) -> bool {
    let mut gate = Gate::new(Box::new(NoWorker));
    let routed = Routed {
        core: &CoreExecutor,
        gate: RefCell::new(&mut gate),
    };
    let tried = routed.run(call, &Context::user(), &ProjectState::new());
    tried.err() != Some(no_executor(call))
}

/// The executor of every call on the command path: the tools that read the
/// kernel's shapes, `measure`, `find_faces` and `export`, run on the gate's
/// worker (Appendix A: executor `worker`), for the user's window and for a
/// turn alike; every other tool goes to the core's executor.
struct Routed<'a> {
    core: &'a dyn Executor,
    gate: RefCell<&'a mut Gate>,
}

impl Executor for Routed<'_> {
    fn run(&self, call: &Call, ctx: &Context, model: &ProjectState) -> Result<Outcome, ToolError> {
        match call {
            Call::Measure(input) => self.gate.borrow_mut().measure_part(model, input),
            Call::FindFaces(input) => self.gate.borrow_mut().find_faces(model, input),
            Call::Export(input) => self.gate.borrow_mut().export_part(model, input),
            other => self.core.run(other, ctx, model),
        }
    }
}
