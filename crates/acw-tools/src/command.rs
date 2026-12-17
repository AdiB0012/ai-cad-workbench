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

use acw_core::{ChangeSet, Journal, Source, Transactions, transaction::Savepoint};
use serde_json::Value;

use crate::core_executor::from_core;
use crate::envelope::Envelope;
use crate::error::ToolError;
use crate::log::{ActionLog, Event};
use crate::policy::{Actor, Context};
use crate::registry::{Confirmation, Executor, Registry};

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
}

/// The registry, the executor and the transactions, joined.
pub struct CommandPath {
    registry: Registry,
    executor: Box<dyn Executor>,
    transactions: Transactions,
    turn: Option<Turn>,
}

impl CommandPath {
    pub fn new(
        registry: Registry,
        executor: Box<dyn Executor>,
        transactions: Transactions,
    ) -> Self {
        Self {
            registry,
            executor,
            transactions,
            turn: None,
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn transactions(&self) -> &Transactions {
        &self.transactions
    }

    /// The change an envelope proposes, with every new intent record
    /// stamped with the time of the call.
    fn change_of(envelope: &Envelope, at: &str) -> Result<Option<ChangeSet>, ToolError> {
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
        Ok(Some(change))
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
        let ctx = Context::user();
        let (envelope, revision) = match self.registry.check(&ctx, request.tool, request.input) {
            Err(err) => (Envelope::from(Err(err)), None),
            Ok(checked) => {
                let id = checked.spec().id();
                let envelope = self.registry.dispatch(
                    &checked,
                    &ctx,
                    request.confirmation,
                    self.executor.as_ref(),
                    self.transactions.state(),
                );
                if !envelope.ok {
                    (envelope, None)
                } else {
                    match Self::change_of(&envelope, request.at) {
                        Err(err) => (Self::failed(&id, err), None),
                        Ok(None) => (envelope, None),
                        Ok(Some(change)) => match self.transactions.edit(
                            Source::Hand,
                            label,
                            change,
                            based_on,
                            sinks.journal,
                        ) {
                            Ok(revision) => (envelope, revision),
                            Err(err) => (Self::failed(&id, from_core(err)), None),
                        },
                    }
                }
            }
        };
        sinks.log.record(&Event::Edit {
            at: request.at.to_string(),
            tool: request.tool.to_string(),
            input: request.input.clone(),
            result: serde_json::to_value(&envelope).unwrap_or_default(),
            revision,
        });
        envelope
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
        });
        log.record(&Event::Begin {
            at: at.to_string(),
            source,
            based_on,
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
            tool: request.tool.to_string(),
            input: request.input.clone(),
            result: serde_json::to_value(&envelope).unwrap_or_default(),
        });
        envelope
    }

    fn call_inner(&mut self, ctx: &Context, request: Request<'_>) -> Envelope {
        let Some(turn) = &self.turn else {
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
        let checked = match self.registry.check(ctx, request.tool, request.input) {
            Ok(checked) => checked,
            Err(err) => return Envelope::from(Err(err)),
        };
        let id = checked.spec().id();
        let envelope = self.registry.dispatch(
            &checked,
            ctx,
            request.confirmation,
            self.executor.as_ref(),
            self.transactions.view(),
        );
        if !envelope.ok {
            return envelope;
        }
        let change = match Self::change_of(&envelope, request.at) {
            Ok(Some(change)) => change,
            Ok(None) => return envelope,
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
        envelope
    }

    /// Drop the change of the last call that staged one (F-214).
    pub fn step_back(&mut self, at: &str, log: &mut dyn ActionLog) -> Result<(), ToolError> {
        let turn = self
            .turn
            .as_mut()
            .ok_or_else(|| ToolError::denied("no turn is open"))?;
        let savepoint = turn
            .savepoints
            .pop()
            .ok_or_else(|| ToolError::denied("no call of this turn changed anything"))?;
        self.transactions
            .rollback_to(savepoint)
            .map_err(from_core)?;
        log.record(&Event::StepBack { at: at.to_string() });
        Ok(())
    }

    /// Accept the turn: one transaction and one undo step. A turn that
    /// changed nothing commits nothing.
    pub fn accept(
        &mut self,
        label: &str,
        at: &str,
        sinks: &mut Sinks<'_>,
    ) -> Result<Option<u64>, ToolError> {
        if self.turn.is_none() {
            return Err(ToolError::denied("no turn is open"));
        }
        let revision = self
            .transactions
            .accept(label, sinks.journal)
            .map_err(from_core)?;
        self.turn = None;
        sinks.log.record(&Event::Accept {
            at: at.to_string(),
            label: label.to_string(),
            revision,
        });
        Ok(revision)
    }

    /// Reject the turn: nothing it staged is kept.
    pub fn reject(&mut self, at: &str, log: &mut dyn ActionLog) -> Result<(), ToolError> {
        self.transactions.reject().map_err(from_core)?;
        self.turn = None;
        log.record(&Event::Reject { at: at.to_string() });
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
            revision,
        });
        Ok(revision)
    }
}
