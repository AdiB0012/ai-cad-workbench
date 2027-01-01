//! A run of several stages as the window shows it (F-215): what each stage
//! came to, what it asks, and which stages go together when the user accepts
//! some of them (F-205).

use std::collections::BTreeSet;

use acw_agent::run::{
    Asked, Failure as StageFailure, Pause, Run, RunLimits, RunState, Stage, StageState,
};
use acw_agent::{Answer, Conversation, Limits, Mode, PlanInput, Question, mode};
use acw_core::project_plan::{MAX_TEXT_CHARS, ProjectPlan};
use acw_tools::CommandPath;
use acw_tools::project_plan::PlanAnswer;
use acw_tools::verify::Verdict;
use serde::{Deserialize, Serialize};

use crate::chat::{AnswerView, QuestionView, ReachedView, answer, paused, question};

/// How the card of a plan that waits proposes to build it, and why (F-215).
/// The user may choose the other way there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PickView {
    /// `assistant` or `agent`.
    pub mode: Mode,
    /// `chosen`: the user picked it on the switch. Auto picks for `long`, a
    /// long plan of several stages, `short`, one that is not long, or
    /// `one_piece`, one without stages. `model`: the model in use can do no
    /// run.
    pub why: &'static str,
    /// How many stages the plan has. With less than two, the app asks the
    /// model for stages first when the user wants it built alone.
    pub stages: usize,
    /// What a run of it may take, before the user changes it (F-209).
    pub limits: RunLimits,
}

/// What the card of `plan` proposes.
pub fn picks(chat: &Conversation, plan: &PlanInput) -> PickView {
    let stages = plan.staged().count();
    let (mode, why) = match (chat.can_run(), chat.mode()) {
        (false, _) => (Mode::Assistant, "model"),
        (true, Mode::Auto) => {
            let why = mode::pick(plan);
            let named = match why {
                mode::Why::Long => "long",
                mode::Why::Short => "short",
                mode::Why::OnePiece => "one_piece",
            };
            (why.mode(), named)
        }
        (true, mode) => (mode, "chosen"),
    };
    PickView {
        mode,
        why,
        stages,
        limits: limits(chat.limits(), stages),
    }
}

fn limits(limits: Limits, stages: usize) -> RunLimits {
    RunLimits::for_stages(limits, stages.max(1))
}

/// A run in the conversation.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunView {
    /// The reply that proposed its plan.
    pub plan: u64,
    pub state: RunState,
    /// Why it waits though stages are left: `stopped`, `failed` when the
    /// provider did, `limit`, or `closed` when the project closed meanwhile.
    pub pause: Option<&'static str>,
    /// The limit it reached.
    pub limit: Option<ReachedView>,
    /// What the user allows it by now.
    pub limits: RunLimits,
    pub tokens: u64,
    /// `None` when the model's price is unknown.
    pub cost_usd: Option<f64>,
    /// "Go on" has a stage to start.
    pub can_go_on: bool,
    pub stages: Vec<StageView>,
    /// How the checks of the whole plan stood once nothing was left to do.
    pub verdict: Option<Verdict>,
}

/// A stage of a run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StageView {
    pub id: String,
    /// What it builds, in the plan's words.
    pub builds: String,
    pub parts: Vec<String>,
    pub state: StageState,
    /// The reply that proposed its own plan.
    pub plan: Option<u64>,
    /// Its checks hold, so the user may well accept it. A check the
    /// assistant proposes to correct counts too, see `to_confirm`.
    pub sound: bool,
    /// A check of it fails until the user says yes to its correction, on the
    /// card of the stage's plan (AD-18).
    pub to_confirm: bool,
    pub questions: Vec<QuestionView>,
    pub answers: Vec<AnswerView>,
    /// Why it could not be built, or not to its end.
    pub failure: Option<StageFailure>,
    /// The user can accept it: it is built, or stopped with something built.
    pub can_keep: bool,
    /// The stages it cannot stay without, by their places, while the run
    /// waits for the user's word.
    pub rests_on: Vec<usize>,
}

/// For each stage of a run, the other ones it cannot stay without, directly
/// or through another. They were built before it, but for one that went on
/// after later stages were built and may now rest on those.
pub type Ties = Vec<Vec<usize>>;

/// The ties of the run that waits, from what is staged on `path`. A stage
/// that built nothing has none.
pub fn ties(run: &Run, path: &CommandPath) -> Ties {
    let pieces = run.pieces_in_order();
    let calls: Vec<_> = pieces.iter().map(|(_, calls)| calls.clone()).collect();
    let Ok(staged) = path.stages(&calls) else {
        // The core still refuses a choice that does not build.
        return vec![Vec::new(); run.stages.len()];
    };
    let mut on: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); run.stages.len()];
    for ((n, _), piece) in pieces.iter().zip(&staged) {
        on[*n].extend(piece.rests_on.iter().map(|(earlier, _)| pieces[*earlier].0));
    }
    through(on)
}

/// `on` with what each rests on through another, and none on itself.
fn through(mut on: Vec<BTreeSet<usize>>) -> Ties {
    // Each pass goes one stage further, and there are not more of them.
    for _ in 0..on.len() {
        for n in 0..on.len() {
            let further: Vec<usize> = on[n].iter().flat_map(|&at| on[at].clone()).collect();
            on[n].extend(further);
        }
    }
    let alone = |(n, on): (usize, BTreeSet<usize>)| on.into_iter().filter(|&at| at != n).collect();
    on.into_iter().enumerate().map(alone).collect()
}

/// Why a run, or a build, waits before its end, by the window's name for it.
pub fn why(pause: &Pause) -> &'static str {
    match pause {
        Pause::Stopped => "stopped",
        Pause::Failed => "failed",
        Pause::Limit(_) => "limit",
        Pause::CutOff => "cut_off",
        Pause::Closed => "closed",
    }
}

/// The run `run` of `chat` for the window; `ties` are those of the one that
/// waits.
pub fn view(run: &Run, chat: &Conversation, ties: &Ties) -> RunView {
    let to_confirm = |stage: &Stage| {
        let card = chat.plans().iter().find(|p| Some(p.reply) == stage.plan);
        stage.state == StageState::Built
            && card.is_some_and(|card| card.corrections.iter().any(|c| !c.accepted))
    };
    let waits = run.state == RunState::Waiting;
    RunView {
        plan: run.plan,
        state: run.state,
        pause: run.pause.as_ref().map(why),
        limit: run.pause.as_ref().and_then(paused),
        limits: run.limits,
        tokens: run.tokens,
        cost_usd: run.cost_usd,
        can_go_on: run.can_go_on(),
        stages: run
            .stages
            .iter()
            .enumerate()
            .map(|(n, stage)| StageView {
                id: stage.id.clone(),
                builds: stage.builds.clone(),
                parts: stage.parts.clone(),
                state: stage.state,
                plan: stage.plan,
                sound: stage.sound,
                to_confirm: to_confirm(stage),
                questions: stage.questions.iter().map(question).collect(),
                answers: stage.answers.iter().map(answer).collect(),
                failure: stage.failure,
                can_keep: run.built().any(|built| built == n),
                rests_on: match ties.get(n) {
                    Some(on) if waits => on.clone(),
                    _ => Vec::new(),
                },
            })
            .collect(),
        verdict: run.verdict.clone(),
    }
}

/// The open questions of the project plan that keep stages of `plan` from
/// their start (F-901): those that block a part the stage makes. One that the
/// assistant asked before it wrote the plan has its answer among `given`, the
/// newest first, by its id or in the same words.
pub fn asked(
    plan: &PlanInput,
    planned: &ProjectPlan,
    given: &[(Option<String>, &Answer)],
) -> Vec<Asked> {
    let words = |text: &str| text.trim().to_lowercase();
    let answer = |open: &acw_core::project_plan::Question| {
        let (_, given) = given.iter().find(|(id, given)| {
            id.as_ref() == Some(&open.id) || words(&given.question) == words(&open.question)
        })?;
        // The project plan could not keep a longer one.
        let fits = given.answer.chars().count() <= MAX_TEXT_CHARS;
        fits.then(|| Answer {
            question: open.question.clone(),
            answer: given.answer.clone(),
            default: given.answer == open.proposal,
        })
    };
    let open = planned.questions.iter().filter(|q| q.answer.is_none());
    open.filter_map(|open| {
        let blocks = |part: &str| open.blocks.iter().any(|id| id == part);
        let stages = plan.staged().enumerate();
        let stages: Vec<usize> = stages
            .filter(|(_, stage)| stage.makes().any(blocks))
            .map(|(n, _)| n)
            .collect();
        (!stages.is_empty()).then(|| Asked {
            stages,
            question: Question {
                question: open.question.clone(),
                default: open.proposal.clone(),
                options: Vec::new(),
                planned: Some(open.id.clone()),
            },
            answer: answer(open),
        })
    })
    .collect()
}

/// The answers the stage `n` of `run` was built with, as they go into the
/// project plan when the user accepts it (F-901).
pub fn plan_answers(run: &Run, n: usize) -> Vec<PlanAnswer> {
    run.planned_answers(n)
        .map(|(id, given)| PlanAnswer {
            id: id.to_string(),
            question: given.question.clone(),
            answer: given.answer.clone(),
        })
        .collect()
}

/// The undo steps of the stages `chosen` of `run`, in the order they were
/// built (F-205). A stage that went on after others were built has a step for
/// each piece, numbered in its name, since those of the others lie between
/// them. One that changed nothing has nothing to undo either.
pub fn steps(run: &Run, chosen: &[Chosen]) -> Vec<acw_tools::Stage> {
    let pieces = run.pieces_in_order();
    let mut done = vec![0; run.stages.len()];
    let steps = pieces.iter().filter_map(|(n, calls)| {
        let one = chosen.iter().find(|one| one.stage == *n)?;
        let all = pieces.iter().filter(|(of, _)| of == n).count();
        done[*n] += 1;
        Some(acw_tools::Stage {
            label: match all {
                1 => one.label.clone(),
                _ => format!("{} ({}/{all})", one.label, done[*n]),
            },
            calls: calls.clone(),
            // With the first: an undo takes the last step back first.
            answers: match done[*n] {
                1 => plan_answers(run, *n),
                _ => Vec::new(),
            },
        })
    });
    let steps = steps.collect::<Vec<_>>().into_iter();
    steps
        .filter(|step| !step.calls.is_empty() || !step.answers.is_empty())
        .collect()
}

/// A stage the user accepts, and what its undo step is called in the UI's
/// language.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chosen {
    /// Its place in the run.
    pub stage: usize,
    pub label: String,
}
