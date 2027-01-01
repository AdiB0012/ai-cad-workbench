//! `split_part@1`: print a part that is too big for the plate in pieces, with
//! joints and numbers, and take the split back (F-803, F-507).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use acw_core::pieces::{self, MOST_CUTS};

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::Size;
use crate::tools::add_joint::{Bought, Printed, takes};
use crate::tools::suggest_joints::JointKind;
use crate::types::{ANY, BaseAxis, Id, Intent, Length, List};

/// On which side of a cut something lies, along the cut's axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Side {
    Before,
    After,
}

impl From<Side> for pieces::Side {
    fn from(side: Side) -> Self {
        match side {
            Side::Before => Self::Before,
            Side::After => Self::After,
        }
    }
}

impl From<pieces::Side> for Side {
    fn from(side: pieces::Side) -> Self {
        match side {
            pieces::Side::Before => Self::Before,
            pieces::Side::After => Self::After,
        }
    }
}

/// One side of an earlier cut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Within {
    pub cut: Id,
    pub side: Side,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CutAt {
    pub id: Id,
    pub across: BaseAxis,
    /// Along that axis of the part.
    pub at_mm: Length,
    /// Cut only there. Default: all the plane meets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<List<Within, 1, MOST_CUTS>>,
    /// Default: one that fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<JointKind>,
    /// The screw of a flange; M3 when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screw: Option<Size>,
    /// How many pins, lugs, tabs, fingers, tails or keys.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 12))]
    pub count: Option<u32>,
    /// true: on the other side of the plate, or open to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitPartInput {
    pub part: Id,
    /// Default: the app picks them. Empty: whole again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cuts: Option<List<CutAt, 0, MOST_CUTS>>,
    /// Ids for them, in order along the part. Default: floor_1, floor_2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pieces: Option<List<Id, 0, ANY>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<Intent>,
}

impl Validate for SplitPartInput {
    fn validate(&self) -> Result<(), Problem> {
        if let Some(ids) = &self.pieces {
            if self.cuts.as_ref().is_some_and(|cuts| cuts.0.is_empty()) {
                return Err(Problem::new("pieces", "a whole part has no pieces to name"));
            }
            if let Some(n) = (1..ids.0.len()).find(|&n| ids.0[..n].contains(&ids.0[n])) {
                return Err(Problem::new(
                    format!("pieces[{n}]"),
                    format!("the id {:?} is given twice", ids.0[n].as_str()),
                ));
            }
        }
        let cuts = self.cuts.iter().flat_map(List::iter);
        let mut known: Vec<&Id> = Vec::new();
        for (n, cut) in cuts.enumerate() {
            let field = |name: &str| format!("cuts[{n}].{name}");
            if known.contains(&&cut.id) {
                return Err(Problem::new(
                    field("id"),
                    format!("cut {:?} is listed twice", cut.id.as_str()),
                ));
            }
            for (i, side) in cut.within.iter().flat_map(List::iter).enumerate() {
                if !known.contains(&&side.cut) {
                    return Err(Problem::new(
                        field(&format!("within[{i}].cut")),
                        format!("there is no earlier cut {:?}", side.cut.as_str()),
                    ));
                }
            }
            known.push(&cut.id);
            let wishes = [
                ("screw", cut.screw.is_some()),
                ("count", cut.count.is_some()),
                ("flip", cut.flip.is_some()),
            ];
            match cut.joint {
                None => {
                    if let Some((name, _)) = wishes.into_iter().find(|(_, given)| *given) {
                        return Err(Problem::new(
                            field("joint"),
                            format!("{name} is for a joint you name; the app sizes its own"),
                        ));
                    }
                }
                // The rules of `add_joint`, which builds it.
                Some(kind) => takes(kind, cut.screw.as_ref(), cut.count)
                    .map_err(|err| Problem::new(field(&err.field), err.message))?,
            }
        }
        Ok(())
    }
}

/// A piece the part is printed in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PrintedPiece {
    /// A part of its own, that follows the whole one.
    pub part: String,
    /// The number engraved on it.
    pub number: u32,
    /// The face that carries the number; none had room when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbered: Option<String>,
    /// As it lies on the plate.
    pub size_mm: [f64; 3],
    pub fits: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct CutMade {
    pub id: String,
    pub across: BaseAxis,
    pub at_mm: f64,
    /// Where it cuts, when that is not all the plane meets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<Within>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct JointMade {
    pub cut: String,
    pub between: [String; 2],
    pub kind: JointKind,
    pub count: u32,
}

/// What `split_part@1` reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SplitMeasure {
    pub part: String,
    /// None once the part is whole again.
    pub pieces: Vec<PrintedPiece>,
    pub cuts: Vec<CutMade>,
    pub joints: Vec<JointMade>,
    /// Screws and heat inserts to buy.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buy: Vec<Bought>,
    /// Pins and keys to print for the joints.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub print: Vec<Printed>,
    /// Where the joints' clearances came from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fit_sources: Vec<String>,
}

pub struct SplitPart;

impl Tool for SplitPart {
    const SPEC: ToolSpec = ToolSpec {
        name: "split_part",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Worker, Runs::Rules, Runs::Core],
        fit_critical: true,
        summary: "Prints a part too big for the plate in pieces, joined and numbered, that follow it (F-803).",
        requirements: &["F-803", "F-507"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::RefNotFound,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
        ],
    };
    type Input = SplitPartInput;
    type Measure = SplitMeasure;

    fn example() -> Example {
        Example {
            input: json!({ "part": "floor" }),
            measure: json!({
                "part": "floor",
                "pieces": [
                    {
                        "part": "floor_1",
                        "number": 1,
                        "numbered": "plate.start",
                        "size_mm": [243.0, 180.0, 6.0],
                        "fits": true
                    },
                    {
                        "part": "floor_2",
                        "number": 2,
                        "numbered": "plate.start",
                        "size_mm": [243.0, 180.0, 6.0],
                        "fits": true
                    }
                ],
                "cuts": [{ "id": "c1", "across": "X", "at_mm": 243.0 }],
                "joints": [
                    { "cut": "c1", "between": ["floor_1", "floor_2"], "kind": "pins", "count": 4 }
                ],
                "print": [{ "part": "floor_joint_1_2_pin", "count": 4 }],
                "fit_sources": ["default:bambu-lab-p1s/petg"]
            }),
            warnings: vec![json!({
                "code": "FIT_UNCALIBRATED",
                "part": "floor_1",
                "feature": "floor_joint_1_2_holes_a"
            })],
        }
    }
}
