//! `set_alias@1`: give a face name a short alias (F-106, F-110; Appendix
//! B, 5.1 rule 5).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::types::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetAliasInput {
    pub part: Id,
    /// The alias, such as top.
    pub alias: Id,
    /// The face name the alias points at, never another alias. Leave it out
    /// to remove the alias.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceName>,
}

impl Validate for SetAliasInput {
    fn validate(&self) -> Result<(), Problem> {
        // A bare identifier can only be an alias, and an alias points at a
        // face name, never at another alias (Appendix B, 5.1 rule 5).
        if let Some(face) = &self.face
            && is_id(face.as_str())
        {
            return Err(Problem::new(
                "face",
                format!(
                    "{:?} is an alias; an alias points at a face name such as rail.end",
                    face.as_str()
                ),
            ));
        }
        Ok(())
    }
}

/// What `set_alias@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AliasMeasure {
    pub alias: String,
    /// The face name the alias points at now; none once it is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<String>,
    /// The face name it pointed at before; none when it is new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
}

pub struct SetAlias;

impl Tool for SetAlias {
    const SPEC: ToolSpec = ToolSpec {
        name: "set_alias",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Give a face name a short alias, such as top.",
        requirements: &["F-106", "F-110"],
        errors: &FEATURE_ERRORS,
    };
    type Input = SetAliasInput;
    type Measure = AliasMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "chassis",
                "alias": "rail_top",
                "face": "rail.end"
            }),
            measure: json!({
                "alias": "rail_top",
                "face": "rail.end"
            }),
            warnings: vec![],
        }
    }
}
