//! What a test piece tries: a hole, a seat or a joint of a part, and the
//! other side of the joint (F-513; architecture, "Test pieces").
//!
//! A test piece is a block cut out of the part round one feature, as it will
//! print there. For a joint it needs both sides, which are features of two
//! parts, and the project says which two belong together only where they
//! meet at an interface. The other side is found:
//!
//! - **By its name**, where `add_joint` made both. The features of one joint
//!   begin with the joint's id, and end in the words of [`ENDS`]. An id never
//!   changes (D-03).
//! - **By the interface** the pins of both sides stand at (F-118).
//! - **By its size** otherwise: the same type of feature with the opposite
//!   end, drawn from the same width and depth. There may be several, such as
//!   four rails alike, so the user can pick another.
//!
//! A joint that a loose pin or a bow-tie key holds has two sides alike, and
//! the pin or the key is a part of its own, which goes onto the plate whole.

use acw_rules::joint::{DOVETAIL_WIDTH_PER_DEPTH, DovetailEnd, PinEnd};
use acw_rules::test_piece::{self, Cut};
use serde_json::{Value, json};

use crate::gist::Graph;
use crate::graph::{CrossPartRef, Feature, HoleAt, SnapEnd, SplitEnd};
use crate::params::Evaluation;
use crate::state::ProjectState;

/// One side of a joint, or a hole or a seat alone: a feature of a part.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Side {
    pub part: String,
    pub feature: String,
}

impl Side {
    pub fn new(part: &str, feature: &str) -> Self {
        Self {
            part: part.to_string(),
            feature: feature.to_string(),
        }
    }
}

/// How `add_joint` ends the ids of a joint's two sides, the first piece's
/// first. A number may follow, one for each place.
const ENDS: [(&str, &str); 7] = [
    ("plug", "socket"),
    ("holes_a", "holes_b"),
    ("tail", "slot"),
    ("ridges", "grooves"),
    ("slot_a", "slot_b"),
    ("cones", "cone_holes"),
    ("head_lugs", "insert_lugs"),
];

/// Two sizes nearer than this are one, in mm: far below the 0.01 mm the app
/// shows.
const SAME_MM: f64 = 1e-6;

/// The other sides of the joint that `side` is one of, the likeliest first.
/// Empty for a hole that takes a bought part, and for a feature that is no
/// joint.
pub fn others(state: &ProjectState, values: &Evaluation, side: &Side) -> Vec<Side> {
    let graph = Graph::of(state, &side.part, values);
    let Some(this) = graph.feature(&side.feature) else {
        return Vec::new();
    };
    let named = other_name(&side.feature);
    let mut found = Vec::new();
    for part in state.part_ids() {
        let graph = Graph::of(state, part, values);
        for feature in graph.features.iter().flatten() {
            let id = feature.common().id;
            if feature.common().suppressed || (part == side.part && id == side.feature) {
                continue;
            }
            let by_name = named.as_deref() == Some(id) && alike(this, feature);
            let fits = goes_into(this, feature, values);
            if by_name || fits {
                let known = by_name || meet(this, feature);
                found.push((!known, part != side.part, Side::new(part, id)));
            }
        }
    }
    // What the project knows to belong together first. A joint within one
    // part is the exception: its bodies print together.
    found.sort_by_key(|(guessed, apart, _)| (*guessed, !*apart));
    found.into_iter().map(|(_, _, side)| side).collect()
}

/// The part that holds both sides of the joint of `side` together, where
/// `add_joint` made one: a loose pin, or a bow-tie key.
pub fn holder(state: &ProjectState, side: &Side) -> Option<String> {
    let (joint, end) = named(&side.feature)?;
    let word = match end {
        "holes_a" | "holes_b" => "pin",
        "slot_a" | "slot_b" => "key",
        _ => return None,
    };
    let part = format!("{joint}_{word}");
    state.part(&part).is_some().then_some(part)
}

/// The feature's id without the end `add_joint` gives it, and that end.
fn named(id: &str) -> Option<(&str, &'static str)> {
    let whole = id.trim_end_matches(|c: char| c.is_ascii_digit());
    let whole = whole.strip_suffix('_').unwrap_or(whole);
    ENDS.iter()
        .flat_map(|(a, b)| [*a, *b])
        .filter_map(|end| Some((whole.strip_suffix(end)?.strip_suffix('_')?, end)))
        // `x_slot_a` ends in no shorter word, but `a_cone_holes` might.
        .min_by_key(|(joint, _)| joint.len())
}

/// The id of the other side, for one that `add_joint` made.
fn other_name(id: &str) -> Option<String> {
    let (joint, end) = named(id)?;
    let (a, b) = ENDS.iter().find(|(a, b)| [*a, *b].contains(&end))?;
    let other = if *a == end { b } else { a };
    let number = id.get(joint.len() + 1 + end.len()..)?;
    Some(format!("{joint}_{other}{number}"))
}

/// Whether both are pins or their holes at one interface.
fn meet(a: &Feature, b: &Feature) -> bool {
    let interface = |feature: &Feature| match feature {
        Feature::Pin(pin) => match &pin.at {
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => Some(on.interface.clone()),
            _ => None,
        },
        _ => None,
    };
    interface(a).is_some_and(|name| interface(b) == Some(name))
}

/// Whether both are of one type, as the two sides of a joint are.
fn alike(a: &Feature, b: &Feature) -> bool {
    a.type_name() == b.type_name()
}

/// Whether `a` goes into `b` or `b` into `a`: the opposite ends of one type,
/// drawn from the same numbers.
fn goes_into(a: &Feature, b: &Feature, values: &Evaluation) -> bool {
    let mm = |source: &str| values.resolve(source, crate::units::Dimension::LENGTH).ok();
    let same = |a: &str, b: &str| match (mm(a), mm(b)) {
        (Some(a), Some(b)) => (a - b).abs() < SAME_MM,
        _ => false,
    };
    let both = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    };
    match (a, b) {
        (Feature::Pin(a), Feature::Pin(b)) => ends(a.end, b.end) && same(&a.diameter, &b.diameter),
        (Feature::AlignmentPin(a), Feature::AlignmentPin(b)) => {
            ends(a.end, b.end) && same(&a.diameter, &b.diameter)
        }
        (Feature::Dovetail(a), Feature::Dovetail(b)) => {
            let width = |width: &Option<String>, depth: &str| match width {
                Some(width) => mm(width),
                None => mm(depth).map(|depth| depth * DOVETAIL_WIDTH_PER_DEPTH),
            };
            let widths = (width(&a.width, &a.depth), width(&b.width, &b.depth));
            let wide = matches!(widths, (Some(a), Some(b)) if (a - b).abs() < SAME_MM);
            (a.end == DovetailEnd::Tail) != (b.end == DovetailEnd::Tail)
                && same(&a.depth, &b.depth)
                && wide
        }
        (Feature::SnapFit(a), Feature::SnapFit(b)) => {
            (a.end == SnapEnd::Hook) != (b.end == SnapEnd::Hook)
                && same(&a.width, &b.width)
                && same(&a.undercut, &b.undercut)
        }
        (Feature::SplitJoint(a), Feature::SplitJoint(b)) => {
            (a.end == SplitEnd::Plug) != (b.end == SplitEnd::Plug)
                && a.shape == b.shape
                && both(&a.width, &b.width)
                && both(&a.depth, &b.depth)
        }
        _ => false,
    }
}

fn ends(a: PinEnd, b: PinEnd) -> bool {
    (a == PinEnd::Pin) != (b == PinEnd::Pin)
}

/// The numbers of the block round `side`, or `None` when the part has no
/// such feature.
pub fn cut(state: &ProjectState, values: &Evaluation, side: &Side) -> Option<Cut> {
    let graph = Graph::of(state, &side.part, values);
    Some(test_piece::cut(graph.feature(&side.feature)?.type_name()))
}

/// The field of a worker request that asks for a block in place of the part.
pub const CUT: &str = "cut";

/// `request`, a part as it lies on the plate, for the block round its
/// feature `feature` at the point `point`, or at its first one.
pub fn cut_out(request: &Value, feature: &str, point: Option<&str>, cut: Cut) -> Value {
    let mut spec = json!({ "feature": feature });
    if let (Value::Object(spec), Ok(Value::Object(numbers))) =
        (&mut spec, serde_json::to_value(cut))
    {
        spec.extend(numbers);
        if let Some(point) = point {
            spec.insert("point".into(), json!(point));
        }
    }
    let mut out = request.clone();
    if let Some(fields) = out.as_object_mut() {
        fields.insert(CUT.into(), spec);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChangeSet;

    fn part(features: Vec<Value>) -> Value {
        json!({ "schema_version": 1, "bodies": ["main"], "aliases": {}, "features": features })
    }

    fn dovetail(id: &str, end: &str, depth: &str, width: Option<&str>) -> Value {
        let mut f = json!({
            "type": "dovetail", "id": id, "intent": "i-1", "on": { "face": "a.end" },
            "from": ["0 mm", "0 mm"], "to": ["40 mm", "0 mm"], "end": end, "depth": depth,
            "fit": "sliding"
        });
        if let Some(width) = width {
            f["width"] = json!(width);
        }
        f
    }

    fn pin(id: &str, end: &str, diameter: &str) -> Value {
        json!({
            "type": "alignment_pin", "id": id, "intent": "i-1", "on": { "face": "a.end" },
            "at": [{ "id": "p", "at": ["0 mm", "0 mm"] }], "end": end, "diameter": diameter,
            "length": "8 mm", "fit": "sliding"
        })
    }

    fn model(parts: &[(&str, Vec<Value>)]) -> ProjectState {
        let mut state = ProjectState::new();
        let mut change = ChangeSet::default()
            .set_parameter("rail", "3 mm")
            .add_intent(
                "i-1",
                crate::Intent {
                    part: None,
                    feature: None,
                    text: "Why".into(),
                    author: crate::Author::User,
                    at: "2026-12-27T09:00:00Z".into(),
                },
            );
        for (id, features) in parts {
            change = change.set_part(id, part(features.clone()));
        }
        state.apply(&change).unwrap();
        state
    }

    fn of(state: &ProjectState, part: &str, feature: &str) -> Vec<(String, String)> {
        let values = state.params().evaluate();
        others(state, &values, &Side::new(part, feature))
            .into_iter()
            .map(|side| (side.part, side.feature))
            .collect()
    }

    fn at(part: &str, feature: &str) -> (String, String) {
        (part.into(), feature.into())
    }

    #[test]
    fn a_rail_goes_into_the_slots_drawn_from_the_same_numbers() {
        let state = model(&[
            (
                "base",
                vec![
                    dovetail("rail_1", "tail", "rail", None),
                    // Within one part: the last choice.
                    dovetail("own", "slot", "3 mm", None),
                ],
            ),
            (
                "cover",
                vec![
                    dovetail("deep", "slot", "4 mm", None),
                    dovetail("wide", "slot", "3 mm", Some("14 mm")),
                    dovetail("cut", "slot", "3 mm", Some("4 * rail")),
                    dovetail("other_rail", "tail", "3 mm", None),
                ],
            ),
        ]);
        assert_eq!(
            of(&state, "base", "rail_1"),
            [at("cover", "cut"), at("base", "own")]
        );
        // And from the slot back to its rails.
        assert_eq!(
            of(&state, "cover", "cut"),
            [at("base", "rail_1"), at("cover", "other_rail")]
        );
        assert_eq!(of(&state, "cover", "gone"), []);
    }

    #[test]
    fn a_joint_the_app_made_knows_its_other_side_and_its_pin() {
        let state = model(&[
            (
                "nose",
                vec![
                    pin("j1_holes_a", "hole", "3 mm"),
                    pin("j2_holes_a", "hole", "3 mm"),
                ],
            ),
            (
                "tub",
                vec![
                    pin("j1_holes_b", "hole", "3 mm"),
                    pin("dowel", "pin", "3 mm"),
                ],
            ),
            ("j1_pin", vec![]),
        ]);
        // The hole of the same joint first, then the pins it might take.
        assert_eq!(
            of(&state, "nose", "j1_holes_a"),
            [at("tub", "j1_holes_b"), at("tub", "dowel")]
        );
        assert_eq!(
            holder(&state, &Side::new("nose", "j1_holes_a")).as_deref(),
            Some("j1_pin")
        );
        assert_eq!(holder(&state, &Side::new("nose", "j2_holes_a")), None);
        assert_eq!(holder(&state, &Side::new("tub", "dowel")), None);
    }

    /// Two motors on pins alike: each mount goes with the pins at its own
    /// interface, whatever the parts are called.
    #[test]
    fn pins_at_an_interface_know_their_other_side() {
        let at_interface = |id: &str, interface: &str, end: &str, side: &str| {
            let mut f = pin(id, end, "3 mm");
            f["type"] = json!("pin");
            f["at"] = json!({ "interface": interface, "item": "hole_points", "side": side });
            f
        };
        let holes = vec![
            at_interface("front_holes", "front", "hole", "base"),
            at_interface("rear_holes", "rear", "hole", "base"),
        ];
        let state = model(&[
            (
                "a_mount",
                vec![at_interface("p", "front", "pin", "attached")],
            ),
            (
                "b_mount",
                vec![at_interface("p", "rear", "pin", "attached")],
            ),
            ("tub", holes),
        ]);
        assert_eq!(
            of(&state, "tub", "rear_holes"),
            [at("b_mount", "p"), at("a_mount", "p")]
        );
        assert_eq!(of(&state, "b_mount", "p")[0], at("tub", "rear_holes"));
    }

    #[test]
    fn the_places_of_a_joint_keep_their_numbers() {
        assert_eq!(other_name("lid_tail_2").as_deref(), Some("lid_slot_2"));
        assert_eq!(other_name("lid_slot_12").as_deref(), Some("lid_tail_12"));
        assert_eq!(
            other_name("halves_slot_b3").as_deref(),
            Some("halves_slot_a3")
        );
        assert_eq!(other_name("a_cone_holes").as_deref(), Some("a_cones"));
        assert_eq!(other_name("plug_socket").as_deref(), Some("plug_plug"));
        assert_eq!(other_name("socket"), None);
        assert_eq!(other_name("seat"), None);
    }

    #[test]
    fn a_request_for_a_block_names_the_feature_and_the_numbers() {
        let state = model(&[("base", vec![dovetail("rail_1", "tail", "rail", None)])]);
        let values = state.params().evaluate();
        let side = Side::new("base", "rail_1");
        let numbers = cut(&state, &values, &side).unwrap();
        let request = json!({ "part": "base", "features": [] });
        assert_eq!(
            cut_out(&request, "rail_1", Some("p"), numbers)["cut"],
            json!({ "feature": "rail_1", "point": "p", "side_mm": 5.0, "under_mm": 3.0, "most_mm": 20.0 })
        );
        assert_eq!(cut(&state, &values, &Side::new("base", "gone")), None);
    }
}
