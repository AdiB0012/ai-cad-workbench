//! What the car's balance (F-406) has the tools do: `check_balance@1` tells
//! it, `set_cable@1` names what is connected, and `nudge_part@1` pushes a part
//! such as the battery to and fro. The balance itself is on the gate
//! ([`crate::geometry::Balance`]).

use std::collections::BTreeSet;

use acw_core::assembly::On;
use acw_core::cables::{Cable, End};
use acw_core::expr::plus_mm;
use acw_core::gist::Named;
use acw_core::{ChangeSet, ProjectState};

use crate::assembly::at_place;
use crate::envelope::Outcome;
use crate::error::ToolError;
use crate::geometry::{AxleLoads, Balance, Gate, NoWeight, components_in};
use crate::shopping::words::Language;
use crate::tools::check_balance::{
    AxlesMeasure, BalanceMeasure, BatteryMeasure, CableLength, NotCounted, NotCountedWhy,
};
use crate::tools::nudge_part::{NudgeMeasure, NudgePartInput};
use crate::tools::set_cable::{CableEnd, CableMeasure, SetCableInput};

/// `check_balance@1`: the balance of `model` in numbers, with every part
/// rebuilt that is not kept. `known` says which components the user's library
/// holds under the name they have in the project.
pub(crate) fn check_balance(
    gate: &mut Gate,
    model: &ProjectState,
    known: &dyn Fn(&Named) -> bool,
) -> Result<Outcome, ToolError> {
    let parts: BTreeSet<&str> = model.placements().map(|(_, at)| at.part.as_str()).collect();
    if parts.is_empty() {
        return Err(ToolError::invalid(
            "places",
            "no part has a place in the project yet, so there is nothing to weigh together; \
             place_part gives it one, and mass_properties weighs one part",
        ));
    }
    for part in parts {
        // Why one does not rebuild, the balance says itself.
        let _ = gate.rebuilt(model, part);
    }
    let found = gate.balance(model, &BTreeSet::new());
    let mut outcome = Outcome::measured(&told(&found));
    // NF-12: a component may have come with a project from somebody else.
    outcome.quotes_outside_text = found.missing.iter().any(|one| {
        let component = one.item.as_ref().and_then(|item| item.component.as_ref());
        component.is_some_and(|named| !known(named))
    });
    Ok(outcome)
}

fn told(found: &Balance) -> BalanceMeasure {
    let to = |value: f64, digits: f64| (value * digits).round() / digits + 0.0;
    let tenth = |value: f64| to(value, 10.0);
    let words = Language::En.words();
    let axles = match found.axles {
        AxleLoads::Two {
            split: Some(split),
            centre: Some(centre),
            ..
        } => Some(AxlesMeasure {
            front_g: tenth(split.front_g),
            rear_g: tenth(split.rear_g),
            front_pct: tenth(split.front_pct),
            off_pct: tenth(split.off_points),
            wanted_pct: found.wanted_pct,
            ahead_mm: tenth(centre.ahead_mm),
            above_ground_mm: tenth(centre.above_mm),
        }),
        AxleLoads::Two { .. } | AxleLoads::More | AxleLoads::None => None,
    };
    let missing = found.missing.iter().map(|one| NotCounted {
        why: why(one.why),
        part: one.part.clone(),
        item: one.item.as_ref().map(|item| words.bought(item)),
        count: one.count,
    });
    BalanceMeasure {
        complete: found.missing.is_empty(),
        mass_g: tenth(found.all.map_or(0.0, |all| all.mass_g)),
        off_g: tenth(found.all.map_or(0.0, |all| all.off_g)),
        printed_g: tenth(found.printed.mass_g),
        components_g: tenth(found.components.mass_g),
        standard_g: tenth(found.standard.mass_g),
        centre_of_mass_mm: found.all.map(|all| all.centre_mm.map(tenth)),
        axles,
        not_counted: missing.collect(),
        batteries: (found.batteries.iter())
            .map(|battery| BatteryMeasure {
                place: battery.place.clone(),
                item: battery.item.clone(),
                front_pct_per_10_mm: battery.points_per_10_mm.map(|points| to(points, 100.0)),
                ahead_to_wanted_mm: battery.to_wanted_mm.map(tenth),
            })
            .collect(),
        cables: (found.cables.iter())
            .map(|cable| CableLength {
                name: cable.name.clone(),
                cut_mm: cable.run.as_ref().map(|run| run.cut_mm),
            })
            .collect(),
    }
}

fn why(why: NoWeight) -> NotCountedWhy {
    match why {
        NoWeight::Unknown => NotCountedWhy::Unknown,
        NoWeight::NoTarget => NotCountedWhy::NoTarget,
        NoWeight::NotBuilt => NotCountedWhy::NotBuilt,
        NoWeight::Waits => NotCountedWhy::Waits,
        NoWeight::Empty => NotCountedWhy::Empty,
        NoWeight::Refused => NotCountedWhy::Refused,
        NoWeight::Nowhere => NotCountedWhy::Nowhere,
        NoWeight::NotDrawn => NotCountedWhy::NotDrawn,
    }
}

/// `set_cable@1`: a cable comes, changes or goes.
pub(crate) fn set_cable(input: &SetCableInput, model: &ProjectState) -> Result<Outcome, ToolError> {
    let name = input.name.as_str();
    let change = match (&input.from, &input.to) {
        (Some(from), Some(to)) => {
            let cable = Cable {
                from: end("from", from, model)?,
                to: end("to", to, model)?,
                margin_pct: input.margin_pct,
            };
            ChangeSet::default().set_cable(name, cable)
        }
        _ if model.cable(name).is_none() => {
            return Err(ToolError::invalid(
                "name",
                format!("the project has no cable {name:?} to take out"),
            ));
        }
        _ => ChangeSet::default().remove_cable(name),
    };
    let after = change.cables.get(name).and_then(Option::as_ref);
    let mut outcome = Outcome::measured(&CableMeasure {
        name: name.to_string(),
        margin_pct: after.map(Cable::margin_pct),
    });
    outcome.change = serde_json::to_value(&change).ok();
    Ok(outcome)
}

/// The end `given`, which has to be a component in `model`.
fn end(field: &str, given: &CableEnd, model: &ProjectState) -> Result<End, ToolError> {
    let place = given.place.as_str();
    let Some(placement) = model.placement(place) else {
        return Err(ToolError::invalid(
            format!("{field}.place"),
            format!("no part stands at a place {place:?}"),
        ));
    };
    let part = placement.part.as_str();
    let item = given.item.as_ref().map(|item| item.as_str());
    let alone = acw_core::carried::carried(model, part).is_some();
    let there = match item {
        None => alone,
        Some(item) => {
            !alone
                && components_in(model, part)
                    .iter()
                    .any(|(held, _)| held == item)
        }
    };
    if !there {
        let why = match item {
            None => format!("{part} is a printed part: name the component in it with the plug"),
            Some(item) => format!("{part} holds no component {item:?}"),
        };
        return Err(ToolError::invalid(format!("{field}.item"), why).in_part(part));
    }
    Ok(End {
        place: place.to_string(),
        item: item.map(str::to_string),
    })
}

/// `nudge_part@1`: the offset of a place on the skeleton grows, and what it is
/// written as stays (F-102).
pub(crate) fn nudge_part(
    input: &NudgePartInput,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let place = input.place.as_str();
    let wrong = |why: String| ToolError::invalid("place", why);
    let Some(was) = model.placement(place) else {
        return Err(wrong(format!("no part stands at a place {place:?}")));
    };
    if !matches!(was.on, On::Skeleton(_)) {
        return Err(wrong(format!(
            "{place:?} does not stand on the skeleton by itself: move what it stands on",
        ))
        .in_part(&was.part));
    }
    let nothing = || std::array::from_fn(|_| "0 mm".to_string());
    let mut offset: [String; 3] = was.offset.clone().unwrap_or_else(nothing);
    for (i, mm) in input.by_mm.iter().enumerate().filter(|(_, mm)| **mm != 0.0) {
        offset[i] = plus_mm(&offset[i], *mm).ok_or_else(|| {
            let why = format!("{:?} cannot be made longer", offset[i]);
            ToolError::invalid(format!("by_mm[{i}]"), why)
        })?;
    }
    let mut placement = was.clone();
    placement.offset = Some(offset.clone());
    placement
        .mount(place, model, &model.params().evaluate())
        .map_err(at_place)?;
    let part = placement.part.clone();
    let mut outcome = Outcome::measured(&NudgeMeasure {
        place: place.to_string(),
        part: part.clone(),
        offset,
    });
    let change = ChangeSet::default().set_placement(place, placement);
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part];
    Ok(outcome)
}
