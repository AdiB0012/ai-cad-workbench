//! Outlines of the user's SVG and DXF files in sketches (F-701; Appendix B,
//! "Drawings"; architecture, "Outlines from drawings"): `add_drawing@1`, and
//! what the rest of the tool layer needs to know of such a sketch.
//!
//! - **The outlines are the file's.** The worker reads them and the sketch
//!   keeps them. A tool moves, turns and sizes them, but none writes one, so a
//!   model can neither make up a drawing nor change its shape.
//! - **They reach no model.** A drawing has thousands of numbers that say
//!   nothing to it, so an input shows where the drawing lies and how wide it
//!   is, and a list of names gives its curves as one entry.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::{Dimension, ProjectState, drawing};
use serde_json::{Value, json};

use crate::add::added;
use crate::envelope::Outcome;
use crate::error::{ErrorCode, ToolError};
use crate::geometry::Gate;
use crate::policy::Context;
use crate::tools::add_drawing::{AddDrawingInput, DrawingMeasure};

/// The one entity of the sketch that `add_drawing` writes. Its curves name
/// faces: `engraving.side[outline.c12]`.
pub const ENTITY: &str = "outline";

/// The fields of a drawing in the graph that no tool's input has: how large
/// it is in the file, and its outlines.
pub(crate) const OWN: [&str; 2] = ["size", "loops"];

/// The most curves of one drawing that a list names one by one.
const NAMED: usize = 8;

/// `add_drawing@1`.
pub(crate) fn add(
    gate: &mut Gate,
    model: &ProjectState,
    ctx: &Context,
    input: &AddDrawingInput,
) -> Result<Outcome, ToolError> {
    if model.reference(&input.file).is_none() {
        return Err(ToolError::invalid(
            "file",
            "the project holds no such file; keep_reference brings one in",
        ));
    }
    let frame = input.frame.unwrap_or(true);
    let found = gate
        .outlines(&json!({ "file": input.file, "frame": frame }))
        .map_err(|mut err| {
            err.field.get_or_insert_with(|| "file".into());
            err
        })?;
    let (size, loops) = read(&found).ok_or_else(|| {
        ToolError::new(
            ErrorCode::WorkerCrashed,
            "the geometry worker's answer to the outlines of a file is unreadable",
        )
    })?;
    if loops.is_empty() {
        return Err(ToolError::invalid(
            "file",
            "the file holds no closed outline that a sketch can use",
        ));
    }

    let mut drawing = json!({
        "centre_mm": input.centre_mm.as_ref().map_or_else(|| json!([0, 0]), |at| json!(at)),
        "width_mm": input.width_mm,
        "size": size,
        "loops": loops,
    });
    if let Some(angle) = &input.angle_deg {
        drawing["angle_deg"] = json!(angle);
    }
    let mut fields = json!({
        "part": input.part,
        "id": input.id,
        "intent": input.intent,
        "on": input.on,
        "entities": [{ "id": ENTITY, "drawing": drawing }],
        "drawn_over": input.file,
    });
    if let Some(body) = &input.body {
        fields["body"] = json!(body);
    }
    let added = added("sketch", &fields, ctx, model)?;

    let width = crate::edit::to_graph("width_mm", &fields["entities"][0]["drawing"]["width_mm"]);
    let width = model
        .params()
        .evaluate()
        .resolve(width.as_str().unwrap_or_default(), Dimension::LENGTH)
        .map_err(|e| ToolError::invalid("width_mm", e.to_string()))?;
    let left_out = found["left_out"].as_object().into_iter().flatten();
    let mut outcome = Outcome::measured(&DrawingMeasure {
        size_mm: [width, width * size[1] / size[0]].map(crate::body::hundredth),
        outline_count: loops.len(),
        curve_count: drawing::count(&loops),
        left_out_count: left_out.filter_map(|(_, count)| count.as_u64()).sum(),
    });
    outcome.change = serde_json::to_value(&added.change).ok();
    outcome.affected = vec![input.part.as_str().to_owned()];
    Ok(outcome)
}

/// How large the outlines are in the file, and each as text.
fn read(found: &Value) -> Option<([f64; 2], Vec<String>)> {
    let size = found["size"].as_array()?;
    let size = [size.first()?.as_f64()?, size.get(1)?.as_f64()?];
    let loops = found["loops"].as_array()?.iter();
    let loops: Option<_> = loops.map(|l| l.as_str().map(str::to_owned)).collect();
    Some((size, loops?))
}

/// The refusal of a drawing that no file of the user's stands behind.
pub(crate) fn not_yours(field: String) -> ToolError {
    ToolError::invalid(
        field,
        "only the user brings in a drawing, from an SVG or DXF file; one the sketch has can be \
         moved, turned and made wider by its id",
    )
}

/// Puts the outlines of each drawing in `entities` back, which an input does
/// not have: they are those of the entity with its id in `was`, the sketch as
/// it was. `field` names an entry of the call by its place.
pub(crate) fn keep(
    entities: &mut [Value],
    was: &[Value],
    field: impl Fn(usize) -> String,
) -> Result<(), ToolError> {
    for (i, entity) in entities.iter_mut().enumerate() {
        let id = entity["id"].clone();
        let Some(drawing) = entity.get_mut("drawing").and_then(Value::as_object_mut) else {
            continue;
        };
        let before = was.iter().find(|e| e["id"] == id);
        let before = before.and_then(|e| e.get("drawing"));
        let before = before.ok_or_else(|| not_yours(format!("{}.drawing", field(i))))?;
        for key in OWN {
            drawing.insert(key.into(), before[key].clone());
        }
    }
    Ok(())
}

/// What stands before the number of a drawing's curve in the name of a face
/// swept from it, and its place. None for any other face.
fn curve(name: &str) -> Option<(&str, usize)> {
    let side = name.strip_suffix(']')?;
    let place = drawing::place(&side[side.rfind('[')? + 1..])?;
    Some((&name[..side.rfind('.')? + 1], place))
}

/// Whether the face `name` is swept from a curve of a drawing.
pub(crate) fn is_curve(name: &str) -> bool {
    curve(name).is_some()
}

/// `names` with the curves of a drawing as one entry, such as
/// `engraving.side[outline.c1..c164]`, where there are more than a few. Where
/// some between the first and the last are not among them, it says how many
/// are: `engraving.side[outline.c3..c90] (14 of them)`.
pub fn runs(names: Vec<String>) -> Vec<String> {
    // How many curves of each drawing there are, the first and the last.
    let mut runs: BTreeMap<String, (usize, [usize; 2])> = BTreeMap::new();
    for (before, at) in names.iter().filter_map(|name| curve(name)) {
        let (count, [first, last]) = runs.entry(before.to_owned()).or_insert((0, [at; 2]));
        (*count, *first, *last) = (*count + 1, at.min(*first), at.max(*last));
    }
    runs.retain(|_, (count, _)| *count > NAMED);
    let mut told = BTreeSet::new();
    let entry = |name: String| {
        let run = curve(&name).and_then(|(before, _)| runs.get_key_value(before));
        let Some((before, &(count, [first, last]))) = run else {
            return Some(name);
        };
        let some = match count {
            all if all == last - first + 1 => String::new(),
            some => format!(" ({some} of them)"),
        };
        let [first, last] = [first, last].map(drawing::name);
        told.insert(before)
            .then(|| format!("{before}{first}..{last}]{some}"))
    };
    names.into_iter().filter_map(entry).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_of_a_drawing_are_one_entry_of_a_list() {
        let curves = |of: &str, n: usize| -> Vec<String> {
            (1..=n).map(|i| format!("{of}.side[logo.c{i}]")).collect()
        };
        let mut names = vec!["a.end".to_owned()];
        names.extend(curves("a", 12));
        names.extend(curves("b", 8));
        names.extend((1..=20).map(|i| format!("a.side[p.s{i}]")));
        names.push("row[2]/a.side[logo.c3]".into());
        let short = runs(names.clone());
        assert_eq!(short[..2], ["a.end", "a.side[logo.c1..c12]"]);
        // A few are worth their names, and so are the sides of a polygon.
        assert_eq!(short[2..10], curves("b", 8));
        assert_eq!(short.len(), 2 + 8 + 20 + 1);
        assert_eq!(short.last(), names.last());
        // A check that finds every second one does not name the others.
        let second = curves("a", 40).into_iter().step_by(2).collect();
        assert_eq!(runs(second), ["a.side[logo.c1..c39] (20 of them)"]);
    }

    #[test]
    fn only_a_drawing_the_sketch_has_can_be_written() {
        let was = [json!({ "id": "logo", "drawing": {
            "centre": ["0 mm", "0 mm"], "width": "10 mm", "size": [4.0, 2.0], "loops": ["O 0 0 2"] } })];
        let wider = |id: &str| json!({ "id": id, "drawing": { "centre": ["0 mm", "0 mm"], "width": "20 mm" } });
        let mut now = [json!({ "id": "a", "circle": {} }), wider("logo")];
        keep(&mut now, &was, |i| format!("entities[{i}]")).unwrap();
        assert_eq!(now[1]["drawing"]["loops"], json!(["O 0 0 2"]));
        assert_eq!(now[1]["drawing"]["size"], json!([4.0, 2.0]));
        assert_eq!(now[1]["drawing"]["width"], "20 mm");
        let err = keep(&mut [wider("other")], &was, |i| format!("upsert[{i}]")).unwrap_err();
        assert_eq!(err.field.as_deref(), Some("upsert[0].drawing"));
    }
}
