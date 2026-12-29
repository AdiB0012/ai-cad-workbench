//! Assistant, Agent or Auto (F-215): whether one yes starts one build, or a
//! longer piece of work the assistant does alone, stage by stage
//! ([`crate::run`]).
//!
//! It is one assistant with one conversation, and the same tools and checks.
//! The user picks on the switch in the chat, and may change it on each plan's
//! card. Auto goes by how complex the task is, and the plan says that, not the
//! words of the request: "a small box" may need forty steps, and "the whole
//! front" may need six. So the choice is made once the plan is there, by
//! [`pick`], a rule of the app and no model's opinion.

use serde::{Deserialize, Serialize};

use crate::PlanInput;

/// How the user wants a plan built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// The plan decides ([`pick`]).
    #[default]
    Auto,
    /// One plan, one build, and the user accepts the change.
    Assistant,
    /// The stages of the plan one after the other, and the user reviews them
    /// together at the end.
    Agent,
}

/// The tool calls from which a plan of several stages is a long one. The
/// evaluation's largest task takes 20, all as one build. From 30 on, a build
/// and its repairs fill the 50 calls one request may take (F-209).
pub const LONG_PLAN: u32 = 30;

/// Why Auto picks what it picks, for the plan's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Several stages, and [`LONG_PLAN`] calls or more.
    Long,
    /// Several stages, but few calls.
    Short,
    /// One piece of work, which nothing splits.
    OnePiece,
}

impl Why {
    /// The mode it stands for, never [`Mode::Auto`].
    pub fn mode(self) -> Mode {
        match self {
            Self::Long => Mode::Agent,
            Self::Short | Self::OnePiece => Mode::Assistant,
        }
    }
}

/// What Auto picks for `plan`. In doubt it is Assistant, which stops for the
/// user sooner.
pub fn pick(plan: &PlanInput) -> Why {
    if plan.staged().count() < 2 {
        Why::OnePiece
    } else if plan.calls_needed() < LONG_PLAN {
        Why::Short
    } else {
        Why::Long
    }
}
