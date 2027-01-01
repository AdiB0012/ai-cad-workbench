//! `submit_plan@1`: the plan card, with the key
//! sizes and the assertions the core checks in Verify (F-204, F-102, AD-18).

use std::borrow::Cow;
use std::sync::LazyLock;

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

use crate::error::ErrorCode;
use crate::policy::{Context, Phase};
use crate::registry::{Example, Problem, Registry, Tool, Validate};
use crate::spec::{Effect, Group, Risk, Runs, ToolSpec};
use crate::tools::add_component::ComponentId;
use crate::tools::add_hole::{HoleKind, Size};
use crate::tools::set_clearance::WIDEST_MM;
use crate::tools::set_parameter::{Expression, NAME as SET_PARAMETER};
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
    AxisDistance,
    Position,
    ChecksPass,
    FitsTarget,
    NoCollisions,
    CanBeAssembled,
    MovesFreely,
}

impl AssertionKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Hole => "hole",
            Self::Clearance => "clearance",
            Self::AxisDistance => "axis_distance",
            Self::Position => "position",
            Self::ChecksPass => "checks_pass",
            Self::FitsTarget => "fits_target",
            Self::NoCollisions => "no_collisions",
            Self::CanBeAssembled => "can_be_assembled",
            Self::MovesFreely => "moves_freely",
        }
    }

    /// Whether it holds a length against a range.
    pub fn is_measured_in_mm(self) -> bool {
        !matches!(
            self,
            Self::ChecksPass
                | Self::FitsTarget
                | Self::NoCollisions
                | Self::CanBeAssembled
                | Self::MovesFreely
        )
    }

    /// Whether it is about the assembly, so that it may name no part.
    pub fn is_of_assembly(self) -> bool {
        matches!(
            self,
            Self::NoCollisions | Self::CanBeAssembled | Self::MovesFreely
        )
    }

    /// Whether it measures from one face to another.
    pub fn is_between_faces(self) -> bool {
        matches!(self, Self::Clearance | Self::AxisDistance)
    }
}

// The model never marks its own work as done (AD-18). That, and that the
// names may be ones the plan's own steps will make, is in the tool's summary
// and in the assistant's instructions, so the schema does not repeat it: a
// small local window has to hold it (F-307).
// One thing the result must show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Assertion {
    // Unique in the plan.
    pub id: Id,
    /// size: the part's extent along `axis`, within min_mm and max_mm.
    /// position: likewise the middle of its box in the project, at `place`.
    /// hole: every hole of `feature`, or the one at `point`, is built, of
    /// `hole_kind` and `size` where given. Only a plain one takes min_mm and
    /// max_mm, its diameter.
    /// clearance: from face `ref` to face `to`, at least min_mm; no max_mm to
    /// the wall or floor of a hole the app sizes. axis_distance: as measure
    /// does, from the middle of the hole whose wall is `ref`.
    /// fits_target: the part fits its printer. checks_pass: no print
    /// check fails or warns; not where an overhang is meant, as a snap
    /// hook's barb.
    /// no_collisions: no placed part, or not `part`, overlaps another or is
    /// nearer than min_mm. moves_freely: nor while the joints move.
    /// can_be_assembled: each can be put in, each screw reached.
    pub kind: AssertionKind,
    // The part it is about. Only a kind about the assembly does without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Id>,
    // size: the axis of the part's box. position: the project's axis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<BaseAxis>,
    /// hole: the add_hole, the add_extrude that cuts circles, or a pin with
    /// `end` hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<Id>,
    // hole: the one at this point or circle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Id>,
    /// A face by its name or alias. An extrude
    /// `base` has `base.start` on its sketch's plane, `base.end` at its far
    /// end and `base.side[e]` for each curve `e`. A rect or slot `e` has
    /// `base.side[e.south]`, east, north and west, its length running east,
    /// and `e.south_east` at a round corner; a polygon `e.s1` and so on; a
    /// wing `e.upper`, `e.lower`. A pocket is an extrude: its floor is its
    /// `.end`, or `.start` when symmetric. A hole feature `bolt` has
    /// `bolt[a].wall` at its point `a` and, unless through, a floor
    /// `bolt[a].floor`, a bearing's `bolt[a].seat` or a nut's `bolt[a].nut`.
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<FaceName>,
    // clearance: the face to measure to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<FaceName>,
    /// The part `to` is of, when another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_part: Option<Id>,
    // position: the place's name, as in place_part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_mm: Option<f64>,
    /// hole: as in add_hole. A pin's hole has none, and no size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hole_kind: Option<HoleKind>,
    /// hole: such as M3 or 608.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<Size>,
    /// fits_target: its material, such as asa. On a new part, set_target then
    /// needs no click.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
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
            ("to_part", self.to_part.is_some()),
            ("place", self.place.is_some()),
            ("min_mm", self.min_mm.is_some()),
            ("max_mm", self.max_mm.is_some()),
            ("hole_kind", self.hole_kind.is_some()),
            ("size", self.size.is_some()),
            ("material", self.material.is_some()),
        ];
        fields
            .into_iter()
            .filter_map(|(name, given)| given.then_some(name))
            .collect()
    }

    /// An assertion Verify can measure, so it can fail (AD-18): every kind
    /// names its part, but one about the assembly may leave it out for all of
    /// them, the fields it is checked by, and no others.
    pub(crate) fn measurable(&self) -> Result<(), (&'static str, String)> {
        if self.part.is_none() && !self.kind.is_of_assembly() {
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
                &["ref", "to", "to_part", "min_mm", "max_mm"]
            }
            AssertionKind::AxisDistance => {
                if self.reference.is_none() {
                    return Err((
                        "ref",
                        "an axis_distance assertion names the wall of the hole it is from".into(),
                    ));
                }
                if self.to.is_none() {
                    return Err((
                        "to",
                        "an axis_distance assertion names the face it is to".into(),
                    ));
                }
                if !bound {
                    return Err((
                        "",
                        "an axis_distance assertion needs min_mm, max_mm or both".into(),
                    ));
                }
                &["ref", "to", "to_part", "min_mm", "max_mm"]
            }
            AssertionKind::Position => {
                if self.axis.is_none() {
                    return Err((
                        "axis",
                        "a position assertion names the axis of the project it measures along"
                            .into(),
                    ));
                }
                if !bound {
                    return Err((
                        "",
                        "a position assertion needs min_mm, max_mm or both".into(),
                    ));
                }
                &["place", "axis", "min_mm", "max_mm"]
            }
            AssertionKind::NoCollisions | AssertionKind::MovesFreely => {
                if self
                    .min_mm
                    .is_some_and(|mm| !(0.0..=WIDEST_MM).contains(&mm))
                {
                    return Err((
                        "min_mm",
                        format!("the clearance between parts is from 0 to {WIDEST_MM} mm"),
                    ));
                }
                &["min_mm"]
            }
            AssertionKind::FitsTarget => {
                if self
                    .material
                    .as_ref()
                    .is_some_and(|id| id.trim().is_empty())
                {
                    return Err(("material", "name the material by its id".into()));
                }
                &["material"]
            }
            AssertionKind::ChecksPass | AssertionKind::CanBeAssembled => &[],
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

/// A hole of `kind`, as a sentence says it.
fn hole_of(kind: HoleKind) -> &'static str {
    match kind {
        HoleKind::Plain => "a plain hole",
        HoleKind::Clearance => "a clearance hole",
        HoleKind::HeatInsert => "a heat insert's hole",
        HoleKind::Tapped => "a tapped hole",
        HoleKind::CaptiveNut => "a captive nut's pocket",
        HoleKind::BearingSeat => "a bearing seat",
    }
}

/// What of a hole the app's rules decide where a face of it lies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decided {
    Depth,
    Width,
}

/// What decides where `face` of the hole feature `hole`, of `kind`, lies,
/// when the app's rules do: the floor of its hole, a nut's pocket or a
/// bearing's seat lies as deep as the hole goes, and its wall as far out as
/// the hole is wide. A copy that a pattern or a mirror made counts too
/// (Appendix B, 5.1). An alias does not say which feature it is of, so
/// Verify alone sees that one.
fn decided(face: &FaceName, hole: &Id, kind: HoleKind) -> Option<Decided> {
    let (path, role) = face.as_str().rsplit_once('.')?;
    let decided = match role {
        "floor" | "nut" | "seat" if kind.depth_from_table() => Decided::Depth,
        "wall" if kind != HoleKind::Plain => Decided::Width,
        _ => return None,
    };
    path.split('/')
        .any(|step| step.split(['[', '.']).next() == Some(hole.as_str()))
        .then_some(decided)
}

/// The most sizes one plan names. Verify moves each of them once or twice,
/// and more sliders than this help no one.
pub const MAX_PARAMETERS: usize = 12;

/// The most tool calls one plan takes: the most a turn may make (F-209).
pub const MAX_CALLS: u32 = 1_000;

// A size the user can change later: a parameter the plan's steps create or
// change (F-102, F-107). The list's own description says so to the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanParameter {
    pub name: Id,
    pub value: Expression,
}

/// The most components one plan puts in place, and the most spaces.
pub const MAX_BOUGHT: usize = 100;

// What the user buys and the build is made around (F-404).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanComponent {
    /// Its part and its place, such as motor.
    pub part: Id,
    pub component: ComponentId,
    /// Of a shock, eye to eye.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_mm: Option<PositiveLength>,
    /// The space it stands on and has to fit in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Id>,
    /// The middle of its mounting face, in the project or from the middle of
    /// its space's floor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_mm: Option<[Length; 3]>,
    /// About X, then Y, then Z. Not turned, it stands on that face, up along
    /// Z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<[Angle; 3]>,
    /// The part it is screwed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_by: Option<Id>,
}

// A room of the skeleton that something has to fit in (F-407).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanSpace {
    pub name: Id,
    /// The smallest x, y, z.
    pub from_mm: [Length; 3],
    pub to_mm: [Length; 3],
}

/// The most stages one plan has.
pub const MAX_STAGES: usize = 20;

// A piece of a larger plan that has a build of its own (F-215).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct PlanStage {
    pub id: Id,
    /// One sentence for the user.
    pub builds: Text<3, 300>,
    /// What it makes or changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<List<Id, 0, ANY>>,
    /// Earlier stages it builds on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<List<Id, 0, MAX_STAGES>>,
    #[schemars(range(min = 1, max = MAX_CALLS))]
    pub call_count: u32,
}

impl PlanStage {
    pub fn makes(&self) -> impl Iterator<Item = &str> {
        self.parts
            .iter()
            .flat_map(|list| list.iter())
            .map(Id::as_str)
    }

    pub fn builds_on(&self) -> impl Iterator<Item = &str> {
        self.needs
            .iter()
            .flat_map(|list| list.iter())
            .map(Id::as_str)
    }
}

/// The tools the act phase offers, in name order.
static ACT_TOOLS: LazyLock<Vec<&'static ToolSpec>> =
    LazyLock::new(|| Registry::new().offered(&Context::agent(Phase::Act)));

/// The names of the tools that change the model or hand a part on.
fn build_tools() -> Vec<&'static str> {
    ACT_TOOLS
        .iter()
        .filter(|spec| spec.effect != Effect::Read)
        .map(|spec| spec.name)
        .collect()
}

/// The name of a tool a plan's steps need. The schema lists every tool of
/// Act that does more than read, since the plan phase offers none of those
/// that change the model. A tool that reads is no mistake: every build has
/// it. A plan read back from a kept conversation may name one this app no
/// longer has, so only a new plan is checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct BuildTool(String);

/// A name with its version, such as `add_hole@1`, is the tool: a result
/// names it so, and a build has the newest version alone.
impl<'de> Deserialize<'de> for BuildTool {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut name = String::deserialize(deserializer)?;
        if let Some((tool, version)) = name.split_once('@')
            && version.parse::<u32>().is_ok()
        {
            name.truncate(tool.len());
        }
        Ok(Self(name))
    }
}

impl BuildTool {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl JsonSchema for BuildTool {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "build_tool".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({ "type": "string", "enum": build_tools() })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubmitPlanInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Text<0, ANY>>,
    // Never a size the app's rules decide: the instructions say so.
    /// The key sizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<List<PlanParameter, 0, MAX_PARAMETERS>>,
    /// What is bought and built around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<List<PlanComponent, 0, MAX_BOUGHT>>,
    /// Rooms for components.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spaces: Option<List<PlanSpace, 0, MAX_BOUGHT>>,
    /// Only for a long plan: the parts, or steps of a complex one, to build
    /// and check one by one. First what they share: sizes, spaces,
    /// interfaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<List<PlanStage, 0, MAX_STAGES>>,
    pub steps: List<Text<3, ANY>, 1, ANY>,
    /// Every tool the steps need.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<List<BuildTool, 0, ANY>>,
    /// About one per sketch, feature, size and place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = MAX_CALLS))]
    pub call_count: Option<u32>,
    /// Empty if it just sets sizes.
    pub assertions: List<Assertion, 0, ANY>,
}

impl SubmitPlanInput {
    /// The key sizes the plan names.
    pub fn key_sizes(&self) -> impl Iterator<Item = &PlanParameter> {
        self.parameters.iter().flat_map(|list| list.iter())
    }

    /// What `part` is printed in, as far as the plan says: the id of the
    /// material. A plan that says two says none.
    pub fn material_of(&self, part: &str) -> Option<&str> {
        let about = |a: &&Assertion| a.part.as_ref().is_some_and(|p| p.as_str() == part);
        let of_it = self.assertions.iter().filter(about);
        let mut named = of_it.filter_map(|a| a.material.as_deref());
        let first = named.next()?;
        named
            .all(|other| other.eq_ignore_ascii_case(first))
            .then_some(first)
    }

    /// The components the build is made around.
    pub fn bought(&self) -> impl Iterator<Item = &PlanComponent> {
        self.components.iter().flat_map(|list| list.iter())
    }

    /// The spaces the plan makes.
    pub fn rooms(&self) -> impl Iterator<Item = &PlanSpace> {
        self.spaces.iter().flat_map(|list| list.iter())
    }

    /// The stages of a larger plan, in the order they are built (F-215).
    pub fn staged(&self) -> impl Iterator<Item = &PlanStage> {
        self.stages.iter().flat_map(|list| list.iter())
    }

    /// Each stage builds on earlier ones alone, so the list is an order to
    /// build them in.
    fn check_stages(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (n, stage) in self.staged().enumerate() {
            let at = |field: &str| format!("stages[{n}].{field}");
            if !(1..=MAX_CALLS).contains(&stage.call_count) {
                return Err(Problem::new(
                    at("call_count"),
                    format!("a stage takes 1 to {MAX_CALLS} tool calls"),
                ));
            }
            if let Some(later) = stage.builds_on().find(|id| !seen.contains(id)) {
                return Err(Problem::new(
                    at("needs"),
                    format!("{later:?} is no stage before this one"),
                ));
            }
            if !seen.insert(stage.id.as_str()) {
                return Err(Problem::new(
                    at("id"),
                    format!("{:?} is listed twice", stage.id.as_str()),
                ));
            }
        }
        Ok(())
    }

    fn check_layout(&self) -> Result<(), Problem> {
        let once = |list: &str, field: &str, names: Vec<&str>| {
            let mut seen = std::collections::BTreeSet::new();
            match names.iter().position(|name| !seen.insert(*name)) {
                None => Ok(()),
                Some(n) => Err(Problem::new(
                    format!("{list}[{n}].{field}"),
                    format!("{:?} is listed twice", names[n]),
                )),
            }
        };
        once(
            "components",
            "part",
            self.bought().map(|one| one.part.as_str()).collect(),
        )?;
        once(
            "spaces",
            "name",
            self.rooms().map(|one| one.name.as_str()).collect(),
        )?;
        for (n, one) in self.bought().enumerate() {
            if one.at_mm.is_none() && one.space.is_none() {
                return Err(Problem::new(
                    format!("components[{n}].at_mm"),
                    "a component has a place in the plan: at_mm, or the space it stands in",
                ));
            }
            if one.held_by.as_ref() == Some(&one.part) {
                return Err(Problem::new(
                    format!("components[{n}].held_by"),
                    "a component does not hold itself: name the part with its mount",
                ));
            }
        }
        Ok(())
    }

    /// The tools the plan's steps need, by name.
    pub fn needs(&self) -> impl Iterator<Item = &str> {
        self.tools
            .iter()
            .flat_map(|list| list.iter())
            .map(BuildTool::as_str)
    }

    /// Whether the build only sets sizes, such as the first stage of a run
    /// (F-215): it names them, and no tool that makes or changes anything
    /// else. Verify measures the sizes themselves, and there may be no part
    /// yet to assert anything of.
    pub fn only_sets_sizes(&self) -> bool {
        let changes = build_tools();
        let mut needs = self.needs().filter(|name| changes.contains(name));
        self.key_sizes().next().is_some()
            && needs.next() == Some(SET_PARAMETER)
            && needs.all(|name| name == SET_PARAMETER)
    }

    /// The tool calls the plan's build needs, as far as the plan says: its
    /// count, or that of its stages together, and at least one for each step.
    /// A step may take many calls, such as the seventeen outlines of one
    /// loft, so the steps alone say little.
    pub fn calls_needed(&self) -> u32 {
        let steps = u32::try_from(self.steps.len()).unwrap_or(MAX_CALLS);
        let staged = self
            .staged()
            .fold(0, |sum: u32, stage| sum.saturating_add(stage.call_count));
        let count = self.call_count.unwrap_or(0).max(staged);
        count.max(steps).min(MAX_CALLS)
    }

    fn check_calls(&self) -> Result<(), Problem> {
        match self.call_count {
            Some(count) if !(1..=MAX_CALLS).contains(&count) => Err(Problem::new(
                "call_count",
                format!(
                    "one plan takes 1 to {MAX_CALLS} tool calls, not {count}: plan a larger \
                     build in several requests"
                ),
            )),
            _ => Ok(()),
        }
    }

    fn check_tools(&self) -> Result<(), Problem> {
        match self
            .needs()
            .enumerate()
            .find(|(_, name)| ACT_TOOLS.iter().all(|spec| spec.name != *name))
        {
            None => Ok(()),
            Some((i, name)) => Err(Problem::new(
                format!("tools[{i}]"),
                format!(
                    "there is no tool {name:?} to build with; there are {}",
                    build_tools().join(", ")
                ),
            )),
        }
    }

    /// The core rule (AD-04) for a hole's depth and width. Where the plan
    /// itself says that a hole is of a kind the rules engine sizes, a largest
    /// distance to its floor or its wall is the model's guess at that size,
    /// and Verify would hold a right part against it. A smallest one alone
    /// may be the user's own wish: the material to leave under the hole or
    /// beside it.
    fn check_sized_holes(&self) -> Result<(), Problem> {
        let sized = |a: &Assertion| {
            let kind = a.hole_kind.filter(|kind| *kind != HoleKind::Plain)?;
            Some((a.part.clone()?, a.feature.clone()?, kind))
        };
        let holes: Vec<(Id, Id, HoleKind)> = self.assertions.iter().filter_map(sized).collect();
        for (i, a) in self.assertions.iter().enumerate() {
            if a.kind != AssertionKind::Clearance || a.max_mm.is_none() {
                continue;
            }
            let ends = [
                (&a.reference, &a.part),
                (
                    &a.to,
                    if a.to_part.is_some() {
                        &a.to_part
                    } else {
                        &a.part
                    },
                ),
            ];
            let guessed = holes.iter().find_map(|(part, hole, kind)| {
                ends.iter()
                    .filter(|(_, of)| of.as_ref() == Some(part))
                    .filter_map(|(face, _)| decided(face.as_ref()?, hole, *kind))
                    .map(|decided| (hole, *kind, decided))
                    .next()
            });
            let Some((hole, kind, decided)) = guessed else {
                continue;
            };
            let (hole, kind) = (hole.as_str(), hole_of(kind));
            return Err(Problem::new(
                format!("assertions[{i}].max_mm"),
                match decided {
                    Decided::Depth => format!(
                        "{hole} is {kind}, and the app's rules decide how deep it goes: leave \
                         this check out. Only where the user asked for material under it, give \
                         min_mm alone, from its floor to the face below"
                    ),
                    Decided::Width => format!(
                        "{hole} is {kind}, and the app's rules decide how wide it is, so the \
                         distance to its wall is no number to plan: measure to its middle with \
                         kind axis_distance, or give min_mm alone"
                    ),
                },
            ));
        }
        Ok(())
    }

    fn check_parameters(&self) -> Result<(), Problem> {
        let mut seen = std::collections::BTreeSet::new();
        for (i, p) in self.key_sizes().enumerate() {
            let name = p.name.as_str();
            let at = |field: &str| format!("parameters[{i}].{field}");
            crate::parameter::check_new_name(name).map_err(|why| Problem::new(at("name"), why))?;
            if !seen.insert(name) {
                return Err(Problem::new(
                    at("name"),
                    format!("the parameter {name:?} is listed twice"),
                ));
            }
            acw_core::expr::parse(p.value.as_str())
                .map_err(|e| Problem::new(at("value"), e.to_string()))?;
        }
        Ok(())
    }
}

impl Validate for SubmitPlanInput {
    fn validate(&self) -> Result<(), Problem> {
        self.check_parameters()?;
        self.check_layout()?;
        self.check_stages()?;
        self.check_tools()?;
        self.check_calls()?;
        if self.assertions.is_empty() && !self.only_sets_sizes() {
            return Err(Problem::new(
                "assertions",
                "at least one assertion has to prove the result; only a plan that names its \
                 `parameters`, and no tool but set_parameter in `tools`, may have none",
            ));
        }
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
        self.check_sized_holes()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlanSubmitted {
    /// The plan card's id
    pub plan: String,
}

pub struct SubmitPlan;

/// The name of the tool.
pub(crate) const NAME: &str = "submit_plan";

impl Tool for SubmitPlan {
    const SPEC: ToolSpec = ToolSpec {
        name: NAME,
        version: 1,
        group: Group::Project,
        effect: Effect::Read,
        risk: Risk::Safe,
        executor: &[Runs::Core],
        fit_critical: false,
        summary: "The plan card. The core measures its assertions (F-204), and refuses components that do not fit (F-407).",
        requirements: &["F-204", "F-215", "F-404", "F-407"],
        errors: &[ErrorCode::InvalidInput, ErrorCode::CheckFailed],
    };
    type Input = SubmitPlanInput;
    type Measure = PlanSubmitted;

    fn example() -> Example {
        Example {
            input: json!({
                "summary": "A chassis floor with servo rails",
                "parameters": [
                    { "name": "floor_length", "value": "240 mm" },
                    { "name": "floor_t", "value": "3 mm" }
                ],
                "steps": [
                    "Outline 240 x 120 mm and a floor 3 mm thick",
                    "Two rails 8 mm high, 40 mm apart",
                    "Four M3 heat inserts in the rails"
                ],
                "tools": ["add_sketch", "add_extrude", "add_hole"],
                "call_count": 8,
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
