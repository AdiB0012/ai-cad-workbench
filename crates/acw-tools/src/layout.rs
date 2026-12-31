//! The places a plan gives to what is bought, before anything is built
//! (F-404, F-407; architecture, "Components to build around").
//!
//! A plan names the components the build is made around, where each will
//! stand, and the spaces they have to fit in ([`PlanComponent`],
//! [`PlanSpace`]). [`tried`] puts them into a copy of the model and compares
//! them there with their real sizes: `submit_plan@1` refuses a plan that
//! cannot be built and says by how much, and an edit of the user's is held to
//! the same before its build starts. Nothing of the copy is kept.
//!
//! Only components are compared with each other here. A part to make may
//! still get a pocket, so what a component meets of one, Verify says at the
//! end of the build.
//!
//! [`checks`] is Verify's part of it: the build has each component where the
//! approved plan says, and each space as large. A part to make may bring the
//! component along to there, as a ready-made mount does its motor.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::assembly::{Placement, Pose};
use acw_core::component::Spec;
use acw_core::layout::Beside;
use acw_core::{ChangeSet, Element, ProjectState, carried};
use serde::Serialize;
use serde_json::{Value, json};

use crate::Context;
use crate::along;
use crate::assembly::fields_of;
use crate::component;
use crate::core_executor::from_core;
use crate::envelope::Warning;
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Collision, Gate, NotCompared};
use crate::spaces::NoRoom;
use crate::tools::submit_plan::{PlanComponent, PlanSpace, SubmitPlanInput};
use crate::verify::{Check, Status, round};

/// How far (mm) a component may stand from where the plan has it, and a
/// space's wall from its own.
pub(crate) const OFF_MM: f64 = 0.01;

/// How far a component may be turned from the plan's way: the length by which
/// a direction differs, a hundredth of a degree.
const TURNED: f64 = 2e-4;

/// How many of the components that could not be compared a warning names.
const NAMED: usize = 5;

/// What does not go together where the plan puts it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Tried {
    /// Two components that share room, or one in the room another keeps free.
    pub collisions: Vec<Collision>,
    /// A component that does not fit its space.
    pub no_room: Vec<NoRoom>,
    /// Components, or pairs of them, that may not go together either: they
    /// could not be compared.
    pub not_compared: Vec<NotCompared>,
}

impl Tried {
    /// Each misfit in a sentence of its own, with the numbers.
    pub fn sentences(&self) -> Vec<String> {
        let no_room = self.no_room.iter().map(crate::spaces::sentence);
        let met = self.collisions.iter().map(crate::collisions::sentence);
        no_room.chain(met).collect()
    }
}

/// `submit_plan@1`: refuse a plan whose components do not go together where
/// it puts them. The answer warns of the ones that could not be compared.
pub(crate) fn go_together(
    plan: &SubmitPlanInput,
    gate: &mut Gate,
    model: &ProjectState,
    library: &[Spec],
) -> Result<Option<Warning>, ToolError> {
    let tried = tried(plan, gate, model, library)?;
    let wrong = tried.sentences();
    if wrong.is_empty() {
        return Ok(unknown(&tried.not_compared));
    }
    let mut err = ToolError::new(
        ErrorCode::CheckFailed,
        format!(
            "the components do not go together where the plan puts them: {}. Move or turn them, or \
             plan more room. Where the user's own sizes leave no room, plan nothing: tell the user \
             what is missing, with these numbers",
            wrong.join("; ")
        ),
    );
    err.field = Some("components".into());
    Err(err)
}

/// The warning about what may still not go together, with the first of them.
fn unknown(not_compared: &[NotCompared]) -> Option<Warning> {
    let said = |one: &NotCompared| format!("{} ({})", one.places.join(" with "), one.message);
    let first: Vec<String> = not_compared.iter().take(NAMED).map(said).collect();
    let more = match not_compared.len().saturating_sub(NAMED) {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    (!first.is_empty()).then(|| {
        Warning::new("COLLISIONS_NOT_COMPARED").saying(format!(
            "these may not go together, since they could not be compared: {}{more}",
            first.join(", ")
        ))
    })
}

/// What of the components of `plan` does not go together, with all of them at
/// their real size and beside those `model` has already.
pub fn tried(
    plan: &SubmitPlanInput,
    gate: &mut Gate,
    model: &ProjectState,
    library: &[Spec],
) -> Result<Tried, ToolError> {
    let state = laid(plan, model, library)?;
    let planned: BTreeSet<String> = plan
        .bought()
        .map(|one| one.part.as_str().to_string())
        .collect();
    if planned.is_empty() {
        return Ok(Tried::default());
    }
    let by_itself = |place: &str| carried::at(&state, place).is_ok();
    let compared = gate.collisions(&state, None, Some(&planned), true);
    let mut collisions = compared.findings;
    collisions.retain(|found| by_itself(&found.a.place) && by_itself(&found.b.place));
    let mut not_compared = compared.not_compared;
    not_compared.retain(|one| {
        one.places.iter().any(|place| planned.contains(place))
            && one.places.iter().all(|place| by_itself(place))
    });
    let mut no_room = crate::spaces::no_room(gate, &state);
    no_room.retain(|found| planned.contains(&found.place));
    Ok(Tried {
        collisions,
        no_room,
        not_compared,
    })
}

/// `model` with the key sizes, the spaces and the components of `plan` in it.
/// The error names the field of the plan that does not hold.
fn laid(
    plan: &SubmitPlanInput,
    model: &ProjectState,
    library: &[Spec],
) -> Result<ProjectState, ToolError> {
    let mut state = model.clone();
    if plan.bought().next().is_none() && plan.rooms().next().is_none() {
        return Ok(state);
    }
    let mut sizes = ChangeSet::default();
    for size in plan.key_sizes() {
        sizes = sizes.set_parameter(size.name.as_str(), size.value.as_str());
    }
    state.apply(&sizes).map_err(from_core)?;
    for (n, space) in plan.rooms().enumerate() {
        let name = space.name.as_str();
        let element = element(space)?;
        element
            .resolve(name, &state.params().evaluate())
            .map_err(|err| {
                let mut out = crate::assembly::at_input(err, &element);
                let field = out.field.take().unwrap_or_default();
                let field = field.strip_prefix("space.").unwrap_or(&field);
                out.field = Some(format!("spaces[{n}].{field}"));
                out
            })?;
        state
            .apply(&ChangeSet::default().set_element(name, element))
            .map_err(from_core)?;
    }
    for (n, one) in plan.bought().enumerate() {
        let at = |field: &str| format!("components[{n}].{field}");
        let part = one.part.as_str();
        if state.part(part).is_some() && carried::carried(&state, part).is_none() {
            return Err(ToolError::invalid(
                at("part"),
                format!("{part} is a part to make: the component needs a part of its own"),
            ));
        }
        let id = one.component.as_str();
        let (change, spec) =
            component::chosen(ChangeSet::default(), &state, library, id).map_err(|mut err| {
                err.field = Some(at("component"));
                err
            })?;
        let length = length(one).or_else(|| stood(&state, part, id));
        if let Some(length) = &length {
            component::long_enough(&spec, length, true, &state).map_err(|mut err| {
                err.field = Some(at("length_mm"));
                err
            })?;
        }
        let why = crate::add::feature_record(&state, part, part);
        let mut said = crate::assembly::record(Some(part), "To build around it", &Context::user());
        said.feature = Some(part.to_string());
        let mut graph = carried::graph(part, id, &why);
        crate::assembly::set_length(&mut graph, length);
        let change = change.set_part(part, graph).add_intent(&why, said);
        state.apply(&change).map_err(from_core)?;
        let (placement, stands_on) = placement(one, &state)?;
        let mut change = ChangeSet::default();
        if let Some((name, element)) = stands_on {
            change = change.set_element(&name, element);
        }
        let change = change.set_placement(part, placement);
        state.apply(&change).map_err(from_core)?;
        let values = state.params().evaluate();
        let placed = state
            .placement(part)
            .map_or(Ok(()), |held| held.mount(part, &state, &values).map(drop));
        placed.map_err(|err| {
            let mut out = crate::assembly::at_place(err);
            // A space the plan forgot is a slip in the plan, whatever a place
            // without its element is elsewhere.
            out.code = ErrorCode::InvalidInput;
            let field = out.field.take().unwrap_or_default();
            out.field = Some(match (field.strip_prefix("offset_mm"), field.as_str()) {
                (Some(index), _) => at(&format!("at_mm{index}")),
                (None, "on.skeleton") => at("space"),
                (None, field) => at(field),
            });
            out
        })?;
    }
    // A layout's sizes follow what comes into its slots, as in the build.
    crate::slots::sized(model, state, &Context::user())
}

/// How far apart the plan has a component's two ends, as the graph stores it.
pub(crate) fn length(one: &PlanComponent) -> Option<Value> {
    let length = one.length_mm.as_ref()?;
    Some(crate::edit::to_graph("length_mm", &json!(length)))
}

/// The length that `part` has in `state`, when it is the component `id`
/// already: a place that is changed without one keeps it.
fn stood(state: &ProjectState, part: &str, id: &str) -> Option<Value> {
    let there = carried::carried(state, part).filter(|there| there.component == id)?;
    there.length.map(|length| json!(length))
}

/// The space as `skeleton.json` would hold it.
fn element(space: &PlanSpace) -> Result<Element, ToolError> {
    let mut fields = fields_of(space);
    fields.remove("name");
    fields.insert("kind".into(), json!("space"));
    serde_json::from_value(Value::Object(fields))
        .map_err(|err| ToolError::invalid("spaces", err.to_string()))
}

/// Where the plan puts a component, as a placement on its space, or on the
/// project's middle, which comes with it as an element no project has.
fn placement(
    one: &PlanComponent,
    state: &ProjectState,
) -> Result<(Placement, Option<(String, Element)>), ToolError> {
    let fields = fields_of(one);
    let mut held = json!({ "part": one.part });
    for (field, name) in [("at", "offset"), ("turn", "turn")] {
        if let Some(value) = fields.get(field) {
            held[name] = value.clone();
        }
    }
    let middle = match &one.space {
        Some(space) => {
            held["on"] = json!({ "skeleton": space });
            None
        }
        None => {
            let name = (1..)
                .map(|n| format!("middle_{n}"))
                .find(|name| state.skeleton_element(name).is_none())
                .unwrap_or_default();
            held["on"] = json!({ "skeleton": name });
            let origin = Element::Point {
                at: std::array::from_fn(|_| "0 mm".to_string()),
            };
            Some((name, origin))
        }
    };
    let held = serde_json::from_value(held)
        .map_err(|err| ToolError::invalid("components", err.to_string()))?;
    Ok((held, middle))
}

/// Which part the plan has hold the component at each place.
pub(crate) fn held_by(plan: &SubmitPlanInput) -> BTreeMap<&str, &str> {
    plan.bought()
        .filter_map(|one| Some((one.part.as_str(), one.held_by.as_ref()?.as_str())))
        .collect()
}

/// Verify's checks that the build in `state` has each component of `plan`
/// where the plan says, as `layout.<part>`, and each space as large, as
/// `spaces.<name>`. `before` is the model the build started from.
pub(crate) fn checks(
    plan: &SubmitPlanInput,
    before: Option<&ProjectState>,
    state: &ProjectState,
) -> Vec<Check> {
    let check = |id: String, came: Result<(), String>| match came {
        Ok(()) => Check::passed(&id, None),
        Err(why) => Check::failed(&id, None, why),
    };
    let spaces = plan.rooms().map(|space| {
        let name = space.name.as_str();
        check(format!("spaces.{name}"), as_large(space, state))
    });
    let along = along::for_plan(plan, before, state);
    let components = plan.bought().map(|one| {
        let part = one.part.as_str();
        let id = format!("layout.{part}");
        let came = as_planned(one, along.get(part), before, state);
        // Verify holds one that stands by itself against `held_by`.
        let holder = one.held_by.as_ref().map(|holder| holder.as_str());
        match (&came, holder) {
            (Ok(Some(by)), Some(holder)) if by != holder => {
                let why = format!(
                    "{by} brings it along and holds it, and the plan has {holder} hold it: tell \
                     the user, whose plan it is"
                );
                Check::new(&id, Status::Warned, None, Some(why))
            }
            _ => check(id, came.map(drop)),
        }
    });
    spaces.chain(components).collect()
}

fn as_large(space: &PlanSpace, state: &ProjectState) -> Result<(), String> {
    let name = space.name.as_str();
    let values = state.params().evaluate();
    let of = |element: &Element| -> Result<[[f64; 3]; 2], String> {
        let room = element.room(name, &values).map_err(|err| err.to_string())?;
        room.ok_or_else(|| format!("{name} is no space"))
    };
    let made = state
        .skeleton_element(name)
        .ok_or_else(|| format!("the skeleton has no space {name}: make it with set_skeleton"))?;
    let (made, planned) = (
        of(made)?,
        of(&element(space).map_err(|e| e.message.clone())?)?,
    );
    let off = made
        .iter()
        .flatten()
        .zip(planned.iter().flatten())
        .any(|(a, b)| (a - b).abs() > OFF_MM);
    if off {
        return Err(format!(
            "it runs from {} to {}, and the plan says from {} to {}",
            point(made[0]),
            point(made[1]),
            point(planned[0]),
            point(planned[1])
        ));
    }
    Ok(())
}

/// Whether `made` is as long between its eyes as `meant`.
pub(crate) fn as_long(made: &Spec, meant: &Spec) -> Result<(), String> {
    let far = |spec: &Spec| spec.lengths_mm().map(|[_, longest]| longest);
    if let (Some(made), Some(meant)) = (far(made), far(meant))
        && (made - meant).abs() > OFF_MM
    {
        return Err(format!(
            "it is {} mm long between its eyes, and the plan has it {} mm long",
            round(made),
            round(meant)
        ));
    }
    Ok(())
}

/// Whether the component `one` stands as the plan has it, and the part that
/// brings it along, if one does.
fn as_planned(
    one: &PlanComponent,
    along: Option<&along::Along>,
    before: Option<&ProjectState>,
    state: &ProjectState,
) -> Result<Option<String>, String> {
    let (part, id) = (one.part.as_str(), one.component.as_str());
    let values = state.params().evaluate();
    let Ok(there) = carried::at(state, part) else {
        // The part that was made for it may bring it along, to its slot in the
        // layout or to where the plan has it.
        let brought = state.layout().brings(part, state, &values);
        if let Some((it, _)) = brought.filter(|(it, _)| it.component == id) {
            return Ok(Some(it.part.to_string()));
        }
        if let Some((it, why)) = state.layout().beside(state, &values).get(part)
            && it.component == id
        {
            let mount = it.part;
            let place = state.layout().slot(part).map(|slot| &slot.place);
            let there = place.and_then(|place| along::put_there(it, part, place, state, &values));
            let mend = match (why, there) {
                (Beside::Unseen, _) => along::unseen(mount, id),
                (_, Some(there)) => there,
                (_, None) => format!("Turn {id} in {mount}"),
            };
            return Err(format!(
                "{mount} holds {id}, but not at {part}: {why}. {mend}"
            ));
        }
        if let Some(along) = along {
            along::as_planned(one, along, state)?;
            return Ok(Some(along.0.part.to_string()));
        }
        return Err(format!(
            "{id} does not stand at a place {part} yet: put it there with place_part"
        ));
    };
    if there.component != id {
        return Err(format!(
            "{} stands there, and the plan says {id}",
            there.component
        ));
    }
    if let Some(space) = &one.space
        && state.placement(part).and_then(|held| held.on.skeleton()) != Some(space.as_str())
    {
        return Err(format!(
            "it has to stand on the space {}, or nobody sees whether it fits in",
            space.as_str()
        ));
    }
    // A plan that gives no length was tried with the one the component had
    // before the build, or the longest. Without a build nobody knows that.
    let length = length(one);
    if length.is_some() || before.is_some() {
        let length = length.or_else(|| stood(before?, part, id));
        let to = length.as_ref().and_then(Value::as_str);
        let meant = acw_core::component::at_length(carried::spec_at(state, part)?, to, &values)?;
        as_long(&carried::set_at(state, &values, part)?, &meant)?;
    }
    let stands = carried::stands(state, &values, part)?;
    let planned = planned(one, state)?;
    let gap = |a: [f64; 3], b: [f64; 3]| {
        a.iter()
            .zip(b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max)
    };
    if gap(stands.move_mm, planned.move_mm) > OFF_MM {
        return Err(format!(
            "it stands at {}, and the plan says {}",
            point(stands.move_mm),
            point(planned.move_mm)
        ));
    }
    let turned = stands
        .rotation
        .iter()
        .zip(planned.rotation)
        .any(|(a, b)| gap(*a, b) > TURNED);
    if turned {
        return Err("it is turned another way than in the plan".into());
    }
    Ok(None)
}

/// Where the plan has the component, with the sizes `state` has.
fn planned(one: &PlanComponent, state: &ProjectState) -> Result<Pose, String> {
    let part = one.part.as_str();
    let (mut state, placement) = meant(one, state)?;
    let change = ChangeSet::default().set_placement(part, placement);
    state.apply(&change).map_err(|err| err.to_string())?;
    carried::stands(&state, &state.params().evaluate(), part)
}

/// The place of the component in the plan, and `state` with the element it
/// stands on.
pub(crate) fn meant(
    one: &PlanComponent,
    state: &ProjectState,
) -> Result<(ProjectState, Placement), String> {
    let (placement, middle) = placement(one, state).map_err(|err| err.message.clone())?;
    let mut state = state.clone();
    if let Some((name, element)) = middle {
        let change = ChangeSet::default().set_element(&name, element);
        state.apply(&change).map_err(|err| err.to_string())?;
    }
    Ok((state, placement))
}

fn point(at: [f64; 3]) -> String {
    let [x, y, z] = at.map(round);
    format!("({x}, {y}, {z})")
}
