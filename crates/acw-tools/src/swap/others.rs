//! What a component can be swapped for (F-405): the others of its kind, each
//! with what it has otherwise. The window shows them, and the assistant reads
//! the same specs with `find_components`.

use acw_core::ProjectState;
use acw_rules::component::{Category, Component, Price};
use serde::Serialize;
use serde_json::Value;

use super::feature;
use crate::component;
use crate::error::ToolError;

/// The groups of a spec that say what a component is like for the part that
/// holds it, its weight and its price, by their names in the library's file
/// (F-401). In the order a mount asks for them.
const GROUPS: [&str; 13] = [
    "envelope", "span", "eyes", "rod", "mount", "shaft", "bearings", "boss", "flange", "bore",
    "hex", "rim", "mass",
];
/// The price has no size, and the user's own counts before the library's.
const PRICE: &str = "price";

/// The component a feature places, and what may take its place.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Others {
    /// The one that is there, with the sizes the project keeps of it.
    pub was: Kind,
    /// The others of its kind in the library: the ones with the same holes
    /// first, then those nearest to it in size.
    pub others: Vec<Other>,
}

/// A component as the list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Kind {
    pub id: String,
    pub spec: Component,
    /// For one piece: what the user noted for it in this project, else what
    /// the library has.
    pub price: Option<Price>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Other {
    #[serde(flatten)]
    pub kind: Kind,
    /// What it has otherwise, by the names of the groups in its spec, and
    /// `price`.
    pub differs: Vec<&'static str>,
}

/// What the component that `id` of `part` places can be swapped for.
pub fn others(
    state: &ProjectState,
    part: &str,
    id: &str,
    library: &[Component],
) -> Result<Others, ToolError> {
    let placed = feature(state, part, id).filter(|feature| feature["type"] == "component");
    let Some(of) = placed.and_then(|feature| feature["component"].as_str()) else {
        return Err(
            ToolError::invalid("id", format!("{id} of {part} places no component")).in_part(part),
        );
    };
    let spec = component::pinned(state, of)?.ok_or_else(|| {
        ToolError::invalid("id", format!("the project holds no sizes of {of:?}")).in_part(part)
    })?;
    let was = Kind {
        id: of.to_string(),
        price: crate::shopping::price_of(state, &spec),
        spec,
    };
    let kind = kind_of(was.spec.category);
    let mut others: Vec<Other> = library
        .iter()
        .filter(|other| other.id != was.id && kind_of(other.category) == kind)
        .map(|other| {
            let kind = Kind {
                id: other.id.clone(),
                spec: other.clone(),
                price: crate::shopping::price_of(state, other),
            };
            let differs = differs(&was, &kind);
            Other { kind, differs }
        })
        .collect();
    others.sort_by(|a, b| {
        let off = |other: &Other| {
            let holes = ["mount", "eyes"].iter().any(|g| other.differs.contains(g));
            (holes, far(&was.spec, &other.kind.spec))
        };
        let ((one, near), (another, far)) = (off(a), off(b));
        one.cmp(&another)
            .then(near.total_cmp(&far))
            .then_with(|| a.kind.id.cmp(&b.kind.id))
    });
    Ok(Others { was, others })
}

/// Components that do the same: a brushed motor and a brushless one both turn
/// a pinion.
fn kind_of(category: Category) -> Category {
    match category {
        Category::MotorBrushed => Category::MotorBrushless,
        other => other,
    }
}

/// The groups in which two components are not the same. Who says a size, and
/// whether somebody measured it, is no difference.
fn differs(was: &Kind, is: &Kind) -> Vec<&'static str> {
    let specs = [was, is].map(|kind| serde_json::to_value(&kind.spec).unwrap_or_default());
    let group = |spec: &Value, name: &str| {
        let mut group = spec[name].clone();
        if let Some(fields) = group.as_object_mut() {
            fields.remove("cite");
            fields.remove("measured");
        }
        let unknown = spec["unknown"].as_array().into_iter().flatten();
        (group, unknown.into_iter().any(|one| one == name))
    };
    let mut differs: Vec<&'static str> = GROUPS
        .into_iter()
        .filter(|name| group(&specs[0], name) != group(&specs[1], name))
        .collect();
    if was.price != is.price {
        differs.push(PRICE);
    }
    differs
}

/// How far the bodies of two components are apart in size (mm): the edges of
/// the boxes round them, one by one.
fn far(was: &Component, is: &Component) -> f64 {
    let [was, is] = [was, is].map(|spec| {
        let [length, width] = spec.envelope.across_mm();
        [length, width, spec.envelope.tall_mm()]
    });
    was.into_iter()
        .zip(is)
        .map(|(was, is)| (was - is).abs())
        .sum()
}
