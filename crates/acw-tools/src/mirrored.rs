//! `mirror_part@1`: the mirror image of a whole part, which follows it
//! (architecture, "Mirrored parts"; Appendix B, section 2). Hand edits, the
//! agent and MCP clients run the same code (F-902).
//!
//! The core works out what the image is made of ([`acw_core::mirrored`]). This
//! module makes the link, puts the image where it belongs in the project, and
//! cuts the link again:
//!
//! - **Each place of the original gets its image**: a place of its own that
//!   mirrors the other one, so it moves with it. The part itself is mirrored in
//!   the plane through its origin that comes nearest to the one between the
//!   two, so an image that stands is as upright as its original.
//! - **It lies on the plate as its original does**, mirrored, until someone
//!   lays it another way.
//! - **A part that goes its own way keeps its features.** Holes that had their
//!   points from an interface, or from a component beside the original, get
//!   them as numbers: where those lie on the other side, no reference says.
//! - **A part that follows another one has no features to change**, so a tool
//!   that would change one is refused with the part to change instead
//!   ([`leaves_alone`]).

use std::collections::BTreeSet;

use acw_core::assembly::{NotAcross, On, OnMirrored, across};
use acw_core::graph::{BasePlane, Orientation};
use acw_core::mirrored::{self, IMAGE, Mirrored};
use acw_core::skeleton::axes;
use acw_core::{ChangeSet, Placement, Pose, ProjectState, Why, carried, display};
use acw_rules::component::InImage;
use acw_rules::orientation::Up;
use serde_json::{Value, json};

use crate::add::{feature_record, new_part_name};
use crate::assembly::record;
use crate::edit::edit_record;
use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Gate, components_in};
use crate::motion::joints_that;
use crate::orientation;
use crate::policy::Context;
use crate::references::is_reference;
use crate::spec::Effect;
use crate::tools::Call;
use crate::tools::mirror_part::{MirrorMeasure, MirrorPartInput};
use crate::types;

/// Between which halves a part is mirrored when nobody says: the left and the
/// right one of what looks along X.
const ACROSS: &str = "XZ";

/// Two places are one when they lie this close (mm).
const SAME_MM: f64 = 0.01;

/// What a tool may still do to a part that follows another one: what the part
/// has for itself. Every other tool that proposes a change to a part changes
/// its features.
const OF_ITS_OWN: [&str; 17] = [
    "accept_warning",
    "add_ready_part",
    "create_part",
    "delete_part",
    "mirror_part",
    "optimize_part",
    "place_part",
    "print_with_supports",
    "propose_fit_correction",
    "record_print",
    "record_test_piece",
    "report_failure",
    "report_fit",
    "set_name",
    "set_orientation",
    "set_target",
    "split_part",
];

fn invalid(field: &str, message: impl Into<String>) -> ToolError {
    ToolError::invalid(field, message)
}

/// Refuses `call` when it would change the features of a part that follows
/// another one. They are the original's, so the next edit there would undo it.
pub(crate) fn leaves_alone(call: &Call, model: &ProjectState) -> Result<(), ToolError> {
    let spec = call.spec();
    if spec.effect != Effect::Propose || !model.part_ids().any(|id| follows(model, id)) {
        return Ok(());
    }
    let input = call.input();
    // A name of the part is its own, that of a feature is not.
    let whole = spec.name != "set_name" || input.get("id").is_none();
    if OF_ITS_OWN.contains(&spec.name) && whole {
        return Ok(());
    }
    // The part of the call, or the two that a joint or a pair of gears joins.
    let named = ["", "a.", "b.", "pinion.", "gear."].into_iter();
    for (at, field) in named.map(|at| (at, format!("{at}part"))) {
        let part = match at.strip_suffix('.') {
            Some(side) => input.get(side).and_then(|side| side.get("part")),
            None => input.get("part"),
        };
        if let Some(part) = part.and_then(Value::as_str)
            && let Some(original) = mirrored::original(model, part)
        {
            return Err(change_the_other(&field, part, original));
        }
    }
    Ok(())
}

fn follows(model: &ProjectState, part: &str) -> bool {
    mirrored::original(model, part).is_some()
}

/// The refusal of a change to the features of `part`, which follows `original`.
pub(crate) fn change_the_other(field: &str, part: &str, original: &str) -> ToolError {
    let mut err = invalid(
        field,
        format!(
            "{part} is the mirror image of {original} and follows it: make the change in \
             {original}, and {part} gets it mirrored in the same step. To change {part} alone, \
             let it go its own way first: mirror_part with part {part:?} and no of"
        ),
    )
    .in_part(part)
    .at_reference(original);
    err.why = Some(Why::Follows {
        original: original.to_string(),
    });
    err
}

/// Refuses to delete `part` while others are its mirror image.
pub(crate) fn nothing_mirrors(model: &ProjectState, part: &str) -> Result<(), ToolError> {
    let images: Vec<&str> = mirrored::following(model, part).collect();
    let Some(first) = images.first() else {
        return Ok(());
    };
    let (them, are) = match images.len() {
        1 => ("it", "is the mirror image"),
        _ => ("them", "are mirror images"),
    };
    let mut err = invalid(
        "part",
        format!(
            "{} {are} of {part} and would have nothing to follow: delete {them} first, or let \
             {them} go {} own way with mirror_part",
            images.join(", "),
            if images.len() == 1 { "its" } else { "their" },
        ),
    )
    .in_part(part)
    .at_reference(*first);
    err.why = Some(Why::HasImage {
        image: first.to_string(),
    });
    Err(err)
}

/// Refuses to take the place `gone` away while another one mirrors it: that
/// part would stand nowhere (F-106).
pub(crate) fn no_place_mirrors(
    model: &ProjectState,
    gone: &str,
    field: &str,
) -> Result<(), ToolError> {
    let places = places_that(model, |on| on.mirrored == gone);
    let Some((first, placement)) = places.first() else {
        return Ok(());
    };
    let names: Vec<&str> = places.iter().map(|(id, _)| *id).collect();
    let one = names.len() == 1;
    let mut err = ToolError::new(
        ErrorCode::RefNotFound,
        format!(
            "{} {} in the mirror image of {gone:?}: put {} somewhere else with place_part, or \
             take {} out first",
            names.join(", "),
            if one { "stands" } else { "stand" },
            if one { "it" } else { "them" },
            if one { "it" } else { "them" },
        ),
    )
    .in_part(&placement.part)
    .at_reference(gone);
    err.field = Some(field.into());
    err.why = Some(Why::HasImage {
        image: first.to_string(),
    });
    Err(err)
}

/// Refuses to take the plane `gone` out of the skeleton while a part stands
/// mirrored across it (F-106).
pub(crate) fn nothing_across(
    model: &ProjectState,
    gone: &str,
    field: &str,
) -> Result<(), ToolError> {
    let places = places_that(model, |on| on.across == gone);
    let Some((first, placement)) = places.first() else {
        return Ok(());
    };
    let names: Vec<&str> = places.iter().map(|(id, _)| *id).collect();
    let (stand, them) = match names.len() {
        1 => ("stands", "it"),
        _ => ("stand", "them"),
    };
    let mut err = ToolError::new(
        ErrorCode::RefNotFound,
        format!(
            "{} {stand} mirrored across {gone:?}: mirror {them} across another plane with \
             mirror_part, or put {them} somewhere else with place_part, first",
            names.join(", "),
        ),
    )
    .in_part(&placement.part)
    .at_reference(gone);
    err.field = Some(field.into());
    err.why = Some(Why::MirroredAcross {
        place: first.to_string(),
    });
    Err(err)
}

/// The mirrored places that `uses` says yes to, in order.
pub(crate) fn places_that(
    model: &ProjectState,
    uses: impl Fn(&OnMirrored) -> bool,
) -> Vec<(&str, &Placement)> {
    let mirrored = |placement: &&Placement| placement.on.mirrored().is_some_and(&uses);
    model
        .placements()
        .filter(|(_, placement)| mirrored(placement))
        .collect()
}

/// `mirror_part@1`.
pub(crate) fn mirror(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &MirrorPartInput,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let Some(of) = &input.of else {
        return go_its_own_way(gate, model, ctx, input);
    };
    let of = of.as_str();
    let source = to_mirror(model, of)?;
    let was = match model.part(part) {
        None => None,
        Some(graph) => Some((graph, link_to(graph, part, of)?)),
    };
    let texts = texts(input, source, was.as_ref().map(|(_, link)| link))?;

    // Where it stands, from the plane between the two.
    let places = match (&input.across, &was) {
        (None, Some(_)) => None,
        (named, _) => {
            let name = named.as_ref().map_or(ACROSS, |name| name.as_str());
            Some(images(gate, model, part, of, name)?)
        }
    };
    let plane = match (&places, &was) {
        (Some(images), _) => images.plane,
        (None, Some((_, link))) => link.plane,
        (None, None) => BasePlane::Xz,
    };

    let mut change = ChangeSet::default();
    let said = input.intent.as_ref().map(|intent| intent.as_str());
    let intent = match (&was, said) {
        (Some((_, link)), None) => link.intent.clone(),
        (_, said) => {
            let id = feature_record(model, part, IMAGE);
            let words = format!("The mirror image of {of}");
            let mut why = record(Some(part), said.unwrap_or(&words), ctx);
            why.feature = Some(IMAGE.to_string());
            change = change.add_intent(&id, why);
            id
        }
    };
    let link = Mirrored {
        of: of.to_string(),
        plane,
        intent,
        texts,
    };
    let given = input.name.as_ref().map(|name| name.as_str());
    let graph = match &was {
        None => {
            let name = given.map(str::to_string).or_else(|| named(model, of));
            let name = new_part_name(model, part, name.as_deref())?;
            let mut graph = mirrored::graph(part, name.as_deref(), &link);
            if let Some(lies) = laid(source, plane) {
                graph["orientation"] = json!(lies);
            }
            graph
        }
        Some((graph, _)) => {
            let mut graph = (*graph).clone();
            graph[mirrored::KEY] = json!(link);
            if let Some(name) = given {
                crate::naming::free(model, part, name)?;
                graph["name"] = json!(name);
            }
            graph
        }
    };
    change = change.set_part(part, graph);
    for (id, placement) in places.into_iter().flat_map(|images| images.places) {
        change = change.set_placement(&id, placement);
    }

    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(crate::core_executor::from_core)?;
    let warnings = warnings(&after, part, of, was.is_none());
    Ok(outcome(&after, change, part, Vec::new(), warnings))
}

/// The part `of` as one that can be mirrored.
fn to_mirror<'m>(model: &'m ProjectState, of: &str) -> Result<&'m Value, ToolError> {
    let graph = model
        .part(of)
        .ok_or_else(|| invalid("of", format!("there is no part {of:?}")))?;
    if let Some(other) = mirrored::original(model, of) {
        return Err(invalid(
            "of",
            format!("{of} is a mirror image itself, and follows {other}: mirror {other}"),
        ));
    }
    if carried::carried(model, of).is_some() {
        return Err(invalid(
            "of",
            format!(
                "{of} is a bought component, and nobody sells its mirror image: put another one \
                 in place with place_part"
            ),
        ));
    }
    if is_reference(model, of) {
        return Err(invalid(
            "of",
            format!(
                "{of} is a model to design around and not a part to make; mirror the part that is \
                 designed over it"
            ),
        ));
    }
    Ok(graph)
}

/// The link of `part`, whose graph is there already, when it is one to `of`.
fn link_to(graph: &Value, part: &str, of: &str) -> Result<Mirrored, ToolError> {
    match Mirrored::read(graph) {
        Some(link) if link.of == of => Ok(link),
        Some(link) => Err(invalid(
            "part",
            format!(
                "{part} is the mirror image of {} already; give the new one another id",
                link.of
            ),
        )),
        None => Err(invalid(
            "part",
            format!(
                "there is a part {part:?} already, with features of its own; give the mirror image \
                 another id"
            ),
        )),
    }
}

/// The texts of `graph` that are switched on, by id, with what they say.
fn texts_in(graph: &Value) -> impl Iterator<Item = (&str, &str)> {
    let features = graph["features"].as_array().into_iter().flatten();
    features
        .filter(|f| f["type"] == "text" && f["suppressed"] != true)
        .filter_map(|f| Some((f["id"].as_str()?, f["text"].as_str()?)))
}

/// What the image's texts say: those the call gives, or those the part has.
fn texts(
    input: &MirrorPartInput,
    source: &Value,
    was: Option<&Mirrored>,
) -> Result<std::collections::BTreeMap<String, String>, ToolError> {
    let Some(given) = &input.texts else {
        return Ok(was.map(|link| link.texts.clone()).unwrap_or_default());
    };
    let there: Vec<&str> = texts_in(source).map(|(id, _)| id).collect();
    for (i, one) in given.0.iter().enumerate() {
        let id = one.id.as_str();
        if !there.contains(&id) {
            let has = match there.as_slice() {
                [] => "it has none".to_string(),
                some => format!("it has {}", some.join(", ")),
            };
            return Err(invalid(
                &format!("texts[{i}].id"),
                format!("the part has no text {id:?}; {has}"),
            ));
        }
    }
    Ok(given
        .0
        .iter()
        .map(|one| (one.id.to_string(), one.text.as_str().to_string()))
        .collect())
}

/// Where the image stands, and the plane of its own it is mirrored in.
struct Images {
    plane: BasePlane,
    places: Vec<(String, Placement)>,
}

/// The images of the places of `of` across the plane `name`, for `part`.
fn images(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    of: &str,
    name: &str,
) -> Result<Images, ToolError> {
    let values = model.params().evaluate();
    let (point, normal) = across(model, &values, name).map_err(|err| match err {
        NotAcross::Gone => {
            let mut err = ToolError::new(
                ErrorCode::RefNotFound,
                format!(
                    "the skeleton has no {name:?} to mirror across: name one of its planes, or \
                     XY, XZ or YZ"
                ),
            )
            .at_reference(name);
            err.field = Some("across".into());
            err
        }
        NotAcross::Wrong(why) => invalid("across", why),
    })?;
    // A part that went its own way may stand where an image did. An image of
    // that place would mirror a mirrored one.
    let still = places_that(model, |_| true)
        .into_iter()
        .find(|(_, at)| at.part == of);
    if let Some((place, at)) = still {
        let other = at.on.name();
        let mut err = invalid(
            "of",
            format!(
                "{of} still stands in the mirror image of {other}, at {place}: put it on \
                 something of its own with place_part first, or take it out there"
            ),
        )
        .in_part(of)
        .at_reference(place);
        err.why = Some(Why::StillMirrored {
            place: place.to_string(),
            other: other.to_string(),
        });
        return Err(err);
    }
    let there: Vec<(&str, Pose)> = model
        .placements()
        .filter(|(_, at)| at.part == of)
        .map(|(id, _)| Ok((id, gate.pose_at(model, id)?)))
        .collect::<Result<_, ToolError>>()?;
    let off = |at: &Pose| -> f64 { (0..3).map(|i| (at.move_mm[i] - point[i]) * normal[i]).sum() };
    let on_the_other = |at: &Pose| -> [f64; 3] {
        std::array::from_fn(|i| at.move_mm[i] - 2.0 * off(at) * normal[i])
    };
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < SAME_MM);
    for (i, (first, at)) in there.iter().enumerate() {
        let twin = there[i + 1..].iter();
        let mut twins = twin.filter(|(_, other)| near(on_the_other(at), other.move_mm));
        if off(at).abs() > SAME_MM
            && let Some((second, _)) = twins.next()
        {
            let mut err = invalid(
                "of",
                format!(
                    "{of} stands on both sides of {name} already, at {first} and {second}: take \
                     it out of the one where its mirror image belongs with place_part first"
                ),
            )
            .in_part(of);
            err.why = Some(Why::BothSides {
                first: first.to_string(),
                second: second.to_string(),
            });
            return Err(err);
        }
    }
    let plane = nearest(there.first().map(|(_, at)| at), normal);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let places = there.iter().map(|(place, _)| {
        let mirrors = |at: &Placement| {
            let on = at.on.mirrored();
            at.part == part && on.is_some_and(|on| on.mirrored == *place)
        };
        let now = model.placements().find(|(_, at)| mirrors(at));
        let id = now.map(|(id, _)| id.to_string());
        let id = id.unwrap_or_else(|| place_of(model, &taken, part, (of, place)));
        taken.insert(id.clone());
        let on = On::Mirrored(OnMirrored {
            mirrored: place.to_string(),
            across: name.to_string(),
            plane,
        });
        let placement = Placement {
            part: part.to_string(),
            anchor: None,
            on,
            offset: None,
            turn: None,
            flip: false,
        };
        (id, placement)
    });
    let places = places.collect();
    Ok(Images { plane, places })
}

/// The base plane of a part that stands at `pose`, or as modeled, that comes
/// nearest to one that faces `normal` in the project.
fn nearest(pose: Option<&Pose>, normal: [f64; 3]) -> BasePlane {
    let turned = pose.map_or(Pose::AS_MODELED.rotation, |pose| pose.rotation);
    // How far each axis of the part points that way.
    let along: [f64; 3] = std::array::from_fn(|j| (0..3).map(|i| turned[i][j] * normal[i]).sum());
    // Of two that are as near, the one between left and right.
    let mut best = (BasePlane::Xz, 0.0);
    for plane in [BasePlane::Xz, BasePlane::Yz, BasePlane::Xy] {
        let faces = axes(plane)[2];
        let near: f64 = (0..3).map(|j| along[j] * faces[j]).sum::<f64>().abs();
        if near > best.1 + 1e-9 {
            best = (plane, near);
        }
    }
    best.0
}

/// The id of the place of `part` that mirrors `place` of `of`: the part's own,
/// or the place's with left and right changed over, such as `wheel_fr` for
/// `wheel_fl`.
fn place_of(
    model: &ProjectState,
    taken: &BTreeSet<String>,
    part: &str,
    (of, place): (&str, &str),
) -> String {
    let swapped = if place == of { None } else { other_side(place) };
    let free = |id: &String| {
        let there = model.placement(id);
        !taken.contains(id) && there.is_none_or(|there| there.part == part)
    };
    let numbered = (2..).map(|n| format!("{part}_{n}"));
    let ids = swapped.into_iter().chain([part.to_string()]);
    ids.chain(numbered).find(free).unwrap_or_default()
}

/// The words that tell the two sides apart, in English and German, and the
/// short ones for the corners of a car.
const SIDES: [(&str, &str); 8] = [
    ("left", "right"),
    ("l", "r"),
    ("fl", "fr"),
    ("rl", "rr"),
    ("links", "rechts"),
    ("linke", "rechte"),
    ("linker", "rechter"),
    ("linkes", "rechtes"),
];

/// `name` with left and right changed over, as `side_pod_right` for
/// `side_pod_left`. None for a name that says no side.
pub fn other_side(name: &str) -> Option<String> {
    let mut found = false;
    let mut swap = |word: &str| -> String {
        let lower = word.to_lowercase();
        let other = SIDES.iter().find_map(|(left, right)| {
            (lower == *left)
                .then_some(right)
                .or_else(|| (lower == *right).then_some(left))
        });
        let Some(other) = other else {
            return word.to_string();
        };
        found = true;
        if word == lower {
            return other.to_string();
        }
        if word == word.to_uppercase() {
            return other.to_uppercase();
        }
        let mut letters = other.chars();
        let first = letters.next().map(|c| c.to_ascii_uppercase());
        first.into_iter().chain(letters).collect()
    };
    let mut out = String::new();
    let mut word = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        out.push_str(&swap(&word));
        out.push(c);
        word.clear();
    }
    out.push_str(&swap(&word));
    found.then_some(out)
}

/// What the image is called when nobody says: what the user calls the
/// original, for the other side. None when the original has no name of its own,
/// or one that says no side: the id says it then.
fn named(model: &ProjectState, of: &str) -> Option<String> {
    other_side(&display::given(model.part(of)?)?)
}

/// How the image of `source` lies on the plate: as its original does, mirrored
/// in `plane`. None as modeled.
fn laid(source: &Value, plane: BasePlane) -> Option<Orientation> {
    let mut lies = orientation::in_graph(source).unwrap_or_default();
    if lies.face.is_none() {
        let up = lies.up.unwrap_or_default();
        let up = match (plane, up) {
            (BasePlane::Yz, Up::PlusX) => Up::MinusX,
            (BasePlane::Yz, Up::MinusX) => Up::PlusX,
            (BasePlane::Xz, Up::PlusY) => Up::MinusY,
            (BasePlane::Xz, Up::MinusY) => Up::PlusY,
            (BasePlane::Xy, Up::PlusZ) => Up::MinusZ,
            (BasePlane::Xy, Up::MinusZ) => Up::PlusZ,
            (_, up) => up,
        };
        lies.up = (up != Up::PlusZ).then_some(up);
    }
    (lies != Orientation::default()).then_some(lies)
}

/// What is the same on both sides of a pair and should not be, as far as the
/// change from `before` to `after` brings it: a text of the original that the
/// image `part` says too, and a bought component whose mounting holes the image
/// has elsewhere. Nothing for a part that follows no other one.
///
/// The gate asks this of every change, since the image also gets what the
/// original gets later.
pub(crate) fn same_on_both_now(
    before: &ProjectState,
    after: &ProjectState,
    part: &str,
) -> Vec<Warning> {
    let now = same_on_both(after, part);
    if now.is_empty() {
        return now;
    }
    let was = same_on_both(before, part);
    now.into_iter().filter(|one| !was.contains(one)).collect()
}

fn same_on_both(model: &ProjectState, part: &str) -> Vec<Warning> {
    let Some((graph, link)) = model
        .part(part)
        .and_then(|graph| Some((graph, Mirrored::read(graph)?)))
    else {
        return Vec::new();
    };
    let of = &link.of;
    let same = texts_in(graph).filter(|(id, _)| !link.texts.contains_key(*id));
    let mut warnings: Vec<Warning> = same
        .map(|(id, text)| {
            Warning::new("TEXT_NOT_MIRRORED")
                .in_part(part)
                .at_feature(id)
                .saying(format!(
                    "{id} says {text:?} on {of} and on {part}: a text is never mirrored; give what \
                     it says on {part} in the texts of mirror_part"
                ))
        })
        .collect();
    let mounted = mounted_in(graph);
    if mounted.is_empty() {
        return warnings;
    }
    let off = components_in(model, part).into_iter();
    let off = off.filter(|(id, spec)| {
        mounted.contains(id.as_str()) && spec.in_image() == InImage::OffItsHoles
    });
    warnings.extend(off.map(|(id, _)| {
        Warning::new("COMPONENT_NOT_MIRRORED")
            .in_part(part)
            .at_feature(&id)
            .saying(format!(
                "{id} does not fit the holes {part} has for it: the holes are mirrored, a bought \
                 component is not, and its own are not alike on both sides; let {part} go its own \
                 way with mirror_part and mount {id} there anew"
            ))
    }));
    warnings
}

/// The components of a part that holes in it are drilled for.
fn mounted_in(graph: &Value) -> BTreeSet<&str> {
    let features = graph["features"].as_array().into_iter().flatten();
    features
        .filter(|f| f["suppressed"] != true)
        .filter_map(|f| f["at"]["component"].as_str())
        .collect()
}

/// The joints that move the original alone, when its image is `new`.
fn warnings(after: &ProjectState, part: &str, of: &str, new: bool) -> Vec<Warning> {
    let mut warnings = Vec::new();
    let of_it = |place: &str| after.placement(place).is_some_and(|at| at.part == of);
    let joints = joints_that(after, |joint| {
        of_it(&joint.moves) || joint.on.as_deref().is_some_and(of_it)
    });
    if new && !joints.is_empty() {
        warnings.push(
            Warning::new("JOINTS_NOT_MIRRORED")
                .in_part(part)
                .at_reference(joints.join(", "))
                .saying(format!(
                    "{} {} {of} alone: {part} gets moving joints of its own with set_moving_joint",
                    joints.join(", "),
                    if joints.len() == 1 { "moves" } else { "move" },
                )),
        );
    }
    warnings
}

/// What the call comes to, once the core has applied it in `after`.
fn outcome(
    after: &ProjectState,
    change: ChangeSet,
    part: &str,
    pinned_down: Vec<String>,
    warnings: Vec<Warning>,
) -> Outcome {
    let graph = after.part(part);
    let link = graph.and_then(Mirrored::read);
    let places = after.placements().filter(|(_, at)| at.part == part);
    let texts = graph.into_iter().flat_map(texts_in);
    let mut outcome = Outcome::measured(&MirrorMeasure {
        part: part.to_string(),
        plane: link.as_ref().map(|link| match link.plane {
            BasePlane::Xy => types::BasePlane::Xy,
            BasePlane::Xz => types::BasePlane::Xz,
            BasePlane::Yz => types::BasePlane::Yz,
        }),
        follows: link.map(|link| link.of),
        places: places.map(|(id, _)| id.to_string()).collect(),
        texts: texts
            .map(|(id, text)| (id.to_string(), text.to_string()))
            .collect(),
        pinned_down,
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = vec![part.to_string()];
    outcome.warnings = warnings;
    outcome
}

/// `mirror_part@1` without `of`: the part keeps the features it has, and
/// follows no other one from now on. Its place still mirrors the other one's.
fn go_its_own_way(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &MirrorPartInput,
) -> Result<Outcome, ToolError> {
    let part = input.part.as_str();
    let graph = model
        .part(part)
        .ok_or_else(|| invalid("part", format!("there is no part {part:?}")))?;
    if !follows(model, part) {
        return Err(invalid(
            "of",
            format!(
                "{part} follows no other part; to make the mirror image of one, name that one in of"
            ),
        ));
    }
    let mut own = mirrored::set_free(graph);
    let pinned_down = pin_down(gate, model, part, &mut own)?;
    // It was made for what its original is made for, and stays so (F-503).
    let target = model.target_of(part);
    if model.own_target(part).is_none() && target != model.default_target() {
        own["target"] = json!(target);
    }
    if model.is_bought(part) {
        own["bought"] = json!(true);
    }
    if model.prints_with_supports(part) {
        own["supports"] = json!(true);
    }
    let mut change = ChangeSet::default().set_part(part, own);
    if let Some(intent) = &input.intent {
        change = change.add_intent(
            &edit_record(model, part, IMAGE),
            record(Some(part), intent.as_str(), ctx),
        );
    }
    let mut after = model.clone();
    after
        .apply(&change)
        .map_err(crate::core_executor::from_core)?;
    Ok(outcome(&after, change, part, pinned_down, Vec::new()))
}

/// Gives each feature of `own` that has its points from an interface or from a
/// component beside the original the points themselves, as numbers in the frame
/// of its face, and names these features. The image has them where the original
/// does, and the interface lies on the original's side.
fn pin_down(
    gate: &mut Gate,
    model: &ProjectState,
    part: &str,
    own: &mut Value,
) -> Result<Vec<String>, ToolError> {
    let elsewhere = |feature: &Value| {
        ["interface", "placed"]
            .into_iter()
            .find_map(|key| feature["at"][key].as_str().map(str::to_string))
    };
    let features = own["features"].as_array_mut().into_iter().flatten();
    let mut found = Vec::new();
    let mut built = None;
    for feature in features {
        let id = feature["id"].as_str().unwrap_or_default().to_string();
        let stops = |other: &str, message: String| {
            let mut err = invalid("part", message).in_part(part).at_feature(&id);
            err.why = Some(Why::LiesWith {
                other: other.to_string(),
            });
            err
        };
        // Its sides are named after the interface's, which are the other way
        // round on some faces.
        let outline = feature["entities"].as_array().into_iter().flatten();
        let outline = outline.filter_map(|one| one["outline"]["interface"].as_str());
        if let Some(name) = outline.into_iter().next() {
            return Err(stops(
                name,
                format!(
                    "sketch {id} draws the outline of the interface {name:?}, which lies on the other \
                 side: draw it with shapes of its own in the original first"
                ),
            ));
        }
        let Some(name) = elsewhere(feature) else {
            continue;
        };
        // Each of its places points its own way, which no list of points says,
        // and a catch is cut into the wall beside its face.
        if ["snap_fit", "dovetail", "split_joint"]
            .contains(&feature["type"].as_str().unwrap_or_default())
        {
            return Err(stops(
                &name,
                format!(
                    "{id} is a side of the interface {name:?}, which lies on the other side, and only \
                 an interface points each of its places: make one for this side, or take {id} out \
                 of the original first"
                ),
            ));
        }
        if feature["suppressed"] == true {
            return Err(stops(
                &name,
                format!(
                    "{id} is switched off, and its points come from {name:?}, which lies on the other \
                 side: switch it on in the original, or delete it there, first"
                ),
            ));
        }
        if built.is_none() {
            let values = model.params().evaluate();
            let request = acw_core::rebuild::part_build(model, part, &values)
                .map_err(crate::core_executor::from_core)?;
            built = request.zip(gate.rebuilt(model, part)?);
        }
        let points = built.as_ref().and_then(|(build, rebuilt)| {
            let sent = build.request["features"].as_array()?;
            points_on_its_face(sent.iter().find(|one| one["id"] == *id)?, rebuilt)
        });
        let points = points.ok_or_else(|| {
            stops(&name, format!(
                "where the points of {id} lie on its face is not known; give it points of its own \
                 in the original first"
            ))
        })?;
        feature["at"] = json!(points);
        found.push(id);
    }
    Ok(found)
}

/// The points of `sent`, a feature as the worker gets it, in the frame of its
/// face (Appendix B, 4.2). `rebuilt` says which way the face looks.
fn points_on_its_face(sent: &Value, rebuilt: &Value) -> Option<Vec<Value>> {
    let vector = |value: &Value| -> Option<[f64; 3]> { serde_json::from_value(value.clone()).ok() };
    let face = sent["on"]["face"].as_str()?;
    let seen = rebuilt["references"].as_array()?.iter();
    let mut seen = seen.filter(|one| one["feature"] == sent["id"] && one["reference"] == face);
    let normal = vector(&seen.next()?["facing"])?;
    // The first axis is the part's X laid into the face, or its Y in a face
    // that looks along X.
    let laid = |axis: usize| -> Option<[f64; 3]> {
        let unit: [f64; 3] = std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        let flat: [f64; 3] = std::array::from_fn(|i| unit[i] - normal[axis] * normal[i]);
        let length = dot(flat, flat).sqrt();
        (length >= 1e-9).then(|| flat.map(|c| c / length))
    };
    let x = laid(0).or_else(|| laid(1))?;
    let y = cross(normal, x);
    let seat = &sent["seat"];
    let (origin, along) = (vector(&seat["origin_mm"])?, vector(&seat["x"])?);
    let aside = cross(vector(&seat["normal"])?, along);
    let points = sent["points"].as_array()?.iter().map(|point| {
        let [u, v]: [f64; 2] = serde_json::from_value(point["at_mm"].clone()).ok()?;
        let at: [f64; 3] = std::array::from_fn(|i| origin[i] + u * along[i] + v * aside[i]);
        let at = [x, y].map(|axis| format!("{} mm", nanometre(dot(at, axis))));
        Some(json!({ "id": point["id"], "at": at }))
    });
    points.collect()
}

/// `mm` without the noise of the arithmetic, and without a minus zero.
fn nanometre(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e6 + 0.0
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_changes_sides() {
        for (left, right) in [
            ("side_pod_left", "side_pod_right"),
            ("wheel_fl", "wheel_fr"),
            ("Left side pod", "Right side pod"),
            ("L bracket", "R bracket"),
            ("Seitenkasten links", "Seitenkasten rechts"),
            ("RL upright", "RR upright"),
        ] {
            assert_eq!(other_side(left).as_deref(), Some(right));
            assert_eq!(other_side(right).as_deref(), Some(left));
        }
        for none in ["wing", "leftover_plate", "bracket_2", ""] {
            assert_eq!(other_side(none), None, "{none}");
        }
    }

    #[test]
    fn the_nearest_plane_turns_with_the_part() {
        let upright = Pose::AS_MODELED;
        assert_eq!(nearest(Some(&upright), [0.0, 1.0, 0.0]), BasePlane::Xz);
        assert_eq!(nearest(None, [1.0, 0.0, 0.0]), BasePlane::Yz);
        // Its X looks along the project's Y.
        let turned = Pose {
            rotation: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            move_mm: [5.0, 60.0, 0.0],
        };
        assert_eq!(nearest(Some(&turned), [0.0, 1.0, 0.0]), BasePlane::Yz);
        assert_eq!(nearest(Some(&turned), [0.0, 0.0, -1.0]), BasePlane::Xy);
    }

    #[test]
    fn it_lies_as_its_original_does() {
        let up = |up: &str| json!({ "orientation": { "up": up } });
        let lies = |graph: &Value, plane| laid(graph, plane).and_then(|lies| lies.up);
        assert_eq!(lies(&up("+Y"), BasePlane::Xz), Some(Up::MinusY));
        assert_eq!(lies(&up("+Y"), BasePlane::Yz), Some(Up::PlusY));
        assert_eq!(lies(&json!({}), BasePlane::Xz), None);
        // Mirrored top to bottom, it would stand on its head.
        assert_eq!(lies(&json!({}), BasePlane::Xy), Some(Up::MinusZ));
        assert_eq!(lies(&up("-Z"), BasePlane::Xy), None);
        let face = json!({ "orientation": { "face": "slab.start" } });
        let lies = laid(&face, BasePlane::Xy).unwrap();
        assert_eq!((lies.face.as_deref(), lies.up), (Some("slab.start"), None));
    }
}
