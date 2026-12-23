//! `submit_plan@1`: the plan card, with the assertions the core checks in Verify (F-204, AD-18).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::registry::{Example, Problem, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_hole::{HoleKind, Size};
use crate::types::*;

/// What an assertion checks. Verify measures each kind (Appendix A, 2.8):
/// `checks_pass` runs the part's print checks against its target (F-504).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum AssertionKind {
    Size,
    Hole,
    Clearance,
    ChecksPass,
    FitsTarget,
}

impl AssertionKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Hole => "hole",
            Self::Clearance => "clearance",
            Self::ChecksPass => "checks_pass",
            Self::FitsTarget => "fits_target",
        }
    }
}

// The model never marks its own work as done (AD-18). That, and that the
// names may be ones the plan's own steps will make, is in the tool's summary
// and in the assistant's instructions, so the schema does not repeat it: a
// small local window has to hold it (F-307).
/// One thing the result must show, as data the core measures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Assertion {
    /// A short id of its own, unique in the plan, such as `length`.
    pub id: Id,
    /// size: the part's extent along `axis`, within min_mm and max_mm.
    /// hole: every hole of `feature`, or its hole at `point`, is built,
    /// of `hole_kind` and `size` where given. Only a plain hole takes
    /// min_mm and max_mm, for its diameter: the app's rules size every
    /// other hole. clearance: the shortest distance from the face
    /// `ref` to the face `to` is at least min_mm, and at most max_mm where
    /// given. fits_target: the part's bounding box, as it prints or turned
    /// a quarter turn, fits the usable volume of its target's printer.
    /// checks_pass: every print check of the part passes against its
    /// target. A warning fails it, so leave it out for a part whose
    /// overhang is meant, such as the barb of a snap hook that stands on
    /// the part.
    pub kind: AssertionKind,
    /// The part it is about, which may be one a step of the plan creates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    /// size: the axis of the part's bounding box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<BaseAxis>,
    /// hole: the feature that makes the holes, by the id its call gives
    /// it: an add_hole feature, an add_extrude that cuts circles, or an
    /// add_pin or add_alignment_pin feature with `end` hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Id>,
    /// hole: one hole of the feature, by the id of its add_hole point or of
    /// the circle it was cut from. Without it, every hole of the feature.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Id>,
    /// clearance: the face the distance is measured from, named as its
    /// feature names it (Appendix B, 5.1), or an alias. An extrude `base`
    /// names `base.start` on its sketch's plane, `base.end` at its far end
    /// and `base.side[e]` for each line, arc or circle `e` of the sketch. A
    /// rect or slot `e` names `base.side[e.south]`, east, north and west, as
    /// on a map with its length running east, and `e.south_east` for a round
    /// corner. A polygon `e` names `base.side[e.s1]`, `e.s2` and so on. A
    /// pocket is an extrude too: its floor is its `.end`, or its `.start`
    /// when it is symmetric. A hole at point `a` names `holes[a].wall`, and
    /// its floor `holes[a].floor`, or `holes[a].seat` for a bearing seat.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<FaceName>,
    /// clearance: the face the distance is measured to, named as `ref` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<FaceName>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mm: Option<f64>,
    /// hole: the kind of hole, as add_hole takes it. The hole of a pin has
    /// none, and no size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_kind: Option<HoleKind>,
    /// hole: the screw or bearing size, as add_hole takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
}

impl Assertion {
    /// The optional fields the assertion gives, by their input names.
    fn given(&self) -> Vec<&'static str> {
        let fields = [
            ("axis", self.axis.is_some()),
            ("feature", self.feature.is_some()),
            ("point", self.point.is_some()),
            ("ref", self.reference.is_some()),
            ("to", self.to.is_some()),
            ("min_mm", self.min_mm.is_some()),
            ("max_mm", self.max_mm.is_some()),
            ("hole_kind", self.hole_kind.is_some()),
            ("size", self.size.is_some()),
        ];
        fields
            .into_iter()
            .filter_map(|(name, given)| given.then_some(name))
            .collect()
    }

    /// An assertion Verify can measure, so it can fail (AD-18): every kind
    /// names its part, the fields it is checked by, and no others.
    fn measurable(&self) -> Result<(), (&'static str, String)> {
        if self.part.is_none() {
            return Err(("part", "an assertion names the part it is about".into()));
        }
        let bound = self.min_mm.is_some() || self.max_mm.is_some();
        let takes: &[&str] = match self.kind {
            AssertionKind::Size => {
                if self.axis.is_none() {
                    return Err(("axis", "a size assertion names the axis it measures".into()));
                }
                if !bound {
                    return Err(("", "a size assertion needs min_mm, max_mm or both".into()));
                }
                &["axis", "min_mm", "max_mm"]
            }
            AssertionKind::Hole => {
                if self.feature.is_none() {
                    return Err((
                        "feature",
                        "a hole assertion names the feature that makes the holes, by the id \
                         its call gives it; the plan may name a feature its steps will make"
                            .into(),
                    ));
                }
                // The core rule (AD-04): the rules engine sizes these holes, so
                // a diameter in the plan would be the model's guess, and Verify
                // would hold a right part against it.
                let plain = self.hole_kind == Some(HoleKind::Plain);
                if plain && self.size.is_some() {
                    return Err((
                        "size",
                        "a plain hole has no size: give its diameter as min_mm and max_mm".into(),
                    ));
                }
                if bound && !plain {
                    let field = if self.min_mm.is_some() {
                        "min_mm"
                    } else {
                        "max_mm"
                    };
                    return Err((
                        field,
                        "only a plain hole takes min_mm and max_mm, and it says hole_kind plain: \
                         the app's rules decide the diameter of every other hole, so leave \
                         it out"
                            .into(),
                    ));
                }
                &["feature", "point", "min_mm", "max_mm", "hole_kind", "size"]
            }
            AssertionKind::Clearance => {
                if self.reference.is_none() {
                    return Err((
                        "ref",
                        "a clearance assertion names the face it is from".into(),
                    ));
                }
                if self.to.is_none() {
                    return Err(("to", "a clearance assertion names the face it is to".into()));
                }
                if self.min_mm.is_none() {
                    return Err(("min_mm", "a clearance assertion needs min_mm".into()));
                }
                &["ref", "to", "min_mm", "max_mm"]
            }
            AssertionKind::ChecksPass | AssertionKind::FitsTarget => &[],
        };
        if let Some(field) = self.given().into_iter().find(|f| !takes.contains(f)) {
            return Err((
                field,
                format!(
                    "{field} does not belong to a {} assertion",
                    self.kind.name()
                ),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubmitPlanInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Text<0, 500>>,
    pub steps: List<Text<3, ANY>, 1, ANY>,
    pub assertions: List<Assertion, 1, ANY>,
}

impl Validate for SubmitPlanInput {
    fn validate(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (i, a) in self.assertions.iter().enumerate() {
            if !seen.insert(a.id.as_str()) {
                return Err(Problem::new(
                    format!("assertions[{i}].id"),
                    format!("the assertion id {:?} is used twice", a.id.as_str()),
                ));
            }
            if let (Some(min), Some(max)) = (a.min_mm, a.max_mm)
                && min > max
            {
                return Err(Problem::new(
                    format!("assertions[{i}].min_mm"),
                    format!("min_mm {min} is above max_mm {max}"),
                ));
            }
            a.measurable().map_err(|(field, message)| {
                let at = format!("assertions[{i}]");
                let field = if field.is_empty() {
                    at
                } else {
                    format!("{at}.{field}")
                };
                Problem::new(field, message)
            })?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSubmitted {
    /// The plan card's id
    pub plan: String,
}

pub struct SubmitPlan;

impl Tool for SubmitPlan {
    const SPEC: ToolSpec = ToolSpec {
        name: "submit_plan",
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "Plan phase: the plan card with parts, key dimensions, components and the assertions that prove success, as data the core evaluates in Verify (F-204, AD-18). Assertions may name parts, features and faces the plan's steps will make: they resolve in Verify, after the build. The turn waits for the user's approval.",
        requirements: &["F-204"],
        errors: &[ErrorCode::InvalidInput],
    };
    type Input = SubmitPlanInput;
    type Measure = PlanSubmitted;

    fn example() -> Example {
        Example {
            input: json!({
                "summary": "A chassis floor with servo rails",
                "steps": [
                    "Outline 240 x 120 mm and a floor 3 mm thick",
                    "Two rails 8 mm high, 40 mm apart",
                    "Four M3 heat inserts in the rails"
                ],
                "assertions": [
                    {
                        "id": "length",
                        "kind": "size",
                        "part": "chassis",
                        "axis": "X",
                        "min_mm": 239.9,
                        "max_mm": 240.1
                    },
                    {
                        "id": "inserts",
                        "kind": "hole",
                        "part": "chassis",
                        "feature": "servo_inserts",
                        "hole_kind": "heat_insert",
                        "size": "M3"
                    },
                    {
                        "id": "rail_gap",
                        "kind": "clearance",
                        "part": "chassis",
                        "ref": "rail_left.side[e_in]",
                        "to": "rail_right.side[e_in]",
                        "min_mm": 39.9,
                        "max_mm": 40.1
                    }
                ]
            }),
            measure: json!({
                "plan": "plan-0003"
            }),
            warnings: vec![],
        }
    }
}
