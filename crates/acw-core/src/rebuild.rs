//! The `rebuild_part` request: a part's features with every quantity
//! resolved to a number (architecture, "Worker API"; AD-04, NF-21).
//!
//! The worker never sees an expression or an alias. Lengths go out in
//! millimetres under `<name>_mm`, as tool inputs name them (Appendix A,
//! 2.1); face references go out as face names. Suppressed features are left
//! out, so their names do not exist (F-107). Each feature carries the
//! SHA-256 of its resolved inputs, which the worker's cache keys build on
//! (AD-15).
//!
//! Before it resolves anything, the core checks the rules of Appendix B,
//! section 6, that a rebuild depends on: ids, references, targets, bodies
//! and aliases. A broken rule is an [`Error::Feature`] that names the
//! feature and the field. Rule 6 (intent records) needs the project state,
//! so [`part_request`] checks it, and the one-body rule belongs to the
//! commit check: a turn may make a helper body before the `boolean` that
//! uses it up.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::Arc;

use serde::Deserialize as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::assembly::Pose;
use crate::carried;
use crate::component;
use crate::drawing;
use crate::error::Error;
use crate::expr::parse;
use crate::fits::{ArmUse, FitPoint, FitSize, FitUse, Fits, TailUse};
use crate::graph::{
    self, AlignmentPin, AxisRef, BaseAxis, BasePlane, Boolean, BooleanOperation, Chamfer, Circle,
    CircleEntity, Component, Count, CrossPartRef, Direction, Dovetail, DovetailEnd, Drawing,
    Entity, Expect, Extrude, FaceRef, Feature, FileUnit, Fillet, FitClass, FitCorrection, Hole,
    HoleAt, HoleKind, HolePoint, Import, InterfaceRef, JointAt, Loft, MAIN_BODY, Mirror,
    NamedEdgeRef, Operation, PartGraph, Pattern, Pin, PinEnd, PlaneRef, Point, Polygon, Rect,
    Revolve, Roof, RoofShape, SCHEMA_VERSION, Shell, ShellDirection, Sketch, SketchOn, SketchPlane,
    Slot, SlotRun, Smooth, SnapEnd, SnapFit, SplineEntity, SplitEnd, SplitJoint, SplitShape,
    StandardAt, StandardPart, Sweep, Text, TextStyle, Tilt, Up, Wing,
};
use crate::interface::{self, Drawn, HOLE_POINTS, Interface, Joint, Made, Outline, Spot};
use crate::memo::{Around, Memo};
use crate::mirrored;
use crate::names::{FaceName, Key, Role, Tail, is_identifier};
use crate::params::Evaluation;
use crate::pieces;
use crate::reference::{self, Format};
use crate::shape::{self, Across, Curve};
use crate::sketch_frame::{SketchFrame, in_plane};
use crate::spline::{self, Spline};
use crate::standard;
use crate::state::ProjectState;
use crate::units::Dimension;
use crate::why::Why;

mod gear;

use acw_rules::airfoil::Naca4;
use acw_rules::component::InImage;
use acw_rules::feedback::FitBasis;
use acw_rules::fit::FitTable;
use acw_rules::hole::{self, FitValue};
use acw_rules::joint::{self, DOVETAIL_WIDTH_PER_DEPTH, PinKind};
use acw_rules::lettering;
use acw_rules::snap;
use acw_rules::split;

/// A revolve's default angle, and the most it may turn.
const FULL_TURN_DEG: f64 = 360.0;

const QUARTER_TURN_DEG: f64 = 90.0;

/// How close to 360 deg an angle counts as a full turn, so `2 * pi rad`
/// is one whatever the rounding (NF-09).
const TURN_EPS_DEG: f64 = 1e-9;

/// How close a sketch line must lie to a revolve axis to lie on it: the
/// kernel's own confusion tolerance, so the core and the worker agree.
const ON_AXIS_MM: f64 = 1e-7;

/// How far a count may lie from a whole number and still count as one.
const WHOLE_EPS: f64 = 1e-9;

/// The depth of a hole, or the distance of a cut, that runs through the
/// whole part (Appendix B, 4.3).
pub(crate) const THROUGH: &str = "through";

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

/// The `rebuild_part` parameters for `graph`, with `values` from the
/// project's parameters. Outside a project the part has no manufacturing
/// target, so a hole by kind, a pin's hole or a dovetail's slot is refused;
/// [`part_request`] gives a project's part its fit table.
pub fn request(graph: &PartGraph, values: &Evaluation) -> Result<Value, Error> {
    let fits = Fits::Missing(
        "the request is made outside a project, so the part has no manufacturing target".into(),
    );
    build(graph, values, &fits, &Pinned::default()).map(|b| b.request)
}

/// What a part takes from the project beside its parameters and its target.
#[derive(Debug, Clone, PartialEq)]
pub struct Pinned {
    /// The components `components.lock` pins, by id, each read or with why
    /// it cannot be (F-402).
    pub components: BTreeMap<String, Result<component::Spec, String>>,
    /// The files `references.lock` lists, by their names in `references/`
    /// (F-700).
    pub files: BTreeSet<String>,
    /// The project's scale, for the files of a thing at its real size
    /// (F-103).
    pub scale: f64,
    /// The interfaces the part takes a side of, by name, each as it lies in
    /// the part or with why that is not known (F-118).
    pub interfaces: BTreeMap<String, Result<Laid, String>>,
    /// The components that stand in the project by themselves and that the
    /// part has holes for, by their places, each as it lies in the part or
    /// with why that is not known (F-404).
    pub placed: BTreeMap<String, Result<Beside, String>>,
}

/// A component that stands beside a part, where it lies in it (F-404).
#[derive(Debug, Clone, PartialEq)]
pub struct Beside {
    pub spec: component::Spec,
    /// Its own space in the part's.
    pub seat: Pose,
}

/// An interface where it lies in a part (F-118).
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    pub interface: Interface,
    /// The hole pattern around its middle.
    pub holes: Vec<Spot>,
    pub outline: Option<Drawn>,
    /// Its own space in the part's.
    pub seat: Pose,
}

impl Default for Pinned {
    fn default() -> Self {
        Self {
            components: BTreeMap::new(),
            files: BTreeSet::new(),
            scale: 1.0,
            interfaces: BTreeMap::new(),
            placed: BTreeMap::new(),
        }
    }
}

/// What `graph`, the part `part`, takes from the project: the components
/// and files it places and the interfaces it meets others at. What the
/// project does not have is left out: the rebuild says so.
fn pinned(state: &ProjectState, values: &Evaluation, part: &str, graph: &PartGraph) -> Pinned {
    let mut pinned = Pinned {
        scale: state.scale(),
        ..Pinned::default()
    };
    for feature in &graph.features {
        match feature {
            Feature::Component(f) => {
                if let Some(spec) = state.component(&f.component) {
                    let spec = component::pinned(&f.component, spec);
                    pinned.components.insert(f.component.clone(), spec);
                }
            }
            Feature::Import(f) if state.reference(&f.file).is_some() => {
                pinned.files.insert(f.file.clone());
            }
            Feature::Sketch(Sketch {
                drawn_over: Some(file),
                ..
            }) if state.reference(file).is_some() => {
                pinned.files.insert(file.clone());
            }
            _ => {}
        }
    }
    for name in interface::named_in(graph) {
        let Some(shared) = state.interface(name) else {
            continue;
        };
        let laid = || {
            let numbers = shared.resolve(name, state, values);
            let numbers = numbers.map_err(|err| err.to_string())?;
            Ok(Laid {
                interface: shared.clone(),
                holes: numbers.holes,
                outline: numbers.outline,
                seat: interface::seat_in(state, values, name, part)?,
            })
        };
        pinned.interfaces.insert(name.to_owned(), laid());
    }
    for place in carried::named_in(graph) {
        let beside = || {
            Ok(Beside {
                spec: carried::set_at(state, values, place)?,
                seat: carried::seat_in(state, values, place, part)?,
            })
        };
        pinned.placed.insert(place.to_owned(), beside());
    }
    pinned
}

/// A part's `rebuild_part` request, and what its target decided: the
/// features whose numbers came from its fit table, and the snap-fit hooks
/// whose arms are as thick as its material allows, each in the order of the
/// features.
#[derive(Debug, Clone, PartialEq)]
pub struct Build {
    pub request: Value,
    pub fits: Vec<FitUse>,
    pub arms: Vec<ArmUse>,
    /// The tails of the wings in its sketches (F-101).
    pub tails: Vec<TailUse>,
    /// The holes, seats and joints a print of the part can be reported on
    /// (F-904), in the order of the features.
    pub points: Vec<FitPoint>,
    key: Memo<String>,
    shape: Memo<String>,
    version: Memo<String>,
}

impl Build {
    /// The [`request_key`] of its request.
    pub fn key(&self) -> &str {
        self.key.get(|| request_key(&self.request))
    }

    /// The [`shape_key`] of its request.
    pub fn shape(&self) -> &str {
        self.shape.get(|| shape_key(&self.request))
    }

    /// How it lies on the plate, as [`lies`] says it.
    pub fn lies(&self) -> String {
        lies(&self.request)
    }

    /// The same part with `orientation` as its request's, so that it lies on
    /// the plate in another way. None is the part as modeled.
    pub fn laid(&self, orientation: Option<Value>) -> Self {
        let mut request = as_modeled(&self.request);
        if let Some(orientation) = orientation {
            request[ORIENTATION] = orientation;
        }
        Self {
            request,
            fits: self.fits.clone(),
            arms: self.arms.clone(),
            tails: self.tails.clone(),
            points: self.points.clone(),
            key: Memo::default(),
            shape: Memo::default(),
            version: Memo::default(),
        }
    }

    /// The part's [`version`].
    pub fn version(&self) -> &str {
        self.version.get(|| version(&self.request))
    }
}

/// The `rebuild_part` parameters for `graph`, with `values` from the
/// project's parameters, `fits` for the features that take their numbers
/// from the fit table (F-503), and what the project has `pinned` for it: its
/// components and its files (F-407, F-700).
pub fn build(
    graph: &PartGraph,
    values: &Evaluation,
    fits: &Fits,
    pinned: &Pinned,
) -> Result<Build, Error> {
    let mut r = Resolver::new(graph, values, fits, pinned)?;
    let mut features = Vec::new();
    for (at, feature) in graph.features.iter().enumerate() {
        let common = feature.common();
        if common.suppressed {
            continue;
        }
        r.at = at;
        let mut resolved = match feature {
            Feature::Sketch(f) => r.sketch(f)?,
            Feature::Extrude(f) => r.extrude(f)?,
            Feature::Revolve(f) => r.revolve(f)?,
            Feature::Loft(f) => r.loft(f)?,
            Feature::Sweep(f) => r.sweep(f)?,
            Feature::Fillet(f) => r.fillet(f)?,
            Feature::Chamfer(f) => r.chamfer(f)?,
            Feature::Shell(f) => r.shell(f)?,
            Feature::Boolean(f) => r.boolean(f)?,
            Feature::Pattern(f) => r.pattern(f)?,
            Feature::Mirror(f) => r.mirror(f)?,
            Feature::Hole(f) => r.hole(f)?,
            Feature::StandardPart(f) => r.standard_part(f)?,
            Feature::Component(f) => r.component(f)?,
            Feature::Import(f) => r.import(f)?,
            Feature::Pin(f) => r.pin(&PinView::joint(f))?,
            Feature::AlignmentPin(f) => r.pin(&PinView::alignment(f))?,
            Feature::Dovetail(f) => r.dovetail(f)?,
            Feature::SnapFit(f) => r.snap_fit(f)?,
            Feature::SplitJoint(f) => r.split_joint(f)?,
            Feature::Text(f) => r.text(f)?,
            Feature::Gear(f) => r.gear(f)?,
            Feature::MirrorImage(f) => r.mirror_image(f)?,
            Feature::CutPiece(f) => r.cut_piece(f)?,
        };
        let hash = hash(&resolved);
        if let Value::Object(map) = &mut resolved {
            map.insert("hash".into(), Value::String(hash));
        }
        features.push(resolved);
    }
    let mut request = json!({ "part": graph.part, "features": features });
    if let Some(orientation) = orientation(graph)? {
        request[ORIENTATION] = orientation;
    }
    Ok(Build {
        request,
        fits: r.fit_uses,
        arms: r.arm_uses,
        tails: r.tail_uses,
        points: r.fit_points,
        key: Memo::default(),
        shape: Memo::default(),
        version: Memo::default(),
    })
}

/// The field of a request that says how the part lies on the plate (F-506).
const ORIENTATION: &str = "orientation";

/// The `orientation` of `graph`'s request: the face that lies on the plate,
/// or the direction that points up. None for a part that prints as modeled.
///
/// The name of a face that is gone goes out all the same: an edit may take
/// away the face a part lies on, and the rebuild then says so beside its
/// result, without failing (AD-17). So only a graph that could never say
/// how the part lies is an error.
fn orientation(graph: &PartGraph) -> Result<Option<Value>, Error> {
    let Some(orientation) = &graph.orientation else {
        return Ok(None);
    };
    let error = |field: &str, message: String| Error::Feature {
        part: graph.part.clone(),
        feature: String::new(),
        field: field.to_owned(),
        message,
        slip: false,
        why: None,
    };
    match (&orientation.face, orientation.up) {
        (Some(_), Some(_)) => Err(error(
            ORIENTATION,
            "an orientation takes a face or the direction that points up, not both".into(),
        )),
        (Some(face), None) => {
            FaceName::parse(face).map_err(|m| error("orientation.face", m))?;
            Ok(Some(json!({ "face": face })))
        }
        (None, None | Some(Up::PlusZ)) => Ok(None),
        (None, Some(up)) => Ok(Some(json!({ "up": up }))),
    }
}

/// `request` for the part as modeled, however it prints.
pub fn as_modeled(request: &Value) -> Value {
    let mut out = request.clone();
    if let Some(fields) = out.as_object_mut() {
        fields.remove(ORIENTATION);
    }
    out
}

/// How the part of `request` lies on the plate, as one word: `face:` and
/// the face that lies on it, or `up:` and the direction that points up.
/// Empty for a part that prints as modeled. What depends on how the part
/// lies is kept under this beside the part's version.
pub fn lies(request: &Value) -> String {
    ["face", "up"]
        .iter()
        .find_map(|kind| {
            let how = request.get(ORIENTATION)?.get(kind)?.as_str()?;
            Some(format!("{kind}:{how}"))
        })
        .unwrap_or_default()
}

/// The `rebuild_part` request for part `id` of `state`, or None when the
/// state has no such part. `values` are the state's parameters, evaluated
/// once for all its parts. A graph that does not read as Appendix B says is
/// an [`Error::Feature`] that names the part.
///
/// The state holds the intent records too, so this is where rule 6 of
/// Appendix B, section 6, is checked: every feature, suppressed or not,
/// names a record the state has (F-207). It comes after the rules the
/// graph alone decides, in the appendix's order.
pub fn part_request(
    state: &ProjectState,
    id: &str,
    values: &Evaluation,
) -> Result<Option<Value>, Error> {
    Ok(part_build(state, id, values)?.map(|b| b.request.clone()))
}

/// As [`part_request`], with the holes whose numbers came from the part's
/// fit table: the fit table of the target the part is made for, as
/// `targets.lock` pins it (AD-13).
///
/// The state keeps the build until a change alters it, so asking again costs
/// nothing (NF-03). An error is not kept.
pub fn part_build(
    state: &ProjectState,
    id: &str,
    values: &Evaluation,
) -> Result<Option<Arc<Build>>, Error> {
    // A build with other values than the state's own is nobody's to keep.
    let own = std::ptr::eq(values, state.params().evaluate().as_ref());
    if own && let Some(build) = state.builds().get(id) {
        return Ok(Some(build));
    }
    let Some(graph) = state.part(id) else {
        return Ok(None);
    };
    let graph = PartGraph::deserialize(graph).map_err(|e| Error::Feature {
        part: id.to_string(),
        feature: String::new(),
        field: String::new(),
        message: format!("the feature graph does not read: {e}"),
        slip: false,
        why: None,
    })?;
    if let Some(link) = &graph.mirrored
        && graph.features.is_empty()
    {
        return Err(Error::Feature {
            part: id.to_string(),
            feature: String::new(),
            field: "mirrored.of".into(),
            message: mirrored::missing(state, &link.of),
            slip: false,
            why: None,
        });
    }
    if let Some(link) = &graph.piece
        && !(graph.features.iter()).any(|f| matches!(f, Feature::CutPiece(_)))
    {
        return Err(Error::Feature {
            part: id.to_string(),
            feature: String::new(),
            field: "piece.of".into(),
            message: pieces::missing(state, link),
            slip: false,
            why: None,
        });
    }
    // Reading the target costs a little, so only a part with a feature
    // that takes the fit table reads it.
    let fits = if graph.features.iter().any(takes_fits) {
        Fits::of_part(state, id)
    } else {
        Fits::Missing(format!(
            "part {id:?} has no hole by kind, pin hole, dovetail slot, snap fit, split joint or wing"
        ))
    };
    let built = Arc::new(build(
        &graph,
        values,
        &fits,
        // What lies in the original lies at the mirrored place in its image,
        // and what lies in the whole part in its pieces.
        &pinned(state, values, pieces::source(state, id), &graph),
    )?);
    // Rule 6, after rules 1 to 5: a broken reference is reported before a
    // missing record.
    for feature in &graph.features {
        let common = feature.common();
        if state.intent(common.intent).is_none() {
            return Err(Error::Feature {
                part: id.to_string(),
                feature: common.id.to_string(),
                field: "intent".into(),
                message: format!(
                    "intent.jsonl has no record {:?}; every feature keeps the record of why \
                     it exists (F-207)",
                    common.intent
                ),
                slip: false,
                why: None,
            });
        }
    }
    if own {
        let intents = graph.features.iter().map(|f| f.common().intent.to_owned());
        let places = carried::named_in(&graph);
        let around = Around {
            meets: !places.is_empty() || !interface::named_in(&graph).is_empty(),
            parts: (places.iter())
                .filter_map(|place| Some(state.placement(place)?.part.clone()))
                .collect(),
        };
        state
            .builds()
            .keep(id, built.clone(), intents.collect(), around);
    }
    Ok(Some(built))
}

/// Whether `feature` takes its numbers from the fit table: a hole by kind,
/// a pin's hole, a dovetail's slot, a snap fit's catch or the end of a split
/// part's joint that keeps the fit's clearance, or from the target's
/// material, which the table comes with: a snap fit's hook. A
/// plain hole with a correction reads it too, for the printer and the
/// material the correction holds for, one with a bridge for the layer
/// height, and a sketch with a wing for the thinnest wall.
fn takes_fits(feature: &Feature) -> bool {
    match feature {
        Feature::Hole(h) => {
            let plain = h.kind == HoleKind::Plain && h.fit_correction.is_none();
            (!plain || h.bridge) && !h.suppressed
        }
        Feature::Pin(p) => p.end == PinEnd::Hole && !p.suppressed,
        Feature::AlignmentPin(p) => p.end == PinEnd::Hole && !p.suppressed,
        Feature::Dovetail(d) => d.end == DovetailEnd::Slot && !d.suppressed,
        // A hook takes the material's strength, which comes with the table.
        Feature::SnapFit(s) => !s.suppressed,
        Feature::SplitJoint(j) => j.shape.takes_fit(j.end) && !j.suppressed,
        // The bore of a printed gear grows by the hole shrink (F-410).
        Feature::Gear(g) => g.bore.is_some() && !g.bought && !g.suppressed,
        // The tail of a wing goes by the thinnest wall that prints (F-101).
        Feature::Sketch(s) => {
            s.entities.iter().any(|e| matches!(e, Entity::Wing(_))) && !s.suppressed
        }
        _ => false,
    }
}

/// What a request's rebuild depends on, as one string: the part, the hash
/// of each feature in order, and how the part lies on the plate, whose box
/// the result holds. Two requests with the same key rebuild to the same
/// solid (NF-09), so a result can be kept under it.
pub fn request_key(request: &Value) -> String {
    let mut key = request
        .get("part")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    for feature in request
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        key.push(' ');
        key.push_str(feature.get("hash").and_then(Value::as_str).unwrap_or("-"));
    }
    let lies = lies(request);
    if !lies.is_empty() {
        key.push(' ');
        key.push_str(&lies);
    }
    key
}

/// What the shape of the part as modeled depends on, its bought parts
/// included: the SHA-256 of its request key, as lowercase hex. Unlike the
/// part's [`version`], it changes with a screw that is only placed in it.
pub fn shape_key(request: &Value) -> String {
    sha256_hex(request_key(&as_modeled(request)).as_bytes())
}

/// A part's version: the SHA-256 of its request key, as lowercase hex
/// (AD-14). The key holds the part and the hash of each feature's resolved
/// inputs in order, fit values included, so the version follows what the
/// geometry is built from and nothing else: undoing back to an earlier
/// state gives that state's version again, and renaming an alias or
/// rewording an intent changes nothing (architecture, "Manufacturing,
/// printer and part lifecycle"). Standard parts are not made with the part,
/// so they do not count, in a pattern's or a mirror's list either: a screw
/// placed for reference leaves a print current (F-401). One does count when
/// a feature that counts names a face of it, such as a sketch on a
/// bearing's top. A bought component is a reference too, and counts once a
/// feature that counts uses it, such as holes at its mounting points
/// (F-404). The same holds for an imported file (F-700). How the part lies on the plate turns the finished part
/// and changes nothing of it, so it does not count either (F-506).
pub fn version(request: &Value) -> String {
    let mut made = as_modeled(request);
    if let Some(features) = made.get_mut("features").and_then(Value::as_array_mut) {
        let mut unused = standard_features(features);
        // A name points at an earlier feature, so what counts is known from
        // the last feature to the first.
        for feature in features.iter().rev() {
            if !text(feature, "id").is_some_and(|id| unused.contains(id)) {
                used_faces(feature, &mut unused);
            }
        }
        features.retain(|feature| !text(feature, "id").is_some_and(|id| unused.contains(id)));
        for feature in features {
            leave_out(feature, &unused);
        }
    }
    sha256_hex(request_key(&made).as_bytes())
}

/// The ids of the features that place references and nothing else: standard
/// parts, components, imported files and bought gears, and the patterns and
/// mirrors of nothing but them.
/// It reads the features of a graph as well as those of a request.
pub fn standard_features(features: &[Value]) -> BTreeSet<String> {
    let mut standard: BTreeSet<String> = BTreeSet::new();
    for feature in features {
        let only = match text(feature, "type") {
            Some("standard_part" | "component" | "import") => true,
            Some("gear") => feature.get("bought").and_then(Value::as_bool) == Some(true),
            Some("pattern" | "mirror") => feature
                .get("features")
                .and_then(Value::as_array)
                .is_some_and(|listed| {
                    !listed.is_empty()
                        && listed
                            .iter()
                            .all(|id| id.as_str().is_some_and(|id| standard.contains(id)))
                }),
            _ => false,
        };
        if only {
            standard.extend(text(feature, "id").map(str::to_string));
        }
    }
    standard
}

/// The field of a request's hole that names the component feature whose
/// points it is drilled at.
const COMPONENT: &str = "component";

/// The field of a request's `mirror_image` that lists the components it
/// turns half round.
const HALF_TURNED: &str = "half_turned";

/// The text of `feature`'s field `name`.
fn text<'v>(feature: &'v Value, name: &str) -> Option<&'v str> {
    feature.get(name).and_then(Value::as_str)
}

/// Takes out of `unused` each feature that a face name in `value` goes
/// through: the feature that made the face, and those that copied it. A
/// component's id does the same: the holes at its points follow it.
fn used_faces(value: &Value, unused: &mut BTreeSet<String>) {
    fn through(name: &FaceName, unused: &mut BTreeSet<String>) {
        unused.remove(&name.feature);
        match &name.tail {
            Tail::Copy(inner) | Tail::Role(Role::Inner(inner)) => through(inner, unused),
            Tail::Role(_) => {}
        }
    }
    match value {
        Value::String(text) => {
            if let Ok(name) = FaceName::parse(text) {
                through(&name, unused);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| used_faces(item, unused)),
        Value::Object(fields) => {
            if let Some(component) = fields.get(COMPONENT).and_then(Value::as_str) {
                unused.remove(component);
            }
            fields.values().for_each(|field| used_faces(field, unused));
        }
        _ => {}
    }
}

/// Takes the features in `unused` off the list a pattern or a mirror
/// copies, or a mirror image turns half round, and hashes what is left, as if
/// they had never been listed.
fn leave_out(feature: &mut Value, unused: &BTreeSet<String>) {
    let Some(fields) = feature.as_object_mut() else {
        return;
    };
    let mut fewer = false;
    for key in ["features", HALF_TURNED] {
        let Some(listed) = fields.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        let before = listed.len();
        listed.retain(|id| !id.as_str().is_some_and(|id| unused.contains(id)));
        fewer |= listed.len() < before;
        if key == HALF_TURNED && listed.is_empty() {
            fields.remove(key);
        }
    }
    if !fewer {
        return;
    }
    fields.remove("hash");
    let digest = hash(feature);
    feature["hash"] = json!(digest);
}

/// The version of part `id` in `state` (AD-14), with `values` from the
/// state's parameters: [`version`] of its [`part_request`]. None when the
/// state has no such part; an error when the part's graph is refused, so it
/// has no version to print or compare (F-903).
pub fn part_version(
    state: &ProjectState,
    id: &str,
    values: &Evaluation,
) -> Result<Option<String>, Error> {
    Ok(part_build(state, id, values)?.map(|built| built.version().to_owned()))
}

/// The SHA-256 of a resolved feature, as lowercase hex, over its JSON with
/// keys in sorted order. The order is fixed here, not left to `serde_json`:
/// its maps would keep insertion order if any crate in a build turned on its
/// `preserve_order` feature, and cache keys build on this hash (AD-15).
fn hash(feature: &Value) -> String {
    let mut text = String::new();
    canonical(feature, &mut text);
    sha256_hex(text.as_bytes())
}

/// The SHA-256 of `bytes` as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        // Writing to a String cannot fail.
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// One side of shape `id` as the worker takes a curve.
fn drawn(id: &str, side: &shape::Side) -> Value {
    let name = match side.name.as_str() {
        "" => id.to_owned(),
        side => format!("{id}.{side}"),
    };
    match &side.curve {
        Curve::Line { from, to } => {
            json!({ "id": name, "line": { "from_mm": from, "to_mm": to } })
        }
        Curve::Arc { from, through, to } => {
            json!({ "id": name, "arc": { "from_mm": from, "through_mm": through, "to_mm": to } })
        }
        Curve::Circle { centre, d } => {
            json!({ "id": name, "circle": { "centre_mm": centre, "d_mm": d } })
        }
        Curve::Spline(spline) => json!({ "id": name, "spline": spline.to_request() }),
    }
}

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let sorted: BTreeMap<&String, &Value> = map.iter().collect();
            out.push('{');
            for (i, (key, item)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                canonical(item, out);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn expect(expect: Option<Expect>) -> &'static str {
    match expect.unwrap_or_default() {
        Expect::One => "one",
        Expect::All => "all",
    }
}

/// A feature's type with its article: "an extrude", "a loft".
fn kind(feature: &Feature) -> String {
    let name = feature.type_name();
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {name}")
}

fn operation(op: Operation) -> &'static str {
    match op {
        Operation::New => "new",
        Operation::Add => "add",
        Operation::Cut => "cut",
        Operation::Intersect => "intersect",
    }
}

fn boolean_operation(op: BooleanOperation) -> &'static str {
    match op {
        BooleanOperation::Add => "add",
        BooleanOperation::Cut => "cut",
        BooleanOperation::Intersect => "intersect",
    }
}

fn text_style(style: TextStyle) -> &'static str {
    match style {
        TextStyle::Engraved => "engraved",
        TextStyle::Raised => "raised",
    }
}

/// An outline of lines and arcs as the worker gets it: a line by its end, an
/// arc by a point on it and its end.
fn outline_json(outline: &lettering::Outline) -> Value {
    let curves: Vec<Value> = outline
        .curves
        .iter()
        .map(|curve| match curve {
            lettering::Curve::Line(to) => json!(to),
            lettering::Curve::Arc([mx, my], [x, y]) => json!([mx, my, x, y]),
        })
        .collect();
    json!({ "from_mm": outline.from, "curves": curves })
}

/// `mm` to the micrometre, as a message shows it.
fn shown(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

/// `mm` to the nearest nanometre, far below what the kernel tells apart, so
/// a request with many letters stays short.
pub(crate) fn to_nm(mm: f64) -> f64 {
    // Adding zero makes a negative zero a plain one.
    (mm * 1e6).round() / 1e6 + 0.0
}

pub(crate) fn hole_kind(kind: HoleKind) -> &'static str {
    match kind {
        HoleKind::Plain => "plain",
        HoleKind::Clearance => "clearance",
        HoleKind::HeatInsert => "heat_insert",
        HoleKind::Tapped => "tapped",
        HoleKind::CaptiveNut => "captive_nut",
        HoleKind::BearingSeat => "bearing_seat",
    }
}

/// Whether a hole runs through the part: its depth is `through`, or a plain
/// or clearance hole has no depth (Appendix B, 4.3). A captive nut's screw
/// hole runs through too; a heat insert's and a tapped hole stop at the
/// depth the rules engine gives, and a bearing seat at its shoulder, with
/// an opening through it.
fn through(f: &Hole) -> bool {
    match &f.depth {
        Some(depth) => depth.trim() == THROUGH,
        None => matches!(
            f.kind,
            HoleKind::Plain | HoleKind::Clearance | HoleKind::CaptiveNut
        ),
    }
}

/// Whether an extrusion cuts through the whole body, on whichever side of
/// its sketch the direction names (Appendix B, 4.3).
fn runs_through(f: &Extrude) -> bool {
    f.operation == Operation::Cut && f.distance.trim() == THROUGH
}

/// The rules engine's kind for a hole by kind, or None for a plain hole.
fn rules_kind(kind: HoleKind) -> Option<hole::HoleKind> {
    match kind {
        HoleKind::Plain => None,
        HoleKind::Clearance => Some(hole::HoleKind::Clearance),
        HoleKind::HeatInsert => Some(hole::HoleKind::HeatInsert),
        HoleKind::Tapped => Some(hole::HoleKind::Tapped),
        HoleKind::CaptiveNut => Some(hole::HoleKind::CaptiveNut),
        HoleKind::BearingSeat => Some(hole::HoleKind::BearingSeat),
    }
}

/// Whether a kind of hole takes its depth from the rules engine, so the
/// graph gives none (Appendix B, 4.3).
fn depth_from_rules(kind: HoleKind) -> bool {
    !matches!(kind, HoleKind::Plain | HoleKind::Clearance)
}

/// Why a feature cannot go at an element of the skeleton (Appendix B, 5.3).
const NOT_AT_THE_SKELETON: &str = "a feature does not go at the skeleton itself; an interface on \
                                   it has the points two parts share";

/// Where an interface lies in a part, as the worker gets it: the point of
/// its middle, its first axis and the way it faces, in the part's space.
fn seat(pose: &Pose) -> Value {
    let axis = |j: usize| pose.rotation.map(|row| row[j]);
    json!({ "origin_mm": pose.move_mm, "x": axis(0), "normal": axis(2) })
}

/// The points a feature's request has.
fn points_of(out: &mut Value) -> &mut Vec<Value> {
    if !out["points"].is_array() {
        out["points"] = Value::Array(Vec::new());
    }
    match &mut out["points"] {
        Value::Array(points) => points,
        _ => unreachable!("made an array above"),
    }
}

/// A place of an interface as the worker gets it, with the way it points
/// when what the interface's joint puts there points anywhere.
fn placed(joint: &Joint, spot: &Spot) -> Value {
    let mut out = json!({ "id": spot.id, "at_mm": spot.at });
    if joint.points() {
        out["toward_deg"] = json!(spot.toward_deg);
    }
    out
}

fn plane_name(plane: BasePlane) -> &'static str {
    match plane {
        BasePlane::Xy => "XY",
        BasePlane::Xz => "XZ",
        BasePlane::Yz => "YZ",
    }
}

fn ids(points: &[HolePoint]) -> Vec<&str> {
    points.iter().map(|p| p.id.as_str()).collect()
}

fn pin_end(end: PinEnd) -> &'static str {
    match end {
        PinEnd::Pin => "pin",
        PinEnd::Hole => "hole",
    }
}

fn dovetail_end(end: DovetailEnd) -> &'static str {
    match end {
        DovetailEnd::Tail => "tail",
        DovetailEnd::Slot => "slot",
    }
}

fn split_end(end: SplitEnd) -> &'static str {
    match end {
        SplitEnd::Plug => "plug",
        SplitEnd::Socket => "socket",
    }
}

fn snap_end(end: SnapEnd) -> &'static str {
    match end {
        SnapEnd::Hook => "hook",
        SnapEnd::Catch => "catch",
    }
}

/// Where a dovetail runs.
enum Run<'g> {
    /// In the face's frame, with the four expressions of its ends.
    Between {
        from: [f64; 2],
        to: [f64; 2],
        ends: [&'g str; 4],
    },
    /// At each place of an interface, with its length also as written.
    At {
        on: &'g InterfaceRef,
        length: f64,
        source: &'g str,
    },
}

impl Run<'_> {
    /// The expressions its length comes from.
    fn sources(&self) -> Vec<&str> {
        match self {
            Self::Between { ends, .. } => ends.to_vec(),
            Self::At { source, .. } => vec![source],
        }
    }
}

/// A pin or an alignment pin, which the core resolves alike (F-503): the
/// two types have the same fields, and the rules engine sizes them by
/// their kind.
struct PinView<'g> {
    id: &'g str,
    body: Option<&'g str>,
    on: &'g FaceRef,
    at: &'g HoleAt,
    end: PinEnd,
    diameter: &'g str,
    length: &'g str,
    fit: FitClass,
    correction: Option<&'g FitCorrection>,
    kind: PinKind,
}

impl<'g> PinView<'g> {
    fn joint(f: &'g Pin) -> Self {
        Self {
            id: &f.id,
            body: f.body.as_deref(),
            on: &f.on,
            at: &f.at,
            end: f.end,
            diameter: &f.diameter,
            length: &f.length,
            fit: f.fit,
            correction: f.fit_correction.as_ref(),
            kind: PinKind::Joint,
        }
    }

    fn alignment(f: &'g AlignmentPin) -> Self {
        Self {
            id: &f.id,
            body: f.body.as_deref(),
            on: &f.on,
            at: &f.at,
            end: f.end,
            diameter: &f.diameter,
            length: &f.length,
            fit: f.fit,
            correction: f.fit_correction.as_ref(),
            kind: PinKind::Alignment,
        }
    }

    fn type_name(&self) -> &'static str {
        match self.kind {
            PinKind::Joint => "pin",
            PinKind::Alignment => "alignment_pin",
        }
    }

    /// What the feature makes, for a message.
    fn what(&self) -> &'static str {
        match (self.kind, self.end) {
            (PinKind::Joint, PinEnd::Pin) => "a pin",
            (PinKind::Joint, PinEnd::Hole) => "a pin's hole",
            (PinKind::Alignment, PinEnd::Pin) => "an alignment pin",
            (PinKind::Alignment, PinEnd::Hole) => "an alignment pin's hole",
        }
    }
}

/// What a feature's own fit correction (F-904) comes to as the part is made
/// and drawn now.
#[derive(Debug, Clone, Copy, Default)]
struct OwnFit {
    /// The value it takes in place of the fit table's, in mm per side.
    per_side: Option<f64>,
    /// The row of the fit table that stands for, while it holds.
    value: Option<FitValue>,
    /// The size the correction was made at, where the feature has another
    /// one now, so it takes the fit table's value.
    waits_for_mm: Option<f64>,
}

/// `mm` kept to the micrometre, as the rules engine keeps every size.
fn to_um(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

struct Resolver<'g> {
    graph: &'g PartGraph,
    values: &'g Evaluation,
    /// Every feature by id, with its place in the list.
    index: BTreeMap<&'g str, (usize, &'g Feature)>,
    /// The place of the feature being resolved.
    at: usize,
    /// Bodies made so far.
    made: BTreeSet<&'g str>,
    /// The body that carries each face-making feature's faces. A sketch on
    /// a face works on that body.
    faces_on: BTreeMap<&'g str, &'g str>,
    /// Bodies a boolean used up, with that boolean's id (rule 4).
    used: BTreeMap<&'g str, &'g str>,
    /// Where holes by kind, pin holes and dovetail slots take their
    /// numbers from.
    fits: &'g Fits,
    /// The features that took numbers from the fit table, in order.
    fit_uses: Vec<FitUse>,
    /// The snap-fit hooks sized from the target's material, in order.
    arm_uses: Vec<ArmUse>,
    tail_uses: Vec<TailUse>,
    /// The holes, seats and joints a print can be reported on (F-904).
    fit_points: Vec<FitPoint>,
    /// The features resolved so far that place references and nothing else
    /// ([`standard_features`]). They work on no body.
    standard: BTreeSet<&'g str>,
    /// What the project holds for the part (F-402, F-700).
    pinned: &'g Pinned,
}

impl<'g> Resolver<'g> {
    fn new(
        graph: &'g PartGraph,
        values: &'g Evaluation,
        fits: &'g Fits,
        pinned: &'g Pinned,
    ) -> Result<Self, Error> {
        if graph.schema_version != SCHEMA_VERSION {
            return Err(Error::BadPart {
                id: graph.part.clone(),
                reason: "the file is not schema_version 1",
            });
        }
        let mut r = Self {
            graph,
            values,
            index: BTreeMap::new(),
            at: 0,
            made: BTreeSet::new(),
            faces_on: BTreeMap::new(),
            used: BTreeMap::new(),
            fits,
            fit_uses: Vec::new(),
            arm_uses: Vec::new(),
            tail_uses: Vec::new(),
            fit_points: Vec::new(),
            standard: BTreeSet::new(),
            pinned,
        };
        // Rule 1: ids are identifiers and unique.
        let mut bodies = BTreeSet::new();
        for (i, body) in graph.bodies.iter().enumerate() {
            let field = format!("bodies[{i}]");
            if !is_identifier(body) {
                return Err(r.error("", &field, format!("{body:?} is not an id")));
            }
            if !bodies.insert(body.as_str()) {
                return Err(r.error("", &field, format!("body {body:?} is listed twice")));
            }
        }
        for (at, feature) in graph.features.iter().enumerate() {
            let id = feature.common().id;
            if !is_identifier(id) {
                return Err(r.error(id, "id", "a feature id matches [a-z][a-z0-9_]*"));
            }
            if r.index.insert(id, (at, feature)).is_some() {
                return Err(r.error(id, "id", "another feature has this id"));
            }
        }
        // Rule 5: an alias points at a face name that some feature makes.
        for (alias, target) in &graph.aliases {
            let field = format!("aliases.{alias}");
            if !is_identifier(alias) {
                return Err(r.error("", &field, "an alias matches [a-z][a-z0-9_]*"));
            }
            if graph.aliases.contains_key(target) {
                return Err(r.error(
                    "",
                    &field,
                    format!("{target:?} is another alias; an alias points at a face name"),
                ));
            }
            let name = FaceName::parse(target).map_err(|m| r.error("", &field, m))?;
            if !r.index.contains_key(name.feature.as_str()) {
                return Err(r.error(
                    "",
                    &field,
                    format!("{target:?}: no feature {:?} in this part", name.feature),
                ));
            }
            r.makes(&name)
                .map_err(|m| r.error("", &field, format!("{target:?}: {m}")))?;
        }
        Ok(r)
    }

    fn error(&self, feature: &str, field: &str, message: impl Into<String>) -> Error {
        Error::Feature {
            part: self.graph.part.clone(),
            feature: feature.to_owned(),
            field: field.to_owned(),
            message: message.into(),
            slip: false,
            why: None,
        }
    }

    /// As [`Self::error`], for a value that is wrong as it stands there,
    /// such as an angle for a length, a screw size that does not exist or
    /// the name of a sketch the part does not have. Only another value mends
    /// it (F-107, F-214).
    fn slip(&self, feature: &str, field: &str, message: impl Into<String>) -> Error {
        let mut err = self.error(feature, field, message);
        if let Error::Feature { slip, .. } = &mut err {
            *slip = true;
        }
        err
    }

    /// `source` gives a value out of its range. That is a slip when the
    /// value was typed so. One worked out from other sizes, such as
    /// `plate_t - 3 mm`, may come right again by another change.
    fn out_of_range(
        &self,
        feature: &str,
        field: &str,
        source: &str,
        message: impl Into<String>,
    ) -> Error {
        if self.values.is_typed(source) {
            self.slip(feature, field, message)
        } else {
            self.error(feature, field, message)
        }
    }

    /// The values of `sources` do not go together, though each could be
    /// right. That is a slip when all of them were typed into the feature
    /// itself: when one follows a parameter, that one may be what gives way.
    fn at_odds(
        &self,
        feature: &str,
        field: &str,
        sources: &[&str],
        message: impl Into<String>,
    ) -> Error {
        let plain = |source: &&str| parse(source).is_ok_and(|expr| expr.names().is_empty());
        if sources.iter().all(plain) {
            self.slip(feature, field, message)
        } else {
            self.error(feature, field, message)
        }
    }

    fn quantity(
        &self,
        feature: &str,
        field: &str,
        source: &str,
        dim: Dimension,
    ) -> Result<f64, Error> {
        self.values.resolve(source, dim).map_err(|err| {
            let message = format!("{source:?}: {err}");
            let why = Why::of(&err);
            let refused = match err {
                // No number comes out, though the expression is a right one:
                // a size it uses has the wrong value.
                Error::DivisionByZero
                | Error::NotFinite
                | Error::PowerOutOfRange
                | Error::Upstream { .. } => self.out_of_range(feature, field, source, message),
                _ => self.slip(feature, field, message),
            };
            match why {
                Some(why) => refused.because(why),
                None => refused,
            }
        })
    }

    fn positive(&self, feature: &str, field: &str, source: &str) -> Result<f64, Error> {
        let value = self.quantity(feature, field, source, Dimension::LENGTH)?;
        if value > 0.0 {
            Ok(value)
        } else {
            let message = format!("{source:?} is {value} mm; it must be above zero");
            let value = value.to_string();
            Err(self
                .out_of_range(feature, field, source, message)
                .because(Why::NotAboveZero { value }))
        }
    }

    fn point(&self, feature: &str, field: &str, point: &Point) -> Result<Value, Error> {
        self.place(feature, field, point).map(|p| json!(p))
    }

    fn place(&self, feature: &str, field: &str, point: &Point) -> Result<[f64; 2], Error> {
        let x = self.quantity(
            feature,
            &format!("{field}[0]"),
            &point[0],
            Dimension::LENGTH,
        )?;
        let y = self.quantity(
            feature,
            &format!("{field}[1]"),
            &point[1],
            Dimension::LENGTH,
        )?;
        Ok([x, y])
    }

    /// An earlier feature by id (rules 2 and 3). A sketch or an imported file
    /// from before the part was mirrored lies where the part was, so nothing
    /// after it takes one.
    fn earlier(&self, id: &str, field: &str, target: &str) -> Result<&'g Feature, Error> {
        match self.index.get(target) {
            Some(&(at, Feature::Sketch(_) | Feature::Import(_)))
                if at < self.at && self.images_after(at).any(|(image, _)| image < self.at) =>
            {
                Err(self.slip(
                    id,
                    field,
                    format!(
                        "{target:?} is from before the part was mirrored; draw a new sketch after \
                         that"
                    ),
                ))
            }
            Some(&(at, feature)) if at < self.at => Ok(feature),
            Some(_) => Err(self.slip(
                id,
                field,
                format!("feature {target:?} comes later; only an earlier feature can be named"),
            )),
            None => Err(self.slip(id, field, format!("no feature {target:?} in this part"))),
        }
    }

    /// The features after place `at` that mirror the whole part, with their
    /// places.
    fn images_after(&self, at: usize) -> impl Iterator<Item = (usize, &'g graph::MirrorImage)> {
        let later = self.graph.features.iter().enumerate().skip(at + 1);
        later.filter_map(|(place, feature)| match feature {
            Feature::MirrorImage(image) if !image.suppressed => Some((place, image)),
            _ => None,
        })
    }

    /// Whether the feature `name` starts with makes a face of that name
    /// (Appendix B, section 4.3). Types that are not rebuilt yet are
    /// checked when they are.
    fn makes(&self, name: &FaceName) -> Result<(), String> {
        let Some(&(_, feature)) = self.index.get(name.feature.as_str()) else {
            return Err(format!("no feature {:?} in this part", name.feature));
        };
        // The sketch whose entities name the sides, whether there are caps,
        // and the roles to list when the name asks for another.
        let (profile, caps, roles) = match feature {
            Feature::Sketch(_) => {
                return Err(format!(
                    "{:?} is a sketch, which makes no faces; the feature made from it does",
                    name.feature
                ));
            }
            // A cut through the body ends outside it, and a symmetric one
            // starts there too.
            Feature::Extrude(f) if runs_through(f) => (
                f.profile.as_str(),
                f.direction != Some(Direction::Symmetric) && name.tail != Tail::Role(Role::End),
                "a cut through the body makes side[<entity>], and start unless it is symmetric",
            ),
            Feature::Extrude(f) => (
                f.profile.as_str(),
                true,
                "an extrude makes start, end and side[<entity>]",
            ),
            Feature::Revolve(f) if self.full_turn(f) => (
                f.profile.as_str(),
                false,
                "a full turn makes side[<entity>] only; start and end need an angle below 360 deg",
            ),
            Feature::Revolve(f) => (
                f.profile.as_str(),
                true,
                "a revolve makes start, end and side[<entity>]",
            ),
            Feature::Loft(f) => {
                let Some(first) = f.profiles.first() else {
                    return Err(format!("loft {:?} has no profiles", name.feature));
                };
                (
                    first.as_str(),
                    true,
                    "a loft makes start, end and side[<entity of its first profile>]",
                )
            }
            Feature::Sweep(f) => (
                f.profile.as_str(),
                true,
                "a sweep makes start, end and side[<entity>]",
            ),
            Feature::Fillet(Fillet { edges, .. }) | Feature::Chamfer(Chamfer { edges, .. }) => {
                return Self::edge_faces(feature, edges, name);
            }
            Feature::Shell(f) => return self.inner_faces(f, name),
            Feature::Boolean(_) => {
                return Err(
                    "a boolean makes no faces; its body keeps the names of both bodies".into(),
                );
            }
            Feature::Pattern(f) => {
                let last = self.instances(f).map(|n| n - 1);
                return self.copy_faces(feature, &f.features, last, name);
            }
            Feature::Mirror(f) => return self.copy_faces(feature, &f.features, Some(1), name),
            Feature::Hole(f) => return self.hole_faces(f, name),
            Feature::StandardPart(f) => return self.standard_faces(f, name),
            Feature::Component(f) => return self.component_faces(f, name),
            Feature::Import(_) => return Self::import_faces(name),
            Feature::Pin(f) => return self.pin_faces(&PinView::joint(f), name),
            Feature::AlignmentPin(f) => return self.pin_faces(&PinView::alignment(f), name),
            Feature::Dovetail(f) => return self.dovetail_faces(f, name),
            Feature::SnapFit(f) => return self.snap_faces(f, name),
            Feature::SplitJoint(f) => return self.split_faces(f, name),
            Feature::Text(f) => return Self::text_faces(f, name),
            Feature::Gear(f) => return Self::gear_faces(f, name),
            Feature::MirrorImage(_) => {
                return Err(
                    "a mirror image makes no faces; every face of the part keeps its name".into(),
                );
            }
            Feature::CutPiece(f) => {
                let cuts: Vec<&str> = f.sides.iter().map(|side| side.cut.as_str()).collect();
                return match (&name.key, &name.tail) {
                    (Some(Key::Id(cut)), Tail::Role(Role::Face)) if cuts.contains(&&**cut) => {
                        Ok(())
                    }
                    _ => Err(format!(
                        "a piece has a face at each of its cuts, [<cut>].face, and its cuts are {}",
                        cuts.join(", ")
                    )),
                };
            }
        };
        let role = match (&name.key, &name.tail) {
            (None, Tail::Role(role)) => role,
            _ => return Err(roles.into()),
        };
        match role {
            Role::Start | Role::End if caps => Ok(()),
            Role::Side(entity) => {
                let Some(&(_, Feature::Sketch(sketch))) = self.index.get(profile) else {
                    return Err(format!("its profile {profile:?} is not a sketch"));
                };
                self.has_curve(sketch, entity)?;
                // A line on the axis sweeps nothing, so it names no face.
                if let Feature::Revolve(f) = feature
                    && self.on_axis(f, sketch, entity)
                {
                    return Err(format!(
                        "{entity:?} lies on the revolve axis, so it sweeps no face"
                    ));
                }
                Ok(())
            }
            _ => Err(roles.into()),
        }
    }

    /// Whether `sketch` has the curve `name`: a line, an arc, a circle or a
    /// spline by its id, or a shape's side by `<shape>.<side>` (Appendix B, 5.1). The
    /// largest corner radius leaves out sides the name check cannot know
    /// of; the worker then makes no face of that name.
    fn has_curve(&self, sketch: &Sketch, name: &str) -> Result<(), String> {
        let (id, side) = match name.split_once('.') {
            Some((id, side)) => (id, Some(side)),
            None => (name, None),
        };
        let entity = sketch
            .entities
            .iter()
            .find(|e| e.id() == id && !matches!(e, Entity::Point(_)));
        let Some(entity) = entity else {
            return Err(format!(
                "sketch {:?} has no line, arc, circle, spline or shape {id:?}",
                sketch.id
            ));
        };
        let (what, sides) = match entity {
            Entity::Rect(e) => {
                let round = e.rect.corner_radius.as_ref().map(|_| shape::CORNERS);
                let sides = shape::SIDES.into_iter().chain(round.into_iter().flatten());
                ("rectangle", sides.map(str::to_owned).collect::<Vec<_>>())
            }
            Entity::Slot(_) => ("slot", shape::SIDES.map(str::to_owned).into()),
            Entity::Polygon(e) => {
                let most = *shape::POLYGON_SIDES.end();
                let sides = self.whole(&e.polygon.sides).unwrap_or(most).min(most);
                ("polygon", (1..=sides).map(|i| format!("s{i}")).collect())
            }
            // The round side keeps the circle's own name.
            Entity::Circle(CircleEntity { circle, .. })
                if side.is_some() && circle.roof.is_some() =>
            {
                let flat = circle
                    .roof
                    .as_ref()
                    .is_some_and(|r| r.shape == RoofShape::Flat);
                let sides = shape::ROOF_SIDES.into_iter();
                let sides = sides.chain(flat.then_some(shape::ROOF_FLAT));
                ("circle with a roof", sides.map(str::to_owned).collect())
            }
            Entity::Wing(_) => ("wing", shape::WING_SIDES.map(str::to_owned).into()),
            Entity::Drawing(e) => {
                let curves = drawing::count(&e.drawing.loops);
                ("drawing", (0..curves).map(drawing::name).collect())
            }
            Entity::Outline(e) if self.outline_sides(&e.outline.interface).is_some() => {
                let sides = self.outline_sides(&e.outline.interface).unwrap_or_default();
                ("rectangle", sides.into_iter().map(str::to_owned).collect())
            }
            Entity::Line(_)
            | Entity::Arc(_)
            | Entity::Circle(_)
            | Entity::Point(_)
            | Entity::Spline(_)
            | Entity::Outline(_) => {
                return match side {
                    None => Ok(()),
                    Some(_) => Err(format!(
                        "{id:?} is one curve, so its face is side[{id}]; only a rectangle, a \
                         slot, a polygon, a wing or a drawing has sides of its own"
                    )),
                };
            }
        };
        if side.is_some_and(|side| sides.iter().any(|s| s == side)) {
            return Ok(());
        }
        let list = match (entity, sides.first(), sides.last()) {
            (Entity::Polygon(_) | Entity::Drawing(_), Some(first), Some(last)) => {
                format!("{first} to {last}")
            }
            _ => sides.join(", "),
        };
        Err(format!(
            "{id:?} is a {what}, whose faces are side[{id}.<side>], with the side one of {list}"
        ))
    }

    /// The ends of the straight curve `name` of `sketch`, in its frame: a
    /// line, or a shape's straight side. None when there is none, or when a
    /// size does not resolve.
    fn straight(&self, sketch: &Sketch, name: &str) -> Option<[[f64; 2]; 2]> {
        let length = |source: &str| self.values.resolve(source, Dimension::LENGTH).ok();
        let place = |p: &Point| Some([length(&p[0])?, length(&p[1])?]);
        let (id, side) = name.split_once('.').unwrap_or((name, ""));
        match sketch.entities.iter().find(|e| e.id() == id)? {
            Entity::Line(e) if side.is_empty() => Some([place(&e.line.from)?, place(&e.line.to)?]),
            // It is known where the interface lies, not in the sketch.
            Entity::Outline(_) => None,
            entity => {
                let sides = self.shape("", "", entity)?.ok()?;
                match sides.iter().find(|s| s.name == side)?.curve {
                    Curve::Line { from, to } => Some([from, to]),
                    Curve::Arc { .. } | Curve::Circle { .. } | Curve::Spline(_) => None,
                }
            }
        }
    }

    /// Whether the profile line `entity` lies on the revolve's axis. The
    /// axis line itself always does. Otherwise both are placed in part
    /// space when their sketches lie on base planes (Appendix B, 4.2); a
    /// face's frame and an edge axis depend on the geometry, so the worker
    /// finds those.
    fn on_axis(&self, f: &Revolve, sketch: &Sketch, entity: &str) -> bool {
        if let AxisRef::SketchLine(line) = &f.axis
            && line.sketch_line == format!("{}.{entity}", f.profile)
        {
            return true;
        }
        let Some((origin, dir)) = self.axis_line(&f.axis) else {
            return false;
        };
        let Some(ends) = self.straight(sketch, entity) else {
            return false;
        };
        ends.into_iter().all(|p| {
            self.plane_point(sketch, p)
                .is_some_and(|p| norm(cross(sub(p, origin), dir)) <= ON_AXIS_MM)
        })
    }

    /// A revolve axis as a point and a unit direction in part space, when
    /// that does not depend on the geometry.
    fn axis_line(&self, axis: &AxisRef) -> Option<([f64; 3], [f64; 3])> {
        match axis {
            AxisRef::Base(base) => Some((
                [0.0; 3],
                match base.axis {
                    BaseAxis::X => [1.0, 0.0, 0.0],
                    BaseAxis::Y => [0.0, 1.0, 0.0],
                    BaseAxis::Z => [0.0, 0.0, 1.0],
                },
            )),
            AxisRef::SketchLine(line) => {
                let (sid, eid) = line.sketch_line.split_once('.')?;
                let Some(&(_, Feature::Sketch(sketch))) = self.index.get(sid) else {
                    return None;
                };
                let [a, b] = self.straight(sketch, eid)?;
                let a = self.plane_point(sketch, a)?;
                let b = self.plane_point(sketch, b)?;
                let d = sub(b, a);
                let length = norm(d);
                (length > ON_AXIS_MM).then(|| (a, d.map(|c| c / length)))
            }
            AxisRef::Edge(_) => None,
        }
    }

    /// A sketch point in part space, when the sketch lies on a base plane
    /// (Appendix B, 4.2: the frames of XY, XZ and YZ), also on a tilted one.
    fn plane_point(&self, sketch: &Sketch, at: [f64; 2]) -> Option<[f64; 3]> {
        Some(SketchFrame::of(&sketch.on, self.values)?.point(at))
    }

    /// A fillet's or a chamfer's names: `face` for every new face, and
    /// `face[<id>]` for those made from one edge reference.
    fn edge_faces(
        feature: &Feature,
        edges: &[NamedEdgeRef],
        name: &FaceName,
    ) -> Result<(), String> {
        let roles = format!("{} makes face and face[<edge reference id>]", kind(feature));
        match (&name.key, &name.tail) {
            (None, Tail::Role(Role::Face)) => Ok(()),
            (None, Tail::Role(Role::FaceOf(edge))) => {
                if edges.iter().any(|e| &e.id == edge) {
                    Ok(())
                } else {
                    Err(format!("it has no edge reference {edge:?}"))
                }
            }
            _ => Err(roles),
        }
    }

    /// A shell's names: `inner[<name>]` for the face offset from a face
    /// named `<name>` that an earlier feature makes and the shell leaves
    /// closed (Appendix B, 4.3).
    fn inner_faces(&self, f: &Shell, name: &FaceName) -> Result<(), String> {
        let roles = "a shell makes inner[<face name>]";
        let outer = match (&name.key, &name.tail) {
            (None, Tail::Role(Role::Inner(outer))) => outer,
            _ => return Err(roles.into()),
        };
        let at = |id: &str| self.index.get(id).map(|&(at, _)| at);
        if at(&outer.feature) >= at(&f.id) {
            return Err(format!(
                "inner[{outer}]: feature {:?} does not come before the shell",
                outer.feature
            ));
        }
        self.makes(outer)
            .map_err(|m| format!("inner[{outer}]: {m}"))?;
        if self.is_standard(outer) {
            return Err(format!(
                "inner[{outer}]: a shell hollows a body, not a standard part or a component"
            ));
        }
        let text = outer.to_string();
        let opened = f.open.iter().any(|o| {
            self.graph
                .aliases
                .get(&o.face)
                .map_or(o.face.as_str(), String::as_str)
                == text
        });
        if opened {
            return Err(format!(
                "the shell opens {text:?}, so that face has no inner face"
            ));
        }
        Ok(())
    }

    /// A pattern's or a mirror's names: `f[i]/<name>` for copy `i` of a
    /// name that a feature it copies makes (Appendix B, 4.3). `last` is the
    /// last copy, when the count resolves.
    fn copy_faces(
        &self,
        feature: &Feature,
        features: &[String],
        last: Option<u32>,
        name: &FaceName,
    ) -> Result<(), String> {
        let roles = match feature {
            Feature::Mirror(_) => format!("a mirror makes {}[1]/<name>", name.feature),
            _ => format!(
                "a pattern makes {}[<copy>]/<name>, copy 1 to count - 1",
                name.feature
            ),
        };
        let (Some(Key::Index(copy)), Tail::Copy(inner)) = (&name.key, &name.tail) else {
            return Err(roles);
        };
        if last == Some(0) {
            return Err(format!(
                "{} has a count of 1, so it makes no copies",
                kind(feature)
            ));
        }
        if *copy < 1 || last.is_some_and(|last| *copy > last) {
            let range = match last {
                Some(last) => format!("1 to {last}"),
                None => "1 on".into(),
            };
            return Err(format!(
                "copy {copy} does not exist; its copies run from {range}"
            ));
        }
        if !features.contains(&inner.feature) {
            return Err(format!(
                "{} does not copy feature {:?}",
                kind(feature),
                inner.feature
            ));
        }
        self.makes(inner).map_err(|m| format!("{inner}: {m}"))
    }

    /// A hole's names: `f[<point>].wall` for every hole, `.floor` for a
    /// blind one, `.nut` and `.seat` for the kinds that make them, and
    /// `.roof` and `.bridge` for a hole that has one: a bearing seat's are
    /// the steps of its shoulder (Appendix B, 4.3).
    fn hole_faces(&self, f: &Hole, name: &FaceName) -> Result<(), String> {
        let roles = "a hole makes [<point id>].wall, .floor when it is blind, .nut for a \
                     captive nut, .seat and .opening for a bearing seat, .roof with a roof, and \
                     .bridge with a sacrificial bridge";
        let (Some(Key::Id(point)), Tail::Role(role)) = (&name.key, &name.tail) else {
            return Err(roles.into());
        };
        if let Some(points) = self.hole_points(f)
            && !points.contains(&point.as_str())
        {
            return Err(format!("it has no point {point:?}"));
        }
        match role {
            Role::Wall => Ok(()),
            Role::Floor if through(f) => Err("a through hole has no floor".into()),
            Role::Floor if f.kind == HoleKind::BearingSeat => {
                Err("a bearing seat has no floor: its bearing sits on .seat".into())
            }
            Role::Floor => Ok(()),
            Role::Nut if f.kind == HoleKind::CaptiveNut => Ok(()),
            Role::Seat | Role::Opening if f.kind == HoleKind::BearingSeat => Ok(()),
            Role::Roof if f.roof.is_some() => Ok(()),
            Role::Bridge if f.bridge => Ok(()),
            _ => Err(roles.into()),
        }
    }

    /// A standard part's names: `f[<point>].<role>`, with the roles its
    /// kind and style have (Appendix B, 4.3).
    fn standard_faces(&self, f: &StandardPart, name: &FaceName) -> Result<(), String> {
        let (Some(Key::Id(point)), Tail::Role(role)) = (&name.key, &name.tail) else {
            return Err(standard::names(f.kind, f.style));
        };
        let points = match &f.at {
            StandardAt::Points(points) => Some(ids(points)),
            StandardAt::Sketch(at) => self.sketch_points(&at.sketch),
            StandardAt::Hole(at) => match self.index.get(at.hole.as_str()) {
                Some(&(_, Feature::Hole(hole))) => self.hole_points(hole),
                _ => None,
            },
        };
        if let Some(points) = points
            && !points.contains(&point.as_str())
        {
            return Err(format!("it has no point {point:?}"));
        }
        if standard::roles(f.kind, f.style).contains(role) {
            Ok(())
        } else {
            Err(standard::names(f.kind, f.style))
        }
    }

    /// A component's names (F-407): the faces its spec has, each under a
    /// role of its own, and `f[<hole>].wall` and `.floor` for its mounting
    /// holes. Without the spec nothing can be said: the rebuild then says
    /// that `components.lock` does not have it.
    fn component_faces(&self, f: &Component, name: &FaceName) -> Result<(), String> {
        let Some(Ok(spec)) = self.pinned.components.get(&f.component) else {
            return Ok(());
        };
        let solid = spec.solid().map_err(|e| e.to_string())?;
        let text = name.to_string();
        let made = component::faces(&solid);
        let own = text.strip_prefix(f.id.as_str()).unwrap_or_default();
        if made.iter().any(|face| face == own) {
            Ok(())
        } else {
            Err(format!("{} makes {}", spec.id, made.join(", ")))
        }
    }

    /// An imported file's names: `f.face[n]`, by the face's place in the
    /// file (F-700). How many it has is known once the worker has read it,
    /// which then finds a number past the last one missing.
    fn import_faces(name: &FaceName) -> Result<(), String> {
        match (&name.key, &name.tail) {
            (None, Tail::Role(Role::FaceNumber(_))) => Ok(()),
            _ => Err("an imported file makes face[<number>], counted from 1".into()),
        }
    }

    /// Whether `name` is a face of a standard part, a component, an
    /// imported file or a bought gear, or of a copy of one. They are
    /// references: they stand beside the bodies.
    fn is_standard(&self, name: &FaceName) -> bool {
        match &name.tail {
            Tail::Copy(inner) => self.is_standard(inner),
            Tail::Role(_) => match self.index.get(name.feature.as_str()) {
                Some((
                    _,
                    Feature::StandardPart(_) | Feature::Component(_) | Feature::Import(_),
                )) => true,
                Some((_, Feature::Gear(gear))) => gear.bought,
                _ => false,
            },
        }
    }

    /// The ids of a hole's points, when the part itself lists them.
    fn hole_points(&self, f: &'g Hole) -> Option<Vec<&'g str>> {
        self.at_points(&f.at)
    }

    /// The ids of the points a hole or a pin is placed at, when the part
    /// itself lists them.
    fn at_points(&self, at: &'g HoleAt) -> Option<Vec<&'g str>> {
        match at {
            HoleAt::Points(points) => Some(ids(points)),
            HoleAt::Sketch { sketch } => self.sketch_points(sketch),
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => self.spots(on),
            // The spec's own ids, which are not in the part: a hole of a
            // name it lacks is found missing by the worker.
            HoleAt::CrossPart(_) => None,
        }
    }

    /// The ids of an interface's places, when the project has them.
    fn spots(&self, on: &InterfaceRef) -> Option<Vec<&'g str>> {
        let laid = self.pinned.interfaces.get(&on.interface)?.as_ref().ok()?;
        Some(laid.holes.iter().map(|spot| spot.id.as_str()).collect())
    }

    /// A pin's names: `f[<point>].outer` and `.top` for a pin,
    /// `f[<point>].wall` and `.floor` for its hole, and `.chamfer` for both
    /// ends of an alignment pin (Appendix B, 4.3).
    fn pin_faces(&self, p: &PinView<'g>, name: &FaceName) -> Result<(), String> {
        let chamfered = p.kind == PinKind::Alignment;
        let roles = match (p.end, chamfered) {
            (PinEnd::Pin, false) => "a pin makes [<point id>].outer and .top",
            (PinEnd::Pin, true) => "an alignment pin makes [<point id>].outer, .top and .chamfer",
            (PinEnd::Hole, false) => "a pin's hole makes [<point id>].wall and .floor",
            (PinEnd::Hole, true) => {
                "an alignment pin's hole makes [<point id>].wall, .floor and .chamfer"
            }
        };
        let (Some(Key::Id(point)), Tail::Role(role)) = (&name.key, &name.tail) else {
            return Err(roles.into());
        };
        if let Some(points) = self.at_points(p.at)
            && !points.contains(&point.as_str())
        {
            return Err(format!("it has no point {point:?}"));
        }
        let made = match (p.end, role) {
            (PinEnd::Pin, Role::Outer | Role::Top) | (PinEnd::Hole, Role::Wall | Role::Floor) => {
                true
            }
            (_, Role::Chamfer) => chamfered,
            _ => false,
        };
        if made { Ok(()) } else { Err(roles.into()) }
    }

    /// A dovetail's names: `f.side[left]` and `f.side[right]`, its flanks
    /// as seen walking from `from` to `to`; `f.top` of a tail and
    /// `f.floor` of a slot; and `f.start` and `f.end`, a tail's ends, and a
    /// slot's where it stops inside the part (Appendix B, 4.3). At an
    /// interface each has its place's id as key.
    fn dovetail_faces(&self, f: &'g Dovetail, name: &FaceName) -> Result<(), String> {
        let what = match f.end {
            DovetailEnd::Tail => {
                "a dovetail's tail makes top, side[left], side[right], start and end"
            }
            DovetailEnd::Slot => {
                "a dovetail's slot makes floor, side[left] and side[right], and start and end \
                 where it stops inside the part"
            }
        };
        let points = f.at.as_ref().map(|on| self.spots(on));
        let roles = match points {
            Some(_) => format!("{what}, each after [<point id>]"),
            None => what.to_owned(),
        };
        let role = match (&points, &name.key, &name.tail) {
            (None, None, Tail::Role(role)) => role,
            (Some(points), Some(Key::Id(point)), Tail::Role(role)) => {
                if let Some(points) = points
                    && !points.contains(&point.as_str())
                {
                    return Err(format!("it has no point {point:?}"));
                }
                role
            }
            _ => return Err(roles),
        };
        let made = match role {
            Role::Side(side) => side == "left" || side == "right",
            Role::Start | Role::End => true,
            Role::Top => f.end == DovetailEnd::Tail,
            Role::Floor => f.end == DovetailEnd::Slot,
            _ => false,
        };
        if made { Ok(()) } else { Err(roles) }
    }

    /// A text's names, each for the faces of all its letters: `f.wall` and
    /// `f.floor` of one cut in, `f.outer` and `f.top` of a raised one
    /// (Appendix B, 4.3).
    fn text_faces(f: &Text, name: &FaceName) -> Result<(), String> {
        let made = matches!(
            (&name.key, &name.tail, f.style),
            (
                None,
                Tail::Role(Role::Wall | Role::Floor),
                TextStyle::Engraved
            ) | (None, Tail::Role(Role::Outer | Role::Top), TextStyle::Raised)
        );
        if made {
            Ok(())
        } else {
            Err(match f.style {
                TextStyle::Engraved => "an engraved text makes wall and floor".into(),
                TextStyle::Raised => "a raised text makes outer and top".into(),
            })
        }
    }

    /// A snap fit's names, each with its point's id as key. A hook's arm
    /// makes `.side[front]`, on the hook's side, `.side[back]`,
    /// `.side[left]` and `.side[right]`, as seen looking the way the hook
    /// points; `.top`, its tip; `.chamfer`, the hook's lead; `.under`, the
    /// hook's square underside; and `.face[front]` and `.face[back]`, the
    /// fillets at its root. A catch makes `.side[front]`, the far side the
    /// way the arm goes in, `.side[back]`, the side the hook holds on,
    /// `.side[left]`, `.side[right]` and `.floor`, where the pocket stops
    /// inside the part, and at an interface `.chamfer`, where the wall's edge
    /// is cut back for the fillet at the arm's root (Appendix B, 4.3).
    fn snap_faces(&self, f: &SnapFit, name: &FaceName) -> Result<(), String> {
        let roles = match f.end {
            SnapEnd::Hook => {
                "a snap fit's hook makes [<point id>].side[front], .side[back], .side[left], \
                 .side[right], .top, .chamfer, .under, .face[front] and .face[back]"
            }
            SnapEnd::Catch => {
                "a snap fit's catch makes [<point id>].side[front], .side[back], .side[left], \
                 .side[right], .floor where it stops inside the part, and .chamfer at an interface"
            }
        };
        let (Some(Key::Id(point)), Tail::Role(role)) = (&name.key, &name.tail) else {
            return Err(roles.into());
        };
        if let Some(points) = self.at_points(&f.at)
            && !points.contains(&point.as_str())
        {
            return Err(format!("it has no point {point:?}"));
        }
        let made = match role {
            Role::Side(side) => ["front", "back", "left", "right"].contains(&side.as_str()),
            Role::Top | Role::Under => f.end == SnapEnd::Hook,
            Role::Chamfer => f.end == SnapEnd::Hook || f.at.interface().is_some(),
            Role::FaceOf(side) => f.end == SnapEnd::Hook && (side == "front" || side == "back"),
            Role::Floor => f.end == SnapEnd::Catch,
            _ => false,
        };
        if made { Ok(()) } else { Err(roles.into()) }
    }

    /// The names of a split part's joint, each with its point's id as key:
    /// the roles the rules engine gives its shape and end (Appendix B, 4.3).
    fn split_faces(&self, f: &'g SplitJoint, name: &FaceName) -> Result<(), String> {
        let roles = split::roles(f.shape, f.end);
        let made = |role: &Role| match role {
            Role::Side(side) => roles.contains(&format!("side[{side}]").as_str()),
            Role::Face | Role::FaceOf(_) | Role::FaceNumber(_) | Role::Inner(_) => false,
            role => roles.contains(&role.word()),
        };
        match (&name.key, &name.tail) {
            (Some(Key::Id(point)), Tail::Role(role)) if made(role) => {
                let points = match &f.at {
                    JointAt::Points(points) => Some(points.iter().map(|p| p.id.as_str()).collect()),
                    JointAt::Interface(on) => self.spots(on),
                };
                if points.is_none_or(|points: Vec<&str>| points.contains(&point.as_str())) {
                    Ok(())
                } else {
                    Err(format!("it has no point {point:?}"))
                }
            }
            _ => Err(format!(
                "the {} of a {} makes [<point id>] with .{}",
                split_end(f.end),
                f.shape.name(),
                roles.join(", .")
            )),
        }
    }

    /// The ids of a sketch's point entities, when there is such a sketch.
    fn sketch_points(&self, sketch: &str) -> Option<Vec<&'g str>> {
        match self.index.get(sketch) {
            Some(&(_, Feature::Sketch(s))) => Some(
                s.entities
                    .iter()
                    .filter(|e| matches!(e, Entity::Point(_)))
                    .map(Entity::id)
                    .collect(),
            ),
            _ => None,
        }
    }

    /// How many instances a pattern makes, the original included, when its
    /// count resolves to a whole number.
    fn instances(&self, f: &Pattern) -> Option<u32> {
        let count = match (&f.linear, &f.polar) {
            (Some(linear), None) => &linear.count,
            (None, Some(polar)) => &polar.count,
            _ => return None,
        };
        self.whole(count)
    }

    /// A count that resolves to a whole number, one or more.
    fn whole(&self, count: &Count) -> Option<u32> {
        let n = match count {
            Count::Number(n) => f64::from(*n),
            Count::Expr(source) => self.values.resolve(source, Dimension::NONE).ok()?,
        };
        let whole = n.round();
        ((n - whole).abs() <= WHOLE_EPS && (1.0..=f64::from(u32::MAX)).contains(&whole))
            .then_some(whole as u32)
    }

    /// Whether a revolve turns all the way round, so it has no caps. An
    /// angle that does not resolve counts as below 360 deg: the revolve
    /// reports it when it is resolved.
    fn full_turn(&self, f: &Revolve) -> bool {
        match &f.angle {
            None => true,
            Some(source) => self
                .values
                .resolve(source, Dimension::ANGLE)
                .is_ok_and(|deg| (deg - FULL_TURN_DEG).abs() <= TURN_EPS_DEG),
        }
    }

    /// A face reference as the worker gets it: any alias replaced, and the
    /// name checked against what earlier features make (rule 2).
    fn face(&self, id: &str, field: &str, face: &FaceRef) -> Result<Value, Error> {
        let text = self.face_name(id, field, &face.face)?;
        Ok(json!({ "face": text, "expect": expect(face.expect) }))
    }

    /// The face name behind `reference`, an alias or a name, checked
    /// against what earlier features make (rule 2).
    fn face_name(&self, id: &str, field: &str, reference: &'g str) -> Result<&'g str, Error> {
        let text = self
            .graph
            .aliases
            .get(reference)
            .map_or(reference, String::as_str);
        let name = FaceName::parse(text).map_err(|m| {
            if is_identifier(reference) {
                self.slip(
                    id,
                    field,
                    format!("{reference:?} is neither an alias nor a face name"),
                )
            } else {
                self.slip(id, field, m)
            }
        })?;
        let feature = self.earlier(id, field, &name.feature)?;
        if feature.common().suppressed {
            return Err(Error::Reference {
                part: self.graph.part.clone(),
                feature: id.to_owned(),
                field: field.to_owned(),
                reference: reference.to_owned(),
                message: format!(
                    "feature {:?} is suppressed, so its faces do not exist (F-107)",
                    name.feature
                ),
            });
        }
        self.makes(&name)
            .map_err(|m| self.slip(id, field, format!("{text:?}: {m}")))?;
        Ok(text)
    }

    /// Whether the face named `name` is a standard part's.
    fn on_standard(&self, name: &Value) -> bool {
        name.as_str()
            .and_then(|name| FaceName::parse(name).ok())
            .is_some_and(|name| self.is_standard(&name))
    }

    /// Refuses a body the part does not list.
    fn listed(&self, id: &str, body: &str) -> Result<(), Error> {
        if self.graph.bodies.iter().any(|b| b == body) {
            Ok(())
        } else {
            Err(self.slip(id, "body", format!("{body:?} is not in the part's bodies")))
        }
    }

    /// The body a feature works on: listed in `bodies`, and made earlier
    /// unless the feature makes it (rule 4).
    fn body(&mut self, id: &str, body: &'g str, makes: bool) -> Result<(), Error> {
        self.body_at(id, "body", body, makes)
    }

    /// As `body`, for the body named in `field`. A body a boolean used up
    /// is gone (rule 4).
    fn body_at(&mut self, id: &str, field: &str, body: &'g str, makes: bool) -> Result<(), Error> {
        if !self.graph.bodies.iter().any(|b| b == body) {
            return Err(self.slip(id, field, format!("{body:?} is not in the part's bodies")));
        }
        match (makes, self.made.contains(body)) {
            (true, true) => Err(self.slip(
                id,
                "operation",
                format!("body {body:?} exists already; `new` makes a body once"),
            )),
            (false, false) => {
                Err(self.slip(id, field, format!("no earlier feature made body {body:?}")))
            }
            (true, false) => {
                self.made.insert(body);
                Ok(())
            }
            (false, true) => match self.used.get(body) {
                Some(by) => {
                    Err(self.slip(id, field, format!("boolean {by:?} used up body {body:?}")))
                }
                None => Ok(()),
            },
        }
    }

    fn sketch(&mut self, f: &'g Sketch) -> Result<Value, Error> {
        let id = f.id.as_str();
        if !f.constraints.is_empty() {
            return Err(self.error(id, "constraints", "sketch constraints come with F-108 (R2)"));
        }
        if let Some(file) = &f.drawn_over {
            // Nothing here quotes a name the rules do not allow (NF-12).
            if Format::of(file).is_none() {
                return Err(self.slip(id, "drawn_over", reference::NAMED));
            }
            if !self.pinned.files.contains(file) {
                return Err(self.error(
                    id,
                    "drawn_over",
                    "references.lock does not list the file it was drawn over, so its license is \
                     not known; bring the file in again",
                ));
            }
        }
        let body = f.body.as_deref().unwrap_or(MAIN_BODY);
        let on = match &f.on {
            SketchOn::Base(base) => {
                self.listed(id, body)?;
                match &base.tilt {
                    Some(tilt) => self.tilted_plane(f, base, tilt)?,
                    None => self.base_plane(id, "on", base.plane, &base.offset)?,
                }
            }
            SketchOn::Face(face) => {
                // A sketch on a face reads that body's faces. The reference
                // is checked first: it says more when its feature is gone.
                let on = self.face(id, "on.face", face)?;
                if self.on_standard(&on["face"]) {
                    // A standard part belongs to no body, and only its
                    // face's plane counts, as with a base plane.
                    self.listed(id, body)?;
                } else {
                    self.body(id, body, false)?;
                    self.lies_on(id, "body", &on["face"], body)?;
                }
                on
            }
        };
        let mut ids = BTreeSet::new();
        let mut entities = Vec::new();
        for (i, entity) in f.entities.iter().enumerate() {
            let field = format!("entities[{i}]");
            if !is_identifier(entity.id()) {
                return Err(self.error(
                    id,
                    &format!("{field}.id"),
                    "an entity id matches [a-z][a-z0-9_]*",
                ));
            }
            if !ids.insert(entity.id()) {
                return Err(self.error(
                    id,
                    &format!("{field}.id"),
                    format!("another entity has id {:?}", entity.id()),
                ));
            }
            if let Entity::Outline(e) = entity {
                if f.entities.len() > 1 {
                    return Err(self.slip(
                        id,
                        &field,
                        "an interface's outline is alone in its sketch: it lies where the \
                         interface does, and the rest would lie in the sketch's own frame",
                    ));
                }
                let at = format!("{field}.outline.interface");
                let laid = self.laid(id, &at, &e.outline.interface)?;
                return Ok(json!({
                    "id": id, "type": "sketch", "body": body, "on": on,
                    "entities": self.outline(id, &at, &e.id, laid)?, "seat": seat(&laid.seat),
                }));
            }
            if let Entity::Wing(e) = entity {
                let field = format!("{field}.wing");
                let (sides, tail) = self.wing(id, &field, &e.wing)?;
                entities.extend(sides.iter().map(|side| drawn(&e.id, side)));
                self.tail_uses.push(TailUse {
                    feature: id.to_string(),
                    wing: e.id.clone(),
                    ..tail
                });
                continue;
            }
            if matches!(entity, Entity::Drawing(_))
                && !f
                    .drawn_over
                    .as_deref()
                    .and_then(Format::of)
                    .is_some_and(Format::is_drawing)
            {
                return Err(self.slip(
                    id,
                    "drawn_over",
                    "a sketch with a drawing names the svg or dxf file it came from",
                ));
            }
            // The worker gets a shape as the curves it is made of.
            if let Some(sides) = self.shape(id, &field, entity) {
                entities.extend(sides?.iter().map(|side| drawn(entity.id(), side)));
                continue;
            }
            entities.push(match entity {
                Entity::Line(e) => json!({ "id": e.id, "line": {
                    "from_mm": self.point(id, &format!("{field}.line.from"), &e.line.from)?,
                    "to_mm": self.point(id, &format!("{field}.line.to"), &e.line.to)?,
                }}),
                Entity::Arc(e) => json!({ "id": e.id, "arc": {
                    "from_mm": self.point(id, &format!("{field}.arc.from"), &e.arc.from)?,
                    "through_mm": self.point(id, &format!("{field}.arc.through"), &e.arc.through)?,
                    "to_mm": self.point(id, &format!("{field}.arc.to"), &e.arc.to)?,
                }}),
                Entity::Circle(e) => json!({ "id": e.id, "circle": {
                    "centre_mm": self.point(id, &format!("{field}.circle.centre"), &e.circle.centre)?,
                    "d_mm": self.positive(id, &format!("{field}.circle.d"), &e.circle.d)?,
                }}),
                Entity::Point(e) => json!({ "id": e.id, "point": {
                    "at_mm": self.point(id, &format!("{field}.point.at"), &e.point.at)?,
                }}),
                Entity::Spline(e) => {
                    let curve = self.spline(id, &format!("{field}.spline"), e, &f.entities)?;
                    json!({ "id": e.id, "spline": curve.to_request() })
                }
                Entity::Rect(_)
                | Entity::Slot(_)
                | Entity::Polygon(_)
                | Entity::Wing(_)
                | Entity::Outline(_)
                | Entity::Drawing(_) => continue,
            });
        }
        if entities.is_empty() {
            return Err(self.error(id, "entities", "a sketch needs at least one entity"));
        }
        Ok(json!({
            "id": id, "type": "sketch", "body": body, "on": on, "entities": entities,
        }))
    }

    /// A shape's sides, drawn from its sizes; None for any other entity.
    /// `field` is the entity's own in feature `id`.
    fn shape(
        &self,
        id: &str,
        field: &str,
        entity: &Entity,
    ) -> Option<Result<Vec<shape::Side>, Error>> {
        match entity {
            Entity::Line(_)
            | Entity::Arc(_)
            | Entity::Point(_)
            | Entity::Spline(_)
            | Entity::Outline(_) => None,
            Entity::Wing(e) => {
                let sides = self.wing(id, &format!("{field}.wing"), &e.wing);
                Some(sides.map(|(sides, _)| sides))
            }
            Entity::Circle(e) => {
                let roof = e.circle.roof.as_ref()?;
                Some(self.roofed(id, &format!("{field}.circle"), &e.circle, roof))
            }
            Entity::Rect(e) => Some(self.rect(id, &format!("{field}.rect"), &e.rect)),
            Entity::Slot(e) => Some(self.slot(id, &format!("{field}.slot"), &e.slot)),
            Entity::Polygon(e) => Some(self.polygon(id, &format!("{field}.polygon"), &e.polygon)),
            Entity::Drawing(e) => Some(self.drawing(id, &format!("{field}.drawing"), &e.drawing)),
        }
    }

    /// The interface `name` as it lies in the part, for the feature `id` that
    /// names it in `field` (F-118).
    fn laid(&self, id: &str, field: &str, name: &str) -> Result<&'g Laid, Error> {
        match self.pinned.interfaces.get(name) {
            Some(Ok(laid)) => Ok(laid),
            Some(Err(reason)) => Err(self.error(id, field, reason.clone())),
            None => Err(self.slip(id, field, format!("the project has no interface {name:?}"))),
        }
    }

    /// The outline of an interface as the entities the worker draws, around
    /// the interface's middle, all under `entity`.
    fn outline(
        &self,
        id: &str,
        field: &str,
        entity: &str,
        laid: &Laid,
    ) -> Result<Vec<Value>, Error> {
        match &laid.outline {
            None => Err(self.slip(
                id,
                field,
                "the interface has no outline; give it one with set_interface",
            )),
            Some(Drawn::Circle(d)) => Ok(vec![
                json!({ "id": entity, "circle": { "centre_mm": [0.0, 0.0], "d_mm": d } }),
            ]),
            Some(Drawn::Sides(sides)) => Ok(sides.iter().map(|side| drawn(entity, side)).collect()),
        }
    }

    /// The sides an interface's outline has names for; None for a round one,
    /// and while the interface is not known.
    fn outline_sides(&self, interface: &str) -> Option<Vec<&'static str>> {
        let laid = self.pinned.interfaces.get(interface)?.as_ref().ok()?;
        let Some(Outline::Rect(rect)) = &laid.interface.outline else {
            return None;
        };
        let round = rect.corner_radius.as_ref().map(|_| shape::CORNERS);
        let round = round.into_iter().flatten();
        Some(shape::SIDES.into_iter().chain(round).collect())
    }

    /// Whether two lengths as written are one: the same expression, or two
    /// plain numbers that come to the same, such as `3 mm` and `3.0mm`. A
    /// parameter that happens to have the other's value now is another one.
    fn same_length(&self, a: &str, b: &str) -> bool {
        let plain = |source: &str| {
            let parsed = parse(source).ok()?;
            let length = self.values.resolve(source, Dimension::LENGTH);
            length.ok().filter(|_| parsed.names().is_empty())
        };
        a == b || matches!((plain(a), plain(b)), (Some(a), Some(b)) if (a - b).abs() < 1e-9)
    }

    /// Places the feature `id`, whose own fields say it is made as `mine`, at
    /// the places of an interface, and gives them back. A side has what the
    /// interface's joint gives it, so that the two sides go together.
    fn seated(
        &self,
        id: &str,
        on: &InterfaceRef,
        mine: Made<'_>,
        out: &mut Value,
    ) -> Result<&'g [Spot], Error> {
        let laid = self.laid(id, "at.interface", &on.interface)?;
        if on.item != HOLE_POINTS {
            return Err(self.slip(
                id,
                "at.item",
                format!(
                    "an interface places features at its {HOLE_POINTS:?}, not {:?}",
                    on.item
                ),
            ));
        }
        let Some(joint) = &laid.interface.joint else {
            return Err(self.slip(
                id,
                "at.interface",
                format!("interface {:?} has an outline and no holes", on.interface),
            ));
        };
        let theirs = joint.side(on.side);
        if !theirs
            .iter()
            .any(|theirs| mine.agrees(theirs, |a, b| self.same_length(a, b)))
        {
            let theirs: Vec<String> = theirs.iter().map(Made::to_string).collect();
            return Err(self.error(
                id,
                "at.side",
                format!(
                    "the {} side of interface {:?} has {}, and this feature makes {mine}; \
                     both sides follow the interface, so change it there with set_interface",
                    on.side.word(),
                    on.interface,
                    theirs.join(" and "),
                ),
            ));
        }
        out["points"] = laid.holes.iter().map(|spot| placed(joint, spot)).collect();
        out["seat"] = seat(&laid.seat);
        Ok(&laid.holes)
    }

    /// A shape's own turn in degrees, none when it is not given.
    fn shape_angle(&self, id: &str, field: &str, angle: Option<&str>) -> Result<f64, Error> {
        angle.map_or(Ok(0.0), |source| {
            self.quantity(id, &format!("{field}.angle"), source, Dimension::ANGLE)
        })
    }

    /// A circle whose top a roof closes, as its sides (F-505).
    fn roofed(
        &self,
        id: &str,
        field: &str,
        e: &Circle,
        roof: &Roof,
    ) -> Result<Vec<shape::Side>, Error> {
        let centre = self.place(id, &format!("{field}.centre"), &e.centre)?;
        let d = self.positive(id, &format!("{field}.d"), &e.d)?;
        let toward = self.toward(id, &format!("{field}.roof"), roof)?;
        Ok(shape::roofed(centre, d, roof.shape, toward))
    }

    /// The way a roof points, in degrees.
    fn toward(&self, id: &str, field: &str, roof: &Roof) -> Result<f64, Error> {
        self.quantity(
            id,
            &format!("{field}.toward"),
            &roof.toward,
            Dimension::ANGLE,
        )
    }

    fn rect(&self, id: &str, field: &str, e: &Rect) -> Result<Vec<shape::Side>, Error> {
        let centre = self.place(id, &format!("{field}.centre"), &e.centre)?;
        let length = self.positive(id, &format!("{field}.length"), &e.length)?;
        let width = self.positive(id, &format!("{field}.width"), &e.width)?;
        let at = format!("{field}.corner_radius");
        let radius = match &e.corner_radius {
            Some(source) => Some(self.positive(id, &at, source)?),
            None => None,
        };
        let place = shape::Place::new(centre, self.shape_angle(id, field, e.angle.as_deref())?);
        shape::rect(place, length, width, radius).map_err(|shape::RadiusTooLarge { largest_mm }| {
            // Read to the micrometre, the largest one rounded down so that
            // it fits as the message gives it.
            let largest = (largest_mm * 1e3 + 1e-6).floor() / 1e3;
            self.error(
                id,
                &at,
                format!(
                    "a corner radius of {} mm does not fit a rectangle of {} x {} mm; the \
                     largest that fits is {largest} mm, half its shorter side",
                    shown(radius.unwrap_or_default()),
                    shown(length),
                    shown(width),
                ),
            )
            .because(Why::RadiusTooLarge {
                largest: largest.to_string(),
            })
        })
    }

    fn slot(&self, id: &str, field: &str, e: &Slot) -> Result<Vec<shape::Side>, Error> {
        let (place, between) = match e.run() {
            Some(SlotRun::Around {
                centre,
                between_centres,
                angle,
            }) => {
                let centre = self.place(id, &format!("{field}.centre"), centre)?;
                let at = format!("{field}.between_centres");
                let between = self.positive(id, &at, between_centres)?;
                let angle = self.shape_angle(id, field, angle.map(String::as_str))?;
                (shape::Place::new(centre, angle), between)
            }
            Some(SlotRun::Between { from, to }) => {
                let start = self.place(id, &format!("{field}.from"), from)?;
                let at = format!("{field}.to");
                let end = self.place(id, &at, to)?;
                shape::Place::between(start, end).ok_or_else(|| {
                    let why = "from and to are the same point; a slot runs between two, and a \
                               round shape alone is a circle";
                    let ends = [&from[0], &from[1], &to[0], &to[1]].map(String::as_str);
                    self.at_odds(id, &at, &ends, why)
                })?
            }
            None => {
                let why = "a slot takes centre and between_centres, with angle if it is turned, \
                           or from and to, never both";
                return Err(self.error(id, field, why));
            }
        };
        let width = self.positive(id, &format!("{field}.width"), &e.width)?;
        Ok(shape::slot(place, between, width))
    }

    /// The outlines of a drawing as wide as it says (F-701).
    fn drawing(&self, id: &str, field: &str, e: &Drawing) -> Result<Vec<shape::Side>, Error> {
        let loops = drawing::read(e).map_err(|why| self.slip(id, field, why))?;
        let centre = self.place(id, &format!("{field}.centre"), &e.centre)?;
        let at = format!("{field}.width");
        let width = self.positive(id, &at, &e.width)?;
        let place = shape::Place::new(centre, self.shape_angle(id, field, e.angle.as_deref())?);
        Ok(drawing::sides(&loops, width / e.size[0], place))
    }

    fn polygon(&self, id: &str, field: &str, e: &Polygon) -> Result<Vec<shape::Side>, Error> {
        let centre = self.place(id, &format!("{field}.centre"), &e.centre)?;
        let at = format!("{field}.sides");
        if let Count::Expr(source) = &e.sides {
            self.quantity(id, &at, source, Dimension::NONE)?;
        }
        let sides = self
            .whole(&e.sides)
            .filter(|n| shape::POLYGON_SIDES.contains(n))
            .ok_or_else(|| {
                let (least, most) = (shape::POLYGON_SIDES.start(), shape::POLYGON_SIDES.end());
                let message =
                    format!("a polygon has a whole number of sides from {least} to {most}");
                self.bad_count(id, &at, &e.sides, message)
                    .because(Why::NotSides {
                        least: *least,
                        most: *most,
                    })
            })?;
        let across = match (&e.across_flats, &e.across_corners) {
            (Some(d), None) => {
                Across::Flats(self.positive(id, &format!("{field}.across_flats"), d)?)
            }
            (None, Some(d)) => {
                Across::Corners(self.positive(id, &format!("{field}.across_corners"), d)?)
            }
            _ => {
                return Err(self.error(
                    id,
                    field,
                    "a polygon takes across_flats or across_corners, exactly one of them",
                ));
            }
        };
        let place = shape::Place::new(centre, self.shape_angle(id, field, e.angle.as_deref())?);
        Ok(shape::polygon(place, sides, across))
    }

    /// A wing's profile as its sides, and its tail, which belongs to no
    /// feature yet.
    fn wing(&self, id: &str, field: &str, e: &Wing) -> Result<(Vec<shape::Side>, TailUse), Error> {
        let at = format!("{field}.naca");
        let profile = Naca4::of(&e.naca).map_err(|why| {
            let message = format!("{:?}: {why}", e.naca);
            self.slip(id, &at, message).because(Why::NotAProfile)
        })?;
        let nose = self.place(id, &format!("{field}.leading_edge"), &e.leading_edge)?;
        let chord = self.positive(id, &format!("{field}.chord"), &e.chord)?;
        let thickest = profile.thickest_tail() * chord;
        let wall_mm = match self.fits {
            Fits::Table { wall_mm, .. } => Some(*wall_mm),
            Fits::Missing(_) => None,
        };
        let thickness_mm = match &e.trailing_edge {
            // As thick as prints, unless that would make a tail that bulges.
            None => wall_mm
                .unwrap_or_default()
                .max(profile.tail() * chord)
                .min(thickest),
            Some(source) => {
                let at = format!("{field}.trailing_edge");
                let given = self.positive(id, &at, source)?;
                if given > thickest + 1e-9 {
                    let most = ((thickest * 1e3 + 1e-6).floor() / 1e3).to_string();
                    let message = format!(
                        "a tail {} mm thick is too thick for a NACA {} with a chord of {} mm; it \
                         takes {most} mm at most, half the profile's own thickness",
                        shown(given),
                        e.naca,
                        shown(chord),
                    );
                    let sources = [source.as_str(), e.chord.as_str()];
                    let least = "0".to_string();
                    let refused = self.at_odds(id, &at, &sources, message);
                    return Err(refused.because(Why::OutOfRange { least, most }));
                }
                given
            }
        };
        let place = shape::Place::new(nose, self.shape_angle(id, field, e.angle.as_deref())?);
        let tail = TailUse {
            feature: String::new(),
            wing: String::new(),
            thickness_mm,
            given: e.trailing_edge.is_some(),
            wall_mm,
        };
        let sides = shape::wing(place, profile, chord, thickness_mm, e.flipped);
        // A thick tail on a profile that bows out close to it folds a side
        // over. No published profile does.
        let folded = sides.iter().find(|side| match &side.curve {
            Curve::Spline(curve) => curve.crosses_itself().is_some(),
            Curve::Line { .. } | Curve::Arc { .. } | Curve::Circle { .. } => false,
        });
        if let Some(side) = folded {
            let (at, mend) = if tail.given {
                ("trailing_edge", "take a thinner tail")
            } else {
                (
                    "chord",
                    "take a longer chord or a profile that bows out less",
                )
            };
            let message = format!(
                "with a tail {} mm thick, the {} side of a NACA {} with a chord of {} mm crosses \
                 itself; {mend}",
                shown(thickness_mm),
                side.name,
                e.naca,
                shown(chord),
            );
            let sources = e.trailing_edge.as_deref().into_iter().chain([&*e.chord]);
            let sources: Vec<&str> = sources.collect();
            return Err(self.at_odds(id, &format!("{field}.{at}"), &sources, message));
        }
        Ok((sides, tail))
    }

    /// A smooth curve through its points. `beside` holds the entities of its
    /// sketch, for an end that carries on one of them.
    fn spline(
        &self,
        id: &str,
        field: &str,
        entity: &SplineEntity,
        beside: &[Entity],
    ) -> Result<Spline, Error> {
        let e = &entity.spline;
        let at = format!("{field}.points");
        let mut points = Vec::new();
        for (i, point) in e.points.iter().enumerate() {
            points.push(self.place(id, &format!("{at}[{i}]"), point)?);
        }
        let sources: Vec<&str> = e.points.iter().flatten().map(String::as_str).collect();
        let ends = [&e.start_angle, &e.end_angle];
        let carried = [Smooth::Start, Smooth::End].map(|end| {
            e.smooth
                .is_some_and(|smooth| [end, Smooth::Both].contains(&smooth))
        });
        if e.closed && (carried != [false; 2] || ends.iter().any(|end| end.is_some())) {
            let why = "a closed curve has no ends, so it takes no start_angle, end_angle or smooth";
            return Err(self.slip(id, field, why));
        }
        let names = ["start_angle", "end_angle"];
        let mut ways = [None; 2];
        for (i, angle) in ends.into_iter().enumerate() {
            let at = format!("{field}.{}", names[i]);
            ways[i] = match angle {
                Some(_) if carried[i] => {
                    let why = "smooth already says which way the curve runs at this end; give one \
                               of the two";
                    return Err(self.slip(id, &at, why));
                }
                Some(angle) => {
                    let deg = self.quantity(id, &at, angle, Dimension::ANGLE)?;
                    Some(shape::direction(deg))
                }
                None => None,
            };
        }
        let least = if e.closed || (ways == [None; 2] && carried == [false; 2]) {
            3
        } else {
            2
        };
        if points.len() < least || points.len() > spline::MOST_POINTS {
            let most = spline::MOST_POINTS;
            let why = format!(
                "a smooth curve runs through 3 to {most} points, or through 2 when an end has a \
                 direction; it has {}",
                points.len()
            );
            return Err(self.slip(id, &at, why));
        }
        let round = e.closed.then_some((points.len() - 1, 0));
        let pairs = (1..points.len()).map(|i| (i - 1, i)).chain(round);
        for (a, b) in pairs {
            if spline::same(points[a], points[b]) {
                let why = if b == 0 {
                    "its last point is its first; a closed curve comes back by itself, so leave \
                     the last one out"
                        .to_string()
                } else {
                    format!("points[{a}] and points[{b}] are one place")
                };
                return Err(self.at_odds(id, &format!("{at}[{}]", a.max(b)), &sources, why));
            }
        }
        let last = points.len() - 1;
        for (i, end) in [(0, points[0]), (1, points[last])] {
            if carried[i] {
                let way = self.carried_on(id, &format!("{field}.smooth"), entity, beside, end)?;
                // It leaves its first point as the other curve would go on,
                // and at its last one it goes on into the other.
                let sign = if i == 0 { 1.0 } else { -1.0 };
                ways[i] = Some(way.map(|c| sign * c));
            }
        }
        let curve = if e.closed {
            Spline::closed(&points)
        } else {
            Spline::open(&points, ways)
        };
        if let Some((a, b)) = curve.crosses_itself() {
            let next = |i: usize| (i + 1) % points.len();
            let why = format!(
                "the curve crosses or touches itself: between points[{a}] and points[{}] it meets \
                 the stretch between points[{b}] and points[{}]; list the points in the order the \
                 curve runs, and put more of them where it turns",
                next(a),
                next(b),
            );
            return Err(self.at_odds(id, &at, &sources, why));
        }
        Ok(curve)
    }

    /// The way, one long, in which the line or the arc of a sketch that ends
    /// at `end` would go on there.
    fn carried_on(
        &self,
        id: &str,
        field: &str,
        entity: &SplineEntity,
        beside: &[Entity],
        end: [f64; 2],
    ) -> Result<[f64; 2], Error> {
        let mut found = Vec::new();
        for (i, other) in beside.iter().enumerate() {
            let place = |name: &str, point| self.place(id, &format!("entities[{i}].{name}"), point);
            // Each of its two ends, with the way it would go on there.
            let ends = match other {
                Entity::Line(e) => {
                    let from = place("line.from", &e.line.from)?;
                    let to = place("line.to", &e.line.to)?;
                    [
                        (from, spline::toward(to, from)),
                        (to, spline::toward(from, to)),
                    ]
                }
                Entity::Arc(e) => {
                    let from = place("arc.from", &e.arc.from)?;
                    let through = place("arc.through", &e.arc.through)?;
                    let to = place("arc.to", &e.arc.to)?;
                    [
                        (from, spline::out_of_arc(to, through, from)),
                        (to, spline::out_of_arc(from, through, to)),
                    ]
                }
                Entity::Spline(e) if e.id != entity.id && !e.spline.closed => {
                    let [Some(first), Some(last)] =
                        [e.spline.points.first(), e.spline.points.last()]
                    else {
                        continue;
                    };
                    let ends = [
                        place("spline.points", first)?,
                        place("spline.points", last)?,
                    ];
                    if ends.iter().any(|at| spline::same(*at, end)) {
                        let why = format!(
                            "it meets the spline {:?} there, and smooth carries on a line or an \
                             arc; draw both as one spline, or give each its angle at this point",
                            e.id
                        );
                        return Err(self.slip(id, field, why));
                    }
                    continue;
                }
                _ => continue,
            };
            let here = ends.into_iter().filter(|(at, _)| spline::same(*at, end));
            found.extend(here.filter_map(|(_, way)| way));
        }
        match found.as_slice() {
            [way] => Ok(*way),
            ways => Err(self.error(
                id,
                field,
                format!(
                    "{} at its end at ({}, {}) mm; smooth carries on the one line or arc of this \
                     sketch that ends there",
                    if ways.is_empty() {
                        "no line or arc ends"
                    } else {
                        "more than one line or arc ends"
                    },
                    shown(end[0]),
                    shown(end[1]),
                ),
            )),
        }
    }

    fn extrude(&mut self, f: &'g Extrude) -> Result<Value, Error> {
        let id = f.id.as_str();
        self.sketch_ref(id, "profile", &f.profile)?;
        let (key, distance) = if runs_through(f) {
            // The worker measures the body the cut runs through.
            ("through", json!(true))
        } else if f.distance.trim() == THROUGH {
            let why = "only a cut runs through the body; give this extrusion a length";
            return Err(self.error(id, "distance", why));
        } else {
            let distance = self.positive(id, "distance", &f.distance)?;
            ("distance_mm", json!(distance))
        };
        let body = self.solid(id, f.body.as_deref(), f.operation)?;
        let direction = match f.direction.unwrap_or_default() {
            Direction::Normal => "normal",
            Direction::Reverse => "reverse",
            Direction::Symmetric => "symmetric",
        };
        Ok(json!({
            "id": id, "type": "extrude", "body": body, "profile": f.profile,
            key: distance, "direction": direction,
            "operation": operation(f.operation),
        }))
    }

    fn revolve(&mut self, f: &'g Revolve) -> Result<Value, Error> {
        let id = f.id.as_str();
        self.sketch_ref(id, "profile", &f.profile)?;
        let axis = self.axis(id, "axis", &f.axis)?;
        let angle = self.turn(id, "angle", f.angle.as_deref(), "a revolve turns")?;
        let body = self.solid(id, f.body.as_deref(), f.operation)?;
        Ok(json!({
            "id": id, "type": "revolve", "body": body, "profile": f.profile,
            "axis": axis, "angle_deg": angle, "operation": operation(f.operation),
        }))
    }

    fn loft(&mut self, f: &'g Loft) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.profiles.len() < 2 {
            return Err(self.error(id, "profiles", "a loft needs two or more profiles"));
        }
        let mut seen = BTreeSet::new();
        for (i, profile) in f.profiles.iter().enumerate() {
            let field = format!("profiles[{i}]");
            self.sketch_ref(id, &field, profile)?;
            if !seen.insert(profile.as_str()) {
                return Err(self.error(id, &field, format!("sketch {profile:?} is listed twice")));
            }
        }
        let guides = self.guides(f)?;
        let body = self.solid(id, f.body.as_deref(), f.operation)?;
        let mut out = json!({
            "id": id, "type": "loft", "body": body, "profiles": f.profiles,
            "ruled": f.ruled.unwrap_or(false), "operation": operation(f.operation),
        });
        // Left out where there are none, so that no loft without any has
        // another version than before.
        if !guides.is_empty() {
            out["guides"] = json!(guides);
        }
        Ok(out)
    }

    /// The lines a loft follows, as the worker gets them. Whether they lie in
    /// the right plane and reach from its first profile to its last is the
    /// worker's to say.
    fn guides(&self, f: &'g Loft) -> Result<Vec<Value>, Error> {
        let id = f.id.as_str();
        if !f.guides.is_empty() && f.ruled == Some(true) {
            return Err(self.error(
                id,
                "ruled",
                "a loft with straight sides follows no guides; leave out one of the two",
            ));
        }
        let mut taken = BTreeSet::new();
        let mut out = Vec::new();
        for (i, guide) in f.guides.iter().enumerate() {
            let field = format!("guides[{i}]");
            let line = guide.line.as_str();
            self.sketch_ref(id, &format!("{field}.line"), line)?;
            if f.profiles.iter().any(|profile| profile == line) {
                return Err(self.error(
                    id,
                    &format!("{field}.line"),
                    format!("sketch {line:?} is a profile of the loft; a guide is another one"),
                ));
            }
            let other = guide.mirrored.then(|| guide.side.opposite());
            for side in std::iter::once(guide.side).chain(other) {
                if !taken.insert(side) {
                    return Err(self.error(
                        id,
                        &format!("{field}.side"),
                        format!(
                            "another guide says already how far {} it reaches",
                            side.name()
                        ),
                    ));
                }
            }
            out.push(json!({
                "line": line, "side": guide.side, "mirrored": guide.mirrored,
            }));
        }
        Ok(out)
    }

    fn sweep(&mut self, f: &'g Sweep) -> Result<Value, Error> {
        let id = f.id.as_str();
        self.sketch_ref(id, "profile", &f.profile)?;
        let path = self.sketch_ref(id, "path", &f.path)?;
        if f.path == f.profile {
            return Err(self.error(id, "path", "the path is another sketch than the profile"));
        }
        let closed = path.entities.iter().find_map(|e| match e {
            Entity::Circle(_) => Some(("circle", e.id())),
            Entity::Rect(_) => Some(("rectangle", e.id())),
            Entity::Slot(_) => Some(("slot", e.id())),
            Entity::Polygon(_) => Some(("polygon", e.id())),
            Entity::Wing(_) => Some(("wing", e.id())),
            Entity::Outline(_) => Some(("interface's outline", e.id())),
            Entity::Drawing(_) => Some(("drawing", e.id())),
            Entity::Spline(s) if s.spline.closed => Some(("spline", e.id())),
            Entity::Line(_) | Entity::Arc(_) | Entity::Point(_) | Entity::Spline(_) => None,
        });
        if let Some((what, closed)) = closed {
            return Err(self.error(
                id,
                "path",
                format!(
                    "path {:?} has {what} {closed:?}, which is closed; a path is open lines, \
                     arcs and splines",
                    f.path
                ),
            ));
        }
        let body = self.solid(id, f.body.as_deref(), f.operation)?;
        Ok(json!({
            "id": id, "type": "sweep", "body": body, "profile": f.profile,
            "path": f.path, "operation": operation(f.operation),
        }))
    }

    fn fillet(&mut self, f: &'g Fillet) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.worked_on(id, f.body.as_deref())?;
        let edges = self.named_edges(id, &f.edges, body)?;
        let radius = self.positive(id, "radius", &f.radius)?;
        self.faces_on.insert(id, body);
        Ok(json!({
            "id": id, "type": "fillet", "body": body, "edges": edges, "radius_mm": radius,
        }))
    }

    fn chamfer(&mut self, f: &'g Chamfer) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.worked_on(id, f.body.as_deref())?;
        let edges = self.named_edges(id, &f.edges, body)?;
        let distance = self.positive(id, "distance", &f.distance)?;
        let mut out = json!({
            "id": id, "type": "chamfer", "body": body, "edges": edges, "distance_mm": distance,
        });
        // `distance2` is measured on the edge's second face (Appendix B, 4.3).
        if let Some(source) = &f.distance2 {
            out["distance2_mm"] = json!(self.positive(id, "distance2", source)?);
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    fn shell(&mut self, f: &'g Shell) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.worked_on(id, f.body.as_deref())?;
        if f.open.is_empty() {
            return Err(self.error(
                id,
                "open",
                "a shell opens one or more faces; with none the kernel makes no hollow",
            ));
        }
        let mut open = Vec::new();
        let mut seen = BTreeSet::new();
        for (i, face) in f.open.iter().enumerate() {
            let field = format!("open[{i}]");
            let resolved = self.face(id, &field, face)?;
            self.lies_on(id, &field, &resolved["face"], body)?;
            let text = resolved["face"].as_str().unwrap_or_default().to_owned();
            if !seen.insert(text.clone()) {
                return Err(self.error(id, &field, format!("{text:?} is opened twice")));
            }
            open.push(resolved);
        }
        let thickness = self.positive(id, "thickness", &f.thickness)?;
        let direction = match f.direction.unwrap_or(ShellDirection::Inward) {
            ShellDirection::Inward => "inward",
            // Names stay on the outside either way (Appendix B, 4.3).
            ShellDirection::Outward => "outward",
        };
        self.faces_on.insert(id, body);
        Ok(json!({
            "id": id, "type": "shell", "body": body, "open": open,
            "thickness_mm": thickness, "direction": direction,
        }))
    }

    fn boolean(&mut self, f: &'g Boolean) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.worked_on(id, f.body.as_deref())?;
        let tool = f.tool.as_str();
        if tool == body {
            return Err(self.error(
                id,
                "tool",
                format!("{tool:?} is the body this boolean works on; the tool is another body"),
            ));
        }
        self.body_at(id, "tool", tool, false)?;
        // The tool is used up, and its faces now lie on the body (rule 4).
        self.used.insert(tool, id);
        for owner in self.faces_on.values_mut() {
            if *owner == tool {
                *owner = body;
            }
        }
        Ok(json!({
            "id": id, "type": "boolean", "body": body,
            "operation": boolean_operation(f.operation), "tool": tool,
        }))
    }

    fn pattern(&mut self, f: &'g Pattern) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.copied_on(id, f.body.as_deref(), &f.features)?;
        self.copied(id, "a pattern", &f.features, body)?;
        let mut out = json!({ "id": id, "type": "pattern", "body": body, "features": f.features });
        match (&f.linear, &f.polar) {
            (Some(linear), None) => {
                let count = self.count(id, "linear.count", &linear.count)?;
                let direction = self.axis(id, "linear.direction", &linear.direction)?;
                let spacing = self.positive(id, "linear.spacing", &linear.spacing)?;
                out["linear"] = json!({
                    "direction": direction, "count": count, "spacing_mm": spacing,
                });
            }
            (None, Some(polar)) => {
                let count = self.count(id, "polar.count", &polar.count)?;
                let axis = self.axis(id, "polar.axis", &polar.axis)?;
                let angle = self.turn(
                    id,
                    "polar.angle",
                    polar.angle.as_deref(),
                    "a polar pattern spans",
                )?;
                // A full turn spreads the instances evenly round it; a part
                // turn puts the first and the last at its ends.
                let gaps = if angle == FULL_TURN_DEG {
                    count
                } else {
                    count - 1
                };
                let step = if gaps == 0 {
                    0.0
                } else {
                    angle / f64::from(gaps)
                };
                out["polar"] = json!({
                    "axis": axis, "count": count, "angle_deg": angle, "step_deg": step,
                });
            }
            (Some(_), Some(_)) => {
                return Err(self.error(id, "polar", "a pattern is linear or polar, not both"));
            }
            (None, None) => {
                return Err(self.error(id, "linear", "a pattern needs linear or polar"));
            }
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    fn mirror(&mut self, f: &'g Mirror) -> Result<Value, Error> {
        let id = f.id.as_str();
        let body = self.copied_on(id, f.body.as_deref(), &f.features)?;
        self.copied(id, "a mirror", &f.features, body)?;
        if let Some((i, text)) = self.text_among(&f.features) {
            return Err(self.error(
                id,
                &format!("features[{i}]"),
                format!(
                    "nobody could read the mirror image of the text {text:?}; leave it out of \
                     the mirror and give the other side a text of its own"
                ),
            ));
        }
        let plane = match &f.plane {
            PlaneRef::Base(base) => self.base_plane(id, "plane", base.plane, &base.offset)?,
            PlaneRef::Face(face) => {
                let on = self.face(id, "plane.face", face)?;
                if !self.on_standard(&on["face"]) && !self.standard.contains(id) {
                    self.lies_on(id, "plane.face", &on["face"], body)?;
                }
                on
            }
        };
        self.faces_on.insert(id, body);
        Ok(json!({
            "id": id, "type": "mirror", "body": body, "features": f.features, "plane": plane,
        }))
    }

    /// The whole part as its mirror image. What was bought is no image: it
    /// stands where its image would, turned half round when its mounting
    /// holes are alike front to back and not side to side.
    fn mirror_image(&mut self, f: &'g graph::MirrorImage) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.body.is_some() {
            return Err(self.error(
                id,
                "body",
                "the whole part is mirrored, with every body; leave body out",
            ));
        }
        let mut turned = Vec::new();
        for feature in &self.graph.features[..self.at] {
            if let Feature::Component(placed) = feature
                && !placed.suppressed
                && self.set(&placed.id, placed)?.in_image() == InImage::HalfTurned
            {
                turned.push(placed.id.as_str());
            }
        }
        let mut out = json!({ "id": id, "type": "mirror_image", "plane": plane_name(f.plane) });
        if !turned.is_empty() {
            out[HALF_TURNED] = json!(turned);
        }
        Ok(out)
    }

    /// What is left of the part between the planes it is cut on (F-803).
    fn cut_piece(&mut self, f: &'g graph::CutPiece) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.body.is_some() {
            return Err(self.error(
                id,
                "body",
                "the whole part is cut, with every body; leave body out",
            ));
        }
        let sides = f
            .sides
            .iter()
            .enumerate()
            .map(|(i, side)| {
                let field = format!("sides[{i}].at");
                let at = self.quantity(id, &field, &side.at, Dimension::LENGTH)?;
                Ok(json!({
                    "cut": side.cut, "across": side.across, "at_mm": at, "side": side.side,
                }))
            })
            .collect::<Result<Vec<Value>, Error>>()?;
        Ok(json!({ "id": id, "type": "cut_piece", "sides": sides }))
    }

    fn hole(&mut self, f: &'g Hole) -> Result<Value, Error> {
        let id = f.id.as_str();
        // The face first: it says more when its feature is gone.
        let on = self.face(id, "on.face", &f.on)?;
        let body = self.worked_on(id, f.body.as_deref())?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let mut out = json!({
            "id": id, "type": "hole", "body": body, "on": on, "kind": hole_kind(f.kind),
            "through": through(f),
        });
        match rules_kind(f.kind) {
            None => {
                let diameter = match (&f.diameter, &f.size) {
                    (_, Some(_)) => {
                        return Err(self.slip(
                            id,
                            "size",
                            "a plain hole takes a diameter, not a size",
                        ));
                    }
                    (None, None) => {
                        return Err(self.slip(id, "diameter", "a plain hole needs a diameter"));
                    }
                    (Some(source), None) => self.positive(id, "diameter", source)?,
                };
                out["diameter_mm"] = json!(self.plain_hole(f, diameter)?);
            }
            Some(kind) => self.sized_hole(f, kind, &mut out)?,
        }
        match &f.at {
            HoleAt::Points(points) => out["points"] = self.listed_points(id, "a hole", points)?,
            HoleAt::Sketch { sketch } => out["sketch"] = self.point_sketch(id, sketch)?,
            HoleAt::CrossPart(CrossPartRef::Component { component, item }) => {
                let spec = self.mounted(id, component)?;
                self.at_component(f, &spec, item, &mut out)?;
                out[COMPONENT] = json!(component);
            }
            HoleAt::CrossPart(CrossPartRef::Placed(at)) => {
                let beside = self.beside(id, &at.placed)?;
                self.at_component(f, &beside.spec, &at.item, &mut out)?;
                out["seat"] = seat(&beside.seat);
                // What the worker calls it when it does not lie flat there.
                out["seat"]["of"] = json!(COMPONENT);
            }
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => {
                let size = f.size.as_deref().unwrap_or_default();
                let mine = Made::Hole { kind: f.kind, size };
                self.seated(id, on, mine, &mut out)?;
            }
            HoleAt::CrossPart(CrossPartRef::Skeleton { .. }) => {
                return Err(self.error(id, "at", NOT_AT_THE_SKELETON));
            }
        }
        if let Some(depth) = f.depth.as_deref().filter(|_| !through(f)) {
            out["depth_mm"] = json!(self.positive(id, "depth", depth)?);
        }
        if let Some(roof) = &f.roof {
            out["outline"] = self.roof(f, roof, &out["diameter_mm"])?;
        }
        if f.bridge {
            let (layer_mm, nozzle_mm) = self.bridge(f)?;
            out["bridge_mm"] = json!(layer_mm);
            if let Some(opening) = out["opening_d_mm"].as_f64() {
                out["bridge_steps"] = json!(hole::shoulder_steps(opening, nozzle_mm));
            }
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    /// The outline of a hole with a roof, around its centre (F-505): the
    /// diameter is the one the kind and the fit table give, so the hole
    /// fits as it does without the roof.
    fn roof(&self, f: &Hole, roof: &Roof, diameter: &Value) -> Result<Value, Error> {
        let id = f.id.as_str();
        if !rules_kind(f.kind).is_none_or(hole::HoleKind::takes_roof) {
            return Err(self.error(
                id,
                "roof",
                format!(
                    "a {} hole stays round: what it takes holds on to its wall all round. Only a \
                     plain, a clearance and a captive_nut hole take a roof; lay the part so that \
                     this hole stands upright",
                    hole_kind(f.kind)
                ),
            ));
        }
        let toward = self.toward(id, "roof", roof)?;
        let d = diameter.as_f64().unwrap_or_default();
        let sides = shape::roofed([0.0, 0.0], d, roof.shape, toward);
        let corner = |side: &shape::Side| {
            let role = if side.name.is_empty() { "wall" } else { "roof" };
            match &side.curve {
                Curve::Line { from, .. } => json!({ "at_mm": from, "role": role }),
                Curve::Arc { from, through, .. } => {
                    json!({ "at_mm": from, "via_mm": through, "role": role })
                }
                Curve::Circle { .. } | Curve::Spline(_) => Value::Null,
            }
        };
        Ok(sides.iter().map(corner).collect())
    }

    /// How thick the layer is that closes a hole over a counterbore, or each
    /// step of a bearing seat's shoulder, from the layer height of the part's
    /// target, and the diameter of the target's nozzle (F-505).
    fn bridge(&self, f: &Hole) -> Result<(f64, f64), Error> {
        let id = f.id.as_str();
        if !rules_kind(f.kind).is_none_or(hole::HoleKind::takes_bridge) {
            return Err(self.error(
                id,
                "bridge",
                format!(
                    "a {} hole takes its part right from the face, so no layer can close it; only \
                     a plain, a clearance, a captive_nut and a bearing_seat hole take a bridge",
                    hole_kind(f.kind)
                ),
            ));
        }
        match self.fits {
            Fits::Table {
                layer_mm,
                nozzle_mm,
                ..
            } => Ok((*layer_mm, *nozzle_mm)),
            Fits::Missing(reason) => Err(self.error(
                id,
                "bridge",
                format!("a sacrificial bridge is one layer thick, and {reason}"),
            )),
        }
    }

    /// The diameter a plain hole designed `diameter` mm wide is drawn with:
    /// that diameter, or a larger or smaller one when a print showed it
    /// needs a correction (F-904).
    fn plain_hole(&mut self, f: &Hole, diameter: f64) -> Result<f64, Error> {
        let id = f.id.as_str();
        let own = match &f.fit_correction {
            None => OwnFit::default(),
            Some(correction) => {
                let (_, table) = self.table(id, "fit_correction", "a corrected hole")?;
                let asks = FitBasis::plain(diameter, 0.0);
                self.own_fit(id, Some(correction), &asks, Some(diameter), table)?
            }
        };
        let basis = FitBasis::plain(diameter, own.per_side.unwrap_or(0.0));
        self.fit_point(id, hole_kind(f.kind), None, basis, Some(diameter), own);
        // Without a correction the design's own number goes out as it is.
        Ok(own.per_side.map_or(diameter, |_| basis.drawn_mm))
    }

    /// What `correction` gives the feature, `design_mm` wide as the design
    /// gives it (F-904). It must replace the value the feature's fit rests
    /// on, `asks`, and stay within that value's limits. It holds for the
    /// target's printer and material alone, and at the size it was made at.
    fn own_fit(
        &self,
        id: &str,
        correction: Option<&FitCorrection>,
        asks: &FitBasis,
        design_mm: Option<f64>,
        table: &FitTable,
    ) -> Result<OwnFit, Error> {
        let Some(correction) = correction else {
            return Ok(OwnFit::default());
        };
        if correction.value != asks.value {
            return Err(self.error(
                id,
                "fit_correction.value",
                format!(
                    "it corrects the {} of a feature whose fit rests on the {}",
                    correction.value.words(),
                    asks.value.words()
                ),
            ));
        }
        let field = "fit_correction.per_side";
        let per_side = self.quantity(id, field, &correction.per_side, Dimension::LENGTH)?;
        let (least, most) = asks.limits();
        if !(least..=most).contains(&per_side) {
            return Err(self.error(
                id,
                field,
                format!("{per_side} mm is not between {least} and {most} mm per side"),
            ));
        }
        let made_at = match &correction.at_size {
            Some(size) => Some(self.positive(id, "fit_correction.at_size", size)?),
            None => None,
        };
        let same_pair = matches!(self.fits, Fits::Table { printer, .. }
            if *printer == correction.printer && table.material == correction.material);
        if !same_pair {
            return Ok(OwnFit::default());
        }
        let other_size = made_at
            .zip(design_mm)
            .map(|(made_at, now)| (to_um(made_at), to_um(now)))
            .filter(|(made_at, now)| made_at != now);
        Ok(match other_size {
            Some((made_at, _)) => OwnFit {
                waits_for_mm: Some(made_at),
                ..OwnFit::default()
            },
            None => OwnFit {
                per_side: Some(per_side),
                value: Some(correction.value),
                waits_for_mm: None,
            },
        })
    }

    /// Refuses a correction on a joint's end that takes nothing from the
    /// fit table (F-904).
    fn no_correction(
        &self,
        id: &str,
        what: &str,
        correction: Option<&FitCorrection>,
    ) -> Result<(), Error> {
        match correction {
            None => Ok(()),
            Some(_) => Err(self.error(
                id,
                "fit_correction",
                format!("{what} is built as the design gives it; the other end takes the fit"),
            )),
        }
    }

    /// A hole by kind (F-503): the rules engine turns its kind and size
    /// into numbers, from the standard part's nominal size and the part's
    /// fit table (AD-04, AD-13). The graph gives no diameter, and for the
    /// kinds whose depth the rules engine decides, no depth.
    fn sized_hole(&mut self, f: &Hole, kind: hole::HoleKind, out: &mut Value) -> Result<(), Error> {
        let id = f.id.as_str();
        let name = kind.name();
        if f.diameter.is_some() {
            return Err(self.slip(
                id,
                "diameter",
                format!(
                    "only a plain hole takes a diameter; a {name} hole takes its diameter from \
                     the fit table, so give its size"
                ),
            ));
        }
        let Some(size) = f.size.as_deref() else {
            let such = match kind {
                hole::HoleKind::BearingSeat => "608",
                _ => "M3",
            };
            return Err(self.slip(
                id,
                "size",
                format!("a {name} hole needs a size, such as {such}"),
            ));
        };
        if depth_from_rules(f.kind) && f.depth.is_some() {
            return Err(self.slip(
                id,
                "depth",
                format!("a {name} hole takes its depth from the rules engine; leave depth out"),
            ));
        }
        let (target, table) = match self.fits {
            Fits::Table { target, table, .. } => (target, table),
            Fits::Missing(reason) => {
                return Err(self.error(
                    id,
                    "kind",
                    format!(
                        "a {name} hole takes its numbers from the part's fit table, and {reason}"
                    ),
                ));
            }
        };
        let parts =
            acw_rules::standard::builtin().map_err(|e| self.error(id, "size", e.to_string()))?;
        let refused = |e: acw_rules::Error| self.slip(id, "size", e.to_string());
        let mut sized = hole::hole(parts, kind, size, table).map_err(refused)?;
        let mut basis = FitBasis::hole(&sized, table);
        let held = sized.held_mm;
        let own = self.own_fit(id, f.fit_correction.as_ref(), &basis, Some(held), table)?;
        if let Some(per_side) = own.per_side {
            let table = table.with_value(basis.value, basis.at_mm, per_side);
            sized = hole::hole(parts, kind, size, &table).map_err(refused)?;
            basis = FitBasis::hole(&sized, &table);
        }
        out["diameter_mm"] = json!(sized.diameter_mm);
        if let Some(depth) = sized.depth_mm {
            out["depth_mm"] = json!(depth);
        }
        if let Some(nut) = sized.nut {
            out["nut_flats_mm"] = json!(nut.flats_mm);
            out["nut_depth_mm"] = json!(nut.depth_mm);
        }
        if let Some(opening) = sized.opening_d_mm {
            out["opening_d_mm"] = json!(opening);
        }
        self.fit_point(id, name, Some(size), basis, Some(held), own);
        self.took(id, target, table, own, FitSize::Hole(sized));
        Ok(())
    }

    /// The part's fit table, for a feature `what` whose numbers come from
    /// it, with its target's name.
    fn table(
        &self,
        id: &str,
        field: &str,
        what: &str,
    ) -> Result<(&'g String, &'g FitTable), Error> {
        match self.fits {
            Fits::Table { target, table, .. } => Ok((target, table)),
            Fits::Missing(reason) => Err(self.error(
                id,
                field,
                format!("{what} takes its numbers from the part's fit table, and {reason}"),
            )),
        }
    }

    /// Note that feature `id` took `size` from `target`'s fit table, with a
    /// correction of its `own` in place of the value its fit rests on
    /// (F-904). The user's print measured that one, so only a second value
    /// can still be open.
    fn took(&mut self, id: &str, target: &str, table: &FitTable, own: OwnFit, size: FitSize) {
        let corrected = own.value;
        let own = own.per_side.is_some();
        let open: Vec<FitValue> = size
            .uses()
            .iter()
            .copied()
            .filter(|value| corrected != Some(*value) && !table.knows(*value))
            .collect();
        self.fit_uses.push(FitUse {
            feature: id.to_string(),
            target: target.to_string(),
            fit_source: match self.fits {
                Fits::Table { printer, .. } if own => {
                    format!("fit_report:{printer}/{}", table.material)
                }
                _ => table.fit_source_of(&open),
            },
            open,
            on_calibration: table.is_calibrated(),
            own,
            size,
        });
    }

    /// Note that a print can be reported on the hole, seat or joint `id`,
    /// `design_mm` wide as the design gives it (F-904).
    fn fit_point(
        &mut self,
        id: &str,
        kind: &'static str,
        size: Option<&str>,
        basis: FitBasis,
        design_mm: Option<f64>,
        own: OwnFit,
    ) {
        self.fit_points.push(FitPoint {
            feature: id.to_string(),
            kind,
            size: size.map(str::to_string),
            basis,
            design_mm: design_mm.map(to_um),
            own: own.per_side.is_some(),
            waits_for_mm: own.waits_for_mm,
        });
    }

    /// The table a joint's end `id` of fit class `fit` is sized from, for a
    /// joint `design_mm` wide as the design gives it: the part's, with the
    /// end's own correction where that holds (F-904), and what came of the
    /// correction.
    fn joint_table(
        &self,
        id: &str,
        fit: FitClass,
        correction: Option<&FitCorrection>,
        design_mm: Option<f64>,
        table: &FitTable,
    ) -> Result<(FitTable, OwnFit), Error> {
        let asks = FitBasis::clearance(fit.into(), 0.0, table);
        let own = self.own_fit(id, correction, &asks, design_mm, table)?;
        let sized_by = match own.per_side {
            Some(per_side) => table.with_value(asks.value, asks.at_mm, per_side),
            None => table.clone(),
        };
        Ok((sized_by, own))
    }

    /// One end of a pin joint or of an alignment pin (F-503): pins standing
    /// out of a planar face, built as the graph gives them, or the holes
    /// they go into, which the rules engine sizes from the part's fit table
    /// (AD-04, AD-13). An alignment pin's diameter is a dowel pin's, and
    /// the rules engine adds the chamfer.
    fn pin(&mut self, p: &PinView<'g>) -> Result<Value, Error> {
        let id = p.id;
        let on = self.face(id, "on.face", p.on)?;
        let body = self.worked_on(id, p.body)?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let diameter = self.positive(id, "diameter", p.diameter)?;
        let length = self.positive(id, "length", p.length)?;
        let table = match p.end {
            PinEnd::Pin => {
                self.no_correction(id, "a pin", p.correction)?;
                None
            }
            PinEnd::Hole => {
                let (target, table) = self.table(id, "end", p.what())?;
                let (sized_by, own) =
                    self.joint_table(id, p.fit, p.correction, Some(diameter), table)?;
                Some((target, table, sized_by, own))
            }
        };
        let sized = joint::pin(
            p.kind,
            p.end,
            diameter,
            length,
            p.fit,
            table.as_ref().map(|(_, _, t, _)| t),
        )
        .map_err(|e| {
            let field = match e {
                acw_rules::Error::UnknownSize { .. } => "diameter",
                _ => "length",
            };
            self.at_odds(id, field, &[p.diameter, p.length], e.to_string())
        })?;
        let mut out = json!({
            "id": id, "type": p.type_name(), "body": body, "on": on, "end": pin_end(p.end),
            "diameter_mm": sized.diameter_mm, "length_mm": sized.length_mm,
        });
        if let Some(chamfer) = sized.chamfer_mm {
            out["chamfer_mm"] = json!(chamfer);
        }
        match p.at {
            HoleAt::Points(points) => out["points"] = self.listed_points(id, p.what(), points)?,
            HoleAt::Sketch { sketch } => out["sketch"] = self.point_sketch(id, sketch)?,
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => {
                if p.kind == PinKind::Alignment {
                    return Err(self.error(
                        id,
                        "at",
                        "an interface's pins are pin features; alignment pins stand on a cut",
                    ));
                }
                let mine = Made::Pin {
                    end: p.end,
                    diameter: p.diameter,
                    length: p.length,
                    fit: p.fit,
                };
                self.seated(id, on, mine, &mut out)?;
            }
            HoleAt::CrossPart(CrossPartRef::Component { .. } | CrossPartRef::Placed(_)) => {
                return Err(self.error(id, "at", "a component's points take holes, not pins"));
            }
            HoleAt::CrossPart(CrossPartRef::Skeleton { .. }) => {
                return Err(self.error(id, "at", NOT_AT_THE_SKELETON));
            }
        }
        if let Some((target, table, sized_by, own)) = table {
            let basis = FitBasis::pin(&sized, &sized_by);
            self.fit_point(id, p.type_name(), None, basis, Some(diameter), own);
            self.took(id, target, table, own, FitSize::Pin(sized));
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    /// One end of a snap fit (F-503): arms with hooks standing on a planar
    /// face, whose thickness the rules engine sizes from the material's
    /// strain limit, or the pockets the hooks spring into, which it sizes
    /// from the part's fit table (AD-04, AD-13).
    fn snap_fit(&mut self, f: &'g SnapFit) -> Result<Value, Error> {
        let id = f.id.as_str();
        let on = self.face(id, "on.face", &f.on)?;
        let body = self.worked_on(id, f.body.as_deref())?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let toward = match (&f.toward, f.at.interface()) {
            (Some(toward), None) => {
                let toward = self.quantity(id, "toward", toward, Dimension::ANGLE)?;
                Some(toward.rem_euclid(FULL_TURN_DEG))
            }
            (None, Some(_)) => None,
            (None, None) => {
                return Err(self.error(id, "toward", "a snap fit needs the way its hook points"));
            }
            (Some(_), Some(_)) => {
                let message = "at an interface each place says which way it points";
                return Err(self.error(id, "toward", message));
            }
        };
        let length = self.positive(id, "length", &f.length)?;
        let width = self.positive(id, "width", &f.width)?;
        let undercut = self.positive(id, "undercut", &f.undercut)?;
        let mut out = json!({
            "id": id, "type": "snap_fit", "body": body, "on": on, "end": snap_end(f.end),
        });
        if let Some(toward) = toward {
            out["toward_deg"] = json!(toward);
        }
        let mut hook = None;
        let catch = match f.end {
            SnapEnd::Hook => {
                let what = "a snap fit's hook";
                self.no_correction(id, what, f.fit_correction.as_ref())?;
                let material = match self.fits {
                    Fits::Table { material, .. } => material,
                    Fits::Missing(reason) => {
                        return Err(self.error(
                            id,
                            "end",
                            format!(
                                "{what} takes its thickness from the part's material, and {reason}"
                            ),
                        ));
                    }
                };
                let rules = snap::builtin().map_err(|e| self.error(id, "end", e.to_string()))?;
                let limit = rules
                    .strain_limit(material)
                    .map_err(|e| self.error(id, "end", e.to_string()))?;
                let sources = [&f.length, &f.width, &f.undercut].map(String::as_str);
                let at_odds =
                    |e: acw_rules::Error| self.at_odds(id, "length", &sources, e.to_string());
                let mut sized = snap::hook(length, width, undercut, f.use_, limit, &material.id)
                    .map_err(at_odds)?;
                if f.at.interface().is_some() {
                    // The other part's edge is cut back for a fillet of this
                    // size, whatever this part is printed with.
                    let foot = snap::foot_mm(length, undercut, f.use_).map_err(at_odds)?;
                    sized.root_fillet_mm = sized.root_fillet_mm.min(foot);
                }
                // Only the numbers the worker builds go out: the use, the
                // strain and the material are no geometry, and the request
                // hashes into the part's version (AD-14).
                out["length_mm"] = json!(sized.length_mm);
                out["width_mm"] = json!(sized.width_mm);
                out["undercut_mm"] = json!(sized.undercut_mm);
                out["thickness_mm"] = json!(sized.thickness_mm);
                out["root_fillet_mm"] = json!(sized.root_fillet_mm);
                out["lead_mm"] = json!(sized.lead_mm);
                hook = Some(sized);
                None
            }
            SnapEnd::Catch => {
                let (target, table) = self.table(id, "end", "a snap fit's catch")?;
                let correction = f.fit_correction.as_ref();
                let (sized_by, own) =
                    self.joint_table(id, f.fit, correction, Some(width), table)?;
                let sized = snap::catch(width, undercut, f.fit, Some(&sized_by))
                    .map_err(|e| self.error(id, "end", e.to_string()))?;
                out["width_mm"] = json!(sized.width_mm);
                out["length_mm"] = json!(sized.length_mm);
                out["depth_mm"] = json!(sized.depth_mm);
                if f.at.interface().is_some() {
                    let seated = snap::seated(length, undercut, f.use_, &sized).map_err(|e| {
                        let sources = [&f.length, &f.undercut].map(String::as_str);
                        self.at_odds(id, "length", &sources, e.to_string())
                    })?;
                    out["below_mm"] = json!(seated.below_mm);
                    out["foot_mm"] = json!(seated.foot_mm);
                }
                Some((target, table, sized_by, own, sized))
            }
        };
        match &f.at {
            HoleAt::Points(points) => {
                out["points"] = self.listed_points(id, "a snap fit", points)?
            }
            HoleAt::Sketch { sketch } => out["sketch"] = self.point_sketch(id, sketch)?,
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => {
                let mine = Made::Snap {
                    end: f.end,
                    length: &f.length,
                    width: &f.width,
                    undercut: &f.undercut,
                    use_: f.use_,
                    fit: f.fit,
                };
                let spots = self.seated(id, on, mine, &mut out)?;
                if let Some(hook) = &hook {
                    // The front of the arm stands at the place, flat against
                    // its wall.
                    for (point, spot) in points_of(&mut out).iter_mut().zip(spots) {
                        point["at_mm"] = json!(spot.moved(-hook.thickness_mm / 2.0, 0.0));
                    }
                }
            }
            HoleAt::CrossPart(_) => {
                return Err(self.error(
                    id,
                    "at",
                    "a snap fit goes at points of its own, of a sketch or of an interface",
                ));
            }
        }
        if let Some((target, table, sized_by, own, sized)) = catch {
            let basis = FitBasis::catch(&sized, &sized_by);
            self.fit_point(id, "snap_fit", None, basis, Some(width), own);
            self.took(id, target, table, own, FitSize::SnapCatch(sized));
        }
        if let Some(size) = hook {
            self.arm_uses.push(ArmUse {
                feature: id.to_string(),
                size,
            });
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    /// Where a dovetail runs: from one point to another, or at the places of
    /// an interface (F-118).
    fn run(&self, id: &str, f: &'g Dovetail) -> Result<Run<'g>, Error> {
        match (&f.from, &f.to, &f.at, &f.length) {
            (Some(from), Some(to), None, None) => {
                let ends = [&from[0], &from[1], &to[0], &to[1]].map(String::as_str);
                let run = Run::Between {
                    from: self.place(id, "from", from)?,
                    to: self.place(id, "to", to)?,
                    ends,
                };
                if matches!(&run, Run::Between { from, to, .. } if from == to) {
                    return Err(self.at_odds(
                        id,
                        "to",
                        &ends,
                        "a dovetail runs from one point to another, and from and to are the \
                         same point",
                    ));
                }
                Ok(run)
            }
            (None, None, Some(on), Some(length)) => Ok(Run::At {
                on,
                length: self.positive(id, "length", length)?,
                source: length,
            }),
            _ => Err(self.error(
                id,
                "from",
                "a dovetail has from and to, or at an interface at and length",
            )),
        }
    }

    /// One end of a dovetail (F-503): a tail standing on a planar face,
    /// built as the graph gives it, or the slot it slides into, which the
    /// rules engine sizes from the part's fit table (AD-04, AD-13). Both
    /// run from `from` to `to` in the face's frame, or as an interface says.
    fn dovetail(&mut self, f: &'g Dovetail) -> Result<Value, Error> {
        let id = f.id.as_str();
        let on = self.face(id, "on.face", &f.on)?;
        let body = self.worked_on(id, f.body.as_deref())?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let run = self.run(id, f)?;
        let depth = self.positive(id, "depth", &f.depth)?;
        let width = match &f.width {
            Some(width) => Some(self.positive(id, "width", width)?),
            None => None,
        };
        // The tail's width at the face, which the slot takes in.
        let neck = width.unwrap_or(DOVETAIL_WIDTH_PER_DEPTH * depth);
        let table = match f.end {
            DovetailEnd::Tail => {
                self.no_correction(id, "a dovetail's tail", f.fit_correction.as_ref())?;
                None
            }
            DovetailEnd::Slot => {
                let (target, table) = self.table(id, "end", "a dovetail's slot")?;
                let correction = f.fit_correction.as_ref();
                let (sized_by, own) = self.joint_table(id, f.fit, correction, Some(neck), table)?;
                Some((target, table, sized_by, own))
            }
        };
        let sized_by = table.as_ref().map(|(_, _, t, _)| t);
        let sized = joint::dovetail(f.end, depth, width, f.fit, sized_by)
            .map_err(|e| self.error(id, "depth", e.to_string()))?;
        let mut out = json!({
            "id": id, "type": "dovetail", "body": body, "on": on, "end": dovetail_end(f.end),
            "neck_mm": sized.neck_mm, "wide_mm": sized.wide_mm,
            "depth_mm": sized.depth_mm, "extend_mm": sized.extend_mm,
        });
        let length = match &run {
            Run::Between { from, to, .. } => {
                (out["from_mm"], out["to_mm"]) = (json!(from), json!(to));
                (to[0] - from[0]).hypot(to[1] - from[1])
            }
            Run::At { on, length, source } => {
                let mine = Made::Dovetail {
                    end: f.end,
                    length: source,
                    depth: &f.depth,
                    width: f.width.as_deref(),
                    sloped: f.sloped,
                    fit: f.fit,
                };
                self.seated(id, on, mine, &mut out)?;
                out["length_mm"] = json!(length);
                if f.end == DovetailEnd::Slot {
                    // The tail comes in by the start of its run, so the slot
                    // goes on from there until it is out of the part.
                    out["open"] = json!(true);
                }
                *length
            }
        };
        if let Some(end) = f.sloped {
            if length <= sized.depth_mm {
                return Err(self.at_odds(
                    id,
                    "sloped",
                    &run.sources(),
                    "a dovetail with an end that leans at 45 degrees runs further than it is deep",
                ));
            }
            out["sloped"] = json!(end.name());
            out["slope"] = json!(sized.sloped());
        }
        if let Some((target, table, sized_by, own)) = table {
            let basis = FitBasis::dovetail(&sized, &sized_by);
            self.fit_point(id, "dovetail", None, basis, Some(neck), own);
            self.took(id, target, table, own, FitSize::Dovetail(sized));
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    /// Text on a planar face (ACW-99). The rules engine lays its letters
    /// out as lines and arcs (AD-04); here they are turned by the text's
    /// angle. The worker lays them on the face at `at_mm`.
    ///
    /// `height_mm` and `detail_mm`, the text's thinnest detail, are for the
    /// check of its size, which reads the request.
    fn text(&mut self, f: &'g Text) -> Result<Value, Error> {
        let id = f.id.as_str();
        let on = self.face(id, "on.face", &f.on)?;
        let body = self.worked_on(id, f.body.as_deref())?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let at = self.point(id, "at", &f.at)?;
        let height = self.positive(id, "height", &f.height)?;
        let depth = self.positive(id, "depth", &f.depth)?;
        let angle = match &f.angle {
            Some(angle) => self
                .quantity(id, "angle", angle, Dimension::ANGLE)?
                .rem_euclid(FULL_TURN_DEG),
            None => 0.0,
        };
        let layout = lettering::builtin()
            .and_then(|l| l.lay_out(&f.text, height, f.align.unwrap_or_default()))
            .map_err(|e| self.slip(id, "text", e.to_string()))?;
        let [cos, sin] = shape::direction(angle);
        let turned = |[x, y]: [f64; 2]| [to_nm(x * cos - y * sin), to_nm(x * sin + y * cos)];
        let outline = |outline: &lettering::Outline| outline_json(&outline.moved(turned));
        let letters: Vec<Value> = layout
            .letters
            .iter()
            .map(|letter| {
                let pieces: Vec<Value> = letter
                    .pieces
                    .iter()
                    .map(|piece| {
                        let holes: Vec<Value> = piece.holes.iter().map(outline).collect();
                        json!({ "outline": outline(&piece.outline), "holes": holes })
                    })
                    .collect();
                json!({ "char": letter.char, "pieces": pieces })
            })
            .collect();
        self.faces_on.insert(id, body);
        let mut out = json!({
            "id": id, "type": "text", "body": body, "on": on, "style": text_style(f.style),
            "at_mm": at, "angle_deg": angle, "depth_mm": depth, "height_mm": height,
            "width_mm": to_nm(layout.width_mm), "detail_mm": to_nm(layout.detail_mm),
            "letters": letters,
        });
        // The part is mirrored later on: the letters are drawn turned over, so
        // that they read right then. Mirrored twice, they do so by themselves.
        let mut images = self.images_after(self.at);
        if let Some((_, first)) = images.next()
            && images.count().is_multiple_of(2)
        {
            out["mirrored"] = json!(plane_name(first.plane));
        }
        Ok(out)
    }

    /// The first text a copy of `features` would hold, itself or in a
    /// pattern of it, with the place of its entry in the list.
    fn text_among(&self, features: &'g [String]) -> Option<(usize, &'g str)> {
        features.iter().enumerate().find_map(|(i, target)| {
            match self.index.get(target.as_str()).map(|(_, f)| *f) {
                Some(Feature::Text(f)) => Some((i, f.id.as_str())),
                Some(Feature::Pattern(f)) => self.text_among(&f.features).map(|(_, id)| (i, id)),
                _ => None,
            }
        })
    }

    /// One end of a joint between the pieces of a split part (F-507). The
    /// rules engine draws the profile's outline and grows a socket by the
    /// fit's clearance (AD-04, AD-13); the worker gets the outline and
    /// sweeps it at each point, or turns it about the face's normal there.
    fn split_joint(&mut self, f: &'g SplitJoint) -> Result<Value, Error> {
        let id = f.id.as_str();
        let shape = f.shape.name();
        let on = self.face(id, "on.face", &f.on)?;
        let body = self.worked_on(id, f.body.as_deref())?;
        self.lies_on(id, "on.face", &on["face"], body)?;
        let listed = f.at.listed();
        if f.at.interface().is_none() && listed.is_empty() {
            return Err(self.error(id, "at", "a split joint needs one or more points"));
        }
        let mut seen = BTreeSet::new();
        let mut points = Vec::new();
        for (i, point) in listed.iter().enumerate() {
            let field = format!("at[{i}]");
            self.point_id(id, &field, &point.id, &mut seen)?;
            let at = self.point(id, &format!("{field}.at"), &point.at)?;
            let toward = self
                .quantity(
                    id,
                    &format!("{field}.toward"),
                    &point.toward,
                    Dimension::ANGLE,
                )?
                .rem_euclid(FULL_TURN_DEG);
            let mut out = json!({ "id": point.id, "at_mm": at, "toward_deg": toward });
            if let Some(end) = point.sloped {
                if !f.shape.slopes() {
                    let what =
                        format!("only a tab and a lug have an end that slopes, not a {shape}");
                    return Err(self.error(id, &format!("{field}.sloped"), what));
                }
                out["sloped"] = json!(end.name());
            }
            points.push(out);
        }
        let given = |field: &str, source: &Option<String>| match source {
            Some(source) => self.positive(id, field, source).map(Some),
            None => Ok(None),
        };
        let length = given("length", &f.length)?;
        let turned = f.shape.turned();
        if length.is_some() == turned {
            let what = if turned {
                format!("a {shape} takes no length: it is turned about the face's normal")
            } else {
                format!("a {shape} needs a length")
            };
            return Err(self.error(id, "length", what));
        }
        let layout = split::Layout {
            width_mm: given("width", &f.width)?,
            depth_mm: given("depth", &f.depth)?,
            wall_mm: given("wall", &f.wall)?,
            tip_mm: given("tip", &f.tip)?,
        };
        let fit = match (f.fit, f.shape) {
            (Some(_), SplitShape::Lug) => {
                return Err(self.error(id, "fit", "a lug takes nothing from the fit table"));
            }
            // A lug's outline uses no fit, whichever stands here.
            (None, SplitShape::Lug) => FitClass::Sliding,
            (Some(fit), _) => fit,
            (None, _) => {
                return Err(self.error(id, "fit", format!("a {shape} needs a fit class")));
            }
        };
        if f.end == SplitEnd::Plug {
            self.no_correction(id, "a split joint's plug", f.fit_correction.as_ref())?;
        }
        let table = if f.shape.takes_fit(f.end) {
            let (target, table) = self.table(id, "fit", &format!("the {shape}"))?;
            let correction = f.fit_correction.as_ref();
            let (sized_by, own) = self.joint_table(id, fit, correction, layout.width_mm, table)?;
            Some((target, table, sized_by, own))
        } else {
            None
        };
        let sized_by = table.as_ref().map(|(_, _, t, _)| t);
        let sized = split::split(f.shape, f.end, layout, fit, sized_by)
            .map_err(|e| self.error(id, "shape", e.to_string()))?;
        let mut out = json!({
            "id": id, "type": "split_joint", "body": body, "on": on, "end": split_end(f.end),
            "points": points, "outline": sized.outline,
        });
        match length {
            Some(length) => {
                out["length_mm"] = json!(length);
                out["extend_mm"] = json!(sized.extend_mm);
            }
            None => out["turned"] = json!(true),
        }
        if sized.trim {
            out["trim"] = json!(true);
        }
        if listed.iter().any(|p| p.sloped.is_some()) {
            out["slope"] = json!(sized.sloped(layout.wall_mm.unwrap_or_default()));
        }
        if let JointAt::Interface(on) = &f.at {
            self.split_at(id, on, f, fit, &mut out)?;
        }
        if let Some((target, table, sized_by, own)) = table {
            // Only a socket takes the other piece in, so only its fit can be
            // reported on (F-904).
            if f.end == SplitEnd::Socket {
                let basis = FitBasis::split(&sized, &sized_by);
                self.fit_point(id, "split_joint", None, basis, layout.width_mm, own);
            }
            self.took(id, target, table, own, FitSize::Split(sized));
        }
        self.faces_on.insert(id, body);
        Ok(out)
    }

    /// Places a joint for split parts at an interface (F-118): the V of a
    /// guide along the way each place points, or the ridge that clicks in
    /// beside its tail, across the way the tail slides.
    fn split_at(
        &self,
        id: &str,
        on: &InterfaceRef,
        f: &SplitJoint,
        fit: FitClass,
        out: &mut Value,
    ) -> Result<(), Error> {
        let own = [("depth", &f.depth), ("wall", &f.wall), ("tip", &f.tip)];
        for (field, given) in own {
            if given.is_some() {
                let message = format!("{field} is not a joint's at an interface: leave it out");
                return Err(self.error(id, field, message));
            }
        }
        let mine = Made::Split {
            shape: f.shape,
            end: f.end,
            length: f.length.as_deref().unwrap_or_default(),
            width: f.width.as_deref(),
            fit,
        };
        let spots = self.seated(id, on, mine, out)?;
        let laid = self.laid(id, "at.interface", &on.interface)?;
        let beside = match &laid.interface.joint {
            Some(Joint::SlideCatch {
                length,
                depth,
                width,
                fit,
            }) => {
                let mm = |source: &str| self.values.resolve(source, Dimension::LENGTH);
                let sizes = || -> Result<_, crate::error::Error> {
                    let width = width.as_deref().map(mm).transpose()?;
                    Ok((mm(length)?, mm(depth)?, width))
                };
                let (length, depth, width) =
                    sizes().map_err(|e| self.error(id, "at.interface", e.to_string()))?;
                let tail = joint::dovetail(DovetailEnd::Tail, depth, width, *fit, None)
                    .map_err(|e| self.error(id, "at.interface", e.to_string()))?;
                Some(split::kind::catch_at_mm(length, tail.wide_mm))
            }
            _ => None,
        };
        if beside.is_some() && f.end == SplitEnd::Plug {
            // The ridge bends out of the way as the tail slides in, so it
            // stops nothing when the assembly is taken apart (F-112).
            out["springs"] = json!(true);
        }
        for (point, spot) in points_of(out).iter_mut().zip(spots) {
            match beside {
                Some([ahead, right]) => point["at_mm"] = json!(spot.moved(ahead, right)),
                // A V is swept square to the way it points.
                None => {
                    let along = spot.toward_deg + QUARTER_TURN_DEG;
                    point["toward_deg"] = json!(along.rem_euclid(FULL_TURN_DEG));
                }
            }
        }
        Ok(())
    }

    /// Checks that a point's id is one, and the feature's own (rule 1).
    fn point_id(
        &self,
        id: &str,
        field: &str,
        point: &'g str,
        seen: &mut BTreeSet<&'g str>,
    ) -> Result<(), Error> {
        let field = format!("{field}.id");
        if !is_identifier(point) {
            return Err(self.error(id, &field, "a point id matches [a-z][a-z0-9_]*"));
        }
        if !seen.insert(point) {
            return Err(self.error(id, &field, format!("another point has id {point:?}")));
        }
        Ok(())
    }

    /// The points a feature lists, each with an id of its own (rule 1).
    fn listed_points(&self, id: &str, what: &str, points: &'g [HolePoint]) -> Result<Value, Error> {
        if points.is_empty() {
            return Err(self.error(id, "at", format!("{what} needs one or more points")));
        }
        let mut ids = BTreeSet::new();
        let mut out = Vec::new();
        for (i, point) in points.iter().enumerate() {
            let field = format!("at[{i}]");
            self.point_id(id, &field, &point.id, &mut ids)?;
            let at = self.point(id, &format!("{field}.at"), &point.at)?;
            out.push(json!({ "id": point.id, "at_mm": at }));
        }
        Ok(Value::Array(out))
    }

    /// An earlier sketch whose point entities place a feature (rule 3).
    fn point_sketch(&self, id: &str, sketch: &str) -> Result<Value, Error> {
        let found = self.sketch_ref(id, "at.sketch", sketch)?;
        if found.entities.iter().any(|e| matches!(e, Entity::Point(_))) {
            Ok(json!(sketch))
        } else {
            Err(self.error(
                id,
                "at.sketch",
                format!("sketch {sketch:?} has no points; its points place the feature"),
            ))
        }
    }

    /// A standard part (F-401): the size's nominal numbers from the rules
    /// engine's tables (AD-04), and where the parts stand. It works on no
    /// body, so it may come before the first one.
    fn standard_part(&mut self, f: &'g StandardPart) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.body.is_some() {
            return Err(self.error(
                id,
                "body",
                "a standard part is a reference and belongs to no body; leave body out",
            ));
        }
        self.standard.insert(id);
        let on = match &f.on {
            PlaneRef::Base(base) => self.base_plane(id, "on", base.plane, &base.offset)?,
            PlaneRef::Face(face) => self.face(id, "on.face", face)?,
        };
        let refused = |err: standard::Refused| self.slip(id, err.field, err.message);
        let size = standard::size(f.kind, f.style, &f.size).map_err(refused)?;
        let length = match &f.length {
            Some(source) => Some(self.positive(id, "length", source)?),
            None => None,
        };
        let nominal = size.nominal(length).map_err(|err| match &f.length {
            Some(source) => self.out_of_range(id, err.field, source, err.message),
            None => refused(err),
        })?;
        let offset = self.length_or_0(id, "offset", &f.offset)?;
        let mut out = json!({
            "id": id, "type": "standard_part", "kind": standard::kind_name(f.kind), "on": on,
            "offset_mm": offset, "reverse": f.reverse, "nominal": nominal,
        });
        if let Some(head) = size.head() {
            out["style"] = json!(head);
        }
        match &f.at {
            StandardAt::Points(points) => {
                out["points"] = self.listed_points(id, "a standard part", points)?;
            }
            StandardAt::Sketch(at) => out["sketch"] = self.point_sketch(id, &at.sketch)?,
            StandardAt::Hole(at) => match self.earlier(id, "at.hole", &at.hole)? {
                Feature::Hole(hole) if hole.suppressed => {
                    return Err(self.error(
                        id,
                        "at.hole",
                        format!("hole {:?} is suppressed", at.hole),
                    ));
                }
                Feature::Hole(_) => out["hole"] = json!(at.hole),
                other => {
                    return Err(self.error(
                        id,
                        "at.hole",
                        format!(
                            "{:?} is {}, not a hole; a pattern of holes is followed by a \
                             pattern of the standard part",
                            at.hole,
                            kind(other)
                        ),
                    ));
                }
            },
        }
        Ok(out)
    }

    /// A bought component (F-407): the shape its pinned spec gives, at its
    /// real size (AD-04), and where it sits. It works on no body, so it may
    /// come before the first one.
    fn component(&mut self, f: &'g Component) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.body.is_some() {
            return Err(self.error(
                id,
                "body",
                "a component is a reference and belongs to no body; leave body out",
            ));
        }
        self.standard.insert(id);
        let mut out = self.stands(
            id,
            "component",
            (&f.on, &f.at, &f.turn, &f.offset),
            f.reverse,
        )?;
        let solid = self
            .set(id, f)?
            .solid()
            .map_err(|e| self.error(id, "component", e.to_string()))?;
        out["solid"] = json!(solid);
        Ok(out)
    }

    /// The request of a reference that stands on a plane: its type and
    /// where it is, from its `on`, `at`, `turn` and `offset`.
    fn stands(
        &mut self,
        id: &str,
        kind: &str,
        (on, at, turn, offset): (
            &'g PlaneRef,
            &Option<Point>,
            &Option<graph::Quantity>,
            &Option<graph::Quantity>,
        ),
        reverse: bool,
    ) -> Result<Value, Error> {
        let on = match on {
            PlaneRef::Base(base) => self.base_plane(id, "on", base.plane, &base.offset)?,
            PlaneRef::Face(face) => self.face(id, "on.face", face)?,
        };
        let turn = match turn {
            Some(source) => self
                .quantity(id, "turn", source, Dimension::ANGLE)?
                .rem_euclid(FULL_TURN_DEG),
            None => 0.0,
        };
        let offset = self.length_or_0(id, "offset", offset)?;
        let at = match at {
            Some(at) => self.place(id, "at", at)?,
            None => [0.0, 0.0],
        };
        Ok(json!({
            "id": id, "type": kind, "on": on, "at_mm": at,
            "turn_deg": turn, "offset_mm": offset, "reverse": reverse,
        }))
    }

    /// An imported file (F-700, F-704): which file, how large it is made,
    /// and where it stands. It works on no body, as a component. The
    /// worker reads the file where the part is shown; its scale is finished
    /// here (AD-04).
    fn import(&mut self, f: &'g Import) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.body.is_some() {
            return Err(self.error(
                id,
                "body",
                "an imported file is a reference and belongs to no body; leave body out",
            ));
        }
        self.standard.insert(id);
        let mut out = self.stands(id, "import", (&f.on, &f.at, &f.turn, &f.offset), f.reverse)?;
        // What the file is stands in its name. Nothing here quotes a name
        // the rules do not allow: it came with the project's files (NF-12).
        let format = match Format::of(&f.file) {
            Some(format) if format.is_model() => format,
            _ => {
                return Err(self.slip(
                    id,
                    "file",
                    "a model is named by its SHA-256 and step, stl, 3mf or obj",
                ));
            }
        };
        if !self.pinned.files.contains(&f.file) {
            return Err(self.error(
                id,
                "file",
                "references.lock does not list this file; bring it in again",
            ));
        }
        if f.unit.is_some() && !format.takes_unit() {
            return Err(self.slip(
                id,
                "unit",
                "only an STL or OBJ file takes a unit; a STEP or 3MF file says its own",
            ));
        }
        let unit = f.unit.map_or(1.0, FileUnit::mm);
        let scale = if f.full_size { self.pinned.scale } else { 1.0 };
        out["file"] = json!(f.file);
        out["scale"] = json!(unit * scale);
        out["up"] = json!(f.up.unwrap_or_default().name());
        out["origin"] = json!(f.origin.unwrap_or_default());
        Ok(out)
    }

    /// The spec of the component that feature `f` places. An error names
    /// `field` of feature `id`, which asks for it.
    fn spec(&self, id: &str, field: &str, f: &Component) -> Result<&'g component::Spec, Error> {
        match self.pinned.components.get(&f.component) {
            Some(Ok(spec)) => Ok(spec),
            Some(Err(why)) => Err(self.error(id, field, why.clone())),
            None => Err(self.error(
                id,
                field,
                format!(
                    "components.lock has no component {:?}; add_component takes one from the \
                     library",
                    f.component
                ),
            )),
        }
    }

    /// The spec of the component that `f` places, with its two ends as far
    /// apart as `f` says. An error names feature `id`, which asks for it, or
    /// the length of `f`.
    fn set(&self, id: &str, f: &Component) -> Result<Cow<'g, component::Spec>, Error> {
        let field = if id == f.id {
            "component"
        } else {
            "at.component"
        };
        let spec = self.spec(id, field, f)?;
        let Some(source) = &f.length else {
            return Ok(Cow::Borrowed(spec));
        };
        let length = self.quantity(&f.id, "length", source, Dimension::LENGTH)?;
        spec.at_length(length)
            .map(Cow::Owned)
            .map_err(|why| self.out_of_range(&f.id, "length", source, why))
    }

    /// The spec of the component that the earlier feature `component`
    /// places, for the holes `id` at its points.
    fn mounted(&self, id: &str, component: &str) -> Result<Cow<'g, component::Spec>, Error> {
        let placed = match self.earlier(id, "at.component", component)? {
            Feature::Component(placed) if placed.suppressed => {
                return Err(self.error(
                    id,
                    "at.component",
                    format!("component {component:?} is suppressed"),
                ));
            }
            Feature::Component(placed) => placed,
            other => {
                return Err(self.error(
                    id,
                    "at.component",
                    format!("{component:?} is {}, not a component", kind(other)),
                ));
            }
        };
        self.set(id, placed)
    }

    /// The component that stands in the project at `place`, for the holes `id`
    /// at its points (F-404).
    fn beside(&self, id: &str, place: &str) -> Result<&'g Beside, Error> {
        match self.pinned.placed.get(place) {
            Some(Ok(beside)) => Ok(beside),
            Some(Err(why)) => Err(self.error(id, "at.component", why.clone())),
            None => Err(self.error(
                id,
                "at.component",
                format!("the part is built outside a project, so nothing stands at {place:?}"),
            )),
        }
    }

    /// Hole `f` at `item` of the component `spec`: its points, and that its
    /// shaft goes through.
    fn at_component(
        &self,
        f: &Hole,
        spec: &component::Spec,
        item: &str,
        out: &mut Value,
    ) -> Result<(), Error> {
        out["points"] = self.component_points(f, spec, item)?;
        let wide = out["diameter_mm"].as_f64();
        if item == component::SHAFT
            && f.kind == HoleKind::Plain
            && let Some(shaft) = component::shaft_wide(spec)
            && wide.is_some_and(|d| d <= shaft)
        {
            return Err(self.error(
                &f.id,
                "diameter",
                format!(
                    "the shaft of {} is {shaft} mm wide; its hole must be wider",
                    spec.id
                ),
            ));
        }
        Ok(())
    }

    /// The points of a component's mounting interface that hole `f` is
    /// drilled at, in the component's own frame (Appendix B, 5.3): the
    /// spec's mounting holes, one of them, its shaft or its middle. The spec
    /// decides them, so nobody copies a hole pattern (F-404).
    fn component_points(
        &self,
        f: &Hole,
        spec: &component::Spec,
        item: &str,
    ) -> Result<Value, Error> {
        let points = component::points(spec, item, f.kind, f.size.as_deref())
            .map_err(|message| self.error(&f.id, "at.item", message))?;
        Ok(points
            .into_iter()
            .map(|(id, at)| json!({ "id": id, "at_mm": at }))
            .collect())
    }

    /// The features a pattern or a mirror copies: earlier, listed once,
    /// not suppressed, on its body, and of a type that adds or cuts
    /// material (Appendix B, 4.3).
    fn copied(
        &self,
        id: &str,
        what: &str,
        features: &'g [String],
        body: &str,
    ) -> Result<(), Error> {
        if features.is_empty() {
            return Err(self.error(id, "features", "name one or more features to copy"));
        }
        let mut seen = BTreeSet::new();
        for (i, target) in features.iter().enumerate() {
            let field = format!("features[{i}]");
            let feature = self.earlier(id, &field, target)?;
            if !seen.insert(target.as_str()) {
                return Err(self.error(id, &field, format!("feature {target:?} is listed twice")));
            }
            let common = feature.common();
            if common.suppressed {
                return Err(Error::Reference {
                    part: self.graph.part.clone(),
                    feature: id.to_owned(),
                    field,
                    reference: target.clone(),
                    message: format!(
                        "feature {target:?} is suppressed, so there is nothing to copy (F-107)"
                    ),
                });
            }
            if let Feature::Import(_) = feature {
                return Err(self.error(
                    id,
                    &field,
                    format!(
                        "{target:?} is an imported file, which is not copied; place each one \
                         with a feature of its own"
                    ),
                ));
            }
            if let Feature::Component(_) = feature {
                return Err(self.error(
                    id,
                    &field,
                    format!(
                        "{target:?} is a component, which is bought and not copied; place each \
                         one with a feature of its own"
                    ),
                ));
            }
            if let Feature::Gear(_) = feature {
                return Err(self.error(
                    id,
                    &field,
                    format!(
                        "{target:?} is a gear, which is not copied; place each one with a \
                         feature of its own"
                    ),
                ));
            }
            // References, which work on no body.
            if self.standard.contains(target.as_str()) {
                continue;
            }
            let op = match feature {
                Feature::Extrude(x) => Some(x.operation),
                Feature::Revolve(x) => Some(x.operation),
                Feature::Loft(x) => Some(x.operation),
                Feature::Sweep(x) => Some(x.operation),
                Feature::Hole(_) | Feature::Pattern(_) | Feature::Mirror(_) => None,
                Feature::Pin(_) | Feature::AlignmentPin(_) | Feature::Dovetail(_) => None,
                Feature::SnapFit(_) | Feature::SplitJoint(_) => None,
                Feature::StandardPart(_) | Feature::Component(_) => None,
                Feature::Import(_) | Feature::Text(_) => None,
                other => {
                    return Err(self.error(
                        id,
                        &field,
                        format!(
                            "{target:?} is {}; {what} copies extrudes, revolves, lofts, sweeps, \
                             holes, standard parts, pins, dovetails, snap fits, split joints, \
                             patterns, mirrors and, in a pattern, text",
                            kind(other)
                        ),
                    ));
                }
            };
            if op == Some(Operation::Intersect) {
                return Err(self.error(
                    id,
                    &field,
                    format!("{target:?} intersects; a copy adds or cuts material"),
                ));
            }
            if common.body != body {
                return Err(self.error(
                    id,
                    &field,
                    format!(
                        "feature {target:?} works on body {:?}, and this feature works on body \
                         {body:?}",
                        common.body
                    ),
                ));
            }
        }
        Ok(())
    }

    /// A pattern's count: a whole number of instances, one or more, the
    /// original included (Appendix A, `count`). A count too large to build
    /// in time meets the worker's time limit (`LIMIT_EXCEEDED`).
    fn count(&self, id: &str, field: &str, count: &Count) -> Result<u32, Error> {
        let whole = self.whole_number(id, field, count)?;
        if !(1.0..=f64::from(u32::MAX)).contains(&whole) {
            let message =
                format!("{whole} instances; a pattern makes one or more, the original included");
            let value = whole.to_string();
            return Err(self
                .bad_count(id, field, count, message)
                .because(Why::NotACount { value }));
        }
        // A whole number from 1 to u32::MAX fits a u32.
        Ok(whole as u32)
    }

    /// The whole number a count gives, of any size and sign.
    fn whole_number(&self, id: &str, field: &str, count: &Count) -> Result<f64, Error> {
        let n = match count {
            Count::Number(n) => f64::from(*n),
            Count::Expr(source) => self.quantity(id, field, source, Dimension::NONE)?,
        };
        let whole = n.round();
        if (n - whole).abs() > WHOLE_EPS {
            let value = n.to_string();
            return Err(self
                .bad_count(id, field, count, format!("{n} is not a whole number"))
                .because(Why::NotACount { value }));
        }
        Ok(whole)
    }

    /// The error for a count out of its range.
    fn bad_count(&self, id: &str, field: &str, count: &Count, message: String) -> Error {
        match count {
            Count::Number(_) => self.slip(id, field, message),
            Count::Expr(source) => self.out_of_range(id, field, source, message),
        }
    }

    /// An angle above 0 and at most 360 deg, 360 deg when not given; within
    /// `TURN_EPS_DEG` of 360 deg it is a full turn. `rule` starts the error.
    fn turn(&self, id: &str, field: &str, source: Option<&str>, rule: &str) -> Result<f64, Error> {
        let Some(source) = source else {
            return Ok(FULL_TURN_DEG);
        };
        let deg = self.quantity(id, field, source, Dimension::ANGLE)?;
        if (deg - FULL_TURN_DEG).abs() <= TURN_EPS_DEG {
            Ok(FULL_TURN_DEG)
        } else if deg > 0.0 && deg < FULL_TURN_DEG {
            Ok(deg)
        } else {
            let message = format!("{source:?} is {deg} deg; {rule} above 0 and at most 360 deg");
            let value = deg.to_string();
            Err(self
                .out_of_range(id, field, source, message)
                .because(Why::NotATurn { value }))
        }
    }

    /// A base plane with its offset, as the worker gets it.
    fn base_plane(
        &self,
        id: &str,
        field: &str,
        plane: BasePlane,
        offset: &Option<graph::Quantity>,
    ) -> Result<Value, Error> {
        let offset = self.length_or_0(id, &format!("{field}.offset"), offset)?;
        Ok(json!({ "plane": plane_name(plane), "offset_mm": offset }))
    }

    /// A sketch's tilted plane, as the worker gets it: its origin, its first
    /// axis and the way it faces, worked out here (Appendix B, 4.2).
    fn tilted_plane(&self, f: &Sketch, base: &SketchPlane, tilt: &Tilt) -> Result<Value, Error> {
        let id = f.id.as_str();
        if f.traced.is_some() {
            return Err(self.slip(
                id,
                "on.tilt",
                "a line traced on a blueprint lies flat on it; leave tilt out",
            ));
        }
        let offset = self.length_or_0(id, "on.offset", &base.offset)?;
        let degrees = self.quantity(id, "on.tilt.angle", &tilt.angle, Dimension::ANGLE)?;
        let hinge = self.length_or_0(id, "on.tilt.hinge", &tilt.hinge)?;
        let frame = SketchFrame::tilted(base.plane, offset, tilt.about, degrees, hinge);
        let frame = frame.ok_or_else(|| {
            let [first, second] = in_plane(base.plane).map(|axis| format!("{axis:?}"));
            let message = format!(
                "the plane {} turns about an axis that lies in it, {first} or {second}; {:?} is \
                 square to it",
                plane_name(base.plane),
                tilt.about,
            );
            let choices = vec![first, second];
            self.slip(id, "on.tilt.about", message)
                .because(Why::NotAChoice { choices })
        })?;
        Ok(json!({
            "frame": { "origin_mm": frame.origin, "x": frame.x, "normal": frame.normal }
        }))
    }

    /// A length that is 0 when the file leaves it out.
    fn length_or_0(
        &self,
        id: &str,
        field: &str,
        source: &Option<graph::Quantity>,
    ) -> Result<f64, Error> {
        match source {
            Some(source) => self.quantity(id, field, source, Dimension::LENGTH),
            None => Ok(0.0),
        }
    }

    /// The body a feature changes, which an earlier feature made.
    fn worked_on(&mut self, id: &str, body: Option<&'g str>) -> Result<&'g str, Error> {
        let body = body.unwrap_or(MAIN_BODY);
        self.body(id, body, false)?;
        Ok(body)
    }

    /// The body whose features a pattern or a mirror copies. Copies of
    /// standard parts stand beside the bodies as the parts do, so for them
    /// alone no body need be there yet (Appendix B, 4.3).
    fn copied_on(
        &mut self,
        id: &'g str,
        body: Option<&'g str>,
        features: &'g [String],
    ) -> Result<&'g str, Error> {
        if !features.is_empty() && features.iter().all(|f| self.standard.contains(f.as_str())) {
            self.standard.insert(id);
            if body.is_none() {
                return Ok(MAIN_BODY);
            }
        }
        self.worked_on(id, body)
    }

    /// A fillet's or a chamfer's edge references, each with an id that is
    /// unique in the list and two different faces of `body` (rule 1).
    fn named_edges(
        &self,
        id: &str,
        edges: &'g [NamedEdgeRef],
        body: &str,
    ) -> Result<Vec<Value>, Error> {
        if edges.is_empty() {
            return Err(self.error(id, "edges", "name one or more edges"));
        }
        let mut ids = BTreeSet::new();
        let mut out = Vec::new();
        for (i, edge) in edges.iter().enumerate() {
            let field = format!("edges[{i}]");
            if !is_identifier(&edge.id) {
                return Err(self.error(
                    id,
                    &format!("{field}.id"),
                    "an edge reference id matches [a-z][a-z0-9_]*",
                ));
            }
            if !ids.insert(edge.id.as_str()) {
                return Err(self.error(
                    id,
                    &format!("{field}.id"),
                    format!("another edge reference has id {:?}", edge.id),
                ));
            }
            let mut names = Vec::new();
            for side in 0..2 {
                let at = format!("{field}.edge[{side}]");
                let name = self.face_name(id, &at, &edge.edge[side])?;
                self.lies_on(id, &at, &json!(name), body)?;
                names.push(name);
            }
            if names[0] == names[1] {
                return Err(self.error(
                    id,
                    &format!("{field}.edge"),
                    format!(
                        "both faces are {:?}; an edge lies between two faces",
                        names[0]
                    ),
                ));
            }
            out.push(json!({ "id": edge.id, "edge": names, "expect": expect(edge.expect) }));
        }
        Ok(out)
    }

    /// Checks that the face named `name` lies on `body`, as far as the
    /// features resolved so far say: a feature works on one body's faces.
    fn lies_on(&self, id: &str, field: &str, name: &Value, body: &str) -> Result<(), Error> {
        if self.on_standard(name) {
            return Err(self.slip(
                id,
                field,
                format!(
                    "face {name} is a standard part's, which is a reference beside the part's \
                     bodies; name a face of body {body:?}"
                ),
            ));
        }
        let name = name.as_str().unwrap_or_default();
        let owner = FaceName::parse(name)
            .ok()
            .and_then(|n| self.faces_on.get(n.feature.as_str()).copied());
        match owner {
            Some(owner) if owner != body => Err(self.slip(
                id,
                field,
                format!(
                    "face {name:?} lies on body {owner:?}, and this feature works on body {body:?}"
                ),
            )),
            _ => Ok(()),
        }
    }

    /// An earlier sketch that is not suppressed, for a profile or a path.
    fn sketch_ref(&self, id: &str, field: &str, target: &str) -> Result<&'g Sketch, Error> {
        match self.earlier(id, field, target)? {
            Feature::Sketch(s) if s.suppressed => {
                Err(self.slip(id, field, format!("sketch {target:?} is suppressed")))
            }
            Feature::Sketch(s) => Ok(s),
            other => Err(self.slip(
                id,
                field,
                format!("{target:?} is {}, not a sketch", kind(other)),
            )),
        }
    }

    /// The body a profile feature makes or changes (rule 4). Its faces lie
    /// on that body, which a sketch on one of them works on.
    fn solid(
        &mut self,
        id: &'g str,
        body: Option<&'g str>,
        op: Operation,
    ) -> Result<&'g str, Error> {
        let body = body.unwrap_or(MAIN_BODY);
        self.body(id, body, op == Operation::New)?;
        self.faces_on.insert(id, body);
        Ok(body)
    }

    /// An axis as the worker gets it, with its sense spelt out (Appendix B,
    /// 5.2).
    fn axis(&self, id: &str, field: &str, axis: &'g AxisRef) -> Result<Value, Error> {
        Ok(match axis {
            AxisRef::Base(base) => {
                let name = match base.axis {
                    BaseAxis::X => "X",
                    BaseAxis::Y => "Y",
                    BaseAxis::Z => "Z",
                };
                json!({ "axis": name, "reverse": base.reverse })
            }
            AxisRef::SketchLine(line) => {
                let field = format!("{field}.sketch_line");
                let Some((sketch, entity)) = line.sketch_line.split_once('.') else {
                    return Err(self.error(
                        id,
                        &field,
                        format!(
                            "{:?} is not <sketch>.<line> or <sketch>.<shape>.<side>",
                            line.sketch_line
                        ),
                    ));
                };
                let found = self.sketch_ref(id, &field, sketch)?;
                if self.straight(found, entity).is_none() {
                    return Err(self.error(
                        id,
                        &field,
                        format!("sketch {sketch:?} has no line {entity:?}"),
                    ));
                }
                json!({ "sketch_line": line.sketch_line, "reverse": line.reverse })
            }
            AxisRef::Edge(edge) => {
                let mut pair = [""; 2];
                for (side, name) in edge.edge.iter().enumerate() {
                    let field = format!("{field}.edge[{side}]");
                    pair[side] = self.face_name(id, &field, name)?;
                    if self.on_standard(&json!(pair[side])) {
                        return Err(self.error(
                            id,
                            &field,
                            format!(
                                "face {:?} is a standard part's; an axis along an edge takes \
                                 an edge of a body",
                                pair[side]
                            ),
                        ));
                    }
                }
                let [first, second] = pair;
                if first == second {
                    return Err(self.error(
                        id,
                        &format!("{field}.edge"),
                        format!("both faces are {first:?}; an edge lies between two faces"),
                    ));
                }
                json!({
                    "edge": [first, second], "expect": expect(edge.expect),
                    "reverse": edge.reverse,
                })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::ParameterSet;

    fn values(pairs: &[(&str, &str)]) -> Arc<Evaluation> {
        let mut set = ParameterSet::new();
        for (name, source) in pairs {
            set.set(name, source).unwrap();
        }
        set.evaluate()
    }

    fn ok() -> Arc<Evaluation> {
        values(&[("w", "40 mm"), ("t", "3 mm")])
    }

    fn graph(features: Value) -> PartGraph {
        serde_json::from_value(json!({
            "schema_version": 1, "part": "plate", "bodies": ["main"],
            "aliases": { "top": "plate.end" }, "features": features,
        }))
        .unwrap()
    }

    fn rect() -> Value {
        json!([
            { "id": "a", "line": { "from": ["-w / 2", "0 mm"], "to": ["w / 2", "0 mm"] } },
            { "id": "b", "line": { "from": ["w / 2", "0 mm"], "to": ["w / 2", "1 cm"] } },
            { "id": "c", "line": { "from": ["w / 2", "1 cm"], "to": ["-w / 2", "1 cm"] } },
            { "id": "d", "line": { "from": ["-w / 2", "1 cm"], "to": ["-w / 2", "0 mm"] } },
            { "id": "mid", "point": { "at": ["0 mm", "5 mm"] } },
        ])
    }

    fn plate() -> Vec<Value> {
        vec![
            json!({ "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
                    "entities": rect() }),
            json!({ "type": "extrude", "id": "plate", "intent": "i-1", "profile": "s",
                    "distance": "t * 2", "operation": "new" }),
        ]
    }

    fn on_face(face: &str) -> Value {
        json!({ "type": "sketch", "id": "s2", "intent": "i-2", "on": { "face": face },
                "entities": [{ "id": "h", "circle": { "centre": ["0 mm", "5 mm"], "d": "3 mm" } }] })
    }

    fn with(mut features: Vec<Value>, more: Value) -> Value {
        features.push(more);
        Value::Array(features)
    }

    fn feature_error(err: Error) -> (String, String, String) {
        match err {
            Error::Feature {
                feature,
                field,
                message,
                ..
            } => (feature, field, message),
            other => panic!("not a feature error: {other:?}"),
        }
    }

    #[test]
    fn quantities_resolve_to_millimetres_and_aliases_to_names() {
        let out = request(&graph(with(plate(), on_face("top"))), &ok()).unwrap();
        let f = out["features"].as_array().unwrap();
        assert_eq!(out["part"], "plate");
        assert_eq!(f[0]["on"], json!({ "plane": "XY", "offset_mm": 0.0 }));
        assert_eq!(f[0]["entities"][1]["line"]["to_mm"], json!([20.0, 10.0]));
        assert_eq!(f[0]["entities"][4]["point"]["at_mm"], json!([0.0, 5.0]));
        assert_eq!(f[1]["distance_mm"], json!(6.0));
        assert_eq!(f[1]["direction"], "normal");
        assert_eq!(f[1]["body"], "main");
        assert_eq!(f[2]["on"], json!({ "face": "plate.end", "expect": "one" }));
        assert_eq!(f[2]["entities"][0]["circle"]["d_mm"], json!(3.0));
        for feature in f {
            assert_eq!(feature["hash"].as_str().unwrap().len(), 64);
        }
    }

    #[test]
    fn the_hash_follows_the_resolved_inputs_only() {
        let g = graph(Value::Array(plate()));
        let a = request(&g, &ok()).unwrap();
        let b = request(&g, &values(&[("w", "4 cm"), ("t", "3 mm")])).unwrap();
        let c = request(&g, &values(&[("w", "40 mm"), ("t", "4 mm")])).unwrap();
        assert_eq!(a, b, "the same numbers give the same request");
        assert_eq!(a["features"][0]["hash"], c["features"][0]["hash"]);
        assert_ne!(a["features"][1]["hash"], c["features"][1]["hash"]);
    }

    #[test]
    fn the_hash_does_not_depend_on_key_order() {
        let mut one = String::new();
        let mut two = String::new();
        canonical(
            &json!({ "b": 1, "a": { "y": [1, 2], "x": "é\"" } }),
            &mut one,
        );
        let mut map = serde_json::Map::new();
        map.insert("a".into(), json!({ "x": "é\"", "y": [1, 2] }));
        map.insert("b".into(), json!(1));
        canonical(&Value::Object(map), &mut two);
        assert_eq!(one, r#"{"a":{"x":"é\"","y":[1,2]},"b":1}"#);
        assert_eq!(one, two);
        // A known value, so the hash never changes by accident: cache keys
        // build on it (AD-15).
        assert_eq!(
            hash(&json!({ "id": "s" })),
            "051a6c0a8d23956e504f9dbad1d78c7d8c346d0ec1f238bddc14365b6eb99876"
        );
    }

    #[test]
    fn a_suppressed_feature_is_left_out() {
        let mut features = plate();
        features[1]["suppressed"] = json!(true);
        let out = request(&graph(Value::Array(features.clone())), &ok()).unwrap();
        assert_eq!(out["features"].as_array().unwrap().len(), 1);

        // A reference to its faces is REF_NOT_FOUND (Appendix B, 5.4).
        let err = request(&graph(with(features.clone(), on_face("plate.end"))), &ok());
        match err {
            Err(Error::Reference {
                feature,
                field,
                reference,
                message,
                ..
            }) => {
                assert_eq!((feature.as_str(), field.as_str()), ("s2", "on.face"));
                assert_eq!(reference, "plate.end");
                assert!(message.contains("\"plate\" is suppressed"), "{message}");
            }
            other => panic!("{other:?}"),
        }

        features[1]["suppressed"] = json!(false);
        features[0]["suppressed"] = json!(true);
        let err = request(&graph(Value::Array(features)), &ok()).unwrap_err();
        assert_eq!(
            feature_error(err),
            (
                "plate".into(),
                "profile".into(),
                "sketch \"s\" is suppressed".into()
            )
        );
    }

    #[test]
    fn a_cut_through_the_body_has_no_length_and_no_end() {
        let slit = |direction: &str| {
            json!([
                on_face("plate.end"),
                { "type": "extrude", "id": "slit", "intent": "i-3", "profile": "s2",
                  "distance": "through", "direction": direction, "operation": "cut" }
            ])
        };
        let on = |direction: &str, face: &str| {
            let mut features = plate();
            for feature in slit(direction).as_array().unwrap() {
                features.push(feature.clone());
            }
            let mut last = on_face(face);
            last["id"] = json!("s3");
            features.push(last);
            request(&graph(Value::Array(features)), &ok())
        };
        // The worker measures the body, so the request has the word only.
        let out = on("reverse", "slit.start").unwrap();
        assert_eq!(out["features"][3]["through"], json!(true));
        assert_eq!(out["features"][3].get("distance_mm"), None);
        for (direction, face) in [
            ("reverse", "slit.end"),
            ("symmetric", "slit.end"),
            ("symmetric", "slit.start"),
        ] {
            let (_, field, message) = feature_error(on(direction, face).unwrap_err());
            assert_eq!(field, "on.face");
            assert!(
                message.contains(face) && message.contains("a cut through the body makes"),
                "{message}"
            );
        }
        assert!(on("symmetric", "plate.start").is_ok());
    }

    #[test]
    fn inputs_that_cannot_be_rebuilt_name_the_feature_and_field() {
        let cases: Vec<(Value, (&str, &str, &str))> = vec![
            (
                json!({ "distance": "5 deg" }),
                ("plate", "distance", "this needs a length"),
            ),
            (
                json!({ "distance": "t - 3 mm" }),
                ("plate", "distance", "above zero"),
            ),
            (
                json!({ "distance": "nope" }),
                ("plate", "distance", "no parameter named"),
            ),
            (
                json!({ "distance": "through" }),
                ("plate", "distance", "only a cut runs through the body"),
            ),
            (
                json!({ "profile": "plate" }),
                ("plate", "profile", "comes later"),
            ),
            (
                json!({ "profile": "nothing" }),
                ("plate", "profile", "no feature \"nothing\""),
            ),
            (
                json!({ "operation": "add" }),
                ("plate", "body", "no earlier feature made body"),
            ),
            (
                json!({ "body": "cutter" }),
                ("plate", "body", "not in the part's bodies"),
            ),
        ];
        for (patch, (feature, field, says)) in cases {
            let mut features = plate();
            for (k, v) in patch.as_object().unwrap() {
                features[1][k] = v.clone();
            }
            let err = request(&graph(Value::Array(features)), &ok()).unwrap_err();
            let (f, fl, msg) = feature_error(err);
            assert_eq!((f.as_str(), fl.as_str()), (feature, field), "{msg}");
            assert!(msg.contains(says), "{msg:?} lacks {says:?}");
        }
    }

    #[test]
    fn face_references_name_faces_an_earlier_feature_makes() {
        for face in ["plate.start", "plate.end", "plate.side[c]", "top"] {
            request(&graph(with(plate(), on_face(face))), &ok()).unwrap();
        }
        for (face, says) in [
            ("roof", "neither an alias nor a face name"),
            ("plate.", "expected a role"),
            ("ghost.end", "no feature \"ghost\""),
            ("s2.end", "comes later"),
            ("s.end", "a sketch, which makes no faces"),
            ("plate.wall", "an extrude makes start, end and side"),
            ("plate[1].end", "an extrude makes start, end and side"),
            (
                "plate.side[mid]",
                "no line, arc, circle, spline or shape \"mid\"",
            ),
            (
                "plate.side[z]",
                "no line, arc, circle, spline or shape \"z\"",
            ),
        ] {
            let err = request(&graph(with(plate(), on_face(face))), &ok()).unwrap_err();
            let (feature, field, msg) = feature_error(err);
            assert_eq!(
                (feature.as_str(), field.as_str()),
                ("s2", "on.face"),
                "{face}"
            );
            assert!(msg.contains(says), "{face}: {msg:?} lacks {says:?}");
        }
    }

    #[test]
    fn graph_rules_are_checked_first() {
        let fails = |g: PartGraph| feature_error(request(&g, &ok()).unwrap_err());

        let mut features = plate();
        features.push(features[1].clone());
        let (_, field, msg) = fails(graph(Value::Array(features)));
        assert_eq!(field, "id");
        assert!(msg.contains("another feature has this id"));

        let mut features = plate();
        features[1]["id"] = json!("Plate");
        assert_eq!(fails(graph(Value::Array(features))).1, "id");

        let (_, field, msg) = fails(graph(with(
            plate(),
            json!({ "type": "extrude", "id": "again", "intent": "i-1", "profile": "s",
                    "distance": "1 mm", "operation": "new" }),
        )));
        assert_eq!(field, "operation");
        assert!(msg.contains("exists already"));

        for (alias, target, says) in [
            ("roof", "top", "another alias"),
            ("roof", "plate.wall", "an extrude makes"),
            ("roof", "ghost.end", "no feature \"ghost\""),
            ("roof", "plate", "not a face name"),
            ("Roof", "plate.end", "an alias matches"),
        ] {
            let mut g = graph(Value::Array(plate()));
            g.aliases.insert(alias.into(), target.into());
            let (feature, field, msg) = fails(g);
            assert_eq!(
                (feature.as_str(), field.as_str()),
                ("", format!("aliases.{alias}").as_str())
            );
            assert!(msg.contains(says), "{target}: {msg:?}");
        }

        let mut g = graph(Value::Array(plate()));
        g.bodies.push("main".into());
        assert_eq!(fails(g).1, "bodies[1]");

        let mut features = plate();
        features[0]["entities"][1]["id"] = json!("a");
        assert_eq!(fails(graph(Value::Array(features))).1, "entities[1].id");
    }

    #[test]
    fn a_sketch_on_a_face_works_on_the_body_that_carries_it() {
        let mut g = graph(with(
            plate(),
            json!({ "type": "extrude", "id": "cutter", "intent": "i-1", "profile": "s",
                    "distance": "1 mm", "operation": "new", "body": "tool" }),
        ));
        g.bodies.push("tool".into());
        let mut on_cutter = on_face("cutter.end");
        let (feature, field, msg) =
            feature_error(request(&with_graph(&g, on_cutter.clone()), &ok()).unwrap_err());
        assert_eq!((feature.as_str(), field.as_str()), ("s2", "body"));
        assert!(msg.contains("lies on body \"tool\""), "{msg}");
        on_cutter["body"] = json!("tool");
        request(&with_graph(&g, on_cutter), &ok()).unwrap();
    }

    fn with_graph(g: &PartGraph, more: Value) -> PartGraph {
        let mut g = g.clone();
        g.features.push(serde_json::from_value(more).unwrap());
        g
    }

    /// The plate, a half section on XZ closed by a line on the axis, and
    /// a revolve of it with `patch` applied.
    fn turned(patch: Value) -> Vec<Value> {
        let mut features = plate();
        features.push(
            json!({ "type": "sketch", "id": "r", "intent": "i-3", "on": { "plane": "XZ" },
            "entities": [
                { "id": "ax", "line": { "from": ["0 mm", "0 mm"], "to": ["0 mm", "20 mm"] } },
                { "id": "top", "line": { "from": ["0 mm", "20 mm"], "to": ["8 mm", "20 mm"] } },
                { "id": "rim", "line": { "from": ["8 mm", "20 mm"], "to": ["8 mm", "0 mm"] } },
                { "id": "foot", "line": { "from": ["8 mm", "0 mm"], "to": ["0 mm", "0 mm"] } },
            ] }),
        );
        let mut revolve = json!({ "type": "revolve", "id": "rev", "intent": "i-3", "profile": "r",
            "axis": { "sketch_line": "r.ax" }, "operation": "add" });
        for (k, v) in patch.as_object().unwrap() {
            revolve[k] = v.clone();
        }
        features.push(revolve);
        features
    }

    fn fails_at(features: Vec<Value>) -> (String, String, String) {
        feature_error(request(&graph(Value::Array(features)), &ok()).unwrap_err())
    }

    #[test]
    fn a_revolve_resolves_its_angle_and_axis() {
        let out = request(&graph(Value::Array(turned(json!({})))), &ok()).unwrap();
        let rev = &out["features"][3];
        assert_eq!(rev["angle_deg"], json!(360.0), "the default is a full turn");
        assert_eq!(
            rev["axis"],
            json!({ "sketch_line": "r.ax", "reverse": false })
        );
        assert_eq!(
            (&rev["profile"], &rev["body"], &rev["operation"]),
            (&json!("r"), &json!("main"), &json!("add"))
        );

        let cases = [
            (json!({ "angle": "90 deg" }), "angle_deg", json!(90.0)),
            // 2 pi rad is a full turn whatever the rounding.
            (
                json!({ "angle": "6.283185307179586 rad" }),
                "angle_deg",
                json!(360.0),
            ),
            (
                json!({ "axis": { "axis": "Z", "reverse": true } }),
                "axis",
                json!({ "axis": "Z", "reverse": true }),
            ),
            (
                json!({ "axis": { "edge": ["top", "plate.side[a]"], "expect": "all" } }),
                "axis",
                json!({ "edge": ["plate.end", "plate.side[a]"], "expect": "all", "reverse": false }),
            ),
        ];
        for (patch, key, want) in cases {
            let out = request(&graph(Value::Array(turned(patch.clone()))), &ok()).unwrap();
            assert_eq!(out["features"][3][key], want, "{patch}");
        }
    }

    #[test]
    fn a_revolve_names_caps_only_below_a_full_turn() {
        let on =
            |patch: Value, face: &str| request(&graph(with(turned(patch), on_face(face))), &ok());
        on(json!({}), "rev.side[rim]").unwrap();
        on(json!({ "angle": "90 deg" }), "rev.start").unwrap();
        on(json!({ "angle": "90 deg" }), "rev.end").unwrap();
        for (patch, face, says) in [
            (
                json!({}),
                "rev.start",
                "a full turn makes side[<entity>] only",
            ),
            (
                json!({ "angle": "6.283185307179586 rad" }),
                "rev.end",
                "a full turn",
            ),
            (json!({}), "rev.side[ax]", "lies on the revolve axis"),
            (json!({}), "rev.wall", "a full turn makes side"),
            (
                json!({ "angle": "90 deg" }),
                "rev.wall",
                "a revolve makes start, end and side",
            ),
        ] {
            let (feature, field, msg) = feature_error(on(patch, face).unwrap_err());
            assert_eq!((feature.as_str(), field.as_str()), ("s2", "on.face"));
            assert!(msg.contains(says), "{face}: {msg:?} lacks {says:?}");
        }
        // The line on the axis is found whichever form the axis takes:
        // `r` lies on XZ, so `ax` lies on Z and `foot` on X.
        let mut features = turned(json!({ "axis": { "sketch_line": "axes.z" } }));
        features.insert(
            3,
            json!({ "type": "sketch", "id": "axes", "intent": "i-3", "on": { "plane": "XZ" },
                    "entities": [{ "id": "z", "line": { "from": ["0 mm", "5 mm"], "to": ["0 mm", "9 mm"] } }] }),
        );
        let collinear = request(&graph(with(features, on_face("rev.side[ax]"))), &ok());
        assert!(
            feature_error(collinear.unwrap_err())
                .2
                .contains("lies on the revolve axis")
        );
        for (axis, on_it, ordinary) in [
            ("Z", "rev.side[ax]", "rev.side[foot]"),
            ("X", "rev.side[foot]", "rev.side[ax]"),
        ] {
            let patch = json!({ "axis": { "axis": axis } });
            let msg = feature_error(on(patch.clone(), on_it).unwrap_err()).2;
            assert!(msg.contains("lies on the revolve axis"), "{axis}: {msg}");
            on(patch, ordinary).unwrap();
        }
        // On an offset plane the line is off the axis.
        let mut features = turned(json!({ "axis": { "axis": "Z" } }));
        features[2]["on"]["offset"] = json!("2 mm");
        request(&graph(with(features, on_face("rev.side[ax]"))), &ok()).unwrap();
    }

    #[test]
    fn revolve_inputs_that_cannot_be_rebuilt_name_the_field() {
        for (patch, field, says) in [
            (
                json!({ "angle": "0 deg" }),
                "angle",
                "above 0 and at most 360",
            ),
            (
                json!({ "angle": "361 deg" }),
                "angle",
                "above 0 and at most 360",
            ),
            (json!({ "angle": "5 mm" }), "angle", "this needs an angle"),
            (
                json!({ "axis": { "sketch_line": "r" } }),
                "axis.sketch_line",
                "not <sketch>.<line>",
            ),
            (
                json!({ "axis": { "sketch_line": "r.zz" } }),
                "axis.sketch_line",
                "sketch \"r\" has no line \"zz\"",
            ),
            (
                json!({ "axis": { "sketch_line": "plate.a" } }),
                "axis.sketch_line",
                "\"plate\" is an extrude, not a sketch",
            ),
            (
                json!({ "axis": { "edge": ["top", "plate.end"] } }),
                "axis.edge",
                "an edge lies between two faces",
            ),
            (
                json!({ "axis": { "edge": ["s.end", "plate.end"] } }),
                "axis.edge[0]",
                "a sketch, which makes no faces",
            ),
            (
                json!({ "axis": { "edge": ["plate.end", "rev.start"] } }),
                "axis.edge[1]",
                "\"rev\" comes later",
            ),
            (json!({ "profile": "plate" }), "profile", "not a sketch"),
            (json!({ "operation": "new" }), "operation", "exists already"),
        ] {
            let (feature, at, msg) = fails_at(turned(patch.clone()));
            assert_eq!(
                (feature.as_str(), at.as_str()),
                ("rev", field),
                "{patch}: {msg}"
            );
            assert!(msg.contains(says), "{patch}: {msg:?} lacks {says:?}");
        }
    }

    /// The plate, two circles 20 mm apart, and a loft through them.
    fn lofted(profiles: Value) -> Vec<Value> {
        let mut features = plate();
        for (id, offset, d) in [("l1", "6 mm", "8 mm"), ("l2", "26 mm", "4 mm")] {
            features.push(json!({ "type": "sketch", "id": id, "intent": "i-4",
                "on": { "plane": "XY", "offset": offset },
                "entities": [{ "id": format!("c{}", &id[1..]),
                               "circle": { "centre": ["0 mm", "5 mm"], "d": d } }] }));
        }
        features.push(json!({ "type": "loft", "id": "neck", "intent": "i-4",
            "profiles": profiles, "operation": "add" }));
        features
    }

    #[test]
    fn a_loft_lists_two_or_more_profiles_and_names_the_first_ones_sides() {
        let out = request(&graph(Value::Array(lofted(json!(["l1", "l2"])))), &ok()).unwrap();
        let neck = &out["features"][4];
        assert_eq!(neck["profiles"], json!(["l1", "l2"]));
        assert_eq!(neck["ruled"], json!(false));
        assert_eq!(neck["operation"], "add");

        for face in ["neck.start", "neck.end", "neck.side[c1]"] {
            request(
                &graph(with(lofted(json!(["l1", "l2"])), on_face(face))),
                &ok(),
            )
            .unwrap();
        }
        let err = request(
            &graph(with(lofted(json!(["l1", "l2"])), on_face("neck.side[c2]"))),
            &ok(),
        )
        .unwrap_err();
        let msg = feature_error(err).2;
        assert!(
            msg.contains("sketch \"l1\" has no line, arc, circle, spline or shape \"c2\""),
            "{msg}"
        );

        for (profiles, field, says) in [
            (json!(["l1"]), "profiles", "two or more profiles"),
            (json!(["l1", "l1"]), "profiles[1]", "listed twice"),
            (json!(["l1", "plate"]), "profiles[1]", "not a sketch"),
            (
                json!(["l1", "ghost"]),
                "profiles[1]",
                "no feature \"ghost\"",
            ),
        ] {
            let (feature, at, msg) = fails_at(lofted(profiles));
            assert_eq!((feature.as_str(), at.as_str()), ("neck", field), "{msg}");
            assert!(msg.contains(says), "{msg:?} lacks {says:?}");
        }
    }

    /// `lofted` along two lines, with `patch` on the loft.
    fn guided(guides: Value, patch: Value) -> Vec<Value> {
        let mut features = lofted(json!(["l1", "l2"]));
        let loft = features.pop().unwrap();
        for (id, plane) in [("top", "YZ"), ("side", "XZ")] {
            features.push(
                json!({ "type": "sketch", "id": id, "intent": "i-4", "on": { "plane": plane },
                "entities": [{ "id": "l", "line": {
                    "from": ["4 mm", "0 mm"], "to": ["2 mm", "30 mm"] } }] }),
            );
        }
        features.push(loft);
        let loft = features.last_mut().unwrap();
        loft["guides"] = guides;
        for (k, v) in patch.as_object().unwrap() {
            loft[k] = v.clone();
        }
        features
    }

    #[test]
    fn a_loft_follows_lines_and_the_worker_hears_which() {
        let asked = json!([{ "line": "top", "side": "+Y" },
                           { "line": "side", "side": "-X", "mirrored": true }]);
        let out = request(&graph(Value::Array(guided(asked, json!({})))), &ok()).unwrap();
        assert_eq!(
            out["features"][6]["guides"],
            json!([{ "line": "top", "side": "+Y", "mirrored": false },
                   { "line": "side", "side": "-X", "mirrored": true }])
        );
        // A loft without any is asked for as before, so its version stays.
        let out = request(&graph(Value::Array(lofted(json!(["l1", "l2"])))), &ok()).unwrap();
        assert_eq!(out["features"][4].get("guides"), None);

        let line = |line: &str, side: &str| json!({ "line": line, "side": side });
        let both = json!({ "line": "top", "side": "+Y", "mirrored": true });
        for (guides, patch, field, says) in [
            (
                json!([line("ghost", "+Y")]),
                json!({}),
                "guides[0].line",
                "no feature \"ghost\"",
            ),
            (
                json!([line("plate", "+Y")]),
                json!({}),
                "guides[0].line",
                "not a sketch",
            ),
            (
                json!([line("l1", "+Y")]),
                json!({}),
                "guides[0].line",
                "is a profile",
            ),
            (
                json!([both, line("side", "-Y")]),
                json!({}),
                "guides[1].side",
                "how far -Y",
            ),
            (
                json!([line("top", "+Y")]),
                json!({ "ruled": true }),
                "ruled",
                "follows no guides",
            ),
        ] {
            let (feature, at, msg) = fails_at(guided(guides, patch));
            assert_eq!((feature.as_str(), at.as_str()), ("neck", field), "{msg}");
            assert!(msg.contains(says), "{msg:?} lacks {says:?}");
        }
    }

    /// The plate, a ring profile on XZ, an open path on XY, and a sweep.
    fn swept(patch: Value) -> Vec<Value> {
        let mut features = plate();
        features.push(
            json!({ "type": "sketch", "id": "ring", "intent": "i-5", "on": { "plane": "YZ" },
            "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "3 mm"], "d": "2 mm" } }] }),
        );
        features.push(
            json!({ "type": "sketch", "id": "route", "intent": "i-5", "on": { "plane": "XY" },
            "entities": [
                { "id": "run", "line": { "from": ["0 mm", "0 mm"], "to": ["30 mm", "0 mm"] } },
                { "id": "bend", "arc": { "from": ["30 mm", "0 mm"], "through": ["37 mm", "3 mm"],
                                          "to": ["40 mm", "10 mm"] } },
            ] }),
        );
        let mut sweep = json!({ "type": "sweep", "id": "pipe", "intent": "i-5",
            "profile": "ring", "path": "route", "operation": "add" });
        for (k, v) in patch.as_object().unwrap() {
            sweep[k] = v.clone();
        }
        features.push(sweep);
        features
    }

    #[test]
    fn a_sweep_takes_an_open_path_from_another_sketch() {
        let out = request(&graph(Value::Array(swept(json!({})))), &ok()).unwrap();
        let pipe = &out["features"][4];
        assert_eq!(
            (&pipe["profile"], &pipe["path"]),
            (&json!("ring"), &json!("route"))
        );
        for face in ["pipe.start", "pipe.end", "pipe.side[c]"] {
            request(&graph(with(swept(json!({})), on_face(face))), &ok()).unwrap();
        }

        let mut closed = swept(json!({}));
        closed[3]["entities"][1] = json!({ "id": "loop",
            "circle": { "centre": ["0 mm", "0 mm"], "d": "4 mm" } });
        for (features, field, says) in [
            (
                swept(json!({ "path": "ring" })),
                "path",
                "another sketch than the profile",
            ),
            (swept(json!({ "path": "plate" })), "path", "not a sketch"),
            (closed, "path", "circle \"loop\", which is closed"),
            (swept(json!({ "path": "pipe" })), "path", "comes later"),
        ] {
            let (feature, at, msg) = fails_at(features);
            assert_eq!((feature.as_str(), at.as_str()), ("pipe", field), "{msg}");
            assert!(msg.contains(says), "{msg:?} lacks {says:?}");
        }
    }

    /// The plate and one more feature of `kind` with `patch` applied.
    fn finished(kind: &str, patch: Value) -> Vec<Value> {
        let mut more = match kind {
            "fillet" => json!({ "type": "fillet", "id": "round", "intent": "i-6",
                "edges": [{ "id": "e", "edge": ["top", "plate.side[a]"] }], "radius": "1 mm" }),
            "chamfer" => json!({ "type": "chamfer", "id": "round", "intent": "i-6",
                "edges": [{ "id": "e", "edge": ["top", "plate.side[a]"] }], "distance": "1 mm" }),
            _ => json!({ "type": "shell", "id": "hollow", "intent": "i-6",
                "open": [{ "face": "top" }], "thickness": "1 mm" }),
        };
        for (k, v) in patch.as_object().unwrap() {
            more[k] = v.clone();
        }
        let mut features = plate();
        features.push(more);
        features
    }

    #[test]
    fn fillets_and_chamfers_resolve_named_edges() {
        let out = request(&graph(Value::Array(finished("fillet", json!({})))), &ok()).unwrap();
        let round = &out["features"][2];
        assert_eq!(
            round["edges"],
            json!([{ "id": "e", "edge": ["plate.end", "plate.side[a]"], "expect": "one" }])
        );
        assert_eq!(
            (&round["radius_mm"], &round["body"]),
            (&json!(1.0), &json!("main"))
        );

        let out = request(&graph(Value::Array(finished("chamfer", json!({})))), &ok()).unwrap();
        assert_eq!(out["features"][2]["distance_mm"], json!(1.0));
        assert!(out["features"][2].get("distance2_mm").is_none());
        let two = finished("chamfer", json!({ "distance2": "t" }));
        let out = request(&graph(Value::Array(two)), &ok()).unwrap();
        assert_eq!(out["features"][2]["distance2_mm"], json!(3.0));

        for kind in ["fillet", "chamfer"] {
            for face in ["round.face", "round.face[e]"] {
                request(
                    &graph(with(finished(kind, json!({})), on_face(face))),
                    &ok(),
                )
                .unwrap();
            }
            for (face, says) in [
                ("round.face[z]", "no edge reference \"z\""),
                ("round.end", "makes face and face[<edge reference id>]"),
            ] {
                let err = request(
                    &graph(with(finished(kind, json!({})), on_face(face))),
                    &ok(),
                );
                let msg = feature_error(err.unwrap_err()).2;
                assert!(msg.contains(says), "{kind} {face}: {msg:?}");
            }
        }
    }

    #[test]
    fn fillet_inputs_that_cannot_be_rebuilt_name_the_field() {
        let edge = |id: &str, a: &str, b: &str| json!({ "id": id, "edge": [a, b] });
        for (patch, field, says) in [
            (json!({ "edges": [] }), "edges", "one or more edges"),
            (
                json!({ "edges": [edge("E", "top", "plate.side[a]")] }),
                "edges[0].id",
                "matches [a-z]",
            ),
            (
                json!({ "edges": [edge("e", "top", "plate.side[a]"), edge("e", "top", "plate.side[b]")] }),
                "edges[1].id",
                "another edge reference has id",
            ),
            (
                json!({ "edges": [edge("e", "top", "plate.end")] }),
                "edges[0].edge",
                "an edge lies between two faces",
            ),
            (
                json!({ "edges": [edge("e", "s.end", "plate.end")] }),
                "edges[0].edge[0]",
                "a sketch, which makes no faces",
            ),
            (
                json!({ "edges": [edge("e", "top", "round.face")] }),
                "edges[0].edge[1]",
                "comes later",
            ),
            (json!({ "radius": "0 mm" }), "radius", "above zero"),
            (
                json!({ "body": "tool" }),
                "body",
                "not in the part's bodies",
            ),
        ] {
            let (feature, at, msg) = fails_at(finished("fillet", patch.clone()));
            assert_eq!(
                (feature.as_str(), at.as_str()),
                ("round", field),
                "{patch}: {msg}"
            );
            assert!(msg.contains(says), "{patch}: {msg:?} lacks {says:?}");
        }

        // A feature works on one body's faces.
        let mut features = finished(
            "fillet",
            json!({
            "edges": [edge("e", "cutter.end", "cutter.side[a]")] }),
        );
        features.insert(
            2,
            json!({ "type": "extrude", "id": "cutter", "intent": "i-1",
            "profile": "s", "distance": "1 mm", "operation": "new", "body": "tool" }),
        );
        let mut g = graph(Value::Array(features));
        g.bodies.push("tool".into());
        let (feature, at, msg) = feature_error(request(&g, &ok()).unwrap_err());
        assert_eq!(
            (feature.as_str(), at.as_str()),
            ("round", "edges[0].edge[0]")
        );
        assert!(msg.contains("lies on body \"tool\""), "{msg}");
    }

    #[test]
    fn a_shell_opens_faces_and_names_the_inner_ones() {
        let out = request(&graph(Value::Array(finished("shell", json!({})))), &ok()).unwrap();
        let hollow = &out["features"][2];
        assert_eq!(
            hollow["open"],
            json!([{ "face": "plate.end", "expect": "one" }])
        );
        assert_eq!(hollow["thickness_mm"], json!(1.0));
        assert_eq!(hollow["direction"], "inward");
        let outward = finished("shell", json!({ "direction": "outward" }));
        let out = request(&graph(Value::Array(outward)), &ok()).unwrap();
        assert_eq!(out["features"][2]["direction"], "outward");

        for face in ["hollow.inner[plate.start]", "hollow.inner[plate.side[a]]"] {
            request(
                &graph(with(finished("shell", json!({})), on_face(face))),
                &ok(),
            )
            .unwrap();
        }
        for (face, says) in [
            ("hollow.inner[plate.end]", "the shell opens \"plate.end\""),
            ("hollow.inner[plate.wall]", "an extrude makes start, end"),
            ("hollow.inner[s.end]", "a sketch, which makes no faces"),
            ("hollow.inner[ghost.end]", "no feature \"ghost\""),
            (
                "hollow.inner[hollow.inner[plate.start]]",
                "does not come before the shell",
            ),
            ("hollow.end", "a shell makes inner[<face name>]"),
        ] {
            let err = request(
                &graph(with(finished("shell", json!({})), on_face(face))),
                &ok(),
            );
            let msg = feature_error(err.unwrap_err()).2;
            assert!(msg.contains(says), "{face}: {msg:?} lacks {says:?}");
        }

        for (patch, field, says) in [
            (json!({ "open": [] }), "open", "opens one or more faces"),
            (
                json!({ "open": [{ "face": "top" }, { "face": "plate.end" }] }),
                "open[1]",
                "opened twice",
            ),
            (
                json!({ "open": [{ "face": "roof" }] }),
                "open[0]",
                "neither an alias",
            ),
            (json!({ "thickness": "-1 mm" }), "thickness", "above zero"),
        ] {
            let (feature, at, msg) = fails_at(finished("shell", patch.clone()));
            assert_eq!(
                (feature.as_str(), at.as_str()),
                ("hollow", field),
                "{patch}: {msg}"
            );
            assert!(msg.contains(says), "{patch}: {msg:?} lacks {says:?}");
        }
    }

    /// The plate with a plain hole `h` on its top at point `a`, then `more`.
    fn drilled(hole: Value, more: &[Value]) -> Vec<Value> {
        let mut features = plate();
        let mut base = json!({ "type": "hole", "id": "h", "intent": "i-2",
                               "on": { "face": "plate.end" }, "kind": "plain",
                               "diameter": "3 mm",
                               "at": [{ "id": "a", "at": ["-15 mm", "5 mm"] }] });
        if let (Value::Object(b), Value::Object(patch)) = (&mut base, hole) {
            b.extend(patch);
        }
        features.push(base);
        features.extend(more.iter().cloned());
        features
    }

    fn resolved(features: Vec<Value>) -> Value {
        request(&graph(Value::Array(features)), &ok()).unwrap()
    }

    /// A graph with `alias` pointing at `target`.
    fn aliased(features: Vec<Value>, target: &str) -> PartGraph {
        let mut g = graph(Value::Array(features));
        g.aliases.insert("probe".into(), target.into());
        g
    }

    #[test]
    fn a_plain_hole_resolves_its_points_and_depth() {
        let out = resolved(drilled(json!({}), &[]));
        let hole = &out["features"][2];
        assert_eq!(hole["on"], json!({ "face": "plate.end", "expect": "one" }));
        assert_eq!(
            hole["points"],
            json!([{ "id": "a", "at_mm": [-15.0, 5.0] }])
        );
        assert_eq!(hole["diameter_mm"], json!(3.0));
        assert_eq!(hole["through"], json!(true));
        assert!(hole.get("depth_mm").is_none());

        let out = resolved(drilled(json!({ "depth": "t" }), &[]));
        assert_eq!(out["features"][2]["through"], json!(false));
        assert_eq!(out["features"][2]["depth_mm"], json!(3.0));
        let out = resolved(drilled(json!({ "depth": "through" }), &[]));
        assert_eq!(out["features"][2]["through"], json!(true));

        // The sketch's point entities place the holes.
        let out = resolved(drilled(json!({ "at": { "sketch": "s" } }), &[]));
        assert_eq!(out["features"][2]["sketch"], json!("s"));
        assert!(out["features"][2].get("points").is_none());
    }

    #[test]
    fn a_hole_names_its_faces_by_point() {
        let request_with =
            |hole: Value, target: &str| request(&aliased(drilled(hole, &[]), target), &ok());
        request_with(json!({}), "h[a].wall").unwrap();
        request_with(json!({ "depth": "2 mm" }), "h[a].floor").unwrap();
        request_with(json!({ "at": { "sketch": "s" } }), "h[mid].wall").unwrap();
        for (hole, target, says) in [
            (json!({}), "h[a].floor", "a through hole has no floor"),
            (json!({}), "h[b].wall", "it has no point \"b\""),
            (
                json!({ "at": { "sketch": "s" } }),
                "h[a].wall",
                "it has no point \"a\"",
            ),
            (json!({}), "h.wall", "a hole makes [<point id>].wall"),
            (json!({}), "h[a].seat", "a hole makes"),
            (json!({}), "h[1].wall", "a hole makes"),
        ] {
            let (_, field, msg) = feature_error(request_with(hole, target).unwrap_err());
            assert_eq!(field, "aliases.probe");
            assert!(msg.contains(says), "{target}: {msg}");
        }
    }

    #[test]
    fn hole_inputs_that_cannot_be_rebuilt_name_the_field() {
        let fails = |hole: Value| fails_at(drilled(hole, &[]));
        for (hole, field, says) in [
            (
                json!({ "kind": "heat_insert", "size": "M3", "diameter": null }),
                "kind",
                "a heat_insert hole takes its numbers from the part's fit table, and the \
                 request is made outside a project",
            ),
            (
                json!({ "size": "M3" }),
                "size",
                "takes a diameter, not a size",
            ),
            (json!({ "diameter": null }), "diameter", "needs a diameter"),
            (json!({ "diameter": "0 mm" }), "diameter", "above zero"),
            (json!({ "depth": "-1 mm" }), "depth", "above zero"),
            (json!({ "at": [] }), "at", "one or more points"),
            (
                json!({ "at": [{ "id": "a", "at": ["0 mm", "1 mm"] },
                            { "id": "a", "at": ["1 mm", "1 mm"] }] }),
                "at[1].id",
                "another point has id",
            ),
            (
                json!({ "at": [{ "id": "A", "at": ["0 mm", "1 mm"] }] }),
                "at[0].id",
                "matches",
            ),
            (
                json!({ "at": [{ "id": "a", "at": ["0 deg", "1 mm"] }] }),
                "at[0].at[0]",
                "",
            ),
            (
                json!({ "at": { "sketch": "plate" } }),
                "at.sketch",
                "not a sketch",
            ),
            (
                json!({ "at": { "interface": "mount", "item": "hole_points", "side": "base" } }),
                "at.interface",
                "the project has no interface \"mount\"",
            ),
            (
                json!({ "on": { "face": "plate.wall" } }),
                "on.face",
                "an extrude makes",
            ),
        ] {
            let (feature, got, msg) = fails(hole.clone());
            assert_eq!(
                (feature.as_str(), got.as_str()),
                ("h", field),
                "{hole}: {msg}"
            );
            assert!(msg.contains(says), "{hole}: {msg}");
        }
        // A sketch with no points places no holes.
        let mut features = drilled(json!({ "at": { "sketch": "s" } }), &[]);
        features[0]["entities"].as_array_mut().unwrap().pop();
        let (_, field, msg) = fails_at(features);
        assert_eq!(field, "at.sketch");
        assert!(msg.contains("has no points"), "{msg}");
    }

    /// The drilled plate with a standard part, an M3 screw over the hole,
    /// changed by `patch`; `more` comes after it.
    fn fastened(patch: Value, more: &[Value]) -> Vec<Value> {
        let mut base = json!({ "type": "standard_part", "id": "screws", "intent": "i-3",
                               "on": { "face": "top" }, "at": { "hole": "h" },
                               "kind": "screw", "size": "M3", "length": "10 mm" });
        if let (Value::Object(b), Value::Object(patch)) = (&mut base, patch) {
            for (key, value) in patch {
                if value.is_null() {
                    b.remove(&key);
                } else {
                    b.insert(key, value);
                }
            }
        }
        let mut features = drilled(json!({}), &[base]);
        features.extend(more.iter().cloned());
        features
    }

    #[test]
    fn a_standard_part_resolves_its_size_to_finished_numbers() {
        let out = resolved(fastened(json!({}), &[]));
        let mut screw = out["features"][3].clone();
        let hash = screw.as_object_mut().unwrap().remove("hash");
        assert!(hash.is_some());
        assert_eq!(
            screw,
            json!({
                "id": "screws", "type": "standard_part", "kind": "screw", "style": "socket_head",
                "on": { "face": "plate.end", "expect": "one" }, "hole": "h",
                "offset_mm": 0.0, "reverse": false,
                "nominal": { "d_mm": 3.0, "length_mm": 10.0, "head_d_mm": 5.5, "head_h_mm": 3.0,
                             "hex_mm": 2.5, "hex_depth_mm": 1.3 },
            })
        );
        // A bearing asked for by a shielded name is the open one, on a base
        // plane, turned round and moved along the normal.
        let out = resolved(fastened(
            json!({ "kind": "bearing", "size": "608zz", "length": null, "on": { "plane": "XY" },
                    "at": { "sketch": "s" }, "offset": "t - 5 mm", "reverse": true }),
            &[],
        ));
        let bearing = &out["features"][3];
        assert_eq!(bearing["on"], json!({ "plane": "XY", "offset_mm": 0.0 }));
        assert_eq!(bearing["sketch"], json!("s"));
        assert_eq!(bearing["offset_mm"], json!(-2.0));
        assert_eq!(bearing["reverse"], json!(true));
        assert_eq!(bearing["nominal"]["outer_d_mm"], json!(22.0));
        assert!(bearing.get("style").is_none());
        // The same solid under two names has one hash: the size's name is
        // no input of the rebuild.
        let named = |size: &str| {
            let out = resolved(fastened(
                json!({ "kind": "bearing", "size": size, "length": null }),
                &[],
            ));
            out["features"][3]["hash"].clone()
        };
        assert_eq!(named("608"), named("608-2RS"));
        assert_ne!(named("608"), named("625"));
    }

    #[test]
    fn a_standard_part_names_its_faces_by_point_and_role() {
        let request_with =
            |patch: Value, target: &str| request(&aliased(fastened(patch, &[]), target), &ok());
        let insert = json!({ "kind": "heat_insert", "length": null });
        for role in ["top", "socket", "head", "under", "shank", "bottom"] {
            request_with(json!({}), &format!("screws[a].{role}")).unwrap();
        }
        request_with(insert.clone(), "screws[a].bore").unwrap();
        request_with(json!({ "at": { "sketch": "s" } }), "screws[mid].head").unwrap();
        for (patch, target, says) in [
            (json!({}), "screws[b].head", "it has no point \"b\""),
            (json!({}), "screws.head", "a screw makes [<point id>] .top"),
            (json!({}), "screws[a].bore", "a screw makes"),
            (json!({}), "screws[a].wall", "a screw makes"),
            (
                json!({ "style": "countersunk" }),
                "screws[a].under",
                "a screw makes",
            ),
            (insert, "screws[a].shank", "a heat insert makes"),
        ] {
            let (_, field, msg) = feature_error(request_with(patch, target).unwrap_err());
            assert_eq!(field, "aliases.probe");
            assert!(msg.contains(says), "{target}: {msg}");
        }
    }

    #[test]
    fn standard_part_inputs_that_cannot_be_rebuilt_name_the_field() {
        for (patch, field, says) in [
            (json!({ "size": "M7" }), "size", "the sizes are M2"),
            (json!({ "length": "11 mm" }), "length", "the lengths are"),
            (
                json!({ "length": null }),
                "length",
                "a screw needs a length",
            ),
            (json!({ "length": "0 mm" }), "length", "above zero"),
            (json!({ "style": "thin" }), "style", "a screw has the style"),
            (json!({ "kind": "nut" }), "length", "leave length out"),
            (json!({ "offset": "1 deg" }), "offset", ""),
            (json!({ "body": "main" }), "body", "belongs to no body"),
            (
                json!({ "at": [] }),
                "at",
                "a standard part needs one or more",
            ),
            (
                json!({ "at": { "sketch": "h" } }),
                "at.sketch",
                "not a sketch",
            ),
            (
                json!({ "at": { "hole": "plate" } }),
                "at.hole",
                "not a hole",
            ),
            (
                json!({ "at": { "hole": "later" } }),
                "at.hole",
                "no feature",
            ),
        ] {
            let (feature, got, msg) = fails_at(fastened(patch.clone(), &[]));
            assert_eq!(
                (feature.as_str(), got.as_str()),
                ("screws", field),
                "{patch}: {msg}"
            );
            assert!(msg.contains(says), "{patch}: {msg}");
        }
        let mut features = fastened(json!({}), &[]);
        features[2]["suppressed"] = json!(true);
        let (_, field, msg) = fails_at(features);
        assert_eq!(field, "at.hole");
        assert!(msg.contains("is suppressed"), "{msg}");
    }

    #[test]
    fn a_standard_part_comes_before_the_first_body_and_places_what_follows() {
        // A bearing first, then a housing sketched on its top.
        let bearing = json!({ "type": "standard_part", "id": "wheel", "intent": "i-1",
                              "on": { "plane": "XY" }, "at": [{ "id": "b", "at": ["0 mm", "0 mm"] }],
                              "kind": "bearing", "size": "608" });
        let sketch = json!({ "type": "sketch", "id": "ring", "intent": "i-2",
                             "on": { "face": "wheel[b].top" },
                             "entities": [{ "id": "c",
                                            "circle": { "centre": ["0 mm", "0 mm"], "d": "26 mm" } }] });
        let lip = json!({ "type": "extrude", "id": "lip", "intent": "i-2", "profile": "ring",
                          "distance": "2 mm", "operation": "new" });
        // The fixture's alias names the plate, which is not here.
        let resolved = |features: Vec<Value>| {
            let mut g = graph(Value::Array(features));
            g.aliases.clear();
            request(&g, &ok()).unwrap()
        };
        let out = resolved(vec![bearing.clone(), sketch, lip]);
        assert_eq!(out["features"][1]["on"]["face"], json!("wheel[b].top"));
        assert_eq!(out["features"][1]["body"], json!("main"));
        // A part may hold nothing else.
        assert_eq!(resolved(vec![bearing])["features"][0]["kind"], "bearing");
    }

    #[test]
    fn no_body_feature_works_on_a_standard_parts_faces() {
        let on_body = |feature: Value| fails_at(fastened(json!({}), &[feature]));
        for (feature, field) in [
            (
                json!({ "type": "hole", "id": "x", "intent": "i-4", "kind": "plain",
                        "diameter": "1 mm", "on": { "face": "screws[a].top" },
                        "at": [{ "id": "p", "at": ["0 mm", "0 mm"] }] }),
                "on.face",
            ),
            (
                json!({ "type": "shell", "id": "x", "intent": "i-4", "thickness": "1 mm",
                        "open": [{ "face": "screws[a].top" }] }),
                "open[0]",
            ),
            (
                json!({ "type": "fillet", "id": "x", "intent": "i-4", "radius": "1 mm",
                        "edges": [{ "id": "e", "edge": ["screws[a].top", "screws[a].head"] }] }),
                "edges[0].edge[0]",
            ),
            (
                json!({ "type": "pattern", "id": "x", "intent": "i-4", "features": ["h"],
                        "polar": { "axis": { "edge": ["plate.end", "screws[a].shank"] },
                                   "count": 2 } }),
                "polar.axis.edge[1]",
            ),
        ] {
            let (id, got, msg) = on_body(feature.clone());
            assert_eq!((id.as_str(), got.as_str()), ("x", field), "{msg}");
            assert!(msg.contains("a standard part's"), "{msg}");
        }
        // A shell has no inner face of one.
        let shell = json!({ "type": "shell", "id": "x", "intent": "i-4", "thickness": "1 mm",
                            "open": [{ "face": "plate.end" }] });
        let g = aliased(fastened(json!({}), &[shell]), "x.inner[screws[a].top]");
        let (_, _, msg) = feature_error(request(&g, &ok()).unwrap_err());
        assert!(msg.contains("not a standard part"), "{msg}");
    }

    #[test]
    fn a_pattern_and_a_mirror_copy_standard_parts() {
        let row = json!({ "type": "pattern", "id": "row", "intent": "i-4",
                          "features": ["h", "screws"],
                          "linear": { "direction": { "axis": "X" }, "count": 2,
                                      "spacing": "10 mm" } });
        let mirror = json!({ "type": "mirror", "id": "twin", "intent": "i-5",
                             "features": ["screws"], "plane": { "face": "row[1]/screws[a].top" } });
        let features = fastened(json!({}), &[row, mirror]);
        let out = request(&aliased(features.clone(), "row[1]/screws[a].shank"), &ok()).unwrap();
        assert_eq!(out["features"][4]["features"], json!(["h", "screws"]));
        assert_eq!(out["features"][5]["plane"]["face"], "row[1]/screws[a].top");
        let (_, _, msg) =
            feature_error(request(&aliased(features, "row[1]/screws[a].bore"), &ok()).unwrap_err());
        assert!(msg.contains("a screw makes"), "{msg}");
    }

    #[test]
    fn standard_parts_are_copied_without_a_body() {
        // A bearing in an empty part, a row of it, and that row mirrored
        // across the bearing's own top.
        let bearing = json!({ "type": "standard_part", "id": "wheel", "intent": "i-1",
                              "on": { "plane": "XY" }, "at": [{ "id": "b", "at": ["0 mm", "0 mm"] }],
                              "kind": "bearing", "size": "608" });
        let row = json!({ "type": "pattern", "id": "row", "intent": "i-2", "features": ["wheel"],
                          "linear": { "direction": { "axis": "X" }, "count": 2,
                                      "spacing": "30 mm" } });
        let twin = json!({ "type": "mirror", "id": "twin", "intent": "i-3", "features": ["row"],
                           "plane": { "face": "wheel[b].top" } });
        let resolve = |features: Vec<Value>| {
            let mut g = graph(Value::Array(features));
            g.aliases.clear();
            g.bodies.clear();
            request(&g, &ok())
        };
        let out = resolve(vec![bearing.clone(), row.clone(), twin]).unwrap();
        assert_eq!(out["features"][2]["features"], json!(["row"]));
        // A body the pattern names must still be there.
        let mut on_body = row;
        on_body["body"] = json!("main");
        let (_, field, _) = feature_error(resolve(vec![bearing, on_body]).unwrap_err());
        assert_eq!(field, "body");
    }

    fn cutter() -> Vec<Value> {
        let mut features = plate();
        features.push(json!({ "type": "extrude", "id": "cutter", "intent": "i-1",
                              "profile": "s", "distance": "1 mm", "operation": "new",
                              "body": "tool" }));
        features
    }

    fn two_bodies(features: Value) -> PartGraph {
        let mut g = graph(features);
        g.bodies.push("tool".into());
        g
    }

    #[test]
    fn a_boolean_uses_up_its_tool_body() {
        let cut = json!({ "type": "boolean", "id": "join", "intent": "i-1",
                          "operation": "cut", "tool": "tool" });
        let out = request(&two_bodies(with(cutter(), cut.clone())), &ok()).unwrap();
        assert_eq!(
            out["features"][3],
            json!({ "id": "join", "type": "boolean", "body": "main", "operation": "cut",
                    "tool": "tool", "hash": out["features"][3]["hash"] })
        );
        // The tool's faces now lie on main, and the tool body is gone.
        let mut features = cutter();
        features.push(cut.clone());
        features.push(on_face("cutter.end"));
        request(&two_bodies(Value::Array(features.clone())), &ok()).unwrap();
        features.pop();
        let mut on_tool = on_face("plate.end");
        on_tool["body"] = json!("tool");
        features.push(on_tool);
        let (feature, field, msg) =
            feature_error(request(&two_bodies(Value::Array(features)), &ok()).unwrap_err());
        assert_eq!((feature.as_str(), field.as_str()), ("s2", "body"));
        assert!(
            msg.contains("boolean \"join\" used up body \"tool\""),
            "{msg}"
        );

        // A boolean names no faces.
        let mut g = two_bodies(with(cutter(), cut.clone()));
        g.aliases.insert("probe".into(), "join.end".into());
        let (_, _, msg) = feature_error(request(&g, &ok()).unwrap_err());
        assert!(msg.contains("a boolean makes no faces"), "{msg}");

        for (patch, field, says) in [
            (
                json!({ "tool": "main" }),
                "tool",
                "the tool is another body",
            ),
            (
                json!({ "tool": "ghost" }),
                "tool",
                "not in the part's bodies",
            ),
            (
                json!({ "body": "spare" }),
                "body",
                "no earlier feature made body \"spare\"",
            ),
        ] {
            let mut b = cut.clone();
            b.as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            let mut g = two_bodies(with(cutter(), b));
            g.bodies.push("spare".into());
            let (_, got, msg) = feature_error(request(&g, &ok()).unwrap_err());
            assert_eq!(got, field, "{patch}: {msg}");
            assert!(msg.contains(says), "{patch}: {msg}");
        }
        // The tool must be made before the boolean.
        let mut g = two_bodies(with(plate(), cut.clone()));
        g.bodies.push("spare".into());
        let (_, field, msg) = feature_error(request(&g, &ok()).unwrap_err());
        assert_eq!(field, "tool");
        assert!(
            msg.contains("no earlier feature made body \"tool\""),
            "{msg}"
        );
        // A body is used up once.
        let mut features = cutter();
        features.push(cut.clone());
        let mut again = cut;
        again["id"] = json!("again");
        features.push(again);
        let (feature, field, msg) =
            feature_error(request(&two_bodies(Value::Array(features)), &ok()).unwrap_err());
        assert_eq!((feature.as_str(), field.as_str()), ("again", "tool"));
        assert!(msg.contains("used up"), "{msg}");
    }

    fn linear(count: Value) -> Value {
        json!({ "type": "pattern", "id": "row", "intent": "i-3", "features": ["h"],
                "linear": { "direction": { "axis": "X" }, "count": count,
                            "spacing": "10 mm" } })
    }

    #[test]
    fn a_pattern_resolves_its_count_spacing_and_steps() {
        let out = resolved(drilled(json!({}), &[linear(json!(3))]));
        assert_eq!(
            out["features"][3]["linear"],
            json!({ "direction": { "axis": "X", "reverse": false }, "count": 3,
                    "spacing_mm": 10.0 })
        );
        assert_eq!(out["features"][3]["features"], json!(["h"]));
        let out = resolved(drilled(json!({}), &[linear(json!("w / 10 mm"))]));
        assert_eq!(out["features"][3]["linear"]["count"], json!(4));
        // A count of 1 is the original alone: no copies, so no names.
        let out = resolved(drilled(json!({}), &[linear(json!(1))]));
        assert_eq!(out["features"][3]["linear"]["count"], json!(1));
        let (_, _, msg) = feature_error(
            request(
                &aliased(drilled(json!({}), &[linear(json!(1))]), "row[1]/h[a].wall"),
                &ok(),
            )
            .unwrap_err(),
        );
        assert!(
            msg.contains("a pattern has a count of 1, so it makes no copies"),
            "{msg}"
        );

        let polar = |angle: Value| {
            let mut p = json!({ "type": "pattern", "id": "ring", "intent": "i-3",
                                "features": ["h"],
                                "polar": { "axis": { "axis": "Z" }, "count": 4 } });
            if !angle.is_null() {
                p["polar"]["angle"] = angle;
            }
            resolved(drilled(json!({}), &[p]))["features"][3]["polar"].clone()
        };
        let full = polar(Value::Null);
        assert_eq!(
            (full["angle_deg"].as_f64(), full["step_deg"].as_f64()),
            (Some(360.0), Some(90.0))
        );
        let mut one = json!({ "type": "pattern", "id": "ring", "intent": "i-3",
                              "features": ["h"],
                              "polar": { "axis": { "axis": "Z" }, "count": 1,
                                         "angle": "90 deg" } });
        let alone = resolved(drilled(json!({}), &[one.take()]))["features"][3]["polar"].clone();
        assert_eq!(alone["step_deg"].as_f64(), Some(0.0));
        let part = polar(json!("90 deg"));
        assert_eq!(
            (part["angle_deg"].as_f64(), part["step_deg"].as_f64()),
            (Some(90.0), Some(30.0))
        );
    }

    #[test]
    fn pattern_inputs_that_cannot_be_rebuilt_name_the_field() {
        let fails = |pattern: Value| fails_at(drilled(json!({}), &[pattern]));
        for (count, says) in [
            (json!(0), "a pattern makes one or more"),
            (json!("0 - 2"), "a pattern makes one or more"),
            (json!("w / 3 mm"), "is not a whole number"),
            (json!("w"), ""),
        ] {
            let (feature, field, msg) = fails(linear(count.clone()));
            assert_eq!(
                (feature.as_str(), field.as_str()),
                ("row", "linear.count"),
                "{count}"
            );
            assert!(msg.contains(says), "{count}: {msg}");
        }
        let mut both = linear(json!(2));
        both["polar"] = json!({ "axis": { "axis": "Z" }, "count": 2 });
        assert_eq!(fails(both).1, "polar");
        let mut neither = linear(json!(2));
        neither.as_object_mut().unwrap().remove("linear");
        assert_eq!(fails(neither).1, "linear");
        let mut spacing = linear(json!(2));
        spacing["linear"]["spacing"] = json!("0 mm");
        assert_eq!(fails(spacing).1, "linear.spacing");
        let mut turn = linear(json!(2));
        turn.as_object_mut().unwrap().remove("linear");
        turn["polar"] = json!({ "axis": { "axis": "Z" }, "count": 3, "angle": "400 deg" });
        let (_, field, msg) = fails(turn);
        assert_eq!(field, "polar.angle");
        assert!(msg.contains("a polar pattern spans above 0"), "{msg}");

        for (features, field, says) in [
            (json!([]), "features", "one or more features"),
            (json!(["h", "h"]), "features[1]", "listed twice"),
            (
                json!(["s"]),
                "features[0]",
                "is a sketch; a pattern copies extrudes",
            ),
            (json!(["ghost"]), "features[0]", "no feature \"ghost\""),
            (json!(["row"]), "features[0]", "comes later"),
        ] {
            let mut p = linear(json!(2));
            p["features"] = features.clone();
            let (_, got, msg) = fails(p);
            assert_eq!(got, field, "{features}: {msg}");
            assert!(msg.contains(says), "{features}: {msg}");
        }
    }

    #[test]
    fn a_copy_adds_or_cuts_on_the_copying_body() {
        // An intersecting feature is not copied.
        let mut features = plate();
        features.push(json!({ "type": "extrude", "id": "trim", "intent": "i-1",
                              "profile": "s", "distance": "1 mm", "operation": "intersect" }));
        let mut p = linear(json!(2));
        p["features"] = json!(["trim"]);
        features.push(p.clone());
        let (_, field, msg) = fails_at(features);
        assert_eq!(field, "features[0]");
        assert!(msg.contains("intersects"), "{msg}");

        // A feature on another body is not copied onto this one.
        let mut features = cutter();
        p["features"] = json!(["cutter"]);
        features.push(p.clone());
        let (_, field, msg) =
            feature_error(request(&two_bodies(Value::Array(features)), &ok()).unwrap_err());
        assert_eq!(field, "features[0]");
        assert!(msg.contains("works on body \"tool\""), "{msg}");

        // A suppressed feature leaves nothing to copy.
        let mut features = drilled(json!({ "suppressed": true }), &[linear(json!(2))]);
        features.truncate(4);
        let err = request(&graph(Value::Array(features)), &ok()).unwrap_err();
        match err {
            Error::Reference {
                feature,
                field,
                reference,
                message,
                ..
            } => {
                assert_eq!(
                    (feature.as_str(), field.as_str(), reference.as_str()),
                    ("row", "features[0]", "h")
                );
                assert!(message.contains("suppressed"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }

    fn mirrored(plane: Value) -> Value {
        json!({ "type": "mirror", "id": "flip", "intent": "i-4", "features": ["h", "row"],
                "plane": plane })
    }

    #[test]
    fn a_mirror_resolves_its_plane_and_copies_patterns() {
        let out = resolved(drilled(
            json!({}),
            &[linear(json!(3)), mirrored(json!({ "plane": "YZ" }))],
        ));
        assert_eq!(
            out["features"][4]["plane"],
            json!({ "plane": "YZ", "offset_mm": 0.0 })
        );
        assert_eq!(out["features"][4]["features"], json!(["h", "row"]));
        let out = resolved(drilled(
            json!({}),
            &[
                linear(json!(3)),
                mirrored(json!({ "face": "plate.side[b]" })),
            ],
        ));
        assert_eq!(
            out["features"][4]["plane"],
            json!({ "face": "plate.side[b]", "expect": "one" })
        );

        let features = || {
            drilled(
                json!({}),
                &[linear(json!(3)), mirrored(json!({ "plane": "YZ" }))],
            )
        };
        for target in [
            "row[1]/h[a].wall",
            "row[2]/h[a].wall",
            "flip[1]/h[a].wall",
            "flip[1]/row[2]/h[a].wall",
        ] {
            request(&aliased(features(), target), &ok()).unwrap();
        }
        for (target, says) in [
            (
                "row[3]/h[a].wall",
                "copy 3 does not exist; its copies run from 1 to 2",
            ),
            ("row[0]/h[a].wall", "copy 0 does not exist"),
            ("row[1]/s.end", "a pattern does not copy feature \"s\""),
            ("row[1]/h[z].wall", "row[1]/h[z].wall"),
            ("row[1]/h[a].floor", "a through hole has no floor"),
            ("row[1].start", "a pattern makes row[<copy>]/<name>"),
            ("flip[2]/h[a].wall", "copies run from 1 to 1"),
            ("flip[1]/row[3]/h[a].wall", "copy 3 does not exist"),
            (
                "flip[1]/plate.end",
                "a mirror does not copy feature \"plate\"",
            ),
            ("flip/h[a].wall", "a mirror makes flip[1]/<name>"),
        ] {
            let (_, field, msg) =
                feature_error(request(&aliased(features(), target), &ok()).unwrap_err());
            assert_eq!(field, "aliases.probe");
            assert!(msg.contains(says), "{target}: {msg}");
        }

        let (feature, field, msg) = fails_at(drilled(
            json!({}),
            &[linear(json!(2)), mirrored(json!({ "face": "ghost.end" }))],
        ));
        assert_eq!((feature.as_str(), field.as_str()), ("flip", "plane.face"));
        assert!(msg.contains("no feature \"ghost\""), "{msg}");
        let (_, field, _) = fails_at(drilled(
            json!({}),
            &[
                linear(json!(2)),
                mirrored(json!({ "plane": "XY", "offset": "1 deg" })),
            ],
        ));
        assert_eq!(field, "plane.offset");
    }

    #[test]
    fn errors_print_their_place() {
        let err =
            feature_error(request(&graph(with(plate(), on_face("ghost.end"))), &ok()).unwrap_err());
        let shown = Error::Feature {
            part: "plate".into(),
            feature: err.0,
            field: err.1,
            message: err.2,
            slip: false,
            why: None,
        }
        .to_string();
        assert_eq!(
            shown,
            "part \"plate\", feature \"s2\", on.face: no feature \"ghost\" in this part"
        );
        let shown = Error::Feature {
            part: "plate".into(),
            feature: String::new(),
            field: "aliases.top".into(),
            message: "m".into(),
            slip: false,
            why: None,
        }
        .to_string();
        assert_eq!(shown, "part \"plate\", aliases.top: m");
    }
    fn plate_state() -> ProjectState {
        let graph = json!({
            "schema_version": 1, "part": "plate", "bodies": ["main"],
            "features": with(plate(), on_face("plate.end")),
        });
        state_with(graph, &["i-1", "i-2"])
    }

    /// A state with part `graph` and an intent record for each of `records`.
    fn state_with(graph: Value, records: &[&str]) -> ProjectState {
        let mut change = crate::state::ChangeSet::default().set_part("plate", graph);
        for id in records {
            change = change.add_intent(
                id,
                crate::state::Intent {
                    part: Some("plate".into()),
                    feature: None,
                    text: format!("why {id}"),
                    author: crate::state::Author::User,
                    at: "2026-12-19T00:00:00Z".into(),
                },
            );
        }
        let mut state = ProjectState::new();
        state.apply(&change).unwrap();
        state
    }

    #[test]
    fn a_feature_without_its_intent_record_is_refused_at_that_feature() {
        let graph = json!({
            "schema_version": 1, "part": "plate", "bodies": ["main"],
            "features": with(plate(), on_face("plate.end")),
        });
        let state = state_with(graph.clone(), &["i-1"]);
        match part_request(&state, "plate", &ok()).unwrap_err() {
            Error::Feature {
                part,
                feature,
                field,
                message,
                ..
            } => {
                assert_eq!((part.as_str(), field.as_str()), ("plate", "intent"));
                assert_eq!(feature, "s2");
                assert!(message.contains("\"i-2\""), "{message}");
            }
            other => panic!("not a feature error: {other:?}"),
        }
        // A suppressed feature still keeps its record (Appendix B, 6).
        let mut quiet = graph;
        quiet["features"][2]["suppressed"] = json!(true);
        let state = state_with(quiet, &["i-1"]);
        assert!(matches!(
            part_request(&state, "plate", &ok()),
            Err(Error::Feature { field, .. }) if field == "intent"
        ));
    }

    #[test]
    fn a_part_request_comes_from_the_state() {
        let state = plate_state();
        let made = part_request(&state, "plate", &ok()).unwrap().unwrap();
        assert_eq!(made["part"], "plate");
        assert_eq!(made["features"].as_array().unwrap().len(), 3);
        assert_eq!(part_request(&state, "ghost", &ok()).unwrap(), None);
    }

    #[test]
    fn a_graph_that_does_not_read_names_its_part() {
        let mut state = ProjectState::new();
        let bad = json!({ "schema_version": 1, "part": "plate", "features": 3 });
        state
            .apply(&crate::state::ChangeSet::default().set_part("plate", bad))
            .unwrap();
        match part_request(&state, "plate", &ok()).unwrap_err() {
            Error::Feature { part, message, .. } => {
                assert_eq!(part, "plate");
                assert!(
                    message.starts_with("the feature graph does not read"),
                    "{message}"
                );
            }
            other => panic!("not a feature error: {other:?}"),
        }
    }

    #[test]
    fn the_request_key_follows_every_feature_and_nothing_else() {
        let state = plate_state();
        let a = part_request(&state, "plate", &ok()).unwrap().unwrap();
        let again = part_request(&state, "plate", &ok()).unwrap().unwrap();
        assert_eq!(request_key(&a), request_key(&again));
        let key = request_key(&a);
        assert!(key.starts_with("plate "), "{key}");
        assert_eq!(key.split(' ').count(), 4);
        // A parameter only the second feature reads changes only its hash.
        let thicker = values(&[("w", "40 mm"), ("t", "4 mm")]);
        let b = part_request(&state, "plate", &thicker).unwrap().unwrap();
        let (ka, kb) = (request_key(&a), request_key(&b));
        let (pa, pb): (Vec<_>, Vec<_>) = (ka.split(' ').collect(), kb.split(' ').collect());
        assert_eq!(pa[1], pb[1]);
        assert_ne!(pa[2], pb[2]);
        assert_ne!(ka, kb);
    }

    #[test]
    fn a_part_s_version_follows_its_geometry_inputs_only() {
        let state = plate_state();
        let a = part_request(&state, "plate", &ok()).unwrap().unwrap();
        let first = version(&a);
        assert_eq!(first.len(), 64);
        assert!(
            first
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(version(&a), first);
        // A value the geometry is built from gives another version...
        let thicker = values(&[("w", "40 mm"), ("t", "4 mm")]);
        let b = part_request(&state, "plate", &thicker).unwrap().unwrap();
        assert_ne!(version(&b), first);
        // ...an alias does not, since no rebuild reads it (AD-14).
        let graph = json!({
            "schema_version": 1, "part": "plate", "bodies": ["main"],
            "aliases": { "lid": "plate.end" },
            "features": with(plate(), on_face("plate.end")),
        });
        let aliased = part_request(&state_with(graph, &["i-1", "i-2"]), "plate", &ok())
            .unwrap()
            .unwrap();
        assert_eq!(version(&aliased), first);
    }

    /// F-506: how a part lies on the plate goes out with its request and
    /// keeps its results apart, but it is no geometry, so the version stays.
    #[test]
    fn how_a_part_lies_goes_out_and_leaves_its_version() {
        let plain = graph(Value::Array(plate()));
        let laid = |orientation: Value| {
            let mut g = plain.clone();
            g.orientation = Some(serde_json::from_value(orientation).unwrap());
            request(&g, &ok())
        };
        let modeled = request(&plain, &ok()).unwrap();
        assert_eq!(lies(&modeled), "");

        let on_face = laid(json!({ "face": "plate.end", "load": "Y" })).unwrap();
        assert_eq!(on_face["orientation"], json!({ "face": "plate.end" }));
        assert_eq!(lies(&on_face), "face:plate.end");
        let turned = laid(json!({ "up": "-X" })).unwrap();
        assert_eq!(turned["orientation"], json!({ "up": "-X" }));
        assert_eq!(lies(&turned), "up:-X");
        assert_ne!(request_key(&on_face), request_key(&modeled));
        assert_ne!(request_key(&on_face), request_key(&turned));
        for request in [&on_face, &turned] {
            assert_eq!(version(request), version(&modeled));
            assert_eq!(as_modeled(request), modeled);
        }

        // As modeled is the same request, whether it is said or not.
        assert_eq!(laid(json!({ "up": "+Z" })).unwrap(), modeled);
        assert_eq!(laid(json!({ "load": "X" })).unwrap(), modeled);
        assert_eq!(laid(json!({})).unwrap(), modeled);

        // A face that no feature makes goes out: the rebuild says it is
        // gone. What names no face at all is refused.
        assert!(laid(json!({ "face": "gone.end" })).is_ok());
        assert_eq!(
            feature_error(laid(json!({ "face": "top" })).unwrap_err()).1,
            "orientation.face"
        );
        assert_eq!(
            feature_error(laid(json!({ "face": "plate.end", "up": "+X" })).unwrap_err()).1,
            "orientation"
        );
        let unknown = json!({ "up": "up" });
        assert!(serde_json::from_value::<crate::graph::Orientation>(unknown).is_err());
    }

    #[test]
    fn a_standard_part_counts_in_the_version_only_when_a_feature_uses_it() {
        let of = |features: Vec<Value>| version(&resolved(features));
        let bare = of(drilled(json!({}), &[]));
        // A screw for reference, and a row of them, change nothing made.
        assert_eq!(of(fastened(json!({}), &[])), bare);
        let row = |listed: Value| {
            json!({ "type": "pattern", "id": "row", "intent": "i-4", "features": listed,
                    "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": "10 mm" } })
        };
        let screws = || row(json!(["screws"]));
        assert_eq!(of(fastened(json!({}), &[screws()])), bare);
        // The result of a rebuild still holds the screw, so its key differs.
        assert_ne!(
            request_key(&resolved(fastened(json!({}), &[]))),
            request_key(&resolved(drilled(json!({}), &[])))
        );
        // A row of the hole does, and is the same with its screw in the
        // row, whatever the screw's length.
        let holes = of(drilled(json!({}), &[row(json!(["h"]))]));
        assert_ne!(holes, bare);
        for length in ["10 mm", "12 mm"] {
            let both = row(json!(["h", "screws"]));
            assert_eq!(of(fastened(json!({ "length": length }), &[both])), holes);
        }
        // A word that is no face name, here a point's id, uses nothing.
        assert_eq!(of(fastened(json!({ "id": "a" }), &[])), bare);
        // A sketch on the screw's head moves with the screw, and so does
        // one on a copy's.
        for (more, face) in [
            (None, "screws[a].top"),
            (Some(screws()), "row[1]/screws[a].top"),
            (Some(row(json!(["h", "screws"]))), "row[1]/screws[a].top"),
        ] {
            let on_head = |length: &str| {
                let sketch = json!({ "type": "sketch", "id": "cap", "intent": "i-5",
                    "on": { "face": face },
                    "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "4 mm" } }] });
                let more: Vec<Value> = more.iter().cloned().chain([sketch]).collect();
                of(fastened(json!({ "length": length }), &more))
            };
            assert_ne!(on_head("10 mm"), bare);
            assert_ne!(on_head("10 mm"), on_head("12 mm"));
        }
    }

    #[test]
    fn part_version_is_the_version_of_the_part_s_request() {
        let state = plate_state();
        let request = part_request(&state, "plate", &ok()).unwrap().unwrap();
        assert_eq!(
            part_version(&state, "plate", &ok()).unwrap(),
            Some(version(&request))
        );
        assert_eq!(part_version(&state, "wing", &ok()).unwrap(), None);
        // A part whose graph is refused has no version.
        let broken = state_with(json!({"part": "plate"}), &[]);
        assert!(part_version(&broken, "plate", &ok()).is_err());
    }
}
