//! `add_snap_fit@1`: cantilever snap fits (F-503). A snap fit has two
//! ends, each a call of its own on its own part: the hooks, an arm standing
//! out of a face with a barb at its tip, and the catches the barbs drop
//! into. Both ends take the arm's length and width, the undercut and the
//! fit class. The rules engine sizes the arm's thickness from the part's
//! material, so that bending it by the undercut stays within the
//! material's strain limit, and sizes each catch from the part's fit table
//! in `targets.lock` (AD-04, AD-13). The model never gives a thickness.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use acw_core::graph::{SnapEnd, SnapUse};

use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_extrude::FEATURE_ERRORS;
use crate::tools::add_hole::{HoleAt, distinct_points};
use crate::tools::add_pin::FitClass;
use crate::types::{Angle, BBox, FaceRef, Id, Intent, PositiveLength};

pub struct AddSnapFit;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSnapFitInput {
    pub part: Id,
    pub id: Id,
    pub intent: Intent,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Id>,
    /// The planar face the hooks stand on, or, for the catches, the face
    /// of the mating part that the arms slide along.
    pub on: FaceRef,
    /// Where each hook's arm stands, or where each catch's middle is.
    pub at: HoleAt,
    /// hook: the arms with their barbs, standing out of the face. catch:
    /// the pockets the barbs drop into, cut into the face of the mating
    /// part.
    #[schemars(with = "SnapEndSchema")]
    pub end: SnapEnd,
    /// An angle in the face's frame: 0 along its x axis, 90 along its y
    /// axis. A hook: the way its barb points. A catch: the way the arm
    /// runs along the catch's face, from its root to its tip; the pocket
    /// is as long as the barb's lead that way.
    pub toward_deg: Angle,
    /// How far the barb's square underside stands from the face: the
    /// length of arm that bends. The lead runs on past it to the arm's
    /// tip. Both ends take the same, so they stay a pair, though a catch's
    /// size does not depend on it.
    pub length_mm: PositiveLength,
    /// The arm's width across its bending, the same for both ends; 5 mm or
    /// more prints well. The rules engine makes the catch wider by the fit.
    pub width_mm: PositiveLength,
    /// How far the barb reaches past the arm, the same for both ends: how
    /// far the arm bends as it snaps in. The rules engine makes the catch
    /// deeper by the fit.
    pub undercut_mm: PositiveLength,
    /// once: snapped in and left, sized to the strain limit. repeated:
    /// opened again and again, sized to 60 % of it.
    #[serde(rename = "use")]
    #[schemars(with = "SnapUseSchema")]
    pub use_: SnapUse,
    pub fit: FitClass,
}

/// The schema of [`SnapEnd`], which the core defines.
#[derive(JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
#[allow(dead_code)]
enum SnapEndSchema {
    /// The arms with their barbs.
    Hook,
    /// The pockets the barbs drop into.
    Catch,
}

/// The schema of [`SnapUse`], which the core defines.
#[derive(JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
#[allow(dead_code)]
enum SnapUseSchema {
    /// Snapped in and left.
    Once,
    /// Opened again and again.
    Repeated,
}

impl Validate for AddSnapFitInput {
    fn validate(&self) -> Result<(), Problem> {
        match &self.at {
            HoleAt::Points(points) => distinct_points(points),
            HoleAt::Sketch { .. } => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SnapFitMeasure {
    /// Volume of the part's body after the change
    pub volume_mm3: f64,
    pub volume_change_mm3: f64,
    pub bbox_mm: BBox,
    /// Names the feature made (Appendix B, 5.1)
    pub faces_made: Vec<String>,
    /// A hook's arm thickness, which the rules engine sizes from the
    /// part's material
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness_mm: Option<f64>,
    /// A hook's fillet where the arm meets its face
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_fillet_mm: Option<f64>,
    /// How far a hook's sloped lead runs along the barb
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_mm: Option<f64>,
    /// The strain at a hook's root as it snaps in, in percent: the
    /// material's limit, or 60 % of it for repeated use
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strain_pct: Option<f64>,
    /// A catch's width, wider than the arm by the fit
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    /// A catch's length along the barb's way
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<f64>,
    /// How deep a catch goes, deeper than the undercut by the fit
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// Where the numbers came from: the material for the hooks, such as
    /// material:pla, or the fit table for the catches, such as
    /// default:bambu-lab-p1s/pla
    pub fit_source: String,
    /// The ids of the points the hooks or catches are at
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snaps: Option<Vec<String>>,
}

impl Tool for AddSnapFit {
    const SPEC: ToolSpec = ToolSpec {
        name: "add_snap_fit",
        version: 1,
        group: Group::Manufacturing,
        effect: Effect::Propose,
        risk: Risk::Safe,
        executor: &[Runs::Rules, Runs::Worker],
        fit_critical: true,
        summary: "Cantilever snap fits by size, use and fit class (F-503). Each end is a call on its own part, with the same length, width, undercut and fit: end hook builds arms with a barb, whose thickness the rules engine sizes from the part's material so the arm bends within its strain limit; end catch cuts the pockets the barbs drop into, which the rules engine makes wider, longer and deeper by the fit from the part's fit table in targets.lock (AD-04, AD-13).",
        requirements: &["F-503", "F-501", "F-101"],
        errors: &FEATURE_ERRORS,
    };
    type Input = AddSnapFitInput;
    type Measure = SnapFitMeasure;

    fn example() -> Example {
        Example {
            input: json!({
                "part": "battery_cover",
                "id": "cover_clips",
                "intent": "Two clips that hold the battery cover shut",
                "on": { "face": "lid.end" },
                "at": [
                    { "id": "left", "at_mm": [-40, 0] },
                    { "id": "right", "at_mm": [40, 0] }
                ],
                "end": "hook",
                "toward_deg": 90,
                "length_mm": 15,
                "width_mm": 6,
                "undercut_mm": 1.2,
                "use": "repeated",
                "fit": "loose"
            }),
            measure: json!({
                "volume_mm3": 14625.7,
                "volume_change_mm3": 225.7,
                "bbox_mm": {
                    "min": [-60.0, -30.0, 0.0],
                    "max": [60.0, 30.0, 19.078],
                    "size": [120.0, 60.0, 19.078]
                },
                "faces_made": [
                    "cover_clips[left].side[front]", "cover_clips[left].side[back]",
                    "cover_clips[left].side[left]", "cover_clips[left].side[right]",
                    "cover_clips[left].top", "cover_clips[left].chamfer",
                    "cover_clips[left].under", "cover_clips[left].face[front]",
                    "cover_clips[left].face[back]",
                    "cover_clips[right].side[front]", "cover_clips[right].side[back]",
                    "cover_clips[right].side[left]", "cover_clips[right].side[right]",
                    "cover_clips[right].top", "cover_clips[right].chamfer",
                    "cover_clips[right].under", "cover_clips[right].face[front]",
                    "cover_clips[right].face[back]"
                ],
                "thickness_mm": 1.022,
                "root_fillet_mm": 0.511,
                "lead_mm": 2.078,
                "strain_pct": 0.814,
                "fit_source": "material:pla",
                "snaps": ["left", "right"]
            }),
            warnings: vec![],
        }
    }
}
