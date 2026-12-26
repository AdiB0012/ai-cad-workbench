//! `measure_cut@1`: exact measurements on a cut through the model, as the
//! window's section view shows one (F-109).
//!
//! The user clicks a line around a cut, which has no name: the model never
//! sees where a plane goes, and measures named faces with `measure@1`.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::measure::{MeasureInput, Measurement, Quantity};
use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::types::*;

/// A normal shorter than this has no direction.
const SHORTEST: f64 = 1e-6;

/// A cutting plane, and where on it was clicked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Cut {
    /// A point of the plane, next to the line that is meant: a plane can
    /// leave several on one face. It is where the part stands, or in the
    /// part's own space when it has no place in the call.
    pub at_mm: [f64; 3],
    /// The way square to the plane.
    pub normal_unit: [f64; 3],
}

/// The line that a plane leaves on a face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CutLine {
    pub face: FaceName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expect: Option<Expect>,
    pub cut: Cut,
}

/// What is measured on a cut: a line of it, or a whole face or edge.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OnCut {
    Line(CutLine),
    Whole(FaceOrEdge),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOnCut {
    face: Option<FaceName>,
    expect: Option<Expect>,
    edge: Option<EdgePair>,
    cut: Option<Cut>,
}

impl<'de> Deserialize<'de> for OnCut {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawOnCut::deserialize(deserializer)?;
        let expect = raw.expect;
        match (raw.face, raw.edge, raw.cut) {
            (Some(face), None, Some(cut)) => Ok(Self::Line(CutLine { face, expect, cut })),
            (Some(face), None, None) => Ok(Self::Whole(FaceOrEdge::Face(FaceRef { face, expect }))),
            (None, Some(edge), None) if expect.is_none() => {
                Ok(Self::Whole(FaceOrEdge::Edge(EdgeRef { edge })))
            }
            _ => Err(de::Error::custom(
                "a reference is {\"face\": \"<face name>\", \"cut\": {…}}, \
                 {\"face\": \"<face name>\"} or {\"edge\": [\"<face>\", \"<face>\"]}",
            )),
        }
    }
}

impl JsonSchema for OnCut {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> Cow<'static, str> {
        "on_cut".into()
    }
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let line = generator.subschema_for::<CutLine>();
        let face = generator.subschema_for::<FaceRef>();
        let edge = generator.subschema_for::<EdgeRef>();
        json_schema!({ "oneOf": [line, face, edge] })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeasureCutInput {
    pub part: Id,
    pub what: Quantity,
    /// One line for its length or how round it is; two for what lies
    /// between them.
    pub refs: List<OnCut, 1, 2>,
    /// Where the part stands. Default: as modeled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Id>,
    /// The second reference's part, when another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_part: Option<Id>,
    /// Its place, or another place of the same part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_place: Option<Id>,
}

impl MeasureCutInput {
    /// The same call without the planes, on the whole faces: what `measure@1`
    /// asks of its input holds for this one too.
    pub fn whole(&self) -> MeasureInput {
        MeasureInput {
            part: self.part.clone(),
            what: self.what,
            refs: None,
            place: self.place.clone(),
            to_part: self.to_part.clone(),
            to_place: self.to_place.clone(),
        }
    }
}

impl Validate for MeasureCutInput {
    fn validate(&self) -> Result<(), Problem> {
        self.whole().validate_count(self.refs.len())?;
        let mut lines = 0;
        for (i, one) in self.refs.iter().enumerate() {
            let OnCut::Line(CutLine { cut, .. }) = one else {
                continue;
            };
            lines += 1;
            if !cut
                .at_mm
                .iter()
                .chain(&cut.normal_unit)
                .all(|c| c.is_finite())
            {
                return Err(Problem::new(
                    format!("refs[{i}].cut"),
                    "a cut takes finite numbers",
                ));
            }
            if cut.normal_unit.iter().map(|c| c * c).sum::<f64>().sqrt() < SHORTEST {
                return Err(Problem::new(
                    format!("refs[{i}].cut.normal_unit"),
                    "a normal of length 0 has no direction",
                ));
            }
        }
        if lines == 0 {
            return Err(Problem::new(
                "refs",
                "one of the two is a line of a cut; without one, use measure",
            ));
        }
        Ok(())
    }
}

pub struct MeasureCut;

impl Tool for MeasureCut {
    const SPEC: ToolSpec = ToolSpec {
        name: "measure_cut",
        version: 1,
        group: Group::Query,
        effect: Effect::Read,
        risk: Risk::NeverAi,
        executor: &[Runs::Worker],
        fit_critical: false,
        summary: "Exact measurements on the lines that a cutting plane leaves on faces, as the user clicks them in the section view: a wall between two of them, a hole's depth or width.",
        requirements: &["F-109"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::Denied,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::RefNotFound,
            ErrorCode::RefAmbiguous,
        ],
    };
    type Input = MeasureCutInput;
    type Measure = Measurement;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "motor_mount",
                "what": "distance",
                "refs": [
                    {
                        "face": "base.end",
                        "cut": { "at_mm": [12.0, 0.0, 4.0], "normal_unit": [0.0, 1.0, 0.0] }
                    },
                    {
                        "face": "base.start",
                        "cut": { "at_mm": [12.0, 0.0, 0.0], "normal_unit": [0.0, 1.0, 0.0] }
                    }
                ]
            }),
            measure: json!({ "distance_mm": 4.0 }),
            warnings: vec![],
        }
    }
}
