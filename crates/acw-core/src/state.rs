//! The project state the core holds in memory, and the change sets that
//! change it (architecture, "Data and storage", "Layers").
//!
//! A [`ChangeSet`] says what each touched item becomes: a parameter's
//! expression, a part's feature graph, an intent record, a manufacturing
//! target, a bought component, a print record, an element of the skeleton,
//! an interface, a placement, a moving joint, a file brought in, a
//! blueprint, or nothing when it goes away.
//! The project plan is one item, replaced whole, and so are the user's
//! decisions, the prices of the shopping list, the build plates, the variants
//! and the layout the project started from. Applying a change set returns its exact inverse, so undo
//! restores the state before it, item by item (F-105).
//!
//! The core keeps a manufacturing target as `targets.lock` holds it: a
//! name and the values it pins (F-800, AD-13). What the values mean is
//! `acw-print`'s to say. A bought component is kept the same way, as
//! `components.lock` holds it: its library id and its whole spec, which
//! `acw-rules` reads (F-402).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::assembly::Placement;
use crate::blueprint::Blueprint;
use crate::cables::Cable;
use crate::decisions::{self, Decision};
use crate::error::Error;
use crate::interface::Interface;
use crate::layout::Layout;
use crate::memo::Builds;
use crate::mirrored;
use crate::motion::MovingJoint;
use crate::names::is_identifier;
use crate::params::ParameterSet;
use crate::pieces;
use crate::plates::Plates;
use crate::prices::Prices;
use crate::prints::PrintRecord;
use crate::project_plan::ProjectPlan;
use crate::reference::{ReferenceFile, SCALES};
use crate::resolution::Resolution;
use crate::skeleton::Element;
use crate::variants::Variants;

/// Who wrote an intent record (D-09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    User,
    Ai,
}

/// Why a feature exists or a decision was taken (F-207, D-09).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    pub text: String,
    pub author: Author,
    /// When it was written, as RFC 3339. The caller stamps it; nothing in a
    /// rebuild reads it (NF-09).
    pub at: String,
}

/// What a set of edits makes of each item it touches. `None` removes the
/// item. Maps keep their keys sorted, so the same edits always give the
/// same change set and the same journal entry (NF-09).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChangeSet {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parameters: BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, Option<Value>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub intents: BTreeMap<String, Option<Intent>>,
    /// The targets of `targets.lock`, by name, with every value they pin.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub targets: BTreeMap<String, Option<Value>>,
    /// The project's default target, when the change sets it: the target's
    /// name, or `Some(None)` to leave the project without one (F-800).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub default_target: Option<Option<String>>,
    /// The components of `components.lock`, by their library ids, each with
    /// its whole spec (F-402).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, Option<Value>>,
    /// The print records of `prints.jsonl`, by id (F-903).
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        with = "print_ids"
    )]
    pub prints: BTreeMap<u64, Option<PrintRecord>>,
    /// The elements of `skeleton.json`, by name (F-117).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skeleton: BTreeMap<String, Option<Element>>,
    /// The interfaces of `interfaces.json`, by name (F-118).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub interfaces: BTreeMap<String, Option<Interface>>,
    /// The placements of `assembly.json`, by id (F-111).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub placements: BTreeMap<String, Option<Placement>>,
    /// The moving joints of `assembly.json`, by name (F-111).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub joints: BTreeMap<String, Option<MovingJoint>>,
    /// The cables of `assembly.json`, by name (F-406).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cables: BTreeMap<String, Option<Cable>>,
    /// The air the user wants between the placed parts, in mm, when the
    /// change sets it: `Some(None)` to ask for none (F-112).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub clearance_mm: Option<Option<f64>>,
    /// The project plan of `plan.json`, whole, when the change sets it
    /// (F-901). An empty one takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<ProjectPlan>,
    /// How large the project's reference and body geometry is beside the
    /// real thing, when the change sets it: 1/7 for a 1:7 car (F-103).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// How fine the project's 3MF and STL exports are, when the change sets
    /// it (F-702).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_resolution: Option<Resolution>,
    /// The files of `references.lock`, by their names in `references/`
    /// (F-700, F-709).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub references: BTreeMap<String, Option<ReferenceFile>>,
    /// The blueprints of `blueprints.json`, by id (F-704).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blueprints: BTreeMap<String, Option<Blueprint>>,
    /// The decisions of `decisions.json`, all of them, when the change sets
    /// them (F-212). An empty list takes them away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decisions: Option<Vec<Decision>>,
    /// The prices of `prices.json`, whole, when the change sets them (F-409).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prices: Option<Prices>,
    /// The build plates of `plates.json`, all of them, when the change sets
    /// them (F-511). An empty list takes them away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plates: Option<Plates>,
    /// The variants of `variants.json` and which one is open, when the
    /// change sets them (F-114).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variants: Option<Variants>,
    /// The layout of `layout.json`, whole, when the change sets it (F-413).
    /// An empty one takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
}

/// Print record ids as the keys of a JSON object. They are written as
/// strings and read back from strings, since the journal reads a change set
/// through a flattened line, and serde reads no number key that way.
mod print_ids {
    use std::collections::BTreeMap;

    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    use crate::prints::PrintRecord;

    pub fn serialize<S: Serializer>(
        prints: &BTreeMap<u64, Option<PrintRecord>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(prints.iter().map(|(id, record)| (id.to_string(), record)))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<u64, Option<PrintRecord>>, D::Error> {
        BTreeMap::<String, Option<PrintRecord>>::deserialize(deserializer)?
            .into_iter()
            .map(|(id, record)| match id.parse::<u64>() {
                Ok(n) if n.to_string() == id => Ok((n, record)),
                _ => Err(D::Error::custom(format!(
                    "{id:?} is not a print record id: a whole number"
                ))),
            })
            .collect()
    }
}

/// Reads a field that is there, so a `null` stays apart from a field the
/// change set leaves out.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty()
            && self.parts.is_empty()
            && self.intents.is_empty()
            && self.targets.is_empty()
            && self.default_target.is_none()
            && self.components.is_empty()
            && self.prints.is_empty()
            && self.skeleton.is_empty()
            && self.interfaces.is_empty()
            && self.placements.is_empty()
            && self.joints.is_empty()
            && self.cables.is_empty()
            && self.clearance_mm.is_none()
            && self.plan.is_none()
            && self.scale.is_none()
            && self.export_resolution.is_none()
            && self.references.is_empty()
            && self.blueprints.is_empty()
            && self.decisions.is_none()
            && self.prices.is_none()
            && self.plates.is_none()
            && self.variants.is_none()
            && self.layout.is_none()
    }

    pub fn set_parameter(mut self, name: &str, expression: &str) -> Self {
        self.parameters
            .insert(name.to_string(), Some(expression.to_string()));
        self
    }

    pub fn remove_parameter(mut self, name: &str) -> Self {
        self.parameters.insert(name.to_string(), None);
        self
    }

    pub fn set_part(mut self, id: &str, graph: Value) -> Self {
        self.parts.insert(id.to_string(), Some(graph));
        self
    }

    pub fn remove_part(mut self, id: &str) -> Self {
        self.parts.insert(id.to_string(), None);
        self
    }

    pub fn add_intent(mut self, id: &str, intent: Intent) -> Self {
        self.intents.insert(id.to_string(), Some(intent));
        self
    }

    pub fn set_target(mut self, name: &str, target: Value) -> Self {
        self.targets.insert(name.to_string(), Some(target));
        self
    }

    pub fn remove_target(mut self, name: &str) -> Self {
        self.targets.insert(name.to_string(), None);
        self
    }

    /// Pin the component `id` with its whole spec (F-402).
    pub fn set_component(mut self, id: &str, spec: Value) -> Self {
        self.components.insert(id.to_string(), Some(spec));
        self
    }

    pub fn remove_component(mut self, id: &str) -> Self {
        self.components.insert(id.to_string(), None);
        self
    }

    /// Record a print under `id` (F-903).
    pub fn add_print(mut self, id: u64, record: PrintRecord) -> Self {
        self.prints.insert(id, Some(record));
        self
    }

    /// Make `name` the project's default target, or leave the project
    /// without one.
    pub fn set_default_target(mut self, name: Option<&str>) -> Self {
        self.default_target = Some(name.map(str::to_string));
        self
    }

    pub fn set_element(mut self, name: &str, element: Element) -> Self {
        self.skeleton.insert(name.to_string(), Some(element));
        self
    }

    pub fn remove_element(mut self, name: &str) -> Self {
        self.skeleton.insert(name.to_string(), None);
        self
    }

    pub fn set_interface(mut self, name: &str, interface: Interface) -> Self {
        self.interfaces.insert(name.to_string(), Some(interface));
        self
    }

    pub fn remove_interface(mut self, name: &str) -> Self {
        self.interfaces.insert(name.to_string(), None);
        self
    }

    pub fn set_placement(mut self, id: &str, placement: Placement) -> Self {
        self.placements.insert(id.to_string(), Some(placement));
        self
    }

    pub fn remove_placement(mut self, id: &str) -> Self {
        self.placements.insert(id.to_string(), None);
        self
    }

    pub fn set_joint(mut self, name: &str, joint: MovingJoint) -> Self {
        self.joints.insert(name.to_string(), Some(joint));
        self
    }

    pub fn remove_joint(mut self, name: &str) -> Self {
        self.joints.insert(name.to_string(), None);
        self
    }

    pub fn set_cable(mut self, name: &str, cable: Cable) -> Self {
        self.cables.insert(name.to_string(), Some(cable));
        self
    }

    pub fn remove_cable(mut self, name: &str) -> Self {
        self.cables.insert(name.to_string(), None);
        self
    }

    /// Ask for this much air between the placed parts (F-112), or for none.
    pub fn set_clearance(mut self, mm: Option<f64>) -> Self {
        self.clearance_mm = Some(mm);
        self
    }

    /// Make `prices` the project's prices (F-409).
    pub fn set_prices(mut self, prices: Prices) -> Self {
        self.prices = Some(prices);
        self
    }

    /// Lay the parts out on these build plates (F-511).
    pub fn set_plates(mut self, plates: Plates) -> Self {
        self.plates = Some(plates);
        self
    }

    /// Make `variants` the project's variants (F-114).
    pub fn set_variants(mut self, variants: Variants) -> Self {
        self.variants = Some(variants);
        self
    }

    /// Make `layout` the one the project started from (F-413).
    pub fn set_layout(mut self, layout: Layout) -> Self {
        self.layout = Some(layout);
        self
    }

    /// Make `plan` the project's plan (F-901).
    pub fn set_plan(mut self, plan: ProjectPlan) -> Self {
        self.plan = Some(plan);
        self
    }

    /// Make the project's reference and body geometry this large beside the
    /// real thing (F-103).
    pub fn set_scale(mut self, scale: f64) -> Self {
        self.scale = Some(scale);
        self
    }

    /// Make the project's 3MF and STL exports this fine (F-702).
    pub fn set_export_resolution(mut self, resolution: Resolution) -> Self {
        self.export_resolution = Some(resolution);
        self
    }

    /// Keep what is known of the file `file` in `references/` (F-709).
    pub fn set_reference(mut self, file: &str, record: ReferenceFile) -> Self {
        self.references.insert(file.to_string(), Some(record));
        self
    }

    pub fn remove_reference(mut self, file: &str) -> Self {
        self.references.insert(file.to_string(), None);
        self
    }

    pub fn set_blueprint(mut self, id: &str, blueprint: Blueprint) -> Self {
        self.blueprints.insert(id.to_string(), Some(blueprint));
        self
    }

    pub fn remove_blueprint(mut self, id: &str) -> Self {
        self.blueprints.insert(id.to_string(), None);
        self
    }

    /// Make `decisions` what the user decided for the project (F-212).
    pub fn set_decisions(mut self, decisions: Vec<Decision>) -> Self {
        self.decisions = Some(decisions);
        self
    }

    /// `later` applied after `self`, as one change set: for each item, the
    /// last word wins.
    pub fn then(mut self, later: &ChangeSet) -> Self {
        for (k, v) in &later.parameters {
            self.parameters.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.parts {
            self.parts.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.intents {
            self.intents.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.targets {
            self.targets.insert(k.clone(), v.clone());
        }
        if later.default_target.is_some() {
            self.default_target.clone_from(&later.default_target);
        }
        for (k, v) in &later.components {
            self.components.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.prints {
            self.prints.insert(*k, v.clone());
        }
        for (k, v) in &later.skeleton {
            self.skeleton.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.interfaces {
            self.interfaces.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.placements {
            self.placements.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.joints {
            self.joints.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.cables {
            self.cables.insert(k.clone(), v.clone());
        }
        if later.clearance_mm.is_some() {
            self.clearance_mm = later.clearance_mm;
        }
        if later.plan.is_some() {
            self.plan.clone_from(&later.plan);
        }
        if later.scale.is_some() {
            self.scale = later.scale;
        }
        if later.export_resolution.is_some() {
            self.export_resolution = later.export_resolution;
        }
        for (k, v) in &later.references {
            self.references.insert(k.clone(), v.clone());
        }
        for (k, v) in &later.blueprints {
            self.blueprints.insert(k.clone(), v.clone());
        }
        if later.decisions.is_some() {
            self.decisions.clone_from(&later.decisions);
        }
        if later.prices.is_some() {
            self.prices.clone_from(&later.prices);
        }
        if later.plates.is_some() {
            self.plates.clone_from(&later.plates);
        }
        if later.variants.is_some() {
            self.variants.clone_from(&later.variants);
        }
        if later.layout.is_some() {
            self.layout.clone_from(&later.layout);
        }
        self
    }
}

/// The project as the core holds it: one copy, changed only through
/// transactions.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProjectState {
    params: ParameterSet,
    parts: BTreeMap<String, Arc<Value>>,
    intents: BTreeMap<String, Intent>,
    targets: BTreeMap<String, Arc<Value>>,
    default_target: Option<String>,
    components: BTreeMap<String, Value>,
    prints: BTreeMap<u64, PrintRecord>,
    skeleton: BTreeMap<String, Element>,
    interfaces: BTreeMap<String, Interface>,
    placements: BTreeMap<String, Placement>,
    joints: BTreeMap<String, MovingJoint>,
    cables: BTreeMap<String, Cable>,
    clearance_mm: Option<f64>,
    plan: ProjectPlan,
    /// None for a project as large as the real thing.
    scale: Option<f64>,
    export_resolution: Resolution,
    references: BTreeMap<String, ReferenceFile>,
    blueprints: BTreeMap<String, Blueprint>,
    decisions: Vec<Decision>,
    prices: Prices,
    plates: Plates,
    variants: Variants,
    layout: Layout,
    /// What the parts are built from, as far as it was worked out.
    builds: Builds,
}

impl ProjectState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn params(&self) -> &ParameterSet {
        &self.params
    }

    pub fn part(&self, id: &str) -> Option<&Value> {
        self.parts.get(id).map(Arc::as_ref)
    }

    pub(crate) fn builds(&self) -> &Builds {
        &self.builds
    }

    pub fn part_ids(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    pub fn intent(&self, id: &str) -> Option<&Intent> {
        self.intents.get(id)
    }

    pub fn intents(&self) -> impl Iterator<Item = (&str, &Intent)> {
        self.intents.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// A manufacturing target of `targets.lock`: the values it pins.
    pub fn target(&self, name: &str) -> Option<&Value> {
        self.target_held(name).map(Arc::as_ref)
    }

    /// As [`ProjectState::target`]. The states of a session share it until a
    /// change sets the target, so what was read from it stands as long.
    pub fn target_held(&self, name: &str) -> Option<&Arc<Value>> {
        self.targets.get(name)
    }

    pub fn targets(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.targets.iter().map(|(k, v)| (k.as_str(), v.as_ref()))
    }

    /// A component of `components.lock`: the spec it pins (F-402).
    pub fn component(&self, id: &str) -> Option<&Value> {
        self.components.get(id)
    }

    /// Every component of `components.lock`, by its library id.
    pub fn components(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.components.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// The name of the target every part builds with that names none of
    /// its own (F-800).
    pub fn default_target(&self) -> Option<&str> {
        self.default_target.as_deref()
    }

    /// The name of the target a part's feature graph names in place of
    /// the project's default (Appendix B, section 2).
    pub fn own_target(&self, part: &str) -> Option<&str> {
        self.parts.get(part)?.get("target")?.as_str()
    }

    /// The name of the target a part is made for: its own, or else the
    /// project's default. A mirrored part that names none is made for its
    /// original's, so that both have one fit ([`crate::mirrored`]), and a piece
    /// for the whole part's ([`crate::pieces`]). `None` for
    /// a part the project does not have, and while neither names one. The name
    /// may be missing from `targets.lock`, as after a hand edit of the files.
    pub fn target_of(&self, part: &str) -> Option<&str> {
        self.parts.get(part)?;
        std::iter::successors(Some(part), |part| pieces::follows(self, part))
            // A file may say that two parts follow each other.
            .take(3)
            .find_map(|part| self.own_target(part))
            .or(self.default_target())
    }

    /// Whether the user said that `part` is bought, such as a steel rod that
    /// was drawn to stand in the project (Appendix B, section 2; F-404).
    /// Nobody prints it. What follows another part, as a mirror image does, is
    /// bought when that one is, until its own file says otherwise. What is cut
    /// into pieces is printed, whatever it follows, and so are its pieces.
    ///
    /// A component that stands by itself is bought too and needs no such word:
    /// [`crate::carried`].
    pub fn is_bought(&self, part: &str) -> bool {
        std::iter::successors(Some(part), |part| pieces::follows(self, part))
            .take(3)
            .find_map(|part| match pieces::is_split(self, part) {
                true => Some(false),
                false => self.parts.get(part)?.get("bought")?.as_bool(),
            })
            .unwrap_or(false)
    }

    /// Whether the user said that `part` prints with supports (Appendix B,
    /// section 2; F-900). What follows another part, as a mirror image or a
    /// piece does, prints with them when that one does, until its own file says
    /// otherwise.
    pub fn prints_with_supports(&self, part: &str) -> bool {
        std::iter::successors(Some(part), |part| pieces::follows(self, part))
            // A piece of a mirror image is two away from the original.
            .take(3)
            .find_map(|part| self.parts.get(part)?.get("supports")?.as_bool())
            .unwrap_or(false)
    }

    /// This model with each part made for what `other` makes it for, so the
    /// two differ in nothing a target decides (F-805). A part `other` does
    /// not have keeps the target it names.
    pub fn with_targets_of(&self, other: &Self) -> Self {
        let mut state = self.clone();
        state.targets.clone_from(&other.targets);
        state.default_target.clone_from(&other.default_target);
        state.builds.clear();
        for (id, graph) in &mut state.parts {
            let Some(theirs) = other.parts.get(id) else {
                continue;
            };
            if theirs.get("target") == graph.get("target") {
                continue;
            }
            if let Some(graph) = Arc::make_mut(graph).as_object_mut() {
                match theirs.get("target") {
                    Some(target) => graph.insert("target".to_string(), target.clone()),
                    None => graph.remove("target"),
                };
            }
        }
        state
    }

    /// A print record of `prints.jsonl` (F-903).
    pub fn print(&self, id: u64) -> Option<&PrintRecord> {
        self.prints.get(&id)
    }

    /// Every print record, by id, oldest first.
    pub fn prints(&self) -> impl Iterator<Item = (u64, &PrintRecord)> {
        self.prints.iter().map(|(id, record)| (*id, record))
    }

    /// The print records of one part, oldest first. A part that is gone
    /// keeps its records.
    pub fn prints_of<'a>(&'a self, part: &str) -> impl Iterator<Item = (u64, &'a PrintRecord)> {
        self.prints().filter(move |(_, record)| record.part == part)
    }

    /// An element of the skeleton, by name (F-117).
    pub fn skeleton_element(&self, name: &str) -> Option<&Element> {
        self.skeleton.get(name)
    }

    /// Every element of the skeleton, by name.
    pub fn skeleton(&self) -> impl Iterator<Item = (&str, &Element)> {
        self.skeleton.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// An interface, by name (F-118).
    pub fn interface(&self, name: &str) -> Option<&Interface> {
        self.interfaces.get(name)
    }

    /// Every interface, by name.
    pub fn interfaces(&self) -> impl Iterator<Item = (&str, &Interface)> {
        self.interfaces.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// A placement of a part, by its id (F-111).
    pub fn placement(&self, id: &str) -> Option<&Placement> {
        self.placements.get(id)
    }

    /// Every placement, by id.
    pub fn placements(&self) -> impl Iterator<Item = (&str, &Placement)> {
        self.placements.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// A moving joint, by its name (F-111).
    pub fn joint(&self, name: &str) -> Option<&MovingJoint> {
        self.joints.get(name)
    }

    /// Every moving joint, by name.
    pub fn joints(&self) -> impl Iterator<Item = (&str, &MovingJoint)> {
        self.joints.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// A cable, by its name (F-406).
    pub fn cable(&self, name: &str) -> Option<&Cable> {
        self.cables.get(name)
    }

    /// Every cable, by name.
    pub fn cables(&self) -> impl Iterator<Item = (&str, &Cable)> {
        self.cables.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// The air the user wants between the placed parts, in mm: nearer than
    /// that is a finding of the collision check (F-112). None asks only that
    /// no two parts overlap.
    pub fn clearance_mm(&self) -> Option<f64> {
        self.clearance_mm
    }

    /// What lies on which build plate (F-511).
    pub fn plates(&self) -> &Plates {
        &self.plates
    }

    /// The project's variants, and which one is open (F-114).
    pub fn variants(&self) -> &Variants {
        &self.variants
    }

    /// The layout the project started from: its slots and its rules (F-413).
    /// A project that started without one has an empty one.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Takes over the records of `other`: what the user did, wants and
    /// knows, which is none of a design ([`crate::variants`]).
    pub(crate) fn take_records_of(&mut self, other: &Self) {
        self.prints.clone_from(&other.prints);
        self.plan.clone_from(&other.plan);
        self.decisions.clone_from(&other.decisions);
        self.prices.clone_from(&other.prices);
        self.variants.clone_from(&other.variants);
    }

    /// What the user noted about prices and suppliers (F-409).
    pub fn prices(&self) -> &Prices {
        &self.prices
    }

    /// The project plan (F-901). A project without one has an empty plan.
    pub fn plan(&self) -> &ProjectPlan {
        &self.plan
    }

    /// How large the project's reference and body geometry is beside the
    /// real thing (F-103): 1 unless the user set it.
    pub fn scale(&self) -> f64 {
        self.scale.unwrap_or(1.0)
    }

    /// How many times larger the real thing is (F-103): the 7 of 1:7. It is
    /// what `scale` is worth in an expression ([`crate::params::SCALE`]).
    pub fn one_to(&self) -> f64 {
        crate::reference::one_to(self.scale())
    }

    /// How fine the project's 3MF and STL exports are (F-702): at the finest
    /// unless the user picked another. No part's version holds it (AD-14).
    pub fn export_resolution(&self) -> Resolution {
        self.export_resolution
    }

    /// What `references.lock` holds of the file `file` (F-709).
    pub fn reference(&self, file: &str) -> Option<&ReferenceFile> {
        self.references.get(file)
    }

    /// Every file of `references.lock`, by its name in `references/`.
    pub fn references(&self) -> impl Iterator<Item = (&str, &ReferenceFile)> {
        self.references.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn blueprint(&self, id: &str) -> Option<&Blueprint> {
        self.blueprints.get(id)
    }

    /// Every blueprint, by id (F-704).
    pub fn blueprints(&self) -> impl Iterator<Item = (&str, &Blueprint)> {
        self.blueprints.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// What the user decided for the whole project, oldest first (F-212).
    /// The files say nothing of who decided it (NF-12).
    pub fn decisions(&self) -> &[Decision] {
        &self.decisions
    }

    /// Lets go of the builds `change` can alter. A build reads the part's own
    /// graph and records, and of the rest what `rebuild::part_build` reads:
    /// whoever adds a field to a change set says here whether it does.
    fn forget_builds(&mut self, change: &ChangeSet) {
        let ChangeSet {
            parameters,
            parts,
            intents,
            targets,
            default_target,
            components,
            scale,
            references,
            skeleton,
            interfaces,
            placements,
            joints: _,
            cables: _,
            prints: _,
            clearance_mm: _,
            plan: _,
            export_resolution: _,
            blueprints: _,
            decisions: _,
            prices: _,
            plates: _,
            variants: _,
            layout: _,
        } = change;
        if !parameters.is_empty()
            || !targets.is_empty()
            || default_target.is_some()
            || !components.is_empty()
            || scale.is_some()
            || !references.is_empty()
        {
            self.builds.clear();
        }
        if !skeleton.is_empty() || !interfaces.is_empty() || !placements.is_empty() {
            self.builds.forget_meeting();
        }
        for part in parts.keys() {
            self.builds.forget(part);
            // An image is made for its original's target, and a piece for the
            // whole part's.
            let images = mirrored::following(self, part);
            let mut following: Vec<String> = images.map(str::to_string).collect();
            let wholes = [part.as_str()].into_iter();
            let wholes = wholes.chain(following.iter().map(String::as_str));
            let cut: Vec<String> = wholes
                .flat_map(|whole| pieces::of(self, whole))
                .map(str::to_string)
                .collect();
            following.extend(cut);
            for one in following {
                self.builds.forget(&one);
            }
        }
        for (intent, record) in intents {
            if record.is_none() {
                self.builds.forget_intent(intent);
            }
        }
    }

    /// Apply a change set and return its inverse. Items already as the
    /// change set says are left out of the inverse, so a change that
    /// changes nothing has an empty inverse. Nothing is applied when an
    /// item is refused, such as a parameter whose expression does not
    /// parse.
    ///
    /// A part that is the mirror image of another one is made anew from it,
    /// so the inverse holds that part too ([`crate::mirrored`]). So are the
    /// pieces of a part that is printed in pieces ([`crate::pieces`]).
    pub fn apply(&mut self, change: &ChangeSet) -> Result<ChangeSet, Error> {
        // An image may be printed in pieces, so its pieces come after it.
        let change = &*pieces::followed(self, mirrored::followed(self, change)?)?;
        // Check everything first, so a refusal leaves the state untouched.
        let mut params = self.params.clone();
        let mut inverse = ChangeSet::default();
        for (name, source) in &change.parameters {
            let before = params.source(name).map(str::to_string);
            if before.as_deref() == source.as_deref() {
                continue;
            }
            match source {
                Some(source) => params.set(name, source)?,
                None => {
                    params.remove(name);
                }
            }
            inverse.parameters.insert(name.clone(), before);
        }
        for (id, graph) in &change.parts {
            // A feature graph is an object (Appendix B). Null would read
            // back from the journal as "remove" (NF-08).
            if let Some(graph) = graph
                && !graph.is_object()
            {
                return Err(Error::BadPart {
                    id: id.clone(),
                    reason: "a part's feature graph is a JSON object",
                });
            }
            let before = self.part(id);
            // Every save would stop at a new part whose file cannot be
            // written (NF-08).
            if before.is_none()
                && graph.is_some()
                && let Some(reason) = crate::names::part_id_problem(id)
            {
                return Err(Error::BadPart {
                    id: id.clone(),
                    reason,
                });
            }
            if before != graph.as_ref() {
                inverse.parts.insert(id.clone(), before.cloned());
            }
        }
        for (id, intent) in &change.intents {
            let before = self.intents.get(id).cloned();
            if before.as_ref() != intent.as_ref() {
                inverse.intents.insert(id.clone(), before);
            }
        }
        for (name, target) in &change.targets {
            check_target_name(name)?;
            // As for a part, null would read back from the journal as
            // "remove" (NF-08).
            if let Some(target) = target
                && !target.is_object()
            {
                return Err(Error::BadTarget {
                    name: name.clone(),
                    reason: "a manufacturing target is a JSON object",
                });
            }
            let before = self.target(name);
            if before != target.as_ref() {
                inverse.targets.insert(name.clone(), before.cloned());
            }
        }
        if let Some(name) = &change.default_target {
            if let Some(name) = name {
                check_target_name(name)?;
            }
            if *name != self.default_target {
                inverse.default_target = Some(self.default_target.clone());
            }
        }
        for (id, spec) in &change.components {
            if !is_component_id(id) {
                return Err(Error::BadComponent {
                    id: id.clone(),
                    reason: "a component's id is lower-case words joined by hyphens",
                });
            }
            // As for a part, null would read back from the journal as
            // "remove" (NF-08).
            if let Some(spec) = spec
                && !spec.is_object()
            {
                return Err(Error::BadComponent {
                    id: id.clone(),
                    reason: "a component's spec is a JSON object",
                });
            }
            let before = self.components.get(id).cloned();
            if before.as_ref() != spec.as_ref() {
                inverse.components.insert(id.clone(), before);
            }
        }
        for (id, record) in &change.prints {
            if !crate::prints::is_id(*id) {
                return Err(Error::BadPrint {
                    id: *id,
                    reason: "its id is not a whole number from 1 to 2^53 - 1",
                });
            }
            if let Some(reason) = record.as_ref().and_then(PrintRecord::problem) {
                return Err(Error::BadPrint { id: *id, reason });
            }
            let before = self.prints.get(id).cloned();
            if before.as_ref() != record.as_ref() {
                inverse.prints.insert(*id, before);
            }
        }
        for (name, element) in &change.skeleton {
            if !is_identifier(name) {
                return Err(Error::BadElement {
                    name: name.clone(),
                    reason: NOT_AN_ID,
                });
            }
            let before = self.skeleton.get(name).cloned();
            if before.as_ref() != element.as_ref() {
                inverse.skeleton.insert(name.clone(), before);
            }
        }
        for (name, interface) in &change.interfaces {
            let reason = if is_identifier(name) {
                interface.as_ref().and_then(Interface::problem)
            } else {
                Some(NOT_AN_ID.into())
            };
            if let Some(reason) = reason {
                return Err(Error::BadInterface {
                    name: name.clone(),
                    reason,
                });
            }
            let before = self.interfaces.get(name).cloned();
            if before.as_ref() != interface.as_ref() {
                inverse.interfaces.insert(name.clone(), before);
            }
        }
        for (id, placement) in &change.placements {
            if !is_identifier(id) {
                return Err(Error::BadPlacement {
                    id: id.clone(),
                    reason: NOT_AN_ID,
                });
            }
            let before = self.placements.get(id).cloned();
            if before.as_ref() != placement.as_ref() {
                inverse.placements.insert(id.clone(), before);
            }
        }
        for (name, joint) in &change.joints {
            let reason = if is_identifier(name) {
                joint.as_ref().and_then(MovingJoint::problem)
            } else {
                Some(NOT_AN_ID)
            };
            if let Some(reason) = reason {
                return Err(Error::BadJoint {
                    name: name.clone(),
                    reason: reason.into(),
                });
            }
            let before = self.joints.get(name).cloned();
            if before.as_ref() != joint.as_ref() {
                inverse.joints.insert(name.clone(), before);
            }
        }
        for (name, cable) in &change.cables {
            let reason = if is_identifier(name) {
                cable.as_ref().and_then(Cable::problem)
            } else {
                Some(NOT_AN_ID)
            };
            if let Some(reason) = reason {
                return Err(Error::BadCable {
                    name: name.clone(),
                    reason: reason.into(),
                });
            }
            let before = self.cables.get(name).cloned();
            if before.as_ref() != cable.as_ref() {
                inverse.cables.insert(name.clone(), before);
            }
        }
        if let Some(clearance) = change.clearance_mm {
            if clearance.is_some_and(|mm| !(mm.is_finite() && mm > 0.0)) {
                return Err(Error::BadClearance);
            }
            if clearance != self.clearance_mm {
                inverse.clearance_mm = Some(self.clearance_mm);
            }
        }
        if let Some(plan) = &change.plan {
            if let Some(reason) = plan.problem() {
                return Err(Error::BadPlan { reason });
            }
            if *plan != self.plan {
                inverse.plan = Some(self.plan.clone());
            }
        }
        if let Some(scale) = change.scale {
            if !SCALES.contains(&scale) {
                return Err(Error::BadScale);
            }
            if scale != self.scale() {
                inverse.scale = Some(self.scale());
            }
        }
        if let Some(resolution) = change.export_resolution
            && resolution != self.export_resolution
        {
            inverse.export_resolution = Some(self.export_resolution);
        }
        for (file, record) in &change.references {
            if let Some(reason) = record.as_ref().and_then(|record| record.problem(file)) {
                return Err(Error::BadReference { reason });
            }
            let before = self.references.get(file).cloned();
            if before.as_ref() != record.as_ref() {
                inverse.references.insert(file.clone(), before);
            }
        }
        let pixels = |file: &str| match change.references.get(file) {
            Some(record) => record.as_ref()?.pixels,
            None => self.references.get(file)?.pixels,
        };
        for (id, blueprint) in &change.blueprints {
            let reason = if is_identifier(id) {
                blueprint.as_ref().and_then(|b| b.problem(pixels(&b.file)))
            } else {
                Some(NOT_AN_ID)
            };
            if let Some(reason) = reason {
                return Err(Error::BadBlueprint {
                    id: id.clone(),
                    reason,
                });
            }
            let before = self.blueprints.get(id).cloned();
            if before.as_ref() != blueprint.as_ref() {
                inverse.blueprints.insert(id.clone(), before);
            }
        }
        // An image a blueprint shows stays: without it, the project's files
        // could not be read again.
        for (id, blueprint) in &self.blueprints {
            if !change.blueprints.contains_key(id)
                && change.references.contains_key(&blueprint.file)
                && let Some(reason) = blueprint.problem(pixels(&blueprint.file))
            {
                return Err(Error::BadBlueprint {
                    id: id.clone(),
                    reason,
                });
            }
        }
        // F-212: tidy whichever way they come, also from a file somebody
        // wrote by hand, so that the same words are the same decision.
        let decisions: Option<Vec<Decision>> = match &change.decisions {
            None => None,
            Some(list) => {
                if let Some(reason) = decisions::problem(list) {
                    return Err(Error::BadDecisions { reason });
                }
                Some(list.iter().map(Decision::tidied).collect())
            }
        };
        if decisions.as_ref().is_some_and(|it| *it != self.decisions) {
            inverse.decisions = Some(self.decisions.clone());
        }
        if let Some(prices) = &change.prices {
            if let Some(reason) = prices.problem() {
                return Err(Error::BadPrices { reason });
            }
            if *prices != self.prices {
                inverse.prices = Some(self.prices.clone());
            }
        }
        if let Some(plates) = &change.plates {
            if let Some(reason) = plates.problem() {
                return Err(Error::BadPlates { reason });
            }
            if *plates != self.plates {
                inverse.plates = Some(self.plates.clone());
            }
        }
        if let Some(variants) = &change.variants {
            if let Some(reason) = variants.problem() {
                return Err(Error::BadVariants { reason });
            }
            if *variants != self.variants {
                inverse.variants = Some(self.variants.clone());
            }
        }
        if let Some(layout) = &change.layout {
            if let Some(reason) = layout.problem() {
                return Err(Error::BadLayout { reason });
            }
            if *layout != self.layout {
                inverse.layout = Some(self.layout.clone());
            }
        }
        self.forget_builds(change);
        self.params = params;
        for (id, graph) in &change.parts {
            match graph {
                Some(graph) => self.parts.insert(id.clone(), Arc::new(graph.clone())),
                None => self.parts.remove(id),
            };
        }
        for (id, intent) in &change.intents {
            match intent {
                Some(intent) => self.intents.insert(id.clone(), intent.clone()),
                None => self.intents.remove(id),
            };
        }
        for (name, target) in &change.targets {
            match target {
                Some(target) => self.targets.insert(name.clone(), Arc::new(target.clone())),
                None => self.targets.remove(name),
            };
        }
        if let Some(name) = &change.default_target {
            self.default_target.clone_from(name);
        }
        for (id, spec) in &change.components {
            match spec {
                Some(spec) => self.components.insert(id.clone(), spec.clone()),
                None => self.components.remove(id),
            };
        }
        for (id, record) in &change.prints {
            match record {
                Some(record) => self.prints.insert(*id, record.clone()),
                None => self.prints.remove(id),
            };
        }
        for (name, element) in &change.skeleton {
            match element {
                Some(element) => self.skeleton.insert(name.clone(), element.clone()),
                None => self.skeleton.remove(name),
            };
        }
        for (name, interface) in &change.interfaces {
            match interface {
                Some(interface) => self.interfaces.insert(name.clone(), interface.clone()),
                None => self.interfaces.remove(name),
            };
        }
        for (id, placement) in &change.placements {
            match placement {
                Some(placement) => self.placements.insert(id.clone(), placement.clone()),
                None => self.placements.remove(id),
            };
        }
        for (name, joint) in &change.joints {
            match joint {
                Some(joint) => self.joints.insert(name.clone(), joint.clone()),
                None => self.joints.remove(name),
            };
        }
        for (name, cable) in &change.cables {
            match cable {
                Some(cable) => self.cables.insert(name.clone(), cable.clone()),
                None => self.cables.remove(name),
            };
        }
        if let Some(clearance) = change.clearance_mm {
            self.clearance_mm = clearance;
        }
        if let Some(plan) = &change.plan {
            self.plan.clone_from(plan);
        }
        if let Some(scale) = change.scale {
            self.scale = (scale != 1.0).then_some(scale);
            self.params.set_one_to(self.one_to());
        }
        if let Some(resolution) = change.export_resolution {
            self.export_resolution = resolution;
        }
        for (file, record) in &change.references {
            match record {
                Some(record) => self.references.insert(file.clone(), record.clone()),
                None => self.references.remove(file),
            };
        }
        for (id, blueprint) in &change.blueprints {
            match blueprint {
                Some(blueprint) => self.blueprints.insert(id.clone(), blueprint.clone()),
                None => self.blueprints.remove(id),
            };
        }
        if let Some(decisions) = decisions {
            self.decisions = decisions;
        }
        if let Some(prices) = &change.prices {
            self.prices.clone_from(prices);
        }
        if let Some(plates) = &change.plates {
            self.plates.clone_from(plates);
        }
        if let Some(variants) = &change.variants {
            self.variants.clone_from(variants);
        }
        if let Some(layout) = &change.layout {
            self.layout.clone_from(layout);
        }
        Ok(inverse)
    }

    /// The change set that turns `self` into `after`, item by item: what a
    /// workspace's edits come to, once they are done.
    pub fn diff(&self, after: &ProjectState) -> ChangeSet {
        let mut change = ChangeSet::default();
        let names: std::collections::BTreeSet<&str> =
            self.params.names().chain(after.params.names()).collect();
        for name in names {
            let (a, b) = (self.params.source(name), after.params.source(name));
            if a != b {
                change
                    .parameters
                    .insert(name.to_string(), b.map(str::to_string));
            }
        }
        let own = |held: &Arc<Value>| Value::clone(held);
        diff_held(&self.parts, &after.parts, &mut change.parts, own);
        diff_maps(&self.intents, &after.intents, &mut change.intents);
        diff_held(&self.targets, &after.targets, &mut change.targets, own);
        if self.default_target != after.default_target {
            change.default_target = Some(after.default_target.clone());
        }
        diff_maps(&self.components, &after.components, &mut change.components);
        diff_maps(&self.prints, &after.prints, &mut change.prints);
        diff_maps(&self.skeleton, &after.skeleton, &mut change.skeleton);
        diff_maps(&self.interfaces, &after.interfaces, &mut change.interfaces);
        diff_maps(&self.placements, &after.placements, &mut change.placements);
        diff_maps(&self.joints, &after.joints, &mut change.joints);
        diff_maps(&self.cables, &after.cables, &mut change.cables);
        if self.clearance_mm != after.clearance_mm {
            change.clearance_mm = Some(after.clearance_mm);
        }
        if self.plan != after.plan {
            change.plan = Some(after.plan.clone());
        }
        if self.scale != after.scale {
            change.scale = Some(after.scale());
        }
        if self.export_resolution != after.export_resolution {
            change.export_resolution = Some(after.export_resolution);
        }
        diff_maps(&self.references, &after.references, &mut change.references);
        diff_maps(&self.blueprints, &after.blueprints, &mut change.blueprints);
        if self.decisions != after.decisions {
            change.decisions = Some(after.decisions.clone());
        }
        if self.prices != after.prices {
            change.prices = Some(after.prices.clone());
        }
        if self.plates != after.plates {
            change.plates = Some(after.plates.clone());
        }
        if self.variants != after.variants {
            change.variants = Some(after.variants.clone());
        }
        if self.layout != after.layout {
            change.layout = Some(after.layout.clone());
        }
        change
    }
}

/// Why a name of the skeleton, an interface, a placement or a blueprint is
/// refused.
const NOT_AN_ID: &str = "its name is a lower-case letter, then a-z, 0-9 or _";

/// Whether `id` can name a component: words of a-z and 0-9 joined by single
/// hyphens, as the library writes its ids (F-400).
fn is_component_id(id: &str) -> bool {
    id.split('-').all(|word| {
        !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    })
}

/// A target's name is an id, as a part's feature graph names it (Appendix
/// B, section 3).
fn check_target_name(name: &str) -> Result<(), Error> {
    if is_identifier(name) {
        Ok(())
    } else {
        Err(Error::BadTarget {
            name: name.to_string(),
            reason: "a target's name is a lower-case letter, then a-z, 0-9 or _",
        })
    }
}

fn diff_maps<K: Clone + Ord, T: Clone + PartialEq>(
    before: &BTreeMap<K, T>,
    after: &BTreeMap<K, T>,
    out: &mut BTreeMap<K, Option<T>>,
) {
    diff_held(before, after, out, T::clone);
}

/// As [`diff_maps`], for a state that holds an item in another way than a
/// change set: `item` makes the one of the other.
fn diff_held<K: Clone + Ord, T: PartialEq, I>(
    before: &BTreeMap<K, T>,
    after: &BTreeMap<K, T>,
    out: &mut BTreeMap<K, Option<I>>,
    item: impl Fn(&T) -> I,
) {
    for (k, b) in after {
        if before.get(k) != Some(b) {
            out.insert(k.clone(), Some(item(b)));
        }
    }
    for k in before.keys() {
        if !after.contains_key(k) {
            out.insert(k.clone(), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn intent(text: &str) -> Intent {
        Intent {
            part: Some("chassis".into()),
            feature: Some("floor".into()),
            text: text.into(),
            author: Author::Ai,
            at: "2026-12-17T10:00:00Z".into(),
        }
    }

    #[test]
    fn apply_returns_the_exact_inverse() {
        let mut state = ProjectState::new();
        state
            .apply(&ChangeSet::default().set_parameter("base_t", "4 mm"))
            .unwrap();
        let before = state.clone();
        let change = ChangeSet::default()
            .set_parameter("base_t", "7 mm")
            .set_parameter("axis_h", "base_t + 25 mm")
            .set_part("chassis", json!({"features": []}))
            .add_intent("i1", intent("Thicker base for the motor"));
        let inverse = state.apply(&change).unwrap();
        assert_eq!(inverse.parameters["base_t"].as_deref(), Some("4 mm"));
        assert_eq!(inverse.parameters["axis_h"], None);
        assert_eq!(inverse.parts["chassis"], None);
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
    }

    /// F-103: the scale is what `scale` is worth, goes back with the change
    /// and reads as it was typed.
    #[test]
    fn a_new_scale_moves_what_follows_it_and_one_undo_brings_it_back() {
        for one_to in [1.0, 7.0, 10.0, 1.5, 0.5, 24.0, 43.5, 1000.0, 0.01] {
            let mut state = ProjectState::new();
            let change = ChangeSet::default().set_scale(1.0 / one_to);
            state.apply(&change).unwrap();
            assert_eq!(state.one_to(), one_to);
            assert_eq!(state.params().evaluate().one_to(), one_to);
        }
        let written = [7.0, 1.0, 43.5, 0.5].map(crate::reference::ratio);
        assert_eq!(written, ["1:7", "1:1", "1:43.5", "2:1"]);
        let mut state = ProjectState::new();
        let start = ChangeSet::default()
            .set_scale(1.0 / 7.0)
            .set_parameter("wheelbase", "3402 mm / scale")
            .set_parameter("wall_t", "2 mm");
        state.apply(&start).unwrap();
        let mm = |state: &ProjectState, name: &str| {
            let values = state.params().evaluate();
            values.resolve(name, crate::Dimension::LENGTH).unwrap()
        };
        assert_eq!(mm(&state, "wheelbase"), 486.0);
        let before = state.clone();
        let smaller = ChangeSet::default().set_scale(1.0 / 8.0);
        let inverse = state.apply(&smaller).unwrap();
        assert_eq!(mm(&state, "wheelbase"), 425.25);
        assert_eq!(mm(&state, "wall_t"), 2.0);
        state.apply(&inverse).unwrap();
        assert_eq!(state, before);
        assert_eq!(mm(&state, "wheelbase"), 486.0);
    }

    /// A state keeps each part's build until a change alters what it was
    /// made of, and no longer (NF-03).
    #[test]
    fn a_change_lets_go_of_the_builds_it_can_alter_and_keeps_the_rest() {
        let plate = |part: &str| {
            json!({
                "schema_version": 1, "part": part, "bodies": ["main"],
                "features": [
                    {"id": "outline", "type": "sketch", "intent": part, "on": {"plane": "XY"},
                     "entities": [{"id": "r", "rect": {
                        "centre": ["0 mm", "0 mm"], "length": "length", "width": "20 mm"}}]},
                    {"id": "plate", "type": "extrude", "intent": part, "profile": "outline",
                     "distance": "3 mm", "operation": "new"}
                ]
            })
        };
        let mut state = ProjectState::new();
        let both = ChangeSet::default()
            .set_parameter("length", "40 mm")
            .set_part("lid", plate("lid"))
            .set_part("tray", plate("tray"))
            .add_intent("lid", intent("Covers the tray"))
            .add_intent("tray", intent("Holds the board"));
        state.apply(&both).unwrap();
        let build = |state: &ProjectState, part: &str| {
            crate::rebuild::part_build(state, part, &state.params().evaluate()).unwrap()
        };
        let builds = |state: &ProjectState| ["lid", "tray"].map(|part| build(state, part).unwrap());
        // Which of the two is still the one `state` has after `change`.
        let kept = |change: ChangeSet| {
            let before = builds(&state);
            let mut after = state.clone();
            after.apply(&change).unwrap();
            [0, 1].map(|i| Arc::ptr_eq(&before[i], &builds(&after)[i]))
        };
        let empty = ChangeSet::default;
        assert_eq!(kept(empty()), [true, true]);
        assert_eq!(kept(empty().set_clearance(Some(0.5))), [true, true]);
        assert_eq!(kept(empty().add_intent("why", intent("New"))), [true, true]);
        let mut thicker = plate("lid");
        thicker["features"][1]["distance"] = json!("4 mm");
        assert_eq!(kept(empty().set_part("lid", thicker)), [false, true]);
        for all in [
            empty().set_parameter("length", "50 mm"),
            empty().set_target("p1s_pla", json!({"plate": "textured_pei"})),
            empty().set_default_target(Some("p1s_pla")),
            empty().set_scale(0.5),
        ] {
            assert_eq!(kept(all.clone()), [false, false], "{all:?}");
        }
        let other = state.with_targets_of(&ProjectState::new());
        assert!(!Arc::ptr_eq(&builds(&state)[0], &builds(&other)[0]));

        // Where parts meet and stand counts for the parts that take their
        // outline from there.
        let mut meets = plate("lid");
        let entities = json!([{"id": "r", "outline": {"interface": "seat"}}]);
        meets["features"][0]["entities"] = entities;
        let read = |v: Value| serde_json::from_value::<Interface>(v).unwrap();
        let on = json!({"skeleton": "deck"});
        let seat = json!({"on": on, "outline": {"circle": {"d": "20 mm"}}});
        let place = |v: Value| serde_json::from_value::<Placement>(v).unwrap();
        let deck = |plane: &str| {
            serde_json::from_value::<Element>(json!({"kind": "plane", "plane": plane})).unwrap()
        };
        let mut joined = state.clone();
        let join = empty()
            .set_part("lid", meets)
            .set_element("deck", deck("XY"))
            .set_interface("seat", read(seat.clone()))
            .set_placement("lid", place(json!({"part": "lid", "on": on})));
        joined.apply(&join).unwrap();
        let before = builds(&joined);
        let mut moved = seat;
        moved["outline"]["circle"]["d"] = json!("24 mm");
        for change in [
            empty().set_interface("seat", read(moved)),
            empty().set_element("deck", deck("XZ")),
            empty().set_placement("tray", place(json!({"part": "tray", "on": on}))),
        ] {
            let mut after = joined.clone();
            after.apply(&change).unwrap();
            let same = [0, 1].map(|i| Arc::ptr_eq(&before[i], &builds(&after)[i]));
            assert_eq!(same, [false, true], "{change:?}");
        }

        // What the build says is that of the state it is asked of.
        let length = |state: &ProjectState| {
            build(state, "lid").unwrap().request["features"][0]["entities"][0].clone()
        };
        let before = length(&state);
        let mut longer = state.clone();
        longer
            .apply(&empty().set_parameter("length", "50 mm"))
            .unwrap();
        assert_ne!(length(&longer), before);
        assert_eq!(length(&state), before);
        // Values that are not the state's own neither use a build nor stay.
        let theirs = crate::rebuild::part_build(&state, "lid", &longer.params().evaluate());
        assert_ne!(*theirs.unwrap().unwrap(), *builds(&state)[0]);
        assert_eq!(length(&state), before);
        // A feature whose record is gone is refused, whatever was kept.
        let mut bare = state.clone();
        let mut unsaid = empty();
        unsaid.intents.insert("lid".into(), None);
        bare.apply(&unsaid).unwrap();
        let values = bare.params().evaluate();
        assert!(crate::rebuild::part_build(&bare, "lid", &values).is_err());
        assert!(Arc::ptr_eq(
            &build(&bare, "tray").unwrap(),
            &builds(&state)[1]
        ));
        // And a part that is gone has none.
        bare.apply(&empty().remove_part("tray")).unwrap();
        assert_eq!(build(&bare, "tray"), None);
    }

    #[test]
    fn a_change_of_the_layout_has_an_exact_inverse_and_journals_as_it_is() {
        let element = |v: Value| serde_json::from_value::<Element>(v).unwrap();
        let placement = |v: Value| serde_json::from_value::<Placement>(v).unwrap();
        let on = json!({"part": "wheel", "on": {"skeleton": "axle"}});
        let mut state = ProjectState::new();
        let first = ChangeSet::default()
            .set_element("axle", element(json!({"kind": "plane", "plane": "XY"})))
            .set_placement("wheel_l", placement(on.clone()));
        state.apply(&first).unwrap();
        let before = state.clone();
        let change = ChangeSet::default()
            .remove_element("axle")
            .set_element(
                "tow_eye",
                element(json!({"kind": "point", "at": ["1 mm", "2 mm", "3 mm"]})),
            )
            .remove_placement("wheel_l")
            .set_placement("wheel_r", placement(on.clone()))
            .set_clearance(Some(0.5));
        let mut after = state.clone();
        let inverse = after.apply(&change).unwrap();
        assert_eq!(before.diff(&after), change);
        assert!(after.placement("wheel_l").is_none() && after.placement("wheel_r").is_some());
        assert_eq!(after.clearance_mm(), Some(0.5));
        // A clearance the user takes back is told from one nobody set.
        let none = ChangeSet::default().set_clearance(None);
        assert!(before.clone().apply(&none).unwrap().is_empty());
        assert_eq!(change.clone().then(&none).clearance_mm, Some(None));
        for set in [&first, &change, &inverse] {
            let text = serde_json::to_string(set).unwrap();
            let back: ChangeSet = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, set, "{text}");
            assert!(!set.is_empty());
        }
        after.apply(&inverse).unwrap();
        assert_eq!(after, before);
        assert!(state.apply(&first).unwrap().is_empty());
        // Two changes in a row come to the last word on each item.
        assert_eq!(first.clone().then(&change).skeleton["axle"], None);
        // A name a file could not hold is refused, and nothing is applied.
        let wrong = ChangeSet::default()
            .set_element("deck", element(json!({"kind": "plane", "plane": "XY"})))
            .set_placement("Wheel", placement(on));
        assert_eq!(
            state.apply(&wrong).unwrap_err().to_string(),
            "placement \"Wheel\": its name is a lower-case letter, then a-z, 0-9 or _"
        );
        assert_eq!(state, before);
        for clearance in [0.0, -0.5, f64::NAN, f64::INFINITY] {
            let wrong = ChangeSet::default().set_clearance(Some(clearance));
            assert_eq!(state.apply(&wrong), Err(Error::BadClearance));
        }
    }

    #[test]
    fn a_change_of_the_plan_has_an_exact_inverse_and_journals_as_it_is() {
        let plan = |v: Value| serde_json::from_value::<ProjectPlan>(v).unwrap();
        let mut state = ProjectState::new();
        assert!(state.plan().is_empty());
        let first = ChangeSet::default().set_plan(plan(json!({"items": [{"id": "floor"}]})));
        state.apply(&first).unwrap();
        let before = state.clone();
        let change = ChangeSet::default().set_plan(plan(json!({
            "items": [{"id": "wing", "needs": ["floor"]}, {"id": "floor"}],
            "questions": [{"id": "q", "question": "Which motor?", "proposal": "A 3650"}]
        })));
        let gone = ChangeSet::default().set_plan(ProjectPlan::default());
        let mut after = state.clone();
        let inverse = after.apply(&change).unwrap();
        assert_eq!(before.diff(&after), change);
        for set in [&first, &change, &inverse, &gone] {
            assert!(!set.is_empty());
            let text = serde_json::to_string(set).unwrap();
            let back: ChangeSet = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, set, "{text}");
        }
        assert_eq!(first.clone().then(&change).plan, change.plan);
        assert_eq!(first.clone().then(&ChangeSet::default()).plan, first.plan);
        after.apply(&inverse).unwrap();
        assert_eq!(after, before);
        assert!(state.apply(&first).unwrap().is_empty());
        // A plan that cannot be kept is refused, with everything beside it.
        let wrong = ChangeSet::default()
            .set_parameter("a", "1 mm")
            .set_plan(plan(json!({"items": [{"id": "wing", "needs": ["floor"]}]})));
        assert_eq!(
            state.apply(&wrong).unwrap_err().to_string(),
            "the project plan cannot be kept: what \"wing\" needs names \"floor\", which is not \
             in the plan"
        );
        assert_eq!(state, before);
        // Taking it away leaves no plan, and undo brings it back.
        let undo = state.apply(&gone).unwrap();
        assert!(state.plan().is_empty());
        state.apply(&undo).unwrap();
        assert_eq!(state, before);
    }

    /// F-212: the decisions are one item, replaced whole.
    #[test]
    fn a_change_of_the_decisions_has_an_exact_inverse_and_journals_as_it_is() {
        let list = |texts: &[&str]| -> Vec<Decision> {
            let said = |text: &&str| Decision {
                decision: (*text).into(),
                made: "2026-12-26T10:00:00Z".into(),
                ..Decision::default()
            };
            texts.iter().map(said).collect()
        };
        let mut state = ProjectState::new();
        assert!(state.decisions().is_empty());
        let first = ChangeSet::default().set_decisions(list(&["Always M3"]));
        state.apply(&first).unwrap();
        let before = state.clone();
        let change = ChangeSet::default().set_decisions(list(&["PLA only", "Always M3"]));
        let gone = ChangeSet::default().set_decisions(Vec::new());
        let mut after = state.clone();
        let inverse = after.apply(&change).unwrap();
        assert_eq!(before.diff(&after), change);
        for set in [&first, &change, &inverse, &gone] {
            assert!(!set.is_empty());
            let text = serde_json::to_string(set).unwrap();
            let back: ChangeSet = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, set, "{text}");
        }
        assert_eq!(first.clone().then(&change).decisions, change.decisions);
        let nothing = ChangeSet::default();
        assert_eq!(first.clone().then(&nothing).decisions, first.decisions);
        after.apply(&inverse).unwrap();
        assert_eq!(after, before);
        assert!(state.apply(&first).unwrap().is_empty());
        // Spaces somebody typed into the file are none of its words.
        let spaced = ChangeSet::default().set_decisions(list(&[" Always  M3 "]));
        assert!(state.apply(&spaced).unwrap().is_empty());
        assert_eq!(state, before);
        // A list that cannot be kept is refused, with everything beside it.
        let wrong = ChangeSet::default()
            .set_parameter("a", "1 mm")
            .set_decisions(list(&["Always M3", "always M3."]));
        assert_eq!(
            state.apply(&wrong).unwrap_err().to_string(),
            "the project's decisions cannot be kept: decisions 1 and 2 say the same"
        );
        assert_eq!(state, before);
        let undo = state.apply(&gone).unwrap();
        assert!(state.decisions().is_empty());
        state.apply(&undo).unwrap();
        assert_eq!(state, before);
    }

    #[test]
    fn a_target_change_has_an_exact_inverse_and_journals_as_it_is() {
        let mut state = ProjectState::new();
        let first = ChangeSet::default()
            .set_target("p1s_petg", json!({"plate": "cool"}))
            .set_default_target(Some("p1s_petg"));
        state.apply(&first).unwrap();
        let before = state.clone();
        let change = ChangeSet::default()
            .set_target("p1s_pla", json!({"plate": "textured_pei"}))
            .remove_target("p1s_petg")
            .set_default_target(None);
        let mut after = state.clone();
        let inverse = after.apply(&change).unwrap();
        assert_eq!(after.default_target(), None);
        assert_eq!(after.target("p1s_petg"), None);
        assert_eq!(before.diff(&after), change);

        // "No default" is not the same as "the default stays", also once
        // the change went through the journal (NF-08).
        for set in [&first, &change, &inverse, &ChangeSet::default()] {
            let text = serde_json::to_string(set).unwrap();
            let back: ChangeSet = serde_json::from_str(&text).unwrap();
            assert_eq!(&back, set, "{text}");
        }
        after.apply(&inverse).unwrap();
        assert_eq!(after, before);
        assert!(state.apply(&first).unwrap().is_empty());
    }

    #[test]
    fn a_part_is_made_for_its_own_target_or_the_default() {
        let mut state = ProjectState::new();
        let parts = ChangeSet::default()
            .set_part("lid", json!({"features": []}))
            .set_part("tyre", json!({"features": [], "target": "p1s_tpu"}));
        state.apply(&parts).unwrap();
        assert_eq!(state.target_of("lid"), None);
        assert_eq!(state.target_of("tyre"), Some("p1s_tpu"));
        let default = ChangeSet::default().set_default_target(Some("p1s_pla"));
        state.apply(&default).unwrap();
        assert_eq!(state.target_of("lid"), Some("p1s_pla"));
        assert_eq!(state.own_target("lid"), None);
        assert_eq!(state.target_of("tyre"), Some("p1s_tpu"));
        assert_eq!(state.target_of("wing"), None);
    }

    /// F-900: as of `bought`, a mirror image prints with supports when its
    /// original does, until its own file says otherwise.
    #[test]
    fn a_mirror_image_prints_with_supports_as_its_original() {
        let mut state = ProjectState::new();
        let image = json!({ "of": "arm", "plane": "YZ", "intent": "i-1" });
        let own = json!({ "features": [], "mirrored": image, "supports": false });
        let parts = ChangeSet::default()
            .set_part("arm", json!({ "features": [], "supports": true }))
            .set_part("arm_right", json!({ "features": [], "mirrored": image }))
            .set_part("arm_spare", own)
            .set_part("lid", json!({ "features": [], "supports": "yes" }));
        state.apply(&parts).unwrap();
        let ids = state.part_ids();
        let printed: Vec<&str> = ids.filter(|id| state.prints_with_supports(id)).collect();
        assert_eq!(printed, ["arm", "arm_right"]);
        assert!(!state.prints_with_supports("no_such_part"));
    }

    /// F-404: a mirror image and a piece are bought with the part they follow,
    /// until their own file says otherwise.
    #[test]
    fn a_part_is_bought_once_its_file_says_so() {
        let mut state = ProjectState::new();
        let image = json!({ "of": "rod", "plane": "YZ", "intent": "i-1" });
        let parts = ChangeSet::default()
            .set_part(
                "rod",
                json!({ "features": [], "bodies": [], "bought": true }),
            )
            .set_part("rod_right", json!({ "features": [], "mirrored": image }))
            .set_part("lid", json!({ "features": [], "bought": "yes" }))
            .set_part("arm", json!({ "features": [], "bought": false }));
        state.apply(&parts).unwrap();
        let bought: Vec<&str> = state.part_ids().filter(|id| state.is_bought(id)).collect();
        assert_eq!(bought, ["rod", "rod_right"]);
        assert!(!state.is_bought("no_such_part"));

        let printed = json!({ "features": [], "bought": false, "mirrored": image });
        let change = ChangeSet::default().set_part("rod_right", printed);
        state.apply(&change).unwrap();
        assert!(!state.is_bought("rod_right"));
        // A word that is no yes or no stops no rebuild.
        let lid = state.part("lid").unwrap().clone();
        let lid = json!({ "schema_version": 1, "part": "lid", "bodies": [],
                          "features": lid["features"], "bought": lid["bought"] });
        let graph: crate::graph::PartGraph = serde_json::from_value(lid).unwrap();
        assert_eq!(graph.bought, None);
    }

    #[test]
    fn a_model_takes_the_targets_of_another_and_keeps_its_parts() {
        let part = |mm: u8, target: Option<&str>| {
            let mut graph = json!({ "features": [{ "id": "body", "depth": mm }] });
            if let Some(name) = target {
                graph["target"] = json!(name);
            }
            graph
        };
        let mut before = ProjectState::new();
        let first = ChangeSet::default()
            .set_target("pla", json!({ "material": "pla" }))
            .set_default_target(Some("pla"))
            .set_part("lid", part(3, None))
            .set_part("tyre", part(3, Some("pla")));
        before.apply(&first).unwrap();
        let mut after = before.clone();
        let change = ChangeSet::default()
            .set_target("pla", json!({ "material": "petg" }))
            .set_target("tpu", json!({ "material": "tpu" }))
            .set_default_target(Some("tpu"))
            .set_part("lid", part(5, Some("tpu")))
            .set_part("tyre", part(3, None))
            .set_part("wing", part(1, None));
        after.apply(&change).unwrap();

        let mixed = after.with_targets_of(&before);
        assert_eq!(mixed.targets, before.targets);
        assert_eq!(mixed.default_target(), Some("pla"));
        // The geometry is the later one, the target the earlier.
        assert_eq!(mixed.part("lid"), Some(&part(5, None)));
        assert_eq!(mixed.part("tyre"), before.part("tyre"));
        assert_eq!(mixed.part("wing"), after.part("wing"));
    }

    #[test]
    fn a_target_has_an_id_for_a_name_and_an_object_for_its_values() {
        let mut state = ProjectState::new();
        for bad in [
            ChangeSet::default().set_target("P1S", json!({})),
            ChangeSet::default().set_target("p1s", json!(null)),
            ChangeSet::default().set_target("p1s", json!("petg")),
            ChangeSet::default().set_default_target(Some("p1s/petg")),
        ] {
            let err = state.apply(&bad).unwrap_err();
            assert!(matches!(err, Error::BadTarget { .. }), "{err:?}");
        }
        assert_eq!(state, ProjectState::new());
    }

    #[test]
    fn a_refused_item_leaves_the_state_untouched() {
        let mut state = ProjectState::new();
        let before = state.clone();
        let change = ChangeSet::default()
            .set_part("chassis", json!({}))
            .set_parameter("bad", "3 +");
        assert!(matches!(state.apply(&change), Err(Error::Parse { .. })));
        assert_eq!(state, before);
    }

    #[test]
    fn a_change_that_changes_nothing_has_an_empty_inverse() {
        let mut state = ProjectState::new();
        let change = ChangeSet::default().set_parameter("a", "1 mm");
        state.apply(&change).unwrap();
        assert!(state.apply(&change).unwrap().is_empty());
        assert!(
            state
                .apply(&ChangeSet::default().remove_part("x"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn diff_is_what_apply_needs() {
        let mut a = ProjectState::new();
        a.apply(
            &ChangeSet::default()
                .set_parameter("x", "1 mm")
                .set_part("p", json!({"v": 1}))
                .add_intent("i", intent("one")),
        )
        .unwrap();
        let mut b = a.clone();
        b.apply(
            &ChangeSet::default()
                .remove_parameter("x")
                .set_parameter("y", "2 mm")
                .set_part("p", json!({"v": 2}))
                .set_part("q", json!({"v": 3})),
        )
        .unwrap();
        let change = a.diff(&b);
        let mut c = a.clone();
        c.apply(&change).unwrap();
        assert_eq!(c, b);
        assert!(b.diff(&c).is_empty());
    }

    #[test]
    fn a_part_graph_is_an_object_so_the_journal_reads_it_back() {
        let mut state = ProjectState::new();
        for bad in [json!(null), json!(3), json!("graph"), json!([])] {
            let err = state
                .apply(&ChangeSet::default().set_part("p", bad))
                .unwrap_err();
            assert!(matches!(err, Error::BadPart { .. }), "{err:?}");
        }
        // Nor can a new part take a name its file cannot have.
        for id in ["nul", "Lid", &"a".repeat(65)] {
            let err = state
                .apply(&ChangeSet::default().set_part(id, json!({})))
                .unwrap_err();
            assert!(matches!(err, Error::BadPart { .. }), "{err:?}");
        }
        // A change set reads back from JSON as it was: Some(graph) stays a
        // graph, None stays a removal.
        let change = ChangeSet::default()
            .set_part("p", json!({"features": []}))
            .remove_part("q")
            .set_parameter("a", "1 mm")
            .remove_parameter("b")
            .add_intent("i", intent("why"));
        let text = serde_json::to_string(&change).unwrap();
        let back: ChangeSet = serde_json::from_str(&text).unwrap();
        assert_eq!(back, change);
    }

    #[test]
    fn change_sets_compose_with_the_last_word_winning() {
        let first = ChangeSet::default()
            .set_parameter("a", "1 mm")
            .set_parameter("b", "2 mm");
        let second = ChangeSet::default()
            .remove_parameter("a")
            .set_parameter("c", "3 mm");
        let both = first.clone().then(&second);
        assert_eq!(both.parameters["a"], None);
        assert_eq!(both.parameters["b"].as_deref(), Some("2 mm"));
        assert_eq!(both.parameters["c"].as_deref(), Some("3 mm"));

        let set = ChangeSet::default()
            .set_target("t", json!({"v": 1}))
            .set_default_target(Some("t"));
        assert_eq!(set.clone().then(&first).default_target, set.default_target);
        let unset = ChangeSet::default()
            .remove_target("t")
            .set_default_target(None);
        let both = set.then(&unset);
        assert_eq!(both.targets["t"], None);
        assert_eq!(both.default_target, Some(None));
    }
}
