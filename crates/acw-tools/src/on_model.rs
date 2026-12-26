//! The sizes the view writes on the model beside what the user picked, for
//! a click to change them there (ACW-151; F-107, F-109).
//!
//! What each size is and the faces it acts at come from
//! [`acw_core::resized`], which reads them from the rebuild request. This
//! module says how a hand changes one: the field of the feature's inputs
//! that holds it, as `set_feature@1` takes it, and how far a flat face moves
//! for each millimetre of it, so that the window can follow a drag without
//! knowing what the feature is (AD-04). A size that the rules engine worked
//! out, such as the hole of a heat insert, has no field: the window shows it
//! locked, and `explain_value@1` says why it is what it is (F-208).

use acw_core::names::{FaceName, Role, Tail};
use acw_core::params::Evaluation;
use acw_core::resized::{Resized, SizedPart, Unit};
use acw_core::{Dimension, ProjectState};
use serde::Serialize;
use serde_json::Value;

use crate::edit::{field_at, to_input};
use crate::sketch::{is_hole, shape_of};

/// How many sizes stand beside a picked feature at most: more would cover
/// the model. A click on a side of a sketch shows that shape's alone.
const SHOWN: usize = 8;

/// How far the number a feature is built with may lie from the one its field
/// gives and still be that number (mm or degrees).
const SAME: f64 = 1e-6;

/// One size of the model as it is saved.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelSize {
    /// The feature that holds it: the picked one, or the sketch it is made
    /// from.
    pub feature: String,
    /// The size as the rebuild request names it, such as `distance_mm` or,
    /// for a shape of a sketch, `outline.width_mm`.
    pub name: String,
    pub value: f64,
    /// `mm` or `deg`.
    pub unit: &'static str,
    /// The names of the faces it acts at, the picked one first.
    pub faces: Vec<String>,
    /// Where the feature's inputs hold it, such as `distance_mm` or
    /// `entities[outline].rect.width_mm`. `None` for a size the rules engine
    /// worked out.
    pub field: Option<String>,
    /// How far such a face moves along its own outward normal when the size
    /// grows by 1 mm, below zero when it moves into the material's side it
    /// looks away from, as the floor of a hole does. `None` where the size
    /// moves no flat face, or not straight.
    pub moves: Option<f64>,
}

/// The sizes of what `reference` names in `part`, as the selection holds it:
/// a feature, a face, or an edge by its two faces. A face stands for the
/// feature that made it, and a copy's face for the pattern or the mirror
/// too. An edge stands for the later one of the two, so the rim of a hole
/// for the hole. `names` are the names of the part's faces in view.
///
/// A feature made of a sketch comes with the sizes of its shapes. None for a
/// part the core refuses to build, and for a feature it leaves out.
pub fn sizes_at<'n>(
    state: &ProjectState,
    part: &str,
    values: &Evaluation,
    reference: &Value,
    names: impl Iterator<Item = &'n str> + Clone,
) -> Vec<ModelSize> {
    let Some(sized) = SizedPart::of(state, part, values) else {
        return Vec::new();
    };
    let Some(pick) = Pick::of(reference, &sized) else {
        return Vec::new();
    };
    let worked = acw_core::explain::drawn(state, part, values).unwrap_or_default();
    let written = |id: &str| -> Option<&Value> {
        let features = state.part(part)?.get("features")?.as_array()?;
        features.iter().find(|f| f["id"].as_str() == Some(id))
    };
    let mut shown: Vec<ModelSize> = Vec::new();
    for id in &pick.features {
        for size in pick.sizes(id, &sized) {
            let Some(graph) = written(&size.feature) else {
                continue;
            };
            let field = field_of(graph, &size, values);
            let by_rule = || {
                let of = worked.iter().find(|drawn| drawn.feature == size.feature);
                of.is_some_and(|drawn| drawn.numbers.iter().any(|n| n.name == size.size))
            };
            if field.is_none() && !by_rule() {
                continue;
            }
            // Where a sketch has several users, those of the picked one.
            let own = names.clone().filter(|name| {
                let made = FaceName::parse(name).is_ok_and(|name| name.feature == *id);
                made || *id == size.feature
            });
            let faces = pick.first(size.faces(own));
            let first = faces.first().and_then(|name| FaceName::parse(name).ok());
            let moves = match (&field, first) {
                (Some(_), Some(face)) => moves(&sized, &size, inner(&face)),
                _ => None,
            };
            shown.push(ModelSize {
                feature: size.feature,
                name: size.size,
                value: size.now,
                unit: match size.unit {
                    Unit::Mm => "mm",
                    Unit::Deg => "deg",
                },
                faces,
                field,
                moves,
            });
        }
    }
    shown.truncate(SHOWN);
    shown
}

/// What the user picked: features, and the face that stands for them.
struct Pick {
    /// The feature whose own face it is comes before what copied it.
    features: Vec<String>,
    face: Option<FaceName>,
}

impl Pick {
    fn of(reference: &Value, part: &SizedPart) -> Option<Self> {
        if let Some(id) = reference["feature"].as_str() {
            return Some(Self {
                features: vec![id.to_string()],
                face: None,
            });
        }
        let face = if let Some(name) = reference["face"].as_str() {
            FaceName::parse(name).ok()?
        } else {
            let sides = reference["edge"].as_array()?;
            let [a, b] = sides.as_slice() else {
                return None;
            };
            let [a, b] = [a, b].map(|name| FaceName::parse(name.as_str()?).ok());
            let (a, b) = (a?, b?);
            if part.later(&a.feature, &b.feature)? == b.feature {
                b
            } else {
                a
            }
        };
        let mut features = Vec::new();
        let mut name = &face;
        loop {
            features.insert(0, name.feature.clone());
            match &name.tail {
                Tail::Copy(original) => name = original,
                Tail::Role(_) => break,
            }
        }
        Some(Self {
            features,
            face: Some(face),
        })
    }

    /// The sizes of feature `id`, with those of the shapes it is made of.
    fn sizes(&self, id: &str, part: &SizedPart) -> Vec<Resized> {
        let mut sizes = part.sizes(id);
        let profiles = part.profiles(id);
        // The end of a loft is its last profile, everything else the first.
        let role = self.face.as_ref().map(|face| match &inner(face).tail {
            Tail::Role(role) if inner(face).feature == id => Some(role),
            _ => None,
        });
        let role = role.flatten();
        let shape = match role {
            Some(Role::Side(curve)) => Some(shape_of(curve)),
            _ => None,
        };
        for (i, sketch) in profiles.iter().enumerate() {
            let (first, last) = (i == 0, i + 1 == profiles.len());
            let meant = match role {
                Some(Role::End) => last,
                Some(_) => first,
                None => true,
            };
            if !meant {
                continue;
            }
            sizes.extend(part.sizes(sketch).into_iter().filter(|size| {
                match size.size.split_once('.') {
                    // How far a profile's plane stands off is the height of a
                    // loft, and for any other feature where it stands.
                    Some(("on", _)) => !first,
                    Some((curve, _)) => shape.is_none_or(|shape| shape == curve),
                    None => false,
                }
            }));
        }
        sizes
    }

    /// `faces` with the one the user picked first, also as a copy of one.
    fn first(&self, faces: Vec<&str>) -> Vec<String> {
        let mut faces: Vec<String> = faces.into_iter().map(str::to_string).collect();
        // The pieces of a split face share its name.
        let mut seen = Vec::new();
        faces.retain(|face| {
            !seen.contains(face) && {
                seen.push(face.clone());
                true
            }
        });
        if let Some(picked) = &self.face
            && let own = inner(picked).to_string()
            && let Some(at) = faces.iter().position(|face| *face == own)
        {
            faces.remove(at);
            faces.insert(0, picked.to_string());
        }
        faces
    }
}

/// The face as the feature that made it names it: a copy's without the
/// pattern or the mirror in front.
fn inner(name: &FaceName) -> &FaceName {
    match &name.tail {
        Tail::Copy(original) => inner(original),
        Tail::Role(_) => name,
    }
}

/// Where the inputs of `graph`, a feature of the graph, hold `size`. `None`
/// when no input does, or when the part is built with another number than the
/// input's: a pin's hole is wider than the pin, and a corrected hole than it
/// was drawn. A joint between two pieces has its sizes in both, so neither
/// is changed alone (F-507).
fn field_of(graph: &Value, size: &Resized, values: &Evaluation) -> Option<String> {
    let kind = graph["type"].as_str()?;
    let path = match kind {
        "split_joint" => return None,
        "sketch" => match size.size.split_once('.')? {
            ("on", _) => size.size.clone(),
            (curve, name) => {
                let entities = graph["entities"].as_array()?;
                let entity = entities.iter().find(|e| e["id"].as_str() == Some(curve))?;
                let shape = entity.as_object()?.keys().find(|key| *key != "id")?;
                format!("entities[{curve}].{shape}.{name}")
            }
        },
        // The tables name the rest of a bought part's sizes.
        "standard_part" => size.size.strip_prefix("nominal.")?.to_string(),
        _ => size.size.clone(),
    };
    let input = to_input(graph);
    let held = field_at(&input, &path)?;
    let dimension = match size.unit {
        Unit::Mm => Dimension::LENGTH,
        Unit::Deg => Dimension::ANGLE,
    };
    let number = held.as_f64().or_else(|| {
        let source = held.get("expr")?.as_str()?;
        values.resolve(source, dimension).ok()
    })?;
    ((number - size.now).abs() < SAME).then_some(path)
}

/// How far `face` moves along its outward normal for each millimetre `size`
/// grows. A face of a cut or a hole looks into it, so it moves the other way
/// than the same face of a body does.
fn moves(part: &SizedPart, size: &Resized, face: &FaceName) -> Option<f64> {
    let request = part.request(&face.feature)?;
    let Tail::Role(role) = &face.tail else {
        return None;
    };
    let kind = request["type"].as_str()?;
    if size.feature == face.feature {
        return match (kind, size.size.as_str(), role) {
            ("extrude", "distance_mm", Role::Start | Role::End) => {
                let way = if request["operation"] == "cut" {
                    -1.0
                } else {
                    1.0
                };
                match (request["direction"].as_str(), role) {
                    (Some("symmetric"), _) => Some(way / 2.0),
                    (_, Role::End) => Some(way),
                    _ => None,
                }
            }
            ("hole", "depth_mm", Role::Floor | Role::Seat) => Some(-1.0),
            ("pin" | "alignment_pin", "length_mm", Role::Top) => Some(1.0),
            ("pin" | "alignment_pin", "length_mm", Role::Floor) => Some(-1.0),
            ("dovetail" | "text", "depth_mm", Role::Top) => Some(1.0),
            ("dovetail" | "text", "depth_mm", Role::Floor) => Some(-1.0),
            // An outward wall grows round the shape: its inside stays.
            ("shell", "thickness_mm", Role::Inner(_)) if request["direction"] != "outward" => {
                Some(1.0)
            }
            _ => None,
        };
    }
    // A shape grows round its middle, so each of two sides takes half.
    let Role::Side(curve) = role else {
        return None;
    };
    let (shape, side) = curve.split_once('.')?;
    let (of, name) = size.size.split_once('.')?;
    let flat = matches!(
        (name, side),
        ("length_mm", "east") | ("width_mm", "north") | ("across_flats_mm", "s1")
    );
    if kind != "extrude" || of != shape || !flat {
        return None;
    }
    let hollow = is_hole(part.request(&size.feature)?, curve)?;
    let cut = request["operation"] == "cut";
    Some(if hollow == cut { 0.5 } else { -0.5 })
}
