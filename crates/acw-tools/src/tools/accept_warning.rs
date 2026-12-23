//! `accept_warning@1`: the user accepts a print warning, or takes that back
//! (F-900).

use schemars::{JsonSchema, Schema};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::check_printability::{CheckResult, PrintCheck};
use crate::tools::record_print::Note;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = reason_rule)]
pub struct AcceptWarningInput {
    pub part: Id,
    /// The check that warns.
    pub check: PrintCheck,
    /// Why the user accepts it, such as "Print it with supports".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Note>,
    /// true: takes the acceptance back, so the warning holds the part again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdraw: Option<bool>,
}

/// A reason goes with accepting a warning alone, as [`Validate`] checks it.
fn reason_rule(schema: &mut Schema) {
    if let Some(schema) = schema.as_object_mut() {
        schema.insert(
            "if".into(),
            json!({ "properties": { "withdraw": { "const": true } }, "required": ["withdraw"] }),
        );
        schema.insert("then".into(), json!({ "not": { "required": ["reason"] } }));
    }
}

impl AcceptWarningInput {
    pub fn withdraws(&self) -> bool {
        self.withdraw == Some(true)
    }
}

impl Validate for AcceptWarningInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.withdraws() && self.reason.is_some() {
            return Err(Problem::new(
                "reason",
                "a reason goes with accepting a warning, not with taking that back",
            ));
        }
        Ok(())
    }
}

/// What `accept_warning@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AcceptanceMeasure {
    pub check: PrintCheck,
    /// The target the warning is about, by its name in targets.lock.
    pub target: String,
    /// Whether the warning is accepted now.
    pub accepted: bool,
    /// What was accepted: the check's result as it is now. Left out when
    /// the acceptance was taken back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finding: Option<CheckResult>,
}

pub struct AcceptWarning;

impl Tool for AcceptWarning {
    const SPEC: ToolSpec = ToolSpec {
        name: "accept_warning",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Worker, Runs::Core],
        fit_critical: false,
        summary: "The user accepts a warning of a print check, such as an overhang to print with supports, so it no longer holds the part back; or takes that back. It holds for this finding on this target. A failure cannot be accepted.",
        requirements: &["F-900", "F-504"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
            ErrorCode::Denied,
        ],
    };
    type Input = AcceptWarningInput;
    type Measure = AcceptanceMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "check": "overhang",
                "reason": "Print it with supports"
            }),
            measure: json!({
                "check": "overhang",
                "target": "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg",
                "accepted": true,
                "finding": {
                    "check": "overhang",
                    "status": "warn",
                    "angle_deg": 90.0,
                    "limit_deg": 45.0,
                    "faces": ["bridge.start"]
                }
            }),
            warnings: vec![],
        }
    }
}
