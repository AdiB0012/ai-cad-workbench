//! `set_layout_rule@1`: let go of a rule of the project's layout, or take it
//! up again (F-413).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::{Id, Text};

/// The most characters of the reason, as `layout.json` takes them.
pub const WHY: usize = acw_core::layout::MAX_TEXT_CHARS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetLayoutRuleInput {
    pub rule: Id,
    /// False lets go of it.
    pub keep: bool,
    /// Why it goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Text<1, WHY>>,
}

impl Validate for SetLayoutRuleInput {
    fn validate(&self) -> Result<(), Problem> {
        if !self.keep && self.why.is_none() {
            return Err(Problem::new("why", "say why the project leaves this rule"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutRuleMeasure {
    pub rule: String,
    /// The rule in a sentence.
    pub text: String,
    pub kept: bool,
}

pub struct SetLayoutRule;

impl Tool for SetLayoutRule {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_layout_rule",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // The rules are what makes the layout a proven one, so leaving one is
        // the user's click, whoever asks for it (F-413).
        risk: Risk::Confirm,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Let go of a rule of the layout the project started from, or keep it again.",
        requirements: &["F-413"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SetLayoutRuleInput;
    type Measure = LayoutRuleMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "rule": "battery",
                "keep": false,
                "why": "Two packs, one on each side, keep the middle free for a gearbox"
            }),
            measure: json!({
                "rule": "battery",
                "text": "The battery lies lengthwise on the centre line, between the motor and the steering servo.",
                "kept": false
            }),
            warnings: vec![],
        }
    }
}
