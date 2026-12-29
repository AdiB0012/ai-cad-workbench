//! `mirror_part@1`: a part that is the mirror image of another one and follows
//! it, and the way back to an ordinary part (F-101, F-111; Appendix B, section
//! 2).

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::borrow::Cow;

use acw_core::assembly::base_plane_named;
use acw_rules::lettering;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// A plane of the skeleton by its name, or `XY`, `XZ` or `YZ`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PlaneName(String);

impl PlaneName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for PlaneName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if base_plane_named(&text).is_some() || is_id(&text) {
            Ok(Self(text))
        } else {
            Err(de::Error::custom(format!(
                "{text:?} is no plane: give the name of one in the skeleton, or XY, XZ or YZ"
            )))
        }
    }
}

impl JsonSchema for PlaneName {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "plane_name".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string" })
    }
}

// What one text says on the mirrored part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct OtherText {
    pub id: Id,
    pub text: Text<1, { lettering::MAX_CHARS }>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorPartInput {
    /// The new part, or one that follows `of` already, to change it.
    pub part: Id,
    /// The part it mirrors and follows. Left out: `part` goes its own way,
    /// with the features it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Id>,
    /// The plane between the two: one of the skeleton, XY, XZ or YZ.
    /// Default: XZ.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub across: Option<PlaneName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<DisplayName>,
    /// What texts of `of` say here instead, such as R for L.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texts: Option<List<OtherText, 1, ANY>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for MirrorPartInput {
    fn validate(&self) -> Result<(), Problem> {
        if self.of.as_ref() == Some(&self.part) {
            return Err(Problem::new(
                "part",
                "a part is no mirror image of itself; give the new one an id of its own",
            ));
        }
        let given = [
            ("across", self.across.is_some()),
            ("name", self.name.is_some()),
            ("texts", self.texts.is_some()),
        ];
        if self.of.is_none()
            && let Some((field, _)) = given.into_iter().find(|(_, given)| *given)
        {
            return Err(Problem::new(
                "of",
                format!(
                    "{field} is for a part that follows another one; name that one in of, or \
                     leave {field} out to let the part go its own way"
                ),
            ));
        }
        let texts = self.texts.iter().flat_map(|texts| &texts.0);
        let mut seen = std::collections::BTreeSet::new();
        for (i, one) in texts.enumerate() {
            let field = format!("texts[{i}]");
            if !seen.insert(&one.id) {
                return Err(Problem::new(
                    format!("{field}.id"),
                    format!("text {:?} is listed twice", one.id.as_str()),
                ));
            }
            lettering::builtin()
                .and_then(|letters| letters.check(one.text.as_str()))
                .map_err(|err| Problem::new(format!("{field}.text"), err.to_string()))?;
        }
        Ok(())
    }
}

/// What `mirror_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MirrorMeasure {
    pub part: String,
    /// The part it follows; none once it goes its own way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follows: Option<String>,
    /// The plane through its own origin it is mirrored in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<BasePlane>,
    /// Where it stands, by its places.
    pub places: Vec<String>,
    /// Its texts, with what each says.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub texts: std::collections::BTreeMap<String, String>,
    /// The features that had their points from an interface or a component
    /// beside the part, and have them as numbers now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_down: Vec<String>,
}

pub struct MirrorPart;

impl Tool for MirrorPart {
    const SPEC: ToolSpec = ToolSpec {
        name: "mirror_part",
        version: 1,
        group: Group::Modeling,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Core, Runs::Worker],
        fit_critical: false,
        summary: "Make the mirror image of a whole part, such as the right side pod of the left one. It follows every change of the other and stands mirrored.",
        requirements: &["F-101", "F-105", "F-111"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = MirrorPartInput;
    type Measure = MirrorMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "side_pod_right",
                "of": "side_pod_left",
                "texts": [{ "id": "side_mark", "text": "R" }],
                "intent": "The right side pod mirrors the left one"
            }),
            measure: json!({
                "part": "side_pod_right",
                "follows": "side_pod_left",
                "plane": "XZ",
                "places": ["side_pod_right"],
                "texts": { "side_mark": "R" }
            }),
            warnings: vec![],
        }
    }
}
