//! Who may call which tool, and when the user must click first
//! (architecture, "Tool layer contract", rules 4 and 6; Appendix A, 2.3;
//! NF-12).
//!
//! The gate goes by the actor and ignores the entry point, so an MCP
//! client is held to the same rules as the in-app agent (F-902).

use serde::{Deserialize, Serialize};

use crate::error::ToolError;
use crate::spec::{Effect, Group, Risk, ToolSpec};

/// Who makes a call. Every call carries one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Actor {
    /// A hand edit in the UI. The user's own click is the approval.
    User,
    /// The in-app agent.
    Agent,
    /// A script the agent or the user wrote (F-210).
    Script,
    /// An outside model through the MCP server (F-310).
    McpClient,
}

impl Actor {
    /// True for every actor but the user: a model, or code a model may
    /// have written.
    pub fn is_model(self) -> bool {
        self != Self::User
    }
}

/// The agent's phase in a turn (architecture, "Agent phases").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Clarify,
    Plan,
    Act,
}

/// What the gate knows about a call besides its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub actor: Actor,
    /// The agent's phase, when the call comes from a turn that has phases.
    pub phase: Option<Phase>,
    /// The turn has read text from outside: an imported file, a datasheet,
    /// a web page (NF-12).
    pub read_outside_text: bool,
}

impl Context {
    /// A hand edit in the UI.
    pub fn user() -> Self {
        Self {
            actor: Actor::User,
            phase: None,
            read_outside_text: false,
        }
    }

    /// The in-app agent in a phase of its turn.
    pub fn agent(phase: Phase) -> Self {
        Self {
            actor: Actor::Agent,
            phase: Some(phase),
            read_outside_text: false,
        }
    }

    /// An outside model through the MCP server. It has no phases.
    pub fn mcp_client() -> Self {
        Self {
            actor: Actor::McpClient,
            phase: None,
            read_outside_text: false,
        }
    }
}

/// Why a call waits for the user's click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confirm {
    /// The tool deletes, overwrites or leaves the project (F-209).
    Risky,
    /// The turn has read outside text, and the tool acts outside the model
    /// (NF-12).
    AfterOutsideText,
}

/// The tool that asks the user the clarify phase's questions (F-203).
const ASK_QUESTIONS: &str = "ask_questions";

/// The tool that submits the plan card (F-204).
const SUBMIT_PLAN: &str = "submit_plan";

/// The tool that proposes the project plan (F-901).
const PROPOSE_PROJECT_PLAN: &str = "propose_project_plan";

/// The tool that offers to remember a decision (F-212).
const PROPOSE_DECISION: &str = "propose_decision";

/// The tool that corrects a check of the plan under way (F-204).
const CORRECT_CHECKS: &str = "correct_checks";

/// Whether only a build under way can use the tool: a menu has no plan whose
/// checks it could correct.
pub fn needs_a_build(spec: &ToolSpec) -> bool {
    spec.name == CORRECT_CHECKS
}

/// The tools that ask for a word from the user, or answer what they said.
/// Act builds the plan the user approved, so it has none of them (F-204).
fn asks_the_user(spec: &ToolSpec) -> bool {
    [
        ASK_QUESTIONS,
        SUBMIT_PLAN,
        PROPOSE_PROJECT_PLAN,
        PROPOSE_DECISION,
    ]
    .contains(&spec.name)
}

/// Whether the tool writes a file of a part as it is, for the user or their
/// slicer. That changes nothing in the model, so it needs no plan (F-509,
/// F-702); the click it may wait for is the same in every phase.
fn exports(spec: &ToolSpec) -> bool {
    spec.group == Group::Export && spec.effect == Effect::Io
}

/// True when a model in this context may see the tool in its tool list.
pub fn offered(spec: &ToolSpec, ctx: &Context) -> bool {
    if spec.risk == Risk::NeverAi && ctx.actor.is_model() {
        return false;
    }
    // Only a build under way has a plan whose checks can be wrong (F-204).
    if needs_a_build(spec) {
        return ctx.phase == Some(Phase::Act);
    }
    match (ctx.actor, ctx.phase) {
        // Clarify and Plan offer what leaves the model as it is: the read
        // tools and the exports. Act adds the rest.
        (_, Some(Phase::Clarify)) => spec.effect == Effect::Read || exports(spec),
        // Plan follows the user's answers, so it asks no more (F-203).
        (_, Some(Phase::Plan)) => {
            (spec.effect == Effect::Read || exports(spec)) && spec.name != ASK_QUESTIONS
        }
        // Act builds the plan the user approved: it neither asks nor plans
        // again (F-204).
        (_, Some(Phase::Act)) => !asks_the_user(spec),
        // The in-app agent always works in a phase; without one it gets
        // the narrowest list.
        (Actor::Agent, None) => spec.effect == Effect::Read,
        // The user, scripts and MCP clients work outside the agent's
        // phases. Their changes are staged and previewed like the agent's
        // (F-902); risk and NF-12 still apply below.
        (Actor::User | Actor::Script | Actor::McpClient, None) => true,
    }
}

/// Decide a call before its input is read: refused, allowed, or allowed
/// once the user clicks.
pub fn gate(spec: &ToolSpec, ctx: &Context) -> Result<Option<Confirm>, ToolError> {
    if spec.risk == Risk::NeverAi && ctx.actor.is_model() {
        return Err(ToolError::denied(format!(
            "{} is the user's to do; no model may call it",
            spec.id()
        )));
    }
    if !offered(spec, ctx) && ctx.phase == Some(Phase::Plan) && spec.name == ASK_QUESTIONS {
        return Err(ToolError::denied(format!(
            "{} belongs to the clarify phase: the user has answered its questions, \
             so the plan phase asks no more (F-203)",
            spec.id()
        )));
    }
    if !offered(spec, ctx) && needs_a_build(spec) {
        return Err(ToolError::denied(format!(
            "{} belongs to the act phase: only a plan whose build is under way has checks to \
             correct (F-204)",
            spec.id()
        )));
    }
    if !offered(spec, ctx) && ctx.phase == Some(Phase::Act) {
        return Err(ToolError::denied(format!(
            "{} belongs to the clarify and plan phases: the user approved the plan, \
             so the act phase builds it and neither asks nor plans again (F-204)",
            spec.id()
        )));
    }
    if !offered(spec, ctx) {
        let phase = match ctx.phase {
            Some(Phase::Clarify) => "the clarify phase",
            Some(Phase::Plan) => "the plan phase",
            _ => {
                return Err(ToolError::denied(format!(
                    "{} is not a read tool; an agent outside a phase gets only read tools",
                    spec.id()
                )));
            }
        };
        // By its name alone: a small model that reads `add_hole@1` here writes
        // the version into its plan. And it says what to send instead, or
        // such a model goes on to the next building tool.
        return Err(ToolError::denied(format!(
            "{0} changes the model, and that takes a plan the user approved (F-204). This is \
             {phase}: send submit_plan now, with {0} among its `tools`. Once the user approves \
             it, {0} runs",
            spec.name
        )));
    }
    if spec.risk == Risk::Confirm {
        return Ok(Some(Confirm::Risky));
    }
    if ctx.read_outside_text && ctx.actor.is_model() && spec.effect == Effect::Io {
        return Ok(Some(Confirm::AfterOutsideText));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::spec::Runs;

    const fn spec(name: &'static str, group: Group, effect: Effect, risk: Risk) -> ToolSpec {
        ToolSpec {
            name,
            version: 1,
            group,
            effect,
            risk,
            executor: &[Runs::Core],
            fit_critical: false,
            summary: "",
            requirements: &[],
            errors: &[],
        }
    }

    const RECORD_PRINT: ToolSpec = spec(
        "record_print",
        Group::Project,
        Effect::Propose,
        Risk::NeverAi,
    );
    const DELETE_PART: ToolSpec = spec(
        "delete_part",
        Group::Project,
        Effect::Propose,
        Risk::Confirm,
    );
    const EXPORT: ToolSpec = spec("export", Group::Export, Effect::Io, Risk::Safe);
    const SLICER: ToolSpec = spec("open_in_slicer", Group::Export, Effect::Io, Risk::Confirm);
    const SUMMARY: ToolSpec = spec(
        "get_model_summary",
        Group::Project,
        Effect::Read,
        Risk::Safe,
    );
    const ASK: ToolSpec = spec("ask_questions", Group::Project, Effect::Read, Risk::Safe);

    /// The agent in its act phase; every other actor outside phases.
    fn ctx(actor: Actor, read_outside_text: bool) -> Context {
        Context {
            actor,
            phase: (actor == Actor::Agent).then_some(Phase::Act),
            read_outside_text,
        }
    }

    #[test]
    fn never_ai_tools_are_the_users_alone() {
        assert_eq!(gate(&RECORD_PRINT, &Context::user()), Ok(None));
        assert!(offered(&RECORD_PRINT, &Context::user()));
        for actor in [Actor::Agent, Actor::Script, Actor::McpClient] {
            let err = gate(&RECORD_PRINT, &ctx(actor, false)).unwrap_err();
            assert_eq!(err.code, ErrorCode::Denied, "{actor:?}");
            assert!(!offered(&RECORD_PRINT, &ctx(actor, false)), "{actor:?}");
        }
    }

    #[test]
    fn confirm_tools_wait_for_a_click_from_anyone() {
        for actor in [Actor::User, Actor::Agent, Actor::McpClient] {
            assert_eq!(
                gate(&DELETE_PART, &ctx(actor, false)),
                Ok(Some(Confirm::Risky)),
                "{actor:?}"
            );
        }
    }

    #[test]
    fn io_after_outside_text_waits_for_a_click() {
        // NF-12: the gate enforces this, not the prompt.
        assert_eq!(gate(&EXPORT, &ctx(Actor::Agent, false)), Ok(None));
        assert_eq!(
            gate(&EXPORT, &ctx(Actor::Agent, true)),
            Ok(Some(Confirm::AfterOutsideText))
        );
        assert_eq!(
            gate(&EXPORT, &ctx(Actor::McpClient, true)),
            Ok(Some(Confirm::AfterOutsideText))
        );
        // The user's own export is their click.
        assert_eq!(gate(&EXPORT, &ctx(Actor::User, true)), Ok(None));
        // Reading stays free.
        assert_eq!(gate(&SUMMARY, &ctx(Actor::Agent, true)), Ok(None));
    }

    #[test]
    fn phases_offer_read_tools_first() {
        for (phase, name) in [
            (Phase::Clarify, "clarify phase"),
            (Phase::Plan, "plan phase"),
        ] {
            let ctx = Context::agent(phase);
            assert!(offered(&SUMMARY, &ctx));
            assert!(!offered(&DELETE_PART, &ctx));
            let err = gate(&DELETE_PART, &ctx).unwrap_err();
            assert_eq!(err.code, ErrorCode::Denied);
            assert!(err.message.contains(name), "{}", err.message);
            assert!(err.message.contains("a plan the user approved"));
        }
        let lost = Context {
            actor: Actor::Agent,
            phase: None,
            read_outside_text: false,
        };
        assert!(offered(&SUMMARY, &lost));
        assert!(!offered(&EXPORT, &lost));
        assert!(offered(&EXPORT, &Context::mcp_client()));
        assert!(offered(&EXPORT, &Context::agent(Phase::Act)));
    }

    #[test]
    fn an_export_needs_no_plan_and_keeps_its_click() {
        // F-509, F-702: a file of the part as it is changes no model.
        for phase in [Phase::Clarify, Phase::Plan] {
            let read = Context::agent(phase);
            let outside = Context {
                read_outside_text: true,
                ..read
            };
            assert!(offered(&EXPORT, &read), "{phase:?}");
            assert_eq!(gate(&EXPORT, &read), Ok(None), "{phase:?}");
            // NF-12 and F-209 hold in every phase.
            assert_eq!(
                gate(&EXPORT, &outside),
                Ok(Some(Confirm::AfterOutsideText)),
                "{phase:?}"
            );
            assert_eq!(gate(&SLICER, &read), Ok(Some(Confirm::Risky)), "{phase:?}");
            // Another tool that acts outside the model still waits for Act.
            const FETCH: ToolSpec = spec("fetch", Group::Project, Effect::Io, Risk::Safe);
            assert!(!offered(&FETCH, &read), "{phase:?}");
        }
    }

    #[test]
    fn questions_belong_to_the_clarify_phase() {
        // F-203: one round of questions; the plan follows the answers.
        assert!(offered(&ASK, &Context::agent(Phase::Clarify)));
        assert!(!offered(&ASK, &Context::agent(Phase::Plan)));
        let err = gate(&ASK, &Context::agent(Phase::Plan)).unwrap_err();
        assert_eq!(err.code, ErrorCode::Denied);
        assert!(err.message.contains("clarify phase"), "{}", err.message);
        assert_eq!(gate(&ASK, &Context::agent(Phase::Clarify)), Ok(None));
    }

    #[test]
    fn act_builds_the_approved_plan_without_asking_or_planning() {
        // F-204: the user approved the plan; Act builds it.
        const PLAN: ToolSpec = spec("submit_plan", Group::Project, Effect::Read, Risk::Safe);
        let act = Context::agent(Phase::Act);
        assert!(offered(&SUMMARY, &act));
        const PROJECT: ToolSpec = spec(
            "propose_project_plan",
            Group::Project,
            Effect::Read,
            Risk::Safe,
        );
        const MEMORY: ToolSpec = spec("propose_decision", Group::Project, Effect::Read, Risk::Safe);
        for tool in [&ASK, &PLAN, &PROJECT, &MEMORY] {
            assert!(!offered(tool, &act), "{}", tool.name);
            let err = gate(tool, &act).unwrap_err();
            assert_eq!(err.code, ErrorCode::Denied);
            assert!(err.message.contains("approved the plan"), "{}", err.message);
        }
        // Plan still submits its plan, for a part or for the project.
        assert!(offered(&PLAN, &Context::agent(Phase::Plan)));
        assert!(offered(&PROJECT, &Context::agent(Phase::Plan)));
        assert!(offered(&MEMORY, &Context::agent(Phase::Plan)));
    }
}
