//! `add_gear@1` and `gear_mesh@1` (F-410). Hand edits, the agent and MCP
//! clients run the same code (F-902).
//!
//! **A pair is parameters.** `gear_mesh` works out how far apart the axes of
//! two gears stand, with the play their teeth need, and writes the result as
//! parameters, so whatever stands at that distance follows them (F-102).
//! Each is a formula over the teeth of both gears, whose plain numbers
//! become parameters too: a pinion with other teeth moves the mount without
//! another call. The formula is the standard one, `m (z₁ + z₂) / 2`, and the
//! play adds a fixed length to it. The rules engine gives that length for the
//! gears as they are (AD-04); other teeth of the same pitch change the play
//! it makes by a few micrometres.

use std::collections::BTreeMap;

use acw_core::expr::{self, Expr};
use acw_core::fits::Fits;
use acw_core::graph::{Count, Feature, Gear};
use acw_core::rebuild::part_build;
use acw_core::{ChangeSet, Intent, ProjectState};
use acw_rules::fit::FitClass;
use acw_rules::gear::{self, GearSpec};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::add::{self, feature_in};
use crate::core_executor::{author, from_core, invalid};
use crate::envelope::{Outcome, Warning};
use crate::error::ToolError;
use crate::parameter::{check_new_name, intent_record, users};
use crate::policy::Context;
use crate::tools::add_gear::{AddGearInput, GearOperation};
use crate::tools::gear_mesh::{GearAt, GearMeshInput, MeshMeasure};

/// `add_gear@1`: as `add::feature`, with the gear's circles and its bore as
/// the rules engine gives them. Without an operation, a printed gear starts
/// the body when it has no solid yet, and joins it otherwise.
pub fn add_gear(
    input: &AddGearInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    let mut input = input.clone();
    let bought = input.bought == Some(true);
    if !bought && input.operation.is_none() {
        let body = input.body.as_ref().map_or(add::MAIN, |body| body.as_str());
        input.operation = Some(if starts(model, input.part.as_str(), body) {
            GearOperation::New
        } else {
            GearOperation::Add
        });
    }
    let added = add::added("gear", &input, ctx, model)?;
    let built = add::built(model, &added);
    let mut outcome = add::rebuilt(added, false);
    if let Some(at) = &mut outcome.measure_from {
        at.faces_only = bought;
    }
    // Without a request, the gate refuses the change and says why.
    let Some((request, fits)) = built else {
        return Ok(outcome);
    };
    let id = input.id.as_str();
    let Some(made) = feature_in(&request, id) else {
        return Ok(outcome);
    };
    let spec = GearSpec::deserialize(&made).ok();
    if let Some(size) = spec.and_then(|spec| spec.size().ok()) {
        for (key, mm) in [
            ("module_mm", size.module_mm),
            ("pitch_d_mm", size.pitch_d_mm),
            ("tip_d_mm", size.tip_d_mm),
            ("root_d_mm", size.root_d_mm),
        ] {
            outcome.measure.insert(key.into(), json!(rounded(mm, 1e6)));
        }
        // A bought gear was cut by someone who knows its teeth.
        if size.undercut && !bought {
            outcome.warnings.push(undercut(
                input.part.as_str(),
                id,
                size.teeth,
                size.pressure_deg,
            ));
        }
    }
    for (key, name) in [
        ("diameter_mm", "bore_d_mm"),
        ("across_flat_mm", "across_flat_mm"),
    ] {
        if let Some(mm) = made.get("bore").and_then(|bore| bore.get(key)) {
            outcome.measure.insert(name.into(), mm.clone());
        }
    }
    add::fit_measure(&mut outcome, &fits, id);
    Ok(outcome)
}

/// Whether a gear of `part` would be the first solid of `body`.
fn starts(model: &ProjectState, part: &str, body: &str) -> bool {
    let text =
        |feature: &Value, key: &str| feature.get(key).and_then(Value::as_str).map(str::to_string);
    let features = model.part(part).and_then(|graph| graph.get("features"));
    !features
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|feature| {
            text(feature, "operation").as_deref() == Some("new")
                && text(feature, "body").as_deref().unwrap_or(add::MAIN) == body
        })
}

/// `GEAR_UNDERCUT`: a gear with so few teeth that cutting them eats into
/// their own roots (KHK, "Gear Technical Reference", section 3.5).
fn undercut(part: &str, id: &str, teeth: u32, pressure_deg: f64) -> Warning {
    let least = gear::least_teeth(pressure_deg).ceil();
    Warning::new("GEAR_UNDERCUT")
        .in_part(part)
        .at_feature(id)
        .saying(format!(
            "gear {id:?} has {teeth} teeth: below {least} at {pressure_deg} degrees, its teeth are \
             thinner at the root and break sooner; give it more teeth, or both gears of the pair a \
             larger pressure angle (F-410)"
        ))
}

/// A gear of a pair: how it stands in the graph, and what the rules engine
/// has to know of it.
struct Mate {
    graph: Gear,
    spec: GearSpec,
}

/// The gear a call names, by the field that names it.
fn mate(model: &ProjectState, field: &str, at: &GearAt) -> Result<Mate, ToolError> {
    let (part, id) = (at.part.as_str(), at.id.as_str());
    let graph = model.part(part).ok_or_else(|| {
        invalid(
            &format!("{field}.part"),
            format!("there is no part {part:?}"),
        )
    })?;
    let features = graph.get("features").and_then(Value::as_array);
    let gears = || {
        let gears = features
            .into_iter()
            .flatten()
            .filter(|f| f["type"] == "gear");
        gears.filter_map(|f| f["id"].as_str())
    };
    let Some(feature) =
        features.and_then(|all| all.iter().find(|f| f["id"] == id && f["type"] == "gear"))
    else {
        let there = match gears().collect::<Vec<_>>() {
            none if none.is_empty() => "it has none; add_gear makes one".to_string(),
            some => format!("it has {}", some.join(", ")),
        };
        return Err(invalid(
            &format!("{field}.id"),
            format!("part {part:?} has no gear {id:?}: {there}"),
        )
        .in_part(part));
    };
    let Ok(Feature::Gear(gear)) = serde_json::from_value(feature.clone()) else {
        return Err(invalid(
            &format!("{field}.id"),
            format!("gear {id:?} of part {part:?} does not read"),
        ));
    };
    let build = part_build(model, part, &model.params().evaluate()).map_err(from_core)?;
    let made = build.and_then(|build| feature_in(&build.request, id));
    let Some(spec) = made.and_then(|made| GearSpec::deserialize(&made).ok()) else {
        return Err(invalid(
            &format!("{field}.id"),
            format!("gear {id:?} of part {part:?} is suppressed; set_feature brings it back"),
        ));
    };
    Ok(Mate { graph: gear, spec })
}

/// The sliding clearance of the fit table a printed gear is made with. None
/// for a bought gear. A part without a target counts as one without
/// clearance: the rules engine's least play holds then.
fn sliding(model: &ProjectState, at: &GearAt, mate: &Mate) -> Option<f64> {
    if mate.graph.bought {
        return None;
    }
    match Fits::of_part(model, at.part.as_str()) {
        Fits::Table { table, .. } => Some(table.clearance_mm(FitClass::Sliding)),
        Fits::Missing(_) => Some(0.0),
    }
}

/// `gear_mesh@1`: how far apart the axes of two gears stand, as parameters
/// that follow their teeth.
pub fn gear_mesh(
    input: &GearMeshInput,
    ctx: &Context,
    model: &ProjectState,
) -> Result<Outcome, ToolError> {
    if input.pinion == input.gear {
        return Err(invalid("gear", "a gear does not run with itself; name two"));
    }
    let pinion = mate(model, "pinion", &input.pinion)?;
    let other = mate(model, "gear", &input.gear)?;
    // What the rules engine finds wrong, at the field of the call: `teeth` is
    // where the teeth it speaks of come from.
    let refused = |teeth: &'static str| {
        move |err: acw_rules::Error| {
            let field = match &err {
                acw_rules::Error::Gear { field, .. } => match *field {
                    "backlash" => "backlash_mm",
                    "pinion_teeth" => "pinion_teeth",
                    "second" => "gear",
                    _ => teeth,
                },
                _ => "pinion",
            };
            invalid(field, err.to_string())
        }
    };
    gear::fits(&pinion.spec, &other.spec).map_err(refused("pinion"))?;
    let module = pinion.spec.module_mm;
    let backlash = input.backlash_mm.unwrap_or_else(|| {
        let printed = [(&input.pinion, &pinion), (&input.gear, &other)];
        let printed = printed
            .iter()
            .filter_map(|(at, mate)| sliding(model, at, mate));
        gear::backlash(module, &printed.collect::<Vec<_>>())
    });
    let pair = gear::pair(&pinion.spec, &other.spec, backlash).map_err(refused("pinion"))?;

    let mut drafts = Drafts::new(input, model);
    let teeth_1 = drafts.teeth("pinion_teeth", &input.pinion, &pinion)?;
    let teeth_2 = drafts.teeth("gear_teeth", &input.gear, &other)?;
    // A diametral pitch counts teeth over an inch.
    let half_module = match (&pinion.graph.diametral_pitch, &pinion.graph.module) {
        (Some(pitch), _) => format!("25.4 mm / {} / 2", source(pitch)),
        (None, module) => format!("{} / 2", grouped(module.as_deref().unwrap_or("1 mm"))),
    };
    let distance = |teeth: &str, more_mm: f64| {
        let more = rounded(more_mm, 1e3);
        let more = if more > 0.0 {
            format!(" + {more} mm")
        } else {
            String::new()
        };
        format!("({teeth} + {teeth_2}) * {half_module}{more}")
    };
    drafts.put(
        "centre",
        &distance(&teeth_1, pair.centre_mm - pair.nominal_mm),
    )?;
    if let Some(range) = &input.pinion_teeth {
        let has = pinion.spec.teeth;
        if !(range.from..=range.to).contains(&has) && range.from <= range.to {
            return Err(invalid(
                "pinion_teeth",
                format!(
                    "the pinion has {has} teeth, which is not from {} to {}",
                    range.from, range.to
                ),
            ));
        }
        let ends = gear::slot(&pinion.spec, (range.from, range.to), &other.spec, backlash)
            .map_err(refused("pinion_teeth"))?;
        for (name, teeth, end) in [
            ("centre_min", range.from, ends.shortest_mm),
            ("centre_max", range.to, ends.longest_mm),
        ] {
            let nominal = f64::from(teeth + other.spec.teeth) * module / 2.0;
            drafts.put(name, &distance(&teeth.to_string(), end - nominal))?;
        }
    } else {
        drafts.without_slots()?;
    }
    drafts.put(
        "turn",
        &turned(&pinion, &teeth_1, &teeth_2, input.toward_deg.unwrap_or(0.0)),
    )?;

    let after = drafts.done(input, ctx, &pinion.spec, &other.spec, pair.backlash_mm)?;
    let values = after.model.params().evaluate();
    let value = |name: &str| {
        let value = values.value(&format!("{}_{name}", input.name.as_str()));
        value.map(|value| rounded(value.value, 1e6))
    };
    let slot = value("centre_min")
        .zip(value("centre_max"))
        .filter(|_| input.pinion_teeth.is_some());
    let mut outcome = Outcome::measured(&MeshMeasure {
        centre_mm: value("centre").unwrap_or(pair.centre_mm),
        nominal_mm: pair.nominal_mm,
        backlash_mm: rounded(pair.backlash_mm, 1e3),
        ratio: rounded(
            f64::from(other.spec.teeth) / f64::from(pinion.spec.teeth),
            1e3,
        ),
        contact_ratio: pair.contact_ratio,
        slot_length_mm: slot.map(|(from, to)| rounded(to - from, 1e3)),
        parameters: after.names,
    });
    if pair.contact_ratio < gear::MIN_CONTACT_RATIO {
        outcome.warnings.push(
            Warning::new("GEAR_CONTACT_LOW")
                .in_part(input.gear.part.as_str())
                .at_feature(input.gear.id.as_str())
                .saying(format!(
                    "on average only {} pairs of teeth touch at once, and a pair that runs evenly \
                     has {} or more; give the gears more teeth or a coarser pitch, or the pair \
                     less backlash (F-410)",
                    pair.contact_ratio,
                    gear::MIN_CONTACT_RATIO
                )),
        );
    }
    outcome.affected = after.parts;
    outcome.change = serde_json::to_value(&after.change).ok();
    Ok(outcome)
}

/// How far to turn the second gear so its teeth stand in the first one's
/// gaps, as a formula over the teeth. `gear::interlock_deg` is the same,
/// less the whole teeth.
fn turned(pinion: &Mate, teeth_1: &str, teeth_2: &str, toward_deg: f64) -> String {
    let half = format!("180 deg / {teeth_2}");
    let turn = pinion.graph.turn.as_deref();
    match (turn, toward_deg == 0.0) {
        (None, true) => format!("180 deg + {half}"),
        (None, false) => {
            let toward = rounded(180.0 + toward_deg, 1e6);
            let back = rounded(toward_deg, 1e6);
            format!("{toward} deg + {half} + {back} deg * {teeth_1} / {teeth_2}")
        }
        (Some(turn), _) => {
            let (toward, back) = (rounded(180.0 + toward_deg, 1e6), rounded(toward_deg, 1e6));
            format!(
                "{toward} deg + {half} - ({} - {back} deg) * {teeth_1} / {teeth_2}",
                grouped(turn)
            )
        }
    }
}

/// A count as an expression another one can hold.
fn source(count: &Count) -> String {
    match count {
        Count::Number(n) => n.to_string(),
        Count::Expr(source) => grouped(source),
    }
}

/// An expression as one atom of another.
fn grouped(source: &str) -> String {
    match expr::parse(source) {
        Ok(Expr::Number(_) | Expr::Name(_) | Expr::Call(..)) => source.trim().to_string(),
        _ => format!("({source})"),
    }
}

fn rounded(value: f64, steps: f64) -> f64 {
    (value * steps).round() / steps
}

/// What the record of each parameter of a pair says between its two gears.
const OF_A_PAIR: &str = " teeth) and ";

/// A gear as those records name it.
fn named(part: &str, id: &str) -> String {
    format!("{part}/{id}")
}

/// Every gear of the project, with the part it is in.
fn gears(model: &ProjectState) -> impl Iterator<Item = (&str, &Value)> {
    model.part_ids().flat_map(|part| {
        let features = model.part(part).and_then(|graph| graph.get("features"));
        let features = features.and_then(Value::as_array);
        let gears = features
            .into_iter()
            .flatten()
            .filter(|f| f["type"] == "gear");
        gears.map(move |gear| (part, gear))
    })
}

/// The parameters of a pair as the call writes them.
struct Drafts<'m> {
    name: &'m str,
    /// The two gears of the call.
    pair: [&'m GearAt; 2],
    model: &'m ProjectState,
    set: Vec<(String, String)>,
    /// The ends of slots that an earlier call wrote, and this one has not.
    dropped: Vec<String>,
    /// The parts whose gears take their teeth from a parameter now.
    parts: BTreeMap<String, Value>,
}

/// What a call comes to.
struct Done {
    change: ChangeSet,
    model: ProjectState,
    /// The parameters it writes, the distance first.
    names: Vec<String>,
    parts: Vec<String>,
}

impl<'m> Drafts<'m> {
    fn new(input: &'m GearMeshInput, model: &'m ProjectState) -> Self {
        Self {
            name: input.name.as_str(),
            pair: [&input.pinion, &input.gear],
            model,
            set: Vec::new(),
            dropped: Vec::new(),
            parts: BTreeMap::new(),
        }
    }

    /// The teeth of a gear as the formulas write them. A plain number
    /// becomes the parameter `role`, in the gear as well.
    fn teeth(&mut self, role: &str, at: &GearAt, mate: &Mate) -> Result<String, ToolError> {
        let Count::Number(n) = &mate.graph.teeth else {
            return Ok(source(&mate.graph.teeth));
        };
        let name = self.put(role, &n.to_string())?;
        self.free_for(&name, *n, at)?;
        let part = at.part.as_str();
        let graph = match self.parts.entry(part.to_string()) {
            std::collections::btree_map::Entry::Occupied(held) => held.into_mut(),
            std::collections::btree_map::Entry::Vacant(free) => {
                free.insert(self.model.part(part).cloned().unwrap_or_default())
            }
        };
        let features = graph.get_mut("features").and_then(Value::as_array_mut);
        for feature in features.into_iter().flatten() {
            if feature["id"] == at.id.as_str() {
                feature["teeth"] = json!(name);
            }
        }
        Ok(name)
    }

    /// A parameter of the pair, `<name>_<role>`. One that this pair wrote
    /// before is written anew.
    fn put(&mut self, role: &str, source: &str) -> Result<String, ToolError> {
        let name = format!("{}_{role}", self.name);
        if self.model.params().source(&name).is_none() {
            check_new_name(&name).map_err(|why| invalid("name", why))?;
        } else if !self.wrote(&name) {
            return Err(invalid(
                "name",
                format!(
                    "there is a parameter {name:?} already, which is not of these two gears; give \
                     the pair another name"
                ),
            ));
        }
        self.set.push((name.clone(), source.to_string()));
        Ok(name)
    }

    /// Whether an earlier call wrote the parameter `name` for this pair. Its
    /// record says so (F-208), and names the two gears. A pair of which a
    /// gear is gone leaves its parameters to the next one, and a layout that
    /// has a pair of this name leaves its own to the first (F-413).
    fn wrote(&self, name: &str) -> bool {
        let Some(record) = self.model.intent(&intent_record(name)) else {
            return false;
        };
        if !record.text.contains(OF_A_PAIR) {
            let layout = self.model.layout();
            return ["pinion_teeth", "gear_teeth"]
                .iter()
                .all(|role| layout.counts_teeth(&format!("{}_{role}", self.name)));
        }
        let speaks_of = |part: &str, id: &str| {
            let gear = named(part, id);
            [" of ", " and "]
                .iter()
                .any(|before| record.text.contains(&format!("{before}{gear} (")))
        };
        !gears(self.model).any(|(part, gear)| {
            let id = gear["id"].as_str().unwrap_or_default();
            let of_the_call = self
                .pair
                .iter()
                .any(|at| at.part.as_str() == part && at.id.as_str() == id);
            !of_the_call && speaks_of(part, id)
        })
    }

    /// Refuses to give the teeth `name` another number while a gear beside
    /// the one `at` takes its own from it: that gear would change too.
    fn free_for(&self, name: &str, teeth: u32, at: &GearAt) -> Result<(), ToolError> {
        let held = self.model.params().source(name);
        if held.is_none_or(|held| held.trim() == teeth.to_string()) {
            return Ok(());
        }
        let reads = |gear: &Value| {
            let teeth = gear["teeth"].as_str().and_then(|it| expr::parse(it).ok());
            teeth.is_some_and(|teeth| teeth.names().contains(name))
        };
        let other = gears(self.model).find(|(part, gear)| {
            (*part, gear["id"].as_str()) != (at.part.as_str(), Some(at.id.as_str())) && reads(gear)
        });
        let Some((part, gear)) = other else {
            return Ok(());
        };
        let id = gear["id"].as_str().unwrap_or_default();
        Err(invalid(
            "name",
            format!(
                "{} takes its teeth from {name}, which would be {teeth} then; give the pair \
                 another name",
                named(part, id)
            ),
        ))
    }

    /// A call without a range of pinions: the ends of the slots that an
    /// earlier one wrote go, since they would keep the old pitch and play.
    fn without_slots(&mut self) -> Result<(), ToolError> {
        for role in ["centre_min", "centre_max"] {
            let name = format!("{}_{role}", self.name);
            if self.model.params().source(&name).is_none() || !self.wrote(&name) {
                continue;
            }
            if let Some(user) = users(self.model, &name).named().first() {
                return Err(invalid(
                    "pinion_teeth",
                    format!(
                        "{name} is in use by {user}: name the pinions that the slots have to take"
                    ),
                ));
            }
            self.dropped.push(name);
        }
        Ok(())
    }

    /// The change and the model after it, with each parameter's record of
    /// what it is (F-207, F-208).
    fn done(
        self,
        input: &GearMeshInput,
        ctx: &Context,
        pinion: &GearSpec,
        gear: &GearSpec,
        backlash_mm: f64,
    ) -> Result<Done, ToolError> {
        let pair = format!(
            "{} ({}{OF_A_PAIR}{} ({} teeth), {}",
            named(input.pinion.part.as_str(), input.pinion.id.as_str()),
            pinion.teeth,
            named(input.gear.part.as_str(), input.gear.id.as_str()),
            gear.teeth,
            gear::pitch_name(pinion.module_mm)
        );
        let play = rounded(backlash_mm, 1e3);
        let mut change = ChangeSet::default();
        let mut names = Vec::new();
        for (name, source) in &self.set {
            let role = name.strip_prefix(self.name).unwrap_or_default();
            let what = match role {
                "_centre" => {
                    format!("The distance between the axes of {pair}, with {play} mm of play")
                }
                "_centre_min" => format!(
                    "Where the slot for the pinion of {pair} starts: the smallest pinion, without play"
                ),
                "_centre_max" => format!(
                    "Where the slot for the pinion of {pair} ends: the largest pinion, with twice the play"
                ),
                "_turn" => format!(
                    "How far the second gear is turned so its teeth stand in the gaps of the first: {pair}"
                ),
                "_pinion_teeth" => format!("The teeth of the pinion of {pair}"),
                _ => format!("The teeth of the gear of {pair}"),
            };
            let text = match &input.intent {
                Some(why) if role == "_centre" => {
                    format!("{}. {what}", why.as_str().trim_end_matches('.'))
                }
                _ => what,
            };
            change = change.set_parameter(name, source).add_intent(
                &intent_record(name),
                Intent {
                    part: None,
                    feature: None,
                    text,
                    author: author(ctx.actor),
                    // The command path stamps the time (NF-09).
                    at: String::new(),
                },
            );
            names.push(name.clone());
        }
        for name in &self.dropped {
            change = change.remove_parameter(name);
            change.intents.insert(intent_record(name), None);
        }
        let first = |name: &String| !name.ends_with("_centre");
        names.sort_by_key(first);
        let parts = self.parts.keys().cloned().collect();
        for (part, graph) in self.parts {
            change = change.set_part(&part, graph);
        }
        let mut model = self.model.clone();
        model
            .apply(&change)
            .map_err(|e| invalid("name", e.to_string()))?;
        let values = model.params().evaluate();
        for name in &names {
            if let Some(err) = values.errors.get(name) {
                return Err(invalid("name", format!("{name} would fail: {err}")));
            }
        }
        Ok(Done {
            change,
            model,
            names,
            parts,
        })
    }
}
