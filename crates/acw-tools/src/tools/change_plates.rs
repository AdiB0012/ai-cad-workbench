//! `change_plates@1`: the user moves a piece on its plate or to another
//! one, turns it, takes it off, or locks a plate (F-511; Appendix A, 2.39).

use acw_core::plates;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::arrange_plates::PlateCount;
use crate::types::{Id, List};

/// The highest number a plate or a piece can have in a call.
fn counts(field: &str, n: u32, most: usize) -> Result<(), Problem> {
    if n == 0 || n as usize > most {
        return Err(Problem::new(field, format!("1 to {most}")));
    }
    Ok(())
}

/// A piece of a part, put somewhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlacePiece {
    pub part: Id,
    /// Which piece of the part. Left out: one more of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub copy: Option<u32>,
    /// A number no plate has makes a new one. Default: the plate it lies on;
    /// for one more piece, the first with room, else a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 99))]
    pub plate: Option<u32>,
    /// Where its middle should go, from the plate's front-left corner. It
    /// goes to the nearest free place. Default: where it is, or the plate's
    /// middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<[f64; 2]>,
    /// Turned about Z from the way the part lies, counter-clockwise from
    /// above, in whole degrees. Default: as it is; for one more piece, as the
    /// part fits the plate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 359))]
    pub turn_deg: Option<u16>,
}

/// Which piece of which part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PieceRef {
    pub part: Id,
    #[schemars(range(min = 1))]
    pub copy: u32,
}

impl PieceRef {
    pub fn id(&self) -> plates::PieceId {
        plates::PieceId {
            part: self.part.as_str().to_owned(),
            copy: self.copy,
        }
    }
}

/// A plate, locked or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct LockPlate {
    #[schemars(range(min = 1, max = 99))]
    pub plate: u32,
    /// A locked plate stays as it is until it is unlocked: arranging leaves
    /// it alone, and no piece goes on it or off it by hand.
    pub locked: bool,
}

/// One of the three.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangePlatesInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<PlacePiece>,
    /// Pieces that leave their plates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_off: Option<List<PieceRef, 1, { plates::MAX_PIECES }>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<LockPlate>,
}

impl Validate for ChangePlatesInput {
    fn validate(&self) -> Result<(), Problem> {
        let given = [
            self.place.is_some(),
            self.take_off.is_some(),
            self.lock.is_some(),
        ];
        if given.iter().filter(|given| **given).count() != 1 {
            return Err(Problem::new(
                "place",
                "give one of place, take_off and lock",
            ));
        }
        if let Some(place) = &self.place {
            if let Some(plate) = place.plate {
                counts("place.plate", plate, plates::MAX_PLATES)?;
            }
            if place
                .at_mm
                .is_some_and(|at| at.iter().any(|v| v.abs() > plates::MAX_MM))
            {
                return Err(Problem::new(
                    "place.at_mm",
                    format!("at most {} mm from the corner", plates::MAX_MM),
                ));
            }
            if place
                .turn_deg
                .is_some_and(|turn| turn > plates::MAX_TURN_DEG)
            {
                let most = plates::MAX_TURN_DEG;
                return Err(Problem::new("place.turn_deg", format!("0 to {most}")));
            }
        }
        if let Some(lock) = &self.lock {
            counts("lock.plate", lock.plate, plates::MAX_PLATES)?;
        }
        Ok(())
    }
}

/// Where a piece lies now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Placed {
    pub plate: u32,
    pub copy: u32,
    /// The middle of its box, from the plate's front-left corner.
    pub at_mm: [f64; 2],
    pub turn_deg: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangedPlates {
    /// Every plate there is now.
    pub plates: Vec<PlateCount>,
    /// Where the piece of `place` went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed: Option<Placed>,
}

pub struct ChangePlates;

impl Tool for ChangePlates {
    const SPEC: ToolSpec = ToolSpec {
        name: "change_plates",
        version: 1,
        group: Group::Project,
        effect: Effect::Propose,
        // The user prints, so the user says what lies on a plate (F-810).
        risk: Risk::NeverAi,
        executor: &[Runs::Worker, Runs::Core],
        fit_critical: false,
        summary: "The user moves, turns or takes a piece off a build plate, or locks the plate (F-511).",
        requirements: &["F-511", "F-802"],
        errors: &[
            ErrorCode::InvalidInput,
            ErrorCode::KernelFailed,
            ErrorCode::LimitExceeded,
            ErrorCode::WorkerCrashed,
            ErrorCode::CheckFailed,
        ],
    };
    type Input = ChangePlatesInput;
    type Measure = ChangedPlates;

    fn example() -> Example {
        Example {
            input: json!({
                "place": { "part": "wheel", "copy": 2, "plate": 1, "at_mm": [60.0, 180.0] }
            }),
            measure: json!({
                "plates": [{ "plate": 1, "target": "p1s_pla", "piece_count": 5 }],
                "placed": { "plate": 1, "copy": 2, "at_mm": [60.0, 180.0], "turn_deg": 0 }
            }),
            warnings: vec![],
        }
    }
}
