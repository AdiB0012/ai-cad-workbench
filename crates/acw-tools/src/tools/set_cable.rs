//! `set_cable@1`: which two bought components the user connects with a cable
//! (F-406).

use acw_core::cables::MOST_MARGIN_PCT;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::Id;

/// One end of a cable: a component in the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CableEnd {
    /// Where its part stands.
    pub place: Id,
    /// The feature that holds it, for one that sits in a printed part. Left
    /// out: the part is the component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Id>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCableInput {
    /// Such as battery_lead. A cable of this name is replaced.
    pub name: Id,
    /// Left out with `to`: the cable goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<CableEnd>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<CableEnd>,
    /// How much longer it is than its way. Default: 10 %.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("minimum" = 0, "maximum" = 100))]
    pub margin_pct: Option<f64>,
}

impl Validate for SetCableInput {
    fn validate(&self) -> Result<(), Problem> {
        match (&self.from, &self.to) {
            (Some(from), Some(to)) if from == to => {
                return Err(Problem::new(
                    "to",
                    "a cable goes from one component to another, not back to the same",
                ));
            }
            (Some(_), None) => {
                return Err(Problem::new("to", "say where the cable goes to as well"));
            }
            (None, Some(_)) => {
                return Err(Problem::new(
                    "from",
                    "say where the cable comes from as well",
                ));
            }
            (None, None) if self.margin_pct.is_some() => {
                return Err(Problem::new(
                    "from",
                    "a margin goes with a cable: give both of its ends too",
                ));
            }
            _ => {}
        }
        match self.margin_pct {
            Some(pct) if !(0.0..=MOST_MARGIN_PCT).contains(&pct) => Err(Problem::new(
                "margin_pct",
                format!("a margin is 0 to {MOST_MARGIN_PCT} %"),
            )),
            _ => Ok(()),
        }
    }
}

/// What `set_cable@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CableMeasure {
    pub name: String,
    /// The margin now; none for a cable that went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_pct: Option<f64>,
}

pub struct SetCable;

impl Tool for SetCable {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_cable",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::NeverAi,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The user says which two components a cable connects and how much longer than its way it is, or takes the cable out.",
        requirements: &["F-406"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::Denied],
    };
    type Input = SetCableInput;
    type Measure = CableMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "name": "battery_lead",
                "from": { "place": "battery" },
                "to": { "place": "chassis", "item": "esc" },
                "margin_pct": 10.0
            }),
            measure: json!({ "name": "battery_lead", "margin_pct": 10.0 }),
            warnings: vec![],
        }
    }
}
