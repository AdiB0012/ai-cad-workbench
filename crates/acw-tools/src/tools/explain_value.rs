//! `explain_value@1`: why a value is what it is (F-208; Appendix A, 2.35).
//! The answer is put together from the project's own records: the reason the
//! feature or the parameter was given, the rules and tables its numbers come
//! from, and the step that set it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::story::{By, SetBy};
use crate::tools::ParameterUnit;
use crate::tools::check_printability::PrintCheck;
use crate::types::Id;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExplainValueInput {
    /// With feature or check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Id>,
    /// Such as distance_mm, or diameter_mm of an insert's hole. Default:
    /// every number the app worked out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    pub field: Option<String>,
    /// Its limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<PrintCheck>,
    /// Alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter: Option<Id>,
}

/// What a call asks about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Subject<'a> {
    Parameter(&'a str),
    Feature {
        part: &'a str,
        feature: &'a str,
        field: Option<&'a str>,
    },
    Check {
        part: &'a str,
        check: PrintCheck,
    },
}

impl ExplainValueInput {
    /// The one thing the call asks about. An error for a call that names
    /// none, or more than one.
    pub fn subject(&self) -> Result<Subject<'_>, Problem> {
        let field = self.field.as_deref();
        match (&self.part, &self.feature, self.check, &self.parameter) {
            (None, None, None, Some(name)) if field.is_none() => {
                Ok(Subject::Parameter(name.as_str()))
            }
            (Some(part), Some(feature), None, None) => Ok(Subject::Feature {
                part: part.as_str(),
                feature: feature.as_str(),
                field,
            }),
            (Some(part), None, Some(check), None) if field.is_none() => Ok(Subject::Check {
                part: part.as_str(),
                check,
            }),
            _ => Err(Problem::new(
                "part",
                "ask about one value: a parameter alone, a part with a feature and its field, or a \
                 part with a check",
            )),
        }
    }
}

impl Validate for ExplainValueInput {
    fn validate(&self) -> Result<(), Problem> {
        self.subject().map(|_| ())
    }
}

/// Why something was made, as it was written down (F-207).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub text: String,
    pub by: By,
    pub at: String,
}

/// One term of a number: `times` the value of `what`, in the number's unit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumberTerm {
    /// Such as insert_hole, thread, hole_shrink or nozzle.
    pub what: String,
    /// 1 when left out.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub times: f64,
    pub value_resolved: f64,
    /// Where it was published.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

fn one() -> f64 {
    1.0
}

fn is_one(times: &f64) -> bool {
    *times == 1.0
}

/// A number the rules engine worked out, in the unit its name ends with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkedNumber {
    pub name: String,
    pub value_resolved: f64,
    /// What adds up to it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<NumberTerm>,
}

/// A row of the fit table, as the number uses it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitRow {
    /// press, sliding, loose or hole_shrink.
    pub value: String,
    pub table_mm: f64,
    /// What the hole takes from it: the hole shrink depends on the size.
    pub per_side_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<f64>,
    /// Set when the user's calibration has not measured the value:
    /// between_holes (it lies between two holes of the coupon that were),
    /// peg_room (no steel pin yet, so the room the printed peg needs) or
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_measured: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
}

/// How far a snap fit's arm bends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HookBend {
    /// The strain at its root, which decides its thickness.
    pub strain_pct: f64,
    /// It is made to be opened again and again.
    pub repeated: bool,
}

/// A parameter a value follows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParameterBehind {
    pub name: String,
    pub written: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_resolved: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ParameterUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_by: Option<SetBy>,
}

/// Every record behind a value. What does not apply is left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Explanation {
    /// The value as the model holds it, such as `plate_t - 2 mm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_resolved: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<ParameterUnit>,
    /// Why the feature or the parameter exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    /// The rule that worked the numbers out, such as heat_insert.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_part: Option<String>,
    /// The printer, the nozzle and the material the numbers are for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made_for: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub numbers: Vec<WorkedNumber>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fits: Vec<FitRow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_source: Option<String>,
    /// False: the fit is a published default, not the user's own print.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibrated: Option<bool>,
    /// The user's own print corrected this feature alone.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<HookBend>,
    /// The parameters the value follows, the nearest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<ParameterBehind>,
    /// Left out when the project's history does not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_by: Option<SetBy>,
}

pub struct ExplainValue;

impl Tool for ExplainValue {
    const SPEC: ToolSpec = ToolSpec {
        name: "explain_value",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Rules],
        fit_critical: false,
        summary: "Why a value or a check's limit is what it is (F-208): its reason, the rule or fit table behind it, who set it when. Call it before you answer such a question.",
        requirements: &["F-208", "F-207", "F-501"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = ExplainValueInput;
    type Measure = Explanation;

    fn example() -> Example {
        Example {
            input: json!({ "part": "lid", "feature": "insert_1", "field": "diameter_mm" }),
            measure: json!({
                "reason": {
                    "text": "Holds the cover with an M3 screw",
                    "by": "ai",
                    "at": "2026-12-26T10:12:00Z"
                },
                "rule": "heat_insert",
                "standard_part": "M3x5.7",
                "made_for": "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate",
                "numbers": [{
                    "name": "diameter_mm",
                    "value_resolved": 4.404,
                    "from": [
                        {
                            "what": "insert_hole",
                            "value_resolved": 4.0,
                            "sources": ["CNC Kitchen's drawing of its inserts and their holes, on Prusa Research's product pages"]
                        },
                        { "what": "hole_shrink", "times": 2.0, "value_resolved": 0.202 }
                    ]
                }],
                "fits": [{
                    "value": "hole_shrink",
                    "table_mm": 0.186,
                    "per_side_mm": 0.202,
                    "at_mm": 4.0,
                    "sources": ["Bambu Studio, auto circle compensation (LayerRegion.cpp): the hole offset per side from those values"]
                }],
                "fit_source": "default:bambu-lab-p1s/pla",
                "calibrated": false,
                "set_by": { "by": "ai", "at": "2026-12-26T10:12:00Z" }
            }),
            warnings: vec![],
        }
    }
}
