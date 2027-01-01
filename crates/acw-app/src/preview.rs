//! A change that waits for the user's Accept or Reject, as the window shows
//! it (F-205; architecture, "UI architecture" and "Viewport"). The core
//! compares the staged model with the committed one: which named
//! parameters, parts and features the change adds, removes or alters, with
//! their values before and after, and what each part it alters measures in
//! the kernel's rebuild. The viewport draws the staged meshes of those
//! parts see-through over the committed model.
//!
//! Every value comes from the two states and their rebuilds, never from
//! the language model (AD-04, AD-18). A part's mass is the estimate of
//! F-600 for the target the part is made for in each state
//! ([`acw_tools::mass`]).

use std::collections::{BTreeMap, BTreeSet};

use acw_core::pieces::{self, Split};
use acw_core::resized::{self, Unit};
use acw_core::{Evaluation, ProjectState, display, mirrored};
use acw_print::Target;
use acw_rules::mass::BodyGeometry;
use acw_tools::geometry::guided::{self, Kept};
use acw_tools::geometry::swing::{self, Swing};
use acw_tools::mass::{Unweighed, Weight};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::assembly::{ElementChange, InterfaceChange, JointChange, PlaceChange, Stood};
use crate::checks::PartChecksView;
use crate::imports::{BlueprintView, TraceView, blueprints, traces};
use crate::layouts::RuleChange;
use crate::plate::OnPlate;
use crate::slicing::PartSlicing;
use crate::target::TargetChange;
use crate::workbench::{FeatureView, PartMesh, features_of};

/// The preview slice: set while a change waits for the user (F-205).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PreviewView {
    /// Each named parameter whose expression or value the change alters,
    /// by name (F-102).
    pub parameters: Vec<ParameterChange>,
    /// What the change does to the project's target and the parts' own
    /// (F-800).
    pub targets: Vec<TargetChange>,
    /// Each element of the skeleton the change adds, removes, alters or
    /// moves, by name (F-117).
    pub skeleton: Vec<ElementChange>,
    /// Each interface between parts the change adds, removes or alters, by
    /// name (F-118).
    pub interfaces: Vec<InterfaceChange>,
    /// Each place the change adds, removes, alters or moves, by name
    /// (F-119).
    pub places: Vec<PlaceChange>,
    /// Each moving joint the change adds, removes or alters, by name
    /// (F-111).
    pub joints: Vec<JointChange>,
    /// Each rule of the project's layout the change lets go of or takes up
    /// again (F-413).
    pub rules: Vec<RuleChange>,
    /// All blueprints as the change leaves them, or `None` when it moves
    /// none of them (F-700). A new scale moves those of a real thing
    /// (F-103).
    pub blueprints: Option<Vec<BlueprintView>>,
    /// All lines traced on them as the change leaves them, each with how near
    /// the bodies stay to it, or `None` when it changes none of that.
    pub traces: Option<Vec<TraceView>>,
    /// Each part the change adds, removes or alters, in the staged model's
    /// order, then the parts it removes.
    pub parts: Vec<PartChange>,
    /// Each loft the change makes swing out too far between two of its
    /// profiles (F-101), by part in the staged model's order.
    pub swings: Vec<LoftSwing>,
    /// Each size the change alters, with the ghost's faces it acts at, by
    /// part and feature in the staged model's order (F-109).
    pub sizes: Vec<SizeChange>,
    /// The ghost: each part the change adds or alters, as the staged model
    /// builds it, in the staged model's order (F-109).
    pub meshes: Vec<PartMesh>,
    /// How each part of the ghost would lie on its plate (F-506). The
    /// workbench adds them: they come from the ghost's rebuilds.
    pub plates: Vec<OnPlate>,
    /// The print checks of each part among [`PreviewView::parts`] that the
    /// change adds or alters, as it leaves the part (F-504). The workbench
    /// adds them: they wait for the worker as the model's do.
    pub checks: Vec<PartChecksView>,
    /// What the car weighs and how it rests on its axles with the change, or
    /// `None` when that stays as it is (F-406). The workbench adds it.
    pub balance: Option<acw_tools::geometry::Balance>,
    /// What each of those parts takes to print as the change leaves it
    /// (F-510). The workbench adds it too. The same parts as they are now
    /// are in the slicing slice.
    pub slicing: Vec<PartSlicing>,
}

/// What the change does to an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Added,
    Removed,
    Changed,
}

/// A named parameter before and after the change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParameterChange {
    pub name: String,
    /// `None` when the change adds it.
    pub before: Option<Valued>,
    /// `None` when the change removes it.
    pub after: Option<Valued>,
}

/// A parameter's expression and what it evaluates to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Valued {
    /// The expression as written (F-102).
    pub expression: String,
    /// The value with its unit, as the app shows it (NF-21), when the
    /// expression evaluates.
    pub value: Option<String>,
}

/// A loft whose surface swings out between two of its profiles.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoftSwing {
    pub part: String,
    pub feature: String,
    /// How far the surface strays from the calm shape there.
    pub stray_mm: f64,
    /// The ids of the two profiles.
    pub between: [String; 2],
}

/// A size the change alters, as the viewport writes it beside the model.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SizeChange {
    pub part: String,
    pub feature: String,
    /// The size, such as `distance_mm` or `outline.width_mm`.
    pub size: String,
    /// How much larger it gets, below zero when it gets smaller.
    pub change: f64,
    /// `mm` or `deg`.
    pub unit: &'static str,
    /// The names of the ghost's faces it acts at. None when the ghost has
    /// none, as while the part waits for its rebuild.
    pub faces: Vec<String>,
}

/// A part the change adds, removes or alters.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PartChange {
    pub part: String,
    /// What the part is called after the change, or was called before a
    /// change that removes it (D-03).
    pub name: String,
    pub change: Change,
    /// The part file's own fields that changed, apart from its features:
    /// `bodies`, or one alias as `aliases.<name>` (Appendix B, 2), and what
    /// the part is called as `name`. Its target is in [`PreviewView::targets`].
    pub fields: Vec<FieldChange>,
    /// The features the change adds, removes, alters or moves, in the
    /// staged graph's order, then the features it removes. A part the
    /// change adds lists each of its features as added.
    pub features: Vec<FeatureChange>,
    /// What the kernel measured of the part before the change, once its
    /// rebuild is known.
    pub before: Option<Measured>,
    /// What the kernel measured of the part after the change, once its
    /// staged rebuild is known.
    pub after: Option<Measured>,
}

/// What a rebuild measured of a part: its bodies together.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Measured {
    /// The size of the box around the bodies along X, Y and Z, in mm.
    pub size_mm: [f64; 3],
    /// Where that box begins along X, Y and Z, as modeled.
    pub min_mm: [f64; 3],
    /// The volume of the bodies, in mm³.
    pub volume_mm3: f64,
    /// The estimated mass for the target the part is made for (F-600):
    /// `None` until [`Measured::weighed`], and for a part without a target
    /// or a body to weigh.
    pub weight: Option<Weight>,
    /// What the kernel measured of each body for the estimate. The window
    /// does not get it.
    #[serde(skip)]
    pub bodies: Vec<BodyGeometry>,
    /// How far each smooth loft swings out. The window gets those that do
    /// so too far, as [`PreviewView::swings`].
    #[serde(skip)]
    pub swings: Vec<Swing>,
    /// How near each loft stays to the lines it follows. The window gets it
    /// with the lines ([`crate::imports::traces`]).
    #[serde(skip)]
    pub kept: Vec<Kept>,
}

impl Measured {
    /// What the worker's rebuild result says of its bodies (architecture,
    /// "Worker API"): the box around them all and their volume. `None`
    /// when no body has a box. Standard parts are not bodies (F-401).
    pub fn of(result: &Value) -> Option<Self> {
        let bodies = result.get("bodies")?.as_object()?;
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let mut volume = 0.0;
        let mut boxed = false;
        for body in bodies.values() {
            let corner = |key: &str| -> Option<[f64; 3]> {
                let xyz = body.get("bbox_mm")?.get(key)?.as_array()?;
                Some([
                    xyz.first()?.as_f64()?,
                    xyz.get(1)?.as_f64()?,
                    xyz.get(2)?.as_f64()?,
                ])
            };
            let (Some(min), Some(max)) = (corner("min"), corner("max")) else {
                continue;
            };
            boxed = true;
            for axis in 0..3 {
                low[axis] = low[axis].min(min[axis]);
                high[axis] = high[axis].max(max[axis]);
            }
            volume += body
                .get("volume_mm3")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
        }
        boxed.then(|| Self {
            size_mm: [high[0] - low[0], high[1] - low[1], high[2] - low[2]],
            min_mm: low,
            volume_mm3: volume,
            weight: None,
            bodies: acw_tools::mass::bodies_of(result).unwrap_or_default(),
            swings: swing::swings(result),
            kept: guided::lines(result),
        })
    }

    /// The same, with the mass of `part` for the target it is made for in
    /// `weigher`'s model.
    pub fn weighed(mut self, weigher: &mut Weigher<'_>, part: &str) -> Self {
        self.weight = weigher.weigh(part, &self.bodies);
        self
    }
}

/// Weighs the parts of one model for the targets they are made for
/// (F-600), reading each target from `targets.lock` once.
pub struct Weigher<'a> {
    model: &'a ProjectState,
    targets: BTreeMap<String, Option<Target>>,
}

impl<'a> Weigher<'a> {
    pub fn new(model: &'a ProjectState) -> Self {
        Self {
            model,
            targets: BTreeMap::new(),
        }
    }

    /// The mass of `part`'s bodies, `None` when the part has no body to
    /// weigh, no target, or one that cannot be used. The window shows no
    /// mass then; `mass_properties@1` says why.
    pub fn weigh(&mut self, part: &str, bodies: &[BodyGeometry]) -> Option<Weight> {
        if bodies.is_empty() {
            return None;
        }
        self.ask(part, bodies)?.ok()
    }

    /// The mass of `part`'s bodies, or why they cannot be weighed. `None`
    /// for a part without a target, or one that cannot be used, and for one
    /// that is bought: its material is not the target's.
    pub fn ask(
        &mut self,
        part: &str,
        bodies: &[BodyGeometry],
    ) -> Option<Result<Weight, Unweighed>> {
        let model = self.model;
        let name = model.target_of(part).filter(|_| !model.is_bought(part))?;
        let target = self
            .targets
            .entry(name.to_string())
            .or_insert_with(|| acw_tools::target::pinned(model, name).ok())
            .as_ref()?;
        Some(acw_tools::mass::weigh_bodies(bodies, target, None))
    }
}

/// A feature the change adds, removes, alters or moves.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FeatureChange {
    pub id: String,
    /// What the feature is called after the change, or was called before a
    /// change that removes it (D-03).
    pub name: String,
    /// The feature type, such as `extrude`.
    pub kind: String,
    pub change: Change,
    /// It stands elsewhere among the part's other features than before
    /// (F-107).
    pub moved: bool,
    /// Each input that changed, as the feature's add tool takes it, with
    /// units in the names (`distance_mm`). A field of a group is named
    /// `group.field`, as the properties panel shows it. `suppressed` says
    /// whether the rebuild leaves the feature out (F-107).
    pub fields: Vec<FieldChange>,
}

/// One field before and after the change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldChange {
    pub field: String,
    /// `None` when the field is new.
    pub before: Option<Value>,
    /// `None` when the field is gone.
    pub after: Option<Value>,
}

/// One side of a waiting change: the model, and what is known of it.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub model: &'a ProjectState,
    /// What the rebuilds measured, by part, each weighed for this model's
    /// targets.
    pub measured: &'a BTreeMap<String, Measured>,
    /// Where the parts stand.
    pub stood: &'a [Stood],
}

/// The preview of the change from `was` to `now`. `ghost` holds the staged
/// meshes of each part whose rebuild the change alters, which includes a
/// part whose graph is the same but uses a changed parameter. A part whose
/// mass alone changes is listed too.
pub fn view(was: Side<'_>, now: Side<'_>, ghost: Vec<PartMesh>) -> PreviewView {
    let (committed, staged) = (was.model, now.model);
    let (before, after) = (was.measured, now.measured);
    let places = crate::assembly::place_changes(committed, staged, was.stood, now.stood);
    let change = committed.diff(staged);
    let rebuilt: BTreeSet<&str> = ghost.iter().map(|m| m.part.as_str()).collect();
    let (called_before, called_after) = (display::of_parts(committed), display::of_parts(staged));
    let called = |names: &BTreeMap<String, String>, id: &str| names.get(id).cloned();
    let mut parts = Vec::new();
    let mut swings = Vec::new();
    let removed = committed.part_ids().filter(|id| staged.part(id).is_none());
    for id in staged.part_ids().chain(removed) {
        // Of a piece of a split part, what is its own: the rest is the whole
        // part's, whose own entry says how it changes (F-803).
        let written = |state: &ProjectState| {
            let own = |graph| pieces::as_written(graph).into_owned();
            let graph = state.part(id)?;
            Some(match pieces::whole_in(graph) {
                Some(_) => own(graph),
                None => graph.clone(),
            })
        };
        let (was, now) = (written(committed), written(staged));
        let (was, now) = (was.as_ref(), now.as_ref());
        // A new target, such as another material, changes a part's mass
        // without changing its file or its rebuild (F-600).
        let weight = |side: &BTreeMap<String, Measured>| side.get(id).map(|m| m.weight.clone());
        let reweighed = was.is_some() && now.is_some() && weight(before) != weight(after);
        if !change.parts.contains_key(id) && !rebuilt.contains(id) && !reweighed {
            continue;
        }
        let kind = match (was, now) {
            (None, _) => Change::Added,
            (_, None) => Change::Removed,
            _ => Change::Changed,
        };
        let (mut fields, features) = match kind {
            Change::Removed => (Vec::new(), Vec::new()),
            // What a mirrored part has is its original's, whose own entry
            // says how it changes (F-101).
            _ if now.and_then(mirrored::original_in).is_some() => {
                (part_fields(was, now), Vec::new())
            }
            _ => (
                part_fields(was, now),
                feature_changes(
                    features_of(was, committed, Vec::new()),
                    features_of(now, staged, Vec::new()),
                ),
            ),
        };
        // The window draws a loose pin or key as it draws a piece: not at its
        // own origin, among the parts that stand somewhere.
        let joins = |state: &ProjectState| {
            let (whole, _) = pieces::joint_of(state, id)?;
            Some(Value::from(whole))
        };
        let (joins_before, joins_after) = (joins(committed), joins(staged));
        if kind != Change::Removed && joins_before != joins_after {
            fields.push(FieldChange {
                field: "piece.of".into(),
                before: joins_before,
                after: joins_after,
            });
        }
        let (name_before, name_after) = (called(&called_before, id), called(&called_after, id));
        if kind == Change::Changed && name_before != name_after {
            fields.push(FieldChange {
                field: "name".into(),
                before: name_before.clone().map(Value::String),
                after: name_after.clone().map(Value::String),
            });
        }
        let lofts = |side: &'_ BTreeMap<String, Measured>| {
            side.get(id).map(|m| m.swings.clone()).unwrap_or_default()
        };
        swings.extend(
            swing::news(&lofts(before), &lofts(after)).map(|swing| LoftSwing {
                part: id.to_string(),
                feature: swing.feature.clone(),
                stray_mm: swing.mm,
                between: swing.between.clone(),
            }),
        );
        parts.push(PartChange {
            part: id.to_string(),
            name: name_after.or(name_before).unwrap_or_default(),
            change: kind,
            fields,
            features,
            before: before.get(id).cloned().filter(|_| was.is_some()),
            after: after.get(id).cloned().filter(|_| now.is_some()),
        });
    }
    PreviewView {
        parameters: parameter_changes(committed, staged),
        targets: crate::target::changes(committed, staged),
        skeleton: crate::assembly::element_changes(committed, staged),
        interfaces: crate::assembly::interface_changes(committed, staged),
        joints: crate::assembly::joint_changes(committed, staged),
        rules: crate::layouts::rule_changes(committed, staged),
        places,
        blueprints: {
            let now = blueprints(staged);
            (now != blueprints(committed)).then_some(now)
        },
        traces: {
            let of = |side: Side<'_>| {
                let lines = crate::imports::lines(side.model);
                traces(side.model, &lines, |part| kept(side.measured, part))
            };
            let after = of(now);
            (after != of(was)).then_some(after)
        },
        parts,
        swings,
        sizes: size_changes(committed, staged, &ghost),
        meshes: ghost,
        plates: Vec::new(),
        checks: Vec::new(),
        balance: None,
        slicing: Vec::new(),
    }
}

/// How near the lofts of `part` stay to their lines.
fn kept<'m>(measured: &'m BTreeMap<String, Measured>, part: &str) -> &'m [Kept] {
    measured.get(part).map_or(&[], |measured| &measured.kept)
}

/// Each size of the ghost's parts that the change alters.
fn size_changes(
    committed: &ProjectState,
    staged: &ProjectState,
    ghost: &[PartMesh],
) -> Vec<SizeChange> {
    if ghost.is_empty() {
        return Vec::new();
    }
    let (was, now) = (committed.params().evaluate(), staged.params().evaluate());
    let mut changes = Vec::new();
    for mesh in ghost {
        let names = mesh.bodies.iter().flat_map(|body| &body.faces).flatten();
        let names = names.map(String::as_str);
        for size in resized::sizes(&mesh.part, (committed, &was), (staged, &now)) {
            let mut faces: Vec<String> = Vec::new();
            for face in size.faces(names.clone()) {
                // The pieces of a split face share its name.
                if !faces.iter().any(|known| known == face) {
                    faces.push(face.to_string());
                }
            }
            changes.push(SizeChange {
                part: mesh.part.clone(),
                feature: size.feature,
                size: size.size,
                change: size.now - size.was,
                unit: match size.unit {
                    Unit::Mm => "mm",
                    Unit::Deg => "deg",
                },
                faces,
            });
        }
    }
    changes
}

/// Each parameter whose expression changed, and each whose value changed
/// because a parameter it uses did, by name.
fn parameter_changes(committed: &ProjectState, staged: &ProjectState) -> Vec<ParameterChange> {
    let (was, now) = (committed.params().evaluate(), staged.params().evaluate());
    let names: BTreeSet<&str> = committed
        .params()
        .names()
        .chain(staged.params().names())
        .collect();
    names
        .into_iter()
        .filter_map(|name| {
            let before = valued(committed, &was, name);
            let after = valued(staged, &now, name);
            (before != after).then(|| ParameterChange {
                name: name.to_string(),
                before,
                after,
            })
        })
        .collect()
}

fn valued(state: &ProjectState, evaluation: &Evaluation, name: &str) -> Option<Valued> {
    let expression = state.params().source(name)?.to_string();
    Some(Valued {
        expression,
        value: evaluation.value(name).map(|q| q.display()),
    })
}

/// The part file's own fields that changed, apart from its id, its name,
/// its schema version, target and features. Each alias is a field of its own. How the
/// part lies on the plate is there whether the file says it or not, so a
/// change shows both sides: `orientation.lies` is the face or the direction
/// that points up, and `orientation.load` the main load, `auto` while nobody
/// has named one (F-506). Of a mirrored part they are whose image it is
/// (`mirrored.of`), in which plane, and what its texts say
/// (`mirrored.texts.<id>`): the bodies and the aliases are its original's,
/// and stay its own when it goes its own way. Of a part that is printed in
/// pieces they are the cuts, each as `split.<id>`, and of a piece whose piece
/// it is (`piece.of`) and which one (`piece.number`). A loose pin or key that
/// joins two pieces has the first of the two alone, from [`view`].
fn part_fields(was: Option<&Value>, now: Option<&Value>) -> Vec<FieldChange> {
    let image = [was, now].into_iter().flatten();
    let image = image.filter_map(mirrored::original_in).next().is_some();
    let own = |graph: Option<&Value>| -> Map<String, Value> {
        let mut map = graph
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for key in ["part", "name", "schema_version", "target", "features"] {
            map.remove(key);
        }
        if image {
            map.remove("bodies");
            map.remove("aliases");
        }
        // Each text is compared by itself, also where only one side has any.
        let link = map.entry(mirrored::KEY).or_insert_with(|| json!({}));
        if let Some(link) = link.as_object_mut() {
            link.remove("intent");
            link.entry("texts").or_insert_with(|| json!({}));
        }
        let split = graph.and_then(Split::read).unwrap_or_default();
        let cut = |cut: &pieces::Cut| {
            let at = json!(format!("{} {}", cut.across.name(), cut.at));
            (cut.id.clone(), at)
        };
        let cuts: Map<String, Value> = split.cuts.iter().map(cut).collect();
        map.insert(pieces::SPLIT.into(), Value::Object(cuts));
        let piece = map.entry(pieces::PIECE).or_insert_with(|| json!({}));
        if let Some(piece) = piece.as_object_mut() {
            piece.retain(|key, _| key == "of" || key == "number");
        }
        let laid = graph.map(acw_tools::orientation::in_graph);
        let laid = laid.flatten().unwrap_or_default();
        let load = laid.load.map_or("auto", |axis| axis.name());
        let lies = acw_tools::orientation::lies(&laid);
        map.insert("orientation".into(), json!({ "lies": lies, "load": load }));
        map
    };
    let mut fields = Vec::new();
    compare(&own(was), &own(now), &mut fields);
    fields
}

/// What happened to each feature: added, removed, altered or moved.
fn feature_changes(before: Vec<FeatureView>, after: Vec<FeatureView>) -> Vec<FeatureChange> {
    let old: BTreeMap<&str, &FeatureView> = before.iter().map(|f| (f.id.as_str(), f)).collect();
    let kept: BTreeSet<&str> = after
        .iter()
        .map(|f| f.id.as_str())
        .filter(|id| old.contains_key(id))
        .collect();
    let moved = moved(
        before
            .iter()
            .map(|f| f.id.as_str())
            .filter(|id| kept.contains(id)),
        after
            .iter()
            .map(|f| f.id.as_str())
            .filter(|id| kept.contains(id)),
    );
    let mut changes = Vec::new();
    for feature in &after {
        let Some(was) = old.get(feature.id.as_str()) else {
            changes.push(FeatureChange {
                id: feature.id.clone(),
                name: feature.name.clone(),
                kind: feature.kind.clone(),
                change: Change::Added,
                moved: false,
                fields: Vec::new(),
            });
            continue;
        };
        let mut fields = Vec::new();
        if was.name != feature.name {
            fields.push(FieldChange {
                field: "name".into(),
                before: Some(json!(was.name)),
                after: Some(json!(feature.name)),
            });
        }
        if was.suppressed != feature.suppressed {
            fields.push(FieldChange {
                field: "suppressed".into(),
                before: Some(Value::Bool(was.suppressed)),
                after: Some(Value::Bool(feature.suppressed)),
            });
        }
        let inputs = |f: &FeatureView| f.inputs.as_object().cloned().unwrap_or_default();
        let (mut a, mut b) = (inputs(was), inputs(feature));
        // The id names the feature already.
        a.remove("id");
        b.remove("id");
        compare(&a, &b, &mut fields);
        let shifted = moved.contains(feature.id.as_str());
        if shifted || !fields.is_empty() {
            changes.push(FeatureChange {
                id: feature.id.clone(),
                name: feature.name.clone(),
                kind: feature.kind.clone(),
                change: Change::Changed,
                moved: shifted,
                fields,
            });
        }
    }
    let now: BTreeSet<&str> = after.iter().map(|f| f.id.as_str()).collect();
    for feature in before.iter().filter(|f| !now.contains(f.id.as_str())) {
        changes.push(FeatureChange {
            id: feature.id.clone(),
            name: feature.name.clone(),
            kind: feature.kind.clone(),
            change: Change::Removed,
            moved: false,
            fields: Vec::new(),
        });
    }
    changes
}

/// The features of `after` that stand elsewhere among the others than in
/// `before`: those outside the longest run both keep in the same order.
/// Moving one feature to the top names that one feature, not every
/// feature it passed.
fn moved<'a>(
    before: impl Iterator<Item = &'a str>,
    after: impl Iterator<Item = &'a str>,
) -> BTreeSet<&'a str> {
    let (a, b): (Vec<&str>, Vec<&str>) = (before.collect(), after.collect());
    // The length of the longest common run of a[i..] and b[j..].
    let mut run = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            run[i][j] = if a[i] == b[j] {
                run[i + 1][j + 1] + 1
            } else {
                run[i + 1][j].max(run[i][j + 1])
            };
        }
    }
    let mut stays = BTreeSet::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            stays.insert(a[i]);
            i += 1;
            j += 1;
        } else if run[i + 1][j] >= run[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    b.into_iter().filter(|id| !stays.contains(id)).collect()
}

/// Each field of `before` and `after` that differs, in `after`'s order,
/// then the fields only `before` has. A group's fields, such as a
/// pattern's `linear.count`, are compared one by one.
pub(crate) fn compare(
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    out: &mut Vec<FieldChange>,
) {
    let keys = after
        .keys()
        .chain(before.keys().filter(|k| !after.contains_key(*k)));
    for key in keys {
        let (was, now) = (before.get(key), after.get(key));
        if was == now {
            continue;
        }
        match (was.and_then(group), now.and_then(group)) {
            (Some(a), Some(b)) => {
                let mut inner = Vec::new();
                compare(a, b, &mut inner);
                out.extend(inner.into_iter().map(|f| FieldChange {
                    field: format!("{key}.{}", f.field),
                    ..f
                }));
            }
            _ => out.push(FieldChange {
                field: key.clone(),
                before: was.cloned(),
                after: now.cloned(),
            }),
        }
    }
}

/// A field that groups fields of its own, such as a pattern's `linear` or
/// the aliases: an object that is not an expression `{"expr": ...}`.
fn group(value: &Value) -> Option<&Map<String, Value>> {
    let map = value.as_object()?;
    let expression = map.len() == 1 && map.get("expr").is_some_and(Value::is_string);
    (!expression).then_some(map)
}

#[cfg(test)]
mod tests {
    use acw_core::ChangeSet;

    use super::*;
    use crate::workbench::MeshState;

    fn plate(distance: &str, extra: Option<Value>) -> Value {
        let mut features = vec![
            json!({ "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
                    "entities": [{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"], "w": "20 mm", "h": "10 mm" } }] }),
            json!({ "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
                    "distance": distance, "operation": "new" }),
        ];
        features.extend(extra);
        json!({ "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {}, "features": features })
    }

    fn state(change: ChangeSet) -> ProjectState {
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    fn ghost(part: &str) -> PartMesh {
        PartMesh {
            part: part.into(),
            state: MeshState::Ready,
            bodies: Default::default(),
            error: None,
        }
    }

    /// The preview of a change that places no part.
    fn view(
        committed: &ProjectState,
        staged: &ProjectState,
        ghost: Vec<PartMesh>,
        before: &BTreeMap<String, Measured>,
        after: &BTreeMap<String, Measured>,
    ) -> PreviewView {
        let side = |model, measured| Side {
            model,
            measured,
            stood: &[],
        };
        super::view(side(committed, before), side(staged, after), ghost)
    }

    fn measured(z: f64, volume: f64) -> Measured {
        Measured {
            size_mm: [20.0, 10.0, z],
            min_mm: [0.0; 3],
            volume_mm3: volume,
            weight: None,
            bodies: Vec::new(),
            swings: Vec::new(),
            kept: Vec::new(),
        }
    }

    /// A changed parameter lists itself and every parameter whose value
    /// follows it, and the part that uses it comes with its sizes, though
    /// its graph is the same (F-205).
    #[test]
    fn a_parameter_lists_what_follows_it_and_the_parts_it_rebuilds() {
        let committed = state(
            ChangeSet::default()
                .set_parameter("base_t", "4 mm")
                .set_parameter("height", "base_t + 50 mm")
                .set_parameter("gap", "1 mm")
                .set_part("plate", plate("base_t", None)),
        );
        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_parameter("base_t", "7 mm"))
            .unwrap();
        let before = BTreeMap::from([("plate".to_string(), measured(4.0, 800.0))]);
        let after = BTreeMap::from([("plate".to_string(), measured(7.0, 1400.0))]);
        let preview = view(&committed, &staged, vec![ghost("plate")], &before, &after);

        let names: Vec<&str> = preview.parameters.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["base_t", "height"]);
        let base = &preview.parameters[0];
        assert_eq!(
            base.before.as_ref().unwrap().value.as_deref(),
            Some("4.00 mm")
        );
        assert_eq!(
            base.after.as_ref().unwrap().value.as_deref(),
            Some("7.00 mm")
        );
        let height = &preview.parameters[1];
        assert_eq!(height.before.as_ref().unwrap().expression, "base_t + 50 mm");
        assert_eq!(
            height.after.as_ref().unwrap().value.as_deref(),
            Some("57.00 mm")
        );

        assert_eq!(preview.parts.len(), 1);
        let plate = &preview.parts[0];
        assert_eq!(plate.change, Change::Changed);
        assert!(plate.features.is_empty() && plate.fields.is_empty());
        assert_eq!(plate.before.as_ref().unwrap().size_mm[2], 4.0);
        assert_eq!(plate.after.as_ref().unwrap().volume_mm3, 1400.0);
        assert_eq!(preview.meshes.len(), 1);
    }

    /// F-506: a build that lays a part down says so, though no shape
    /// changes.
    #[test]
    fn a_part_laid_down_lists_how_it_lay_before() {
        let laid = |orientation: Option<Value>| {
            let mut graph = plate("4 mm", None);
            if let Some(orientation) = orientation {
                graph["orientation"] = orientation;
            }
            state(ChangeSet::default().set_part("plate", graph))
        };
        let fields = |was: &ProjectState, now: &ProjectState| -> Vec<(String, Value, Value)> {
            let none = BTreeMap::new();
            let preview = view(was, now, Vec::new(), &none, &none);
            let fields = preview.parts[0].fields.iter();
            fields
                .map(|f| {
                    let side = |v: &Option<Value>| v.clone().unwrap();
                    (f.field.clone(), side(&f.before), side(&f.after))
                })
                .collect()
        };
        let modeled = laid(None);
        let on_end = laid(Some(json!({ "face": "body.end", "load": "Y" })));
        assert_eq!(
            fields(&modeled, &on_end),
            [
                ("orientation.lies".into(), json!("+Z"), json!("body.end")),
                ("orientation.load".into(), json!("auto"), json!("Y")),
            ]
        );
        let on_side = laid(Some(json!({ "up": "-X", "load": "Y" })));
        assert_eq!(
            fields(&on_end, &on_side),
            [("orientation.lies".into(), json!("body.end"), json!("-X"))]
        );
    }

    /// D-03: another name lists as one field, for the part and for the
    /// feature, and a name nobody gave is the one the id reads as.
    #[test]
    fn a_renamed_part_and_feature_list_what_they_were_called() {
        let committed = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let mut graph = plate("4 mm", None);
        graph["name"] = json!("Deckel");
        graph["features"][1]["name"] = json!("Dicke Platte");
        let staged = state(ChangeSet::default().set_part("plate", graph));
        let listed = |was: &ProjectState, now: &ProjectState| {
            let none = BTreeMap::new();
            let preview = view(was, now, Vec::new(), &none, &none);
            assert_eq!(preview.parts.len(), 1);
            assert!(preview.sizes.is_empty());
            preview.parts[0].clone()
        };
        let named = |fields: &[FieldChange]| -> Vec<(String, Value, Value)> {
            fields
                .iter()
                .map(|f| {
                    let side = |v: &Option<Value>| v.clone().unwrap();
                    (f.field.clone(), side(&f.before), side(&f.after))
                })
                .collect()
        };
        let part = listed(&committed, &staged);
        assert_eq!((part.name.as_str(), part.features.len()), ("Deckel", 1));
        assert_eq!(
            named(&part.fields),
            [("name".into(), json!("Plate"), json!("Deckel"))]
        );
        assert_eq!(
            named(&part.features[0].fields),
            [("name".into(), json!("Body"), json!("Dicke Platte"))]
        );
        // Taken back, the names of the ids are the ones after.
        let back = listed(&staged, &committed);
        assert_eq!(back.name, "Plate");
        assert_eq!(
            named(&back.fields),
            [("name".into(), json!("Deckel"), json!("Plate"))]
        );
    }

    /// An added feature, a changed input, a suppressed feature and a new
    /// alias are each listed with their values before and after.
    #[test]
    fn features_and_fields_list_what_changed() {
        let hole = json!({ "type": "hole", "id": "bore", "intent": "i-2", "kind": "plain",
                           "d": "3 mm", "at": ["0 mm", "0 mm"], "on": "body.end" });
        let committed = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let mut graph = plate("6 mm", Some(hole));
        graph["aliases"] = json!({ "top": "body.end" });
        graph["features"][0]["suppressed"] = json!(true);
        let staged = state(ChangeSet::default().set_part("plate", graph));
        let preview = view(
            &committed,
            &staged,
            Vec::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
        );

        assert!(preview.parameters.is_empty());
        let plate = &preview.parts[0];
        assert_eq!(plate.change, Change::Changed);
        assert_eq!(plate.fields.len(), 1);
        assert_eq!(plate.fields[0].field, "aliases.top");
        assert_eq!(plate.fields[0].before, None);
        assert_eq!(plate.fields[0].after, Some(json!("body.end")));

        let ids: Vec<(&str, Change)> = plate
            .features
            .iter()
            .map(|f| (f.id.as_str(), f.change))
            .collect();
        assert_eq!(
            ids,
            [
                ("outline", Change::Changed),
                ("body", Change::Changed),
                ("bore", Change::Added)
            ]
        );
        let outline = &plate.features[0];
        assert_eq!(outline.fields[0].field, "suppressed");
        assert_eq!(outline.fields[0].after, Some(json!(true)));
        let body = &plate.features[1];
        assert_eq!(body.kind, "extrude");
        assert_eq!(body.fields.len(), 1);
        assert_eq!(body.fields[0].field, "distance_mm");
        assert_eq!(body.fields[0].before, Some(json!(4.0)));
        assert_eq!(body.fields[0].after, Some(json!(6.0)));
        assert!(plate.features.iter().all(|f| !f.moved));
    }

    /// F-800: a new default, a part's own target and newer values are each
    /// listed; a part that only follows the default is not listed again.
    #[test]
    fn targets_list_the_default_and_each_part_of_its_own() {
        let catalog = acw_print::Catalog::builtin().unwrap();
        let pinned = |material: &str| {
            let selection = acw_print::Selection {
                material: material.into(),
                ..catalog.default_selection("bambu-lab-p1s").unwrap()
            };
            serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap()
        };
        let mut own = plate("4 mm", None);
        own["target"] = json!("petg");
        let committed = state(
            ChangeSet::default()
                .set_part("lid", plate("4 mm", None))
                .set_part("plate", plate("4 mm", None))
                .set_target("pla", pinned("pla"))
                .set_target("petg", pinned("petg"))
                .set_default_target(Some("pla")),
        );
        let look = |staged: &ProjectState| {
            let none = BTreeMap::new();
            view(&committed, staged, Vec::new(), &none, &none)
        };

        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_part("plate", own))
            .unwrap();
        let preview = look(&staged);
        assert_eq!(preview.targets.len(), 1);
        let plate = &preview.targets[0];
        assert_eq!(plate.part.as_deref(), Some("plate"));
        let (before, after) = (
            plate.before.as_ref().unwrap(),
            plate.after.as_ref().unwrap(),
        );
        assert_eq!((before.own, after.own), (false, true));
        assert_eq!(after.target.as_ref().unwrap().material.id, "petg");
        // The target has its own row, not a field with the file's name.
        assert!(preview.parts[0].fields.is_empty());

        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_default_target(Some("petg")))
            .unwrap();
        let preview = look(&staged);
        assert_eq!(preview.targets.len(), 1);
        assert_eq!(preview.targets[0].part, None);
        assert_eq!(preview.targets[0].before.as_ref().unwrap().name, "pla");

        // Newer values under the same choices.
        let mut newer = pinned("pla");
        newer["material"]["density"]["g_per_cm3"] = json!(1.3);
        newer["material"]["density"]["cite"] = json!([]);
        let mut staged = committed.clone();
        staged
            .apply(&ChangeSet::default().set_target("pla", newer))
            .unwrap();
        let preview = look(&staged);
        assert_eq!(preview.targets.len(), 1);
        assert_eq!(
            preview.targets[0].before.as_ref().map(|t| &t.name),
            preview.targets[0].after.as_ref().map(|t| &t.name)
        );
        assert!(look(&committed).targets.is_empty());
    }

    /// A group's field is compared on its own, and an expression is a
    /// value, not a group.
    #[test]
    fn a_group_s_field_is_named_with_its_group() {
        let a = Map::from_iter([
            (
                "linear".to_string(),
                json!({ "count": 3, "spacing_mm": 10.0 }),
            ),
            ("distance_mm".to_string(), json!({ "expr": "base_t" })),
        ]);
        let b = Map::from_iter([
            (
                "linear".to_string(),
                json!({ "count": 4, "spacing_mm": 10.0 }),
            ),
            (
                "distance_mm".to_string(),
                json!({ "expr": "base_t + 1 mm" }),
            ),
        ]);
        let mut out = Vec::new();
        compare(&a, &b, &mut out);
        let fields: Vec<&str> = out.iter().map(|f| f.field.as_str()).collect();
        assert_eq!(fields, ["distance_mm", "linear.count"]);
        assert_eq!(out[0].after, Some(json!({ "expr": "base_t + 1 mm" })));
        assert_eq!(out[1].before, Some(json!(3)));
    }

    /// Moving one feature names that feature alone, and a removed feature
    /// comes last.
    #[test]
    fn a_moved_feature_is_named_once_and_a_removed_one_last() {
        let set = |ids: &[&str]| -> BTreeSet<String> {
            moved(["a", "b", "c", "d"].into_iter(), ids.iter().copied())
                .into_iter()
                .map(str::to_string)
                .collect()
        };
        assert!(set(&["a", "b", "c", "d"]).is_empty());
        assert_eq!(
            set(&["d", "a", "b", "c"]),
            BTreeSet::from(["d".to_string()])
        );
        assert_eq!(set(&["b", "a", "c", "d"]).len(), 1);

        let fillet =
            json!({ "type": "fillet", "id": "round", "intent": "i-3", "edges": [], "r": "1 mm" });
        let committed = state(ChangeSet::default().set_part("plate", plate("4 mm", Some(fillet))));
        let staged = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let preview = view(
            &committed,
            &staged,
            Vec::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        let features = &preview.parts[0].features;
        assert_eq!(features.len(), 1);
        assert_eq!(
            (features[0].id.as_str(), features[0].change),
            ("round", Change::Removed)
        );
    }

    /// F-101, F-205: an edit of the left part lists its feature there alone.
    /// The right one is listed without fields, since its shape follows; what
    /// is its own, such as a text, is one of its fields. The way of its own
    /// it goes is the end of the link, and no feature is new then.
    #[test]
    fn a_mirrored_part_lists_whose_image_it_is_and_no_features() {
        let link = |text: &str| {
            json!({ "schema_version": 1, "part": "right", "bodies": [], "features": [],
                    "mirrored": { "of": "left", "plane": "XZ", "intent": "i-2",
                                  "texts": { "side": text } } })
        };
        let left = |distance: &str| {
            let mut graph = plate(distance, None);
            graph["part"] = json!("left");
            graph["aliases"] = json!({ "top": "body.end" });
            graph
        };
        let alone = state(ChangeSet::default().set_part("left", left("4 mm")));
        let pair = {
            let mut pair = alone.clone();
            pair.apply(&ChangeSet::default().set_part("right", link("R")))
                .unwrap();
            pair
        };
        let after = |change: ChangeSet| {
            let mut after = pair.clone();
            after.apply(&change).unwrap();
            after
        };
        let none = BTreeMap::new();
        let of = |was: &ProjectState, now: &ProjectState, part: &str| {
            let ghost = vec![ghost("left"), ghost("right")];
            let preview = view(was, now, ghost, &none, &none);
            let part = preview.parts.iter().find(|p| p.part == part);
            let part = part.unwrap().clone();
            let fields: Vec<_> = part
                .fields
                .into_iter()
                .map(|f| (f.field, f.before, f.after))
                .collect();
            (part.change, fields, part.features.len())
        };

        let (change, fields, features) = of(&alone, &pair, "right");
        assert_eq!((change, features), (Change::Added, 0));
        for (field, value) in [
            ("mirrored.of", "left"),
            ("mirrored.plane", "XZ"),
            ("mirrored.texts.side", "R"),
        ] {
            let field = (field.to_string(), None, Some(json!(value)));
            assert!(fields.contains(&field), "{field:?} in {fields:?}");
        }
        assert!(!fields.iter().any(|(field, ..)| field.contains("intent")));

        let longer = after(ChangeSet::default().set_part("left", left("6 mm")));
        assert_eq!(of(&pair, &longer, "left").2, 1);
        assert_eq!(of(&pair, &longer, "right"), (Change::Changed, vec![], 0));

        let said = after(ChangeSet::default().set_part("right", link("RE")));
        let field = (
            "mirrored.texts.side".into(),
            Some(json!("R")),
            Some(json!("RE")),
        );
        assert_eq!(of(&pair, &said, "right"), (Change::Changed, vec![field], 0));

        let free = mirrored::set_free(pair.part("right").unwrap());
        let free = after(ChangeSet::default().set_part("right", free));
        let (_, fields, features) = of(&pair, &free, "right");
        assert_eq!(features, 0);
        let gone = |(field, _, after): &(String, _, Option<Value>)| {
            field.starts_with("mirrored") && after.is_none()
        };
        assert!(!fields.is_empty() && fields.iter().all(gone), "{fields:?}");
    }

    /// F-803, F-205: a split lists the cut at the part, and what comes of it
    /// says whose piece it is, the pin that joins the two included.
    #[test]
    fn a_split_lists_the_cut_and_whose_piece_each_part_is() {
        let named = |id: &str| {
            let mut graph = plate("4 mm", None);
            graph["part"] = json!(id);
            graph
        };
        let mut cut = named("floor");
        cut["split"] = json!({
            "cuts": [{ "id": "c1", "across": "X", "at": "2 mm" }],
            "joints": [{ "id": "j", "cut": "c1", "between": ["floor_1", "floor_2"],
                         "kind": "pins", "loose": "j_pin" }],
        });
        let piece = |id: &str, number: u32, side: &str| {
            json!({ "schema_version": 1, "part": id, "bodies": [], "features": [],
                    "piece": { "of": "floor", "number": number, "sides": { "c1": side }, "intent": "i-2" } })
        };
        let whole = state(ChangeSet::default().set_part("floor", named("floor")));
        let mut split = whole.clone();
        let change = ChangeSet::default()
            .set_part("floor", cut)
            .set_part("floor_1", piece("floor_1", 1, "before"))
            .set_part("floor_2", piece("floor_2", 2, "after"))
            .set_part("j_pin", named("j_pin"));
        split.apply(&change).unwrap();
        let none = BTreeMap::new();
        let fields = |was: &ProjectState, now: &ProjectState, part: &str| {
            let preview = view(was, now, Vec::new(), &none, &none);
            let part = preview.parts.iter().find(|p| p.part == part);
            let fields = part.unwrap().fields.clone().into_iter();
            let fields =
                fields.filter(|f| f.field.starts_with("split") || f.field.starts_with("piece"));
            fields
                .map(|f| (f.field, f.before, f.after))
                .collect::<Vec<_>>()
        };
        let new = |field: &str, value: Value| (field.to_string(), None, Some(value));
        assert_eq!(
            fields(&whole, &split, "floor"),
            [new("split.c1", json!("X 2 mm"))]
        );
        assert_eq!(
            fields(&whole, &split, "floor_2"),
            [
                new("piece.number", json!(2)),
                new("piece.of", json!("floor"))
            ]
        );
        assert_eq!(
            fields(&whole, &split, "j_pin"),
            [new("piece.of", json!("floor"))]
        );
        // The way back takes the pin out with the pieces.
        assert_eq!(fields(&split, &whole, "j_pin"), []);
    }

    /// A part the change adds lists its features as added; a part it
    /// removes lists none, and keeps only what it measured before.
    #[test]
    fn added_and_removed_parts() {
        let committed = state(ChangeSet::default().set_part("old", plate("4 mm", None)));
        let staged = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let before = BTreeMap::from([("old".to_string(), measured(4.0, 800.0))]);
        let after = BTreeMap::from([("plate".to_string(), measured(4.0, 800.0))]);
        let preview = view(&committed, &staged, vec![ghost("plate")], &before, &after);
        let kinds: Vec<(&str, Change)> = preview
            .parts
            .iter()
            .map(|p| (p.part.as_str(), p.change))
            .collect();
        assert_eq!(kinds, [("plate", Change::Added), ("old", Change::Removed)]);
        let added = &preview.parts[0];
        assert!(added.features.iter().all(|f| f.change == Change::Added));
        assert_eq!(added.features.len(), 2);
        assert!(added.before.is_none() && added.after.is_some());
        let removed = &preview.parts[1];
        assert!(removed.features.is_empty());
        assert!(removed.before.is_some() && removed.after.is_none());
    }

    /// F-600: a new material changes a part's mass and nothing else, and
    /// the part is still listed, with the mass on both sides. A part whose
    /// mass stays is not.
    #[test]
    fn a_part_whose_mass_alone_changes_is_listed() {
        let both = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let weighed = |material: &str, mass_g: f64| Measured {
            weight: Some(Weight {
                volume_mm3: 800.0,
                mass_g,
                centre_of_mass_mm: [0.0, 0.0, 2.0],
                inertia_g_mm2: [1.0, 1.0, 1.0, 0.0, 0.0, 0.0],
                material: material.into(),
                density_g_per_cm3: 1.25,
                material_source: format!("default:{}", material.to_lowercase()),
                wall_count: 2,
                line_width_mm: 0.42,
                infill_pct: 15.0,
                accuracy_pct: 15.0,
            }),
            ..measured(4.0, 800.0)
        };
        let before = BTreeMap::from([("plate".to_string(), weighed("PLA", 0.99))]);
        let after = BTreeMap::from([("plate".to_string(), weighed("PETG", 1.0))]);
        let shown = view(&both, &both, Vec::new(), &before, &after);
        assert_eq!(shown.parts.len(), 1);
        let plate = &shown.parts[0];
        assert!(plate.features.is_empty() && plate.fields.is_empty());
        let material = |side: &Option<Measured>| {
            let weight = side.as_ref().and_then(|m| m.weight.as_ref());
            weight.map(|w| w.material.clone())
        };
        assert_eq!(material(&plate.before).as_deref(), Some("PLA"));
        assert_eq!(material(&plate.after).as_deref(), Some("PETG"));
        let same = view(&both, &both, Vec::new(), &before, &before);
        assert!(same.parts.is_empty());
    }

    /// F-101: a loft the change makes swing out too far is named with its
    /// two profiles; a calm one, and one the change leaves as it was, are
    /// not.
    #[test]
    fn a_loft_that_swings_out_is_named() {
        let committed = state(ChangeSet::default().set_part("plate", plate("4 mm", None)));
        let staged = state(ChangeSet::default().set_part("plate", plate("7 mm", None)));
        let lofted = |z: f64, lofts: &[(&str, f64)]| {
            let features: Vec<Value> = lofts
                .iter()
                .map(|(id, mm)| {
                    json!({ "id": id, "swing":
                        { "mm": mm, "thickness_mm": 20.0, "between": ["low", "high"] } })
                })
                .collect();
            let measured = Measured::of(&json!({ "features": features, "bodies": { "main": {
                "volume_mm3": 1.0, "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [1.0, 1.0, z] }
            } } }));
            BTreeMap::from([("plate".to_string(), measured.unwrap())])
        };
        let before = lofted(4.0, &[("neck", 1.5), ("spout", 0.2)]);
        let after = lofted(7.0, &[("neck", 1.5), ("spout", 1.7), ("foot", 0.9)]);
        let shown = view(&committed, &staged, Vec::new(), &before, &after);
        assert_eq!(
            serde_json::to_value(&shown.swings).unwrap(),
            json!([{ "part": "plate", "feature": "spout", "stray_mm": 1.7,
                "between": ["low", "high"] }])
        );
    }

    /// A rebuild's bodies are measured together: the box around them all
    /// and their volume.
    #[test]
    fn a_rebuild_is_measured_over_its_bodies() {
        let result = json!({ "part": "plate", "bodies": {
            "main": { "volume_mm3": 100.0, "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": [10.0, 5.0, 2.0] } },
            "cutter": { "volume_mm3": 20.0, "bbox_mm": { "min": [-5.0, 1.0, 1.0], "max": [1.0, 2.0, 8.0] } },
            "bare": {}
        } });
        let measured = Measured::of(&result).unwrap();
        assert_eq!(measured.size_mm, [15.0, 5.0, 8.0]);
        assert_eq!(measured.min_mm, [-5.0, 0.0, 0.0]);
        assert_eq!(measured.volume_mm3, 120.0);
        assert_eq!(Measured::of(&Value::Null), None);
        assert_eq!(Measured::of(&json!({ "bodies": { "main": {} } })), None);
    }
}
