//! The user's own names for sizes (F-102, F-107): rename, delete and make a
//! parameter, through the registry, the rebuild gate and undo (F-902).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::core_executor::QUANTITY_FIELDS;
use acw_tools::parameter::{Axis, Size, sizes};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, Executor, Geometry, MemoryLog, Registry,
    Request, Sinks, ToolError, catalogue,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// A worker that builds everything, and keeps the last request it built.
#[derive(Clone, Default)]
struct Kernel {
    last: Arc<Mutex<Value>>,
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        *self.last.lock().unwrap() = request.clone();
        let made: Vec<Value> = request["features"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| json!({ "id": f["id"], "faces_made": [] }))
            .collect();
        let size = json!([60.0, 40.0, 5.0]);
        Ok(json!({
            "part": request["part"],
            "bodies": { "main": { "volume_mm3": 1.0, "bbox_mm": {
                "min": [0.0, 0.0, 0.0], "max": size, "size": size } } },
            "features": made,
            "references": []
        }))
    }
}

/// The ticket's plate, 60 x 40 x 5 mm with four holes 5 mm from the edges,
/// as a model without parameters writes it.
fn plate() -> Value {
    let line = |id: &str, from: [&str; 2], to: [&str; 2]| json!({ "id": id, "line": { "from": from, "to": to } });
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  line("bottom", ["-30 mm", "-20 mm"], ["30 mm", "-20 mm"]),
                  line("right", ["30 mm", "-20 mm"], ["30 mm", "20 mm"]),
                  line("top", ["30 mm", "20 mm"], ["-30 mm", "20 mm"]),
                  line("left", ["-30 mm", "20 mm"], ["-30 mm", "-20 mm"]) ] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "5 mm", "operation": "new" },
            { "type": "hole", "id": "holes", "intent": "i-1", "on": { "face": "body.end" },
              "kind": "clearance", "size": "M3", "depth": "through",
              "at": [ { "id": "a", "at": ["-25 mm", "-15 mm"] },
                      { "id": "b", "at": ["25 mm", "-15 mm"] },
                      { "id": "c", "at": ["25 mm", "15 mm"] },
                      { "id": "d", "at": ["-25 mm", "15 mm"] } ] },
        ]
    })
}

fn intent(text: &str) -> Intent {
    Intent {
        part: None,
        feature: None,
        text: text.into(),
        author: Author::User,
        at: AT.into(),
    }
}

struct Model {
    path: CommandPath,
}

impl Model {
    fn new(change: ChangeSet) -> Self {
        let mut state = ProjectState::new();
        // A screw hole takes its size from the fit table of the target.
        let user = Context::user();
        let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
        let checked = Registry::new().check(&user, "set_target", &target).unwrap();
        let pinned = CoreExecutor.run(checked.call(), &user, &state).unwrap();
        let pinned: ChangeSet = serde_json::from_value(pinned.change.unwrap()).unwrap();
        state.apply(&pinned).unwrap();
        state
            .apply(&change.add_intent("i-1", intent("Why")))
            .unwrap();
        let kernel = Kernel::default();
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(kernel.clone()),
            Transactions::new(state, 1),
        );
        Self { path }
    }

    fn call(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: AT,
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
    }

    fn done(&mut self, tool: &str, input: Value) -> Value {
        let envelope = self.call(tool, input);
        assert!(envelope.ok, "{:?}", envelope.error);
        Value::Object(envelope.measure)
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let before = self.state().clone();
        let envelope = self.call(tool, input);
        assert!(!envelope.ok);
        assert_eq!(self.state(), &before, "a refused call changes nothing");
        envelope.error.unwrap()
    }

    fn undo(&mut self) {
        let revision = self.path.transactions().revision();
        self.path
            .undo(
                Actor::User,
                revision,
                AT,
                &mut Sinks {
                    journal: &mut NoJournal,
                    log: &mut MemoryLog::default(),
                },
            )
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn feature(&self, id: &str) -> Value {
        self.state().part("plate").unwrap()["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .cloned()
            .unwrap()
    }

    /// What the worker is asked to build now, with every number resolved.
    fn build(&self) -> Value {
        let values = self.state().params().evaluate();
        acw_core::rebuild::part_request(self.state(), "plate", &values)
            .unwrap()
            .unwrap()
    }
}

/// The plate's sizes as parameters, and one that uses another.
fn named() -> Model {
    let mut model = Model::new(
        ChangeSet::default()
            .set_parameter("margin", "10 mm")
            .set_parameter("edge", "margin / 2")
            .set_part("plate", plate()),
    );
    for (id, field, name) in [
        ("outline", "entities[bottom].line.to_mm[0]", "length"),
        ("body", "distance_mm", "thickness"),
    ] {
        model.done(
            "make_parameter",
            json!({ "part": "plate", "id": id, "field": field, "name": name }),
        );
    }
    let at =
        |id: &str, x: &str, y: &str| json!({ "id": id, "at_mm": [{ "expr": x }, { "expr": y }] });
    model.done(
        "set_feature",
        json!({ "part": "plate", "id": "holes", "set": { "at": [
            at("a", "edge - length / 2", "-15 mm"),
            at("b", "length / 2 - edge", "-15 mm"),
        ] } }),
    );
    model
}

#[test]
fn the_sizes_of_a_feature_are_its_numbers_in_line() {
    let plate = plate();
    let size = |field: &str, value: &str, axis, centred, places| Size {
        field: field.into(),
        value: value.into(),
        axis,
        centred,
        places,
    };
    // The outline reaches as far to both sides: its sizes are whole spans.
    assert_eq!(
        sizes(&plate["features"][0]),
        [
            size(
                "entities[bottom].line.from_mm[0]",
                "60 mm",
                Some(Axis::X),
                true,
                8
            ),
            size(
                "entities[bottom].line.from_mm[1]",
                "40 mm",
                Some(Axis::Y),
                true,
                8
            ),
        ]
    );
    assert_eq!(
        sizes(&plate["features"][1]),
        [size("distance_mm", "5 mm", None, false, 1)]
    );
    // A screw hole's diameter comes from the fit table, and "through" is no
    // number (AD-04).
    assert_eq!(
        sizes(&plate["features"][2]),
        [
            size("at[a].at_mm[0]", "50 mm", Some(Axis::X), true, 4),
            size("at[a].at_mm[1]", "30 mm", Some(Axis::Y), true, 4),
        ]
    );
    // What uses a parameter is named already, and a zero is no size.
    let taken = json!({ "type": "extrude", "id": "e", "distance": "t + 1 mm", "offset": "0 mm" });
    assert_eq!(sizes(&taken), []);
}

#[test]
fn a_number_becomes_a_parameter_and_nothing_moves() {
    let mut model = Model::new(ChangeSet::default().set_part("plate", plate()));
    let before = model.build();
    let measure = model.done(
        "make_parameter",
        json!({ "part": "plate", "id": "outline", "name": "length",
                "field": "entities[right].line.from_mm[0]",
                "intent": "The plate's length" }),
    );
    assert_eq!(measure["value_resolved"], 60.0);
    assert_eq!(measure["unit"], "mm");
    assert_eq!(measure["used_by"], json!(["plate/outline"]));
    assert_eq!(measure["fields"].as_array().unwrap().len(), 8);
    let entities = &model.feature("outline")["entities"];
    assert_eq!(entities[1]["line"]["from"], json!(["length / 2", "-20 mm"]));
    assert_eq!(entities[3]["line"]["from"], json!(["-length / 2", "20 mm"]));
    // AD-14: the same geometry is the same version.
    assert_eq!(model.build(), before);
    let record = model.state().intent("parameter.length").unwrap();
    assert_eq!(
        (record.text.as_str(), record.at.as_str()),
        ("The plate's length", AT)
    );

    // The outline follows its new parameter, on both sides, and stays closed.
    model.done(
        "set_parameter",
        json!({ "name": "length", "value": "80 mm" }),
    );
    let built = model.build();
    assert_ne!(built, before);
    let right = &built["features"][0]["entities"][1]["line"];
    assert_eq!(
        right,
        &json!({ "from_mm": [40.0, -20.0], "to_mm": [40.0, 20.0] })
    );

    // One undo step each (F-105).
    model.undo();
    model.undo();
    assert_eq!(model.state().params().source("length"), None);
    assert_eq!(model.feature("outline"), plate()["features"][0]);
}

#[test]
fn only_a_number_of_its_own_becomes_a_parameter() {
    let mut model = named();
    let make = |id: &str, field: &str, name: &str| json!({ "part": "plate", "id": id, "field": field, "name": name });
    for (input, field, words) in [
        (
            make("body", "distance_mm", "t"),
            "field",
            "no number that could become",
        ),
        (
            make("outline", "distance_mm", "t"),
            "field",
            "entities[bottom].line.from_mm[1]",
        ),
        // It uses `length` already.
        (
            make("outline", "entities[right].line.from_mm[0]", "t"),
            "field",
            "of its own",
        ),
        (
            make("outline", "entities[top].line.from_mm[1]", "edge"),
            "name",
            "margin / 2",
        ),
        (
            make("outline", "entities[top].line.from_mm[1]", "through"),
            "name",
            "through",
        ),
        (make("nothing", "distance_mm", "t"), "id", "nothing"),
    ] {
        let error = model.refused("make_parameter", input);
        assert_eq!(error.field.as_deref(), Some(field), "{}", error.message);
        assert!(error.message.contains(words), "{}", error.message);
    }
}

#[test]
fn a_renamed_parameter_keeps_its_users() {
    let mut model = named();
    model.done(
        "set_parameter",
        json!({ "name": "edge", "value": "margin / 2", "intent": "Room for the screw heads" }),
    );
    let before = model.build();
    let start = model.state().clone();
    let measure = model.done(
        "rename_parameter",
        json!({ "name": "edge", "to": "edge_distance" }),
    );
    assert_eq!(
        measure,
        json!({ "name": "edge_distance", "was": "edge",
                "used_by": ["plate/holes"] })
    );
    assert_eq!(model.state().params().source("edge"), None);
    assert_eq!(
        model.feature("holes")["at"][0]["at"],
        json!(["edge_distance - length / 2", "-15 mm"])
    );
    assert_eq!(model.build(), before);
    let reason = |m: &Model, name: &str| {
        m.state()
            .intent(&format!("parameter.{name}"))
            .map(|i| i.text.clone())
    };
    assert_eq!(reason(&model, "edge"), None);
    assert_eq!(
        reason(&model, "edge_distance").as_deref(),
        Some("Room for the screw heads")
    );

    // A parameter that another one uses.
    let measure = model.done(
        "rename_parameter",
        json!({ "name": "margin", "to": "room" }),
    );
    assert_eq!(measure["parameters"], json!(["edge_distance"]));
    assert_eq!(
        model.state().params().source("edge_distance"),
        Some("room / 2")
    );

    model.undo();
    model.undo();
    assert_eq!(model.state(), &start);
}

#[test]
fn a_name_that_is_taken_or_no_name_is_refused() {
    let mut model = named();
    for (name, to, field) in [
        ("edge", "length", "to"),
        ("edge", "edge", "to"),
        ("edge", "mm", "to"),
        ("edge", "through", "to"),
        ("nothing", "something", "name"),
    ] {
        let error = model.refused("rename_parameter", json!({ "name": name, "to": to }));
        assert_eq!(error.field.as_deref(), Some(field), "{name} to {to}");
    }
    // A depth written with it would drill the hole through.
    let error = model.refused(
        "set_parameter",
        json!({ "name": "through", "value": "5 mm" }),
    );
    assert_eq!(error.field.as_deref(), Some("name"), "{}", error.message);
}

/// F-904: a correction from a print that does not say for which size it holds
/// would go along with a slider, so that size stays a number. The feature's
/// other numbers may move under it.
#[test]
fn a_size_stays_a_number_under_a_correction_that_names_none() {
    let mut graph = plate();
    graph["features"][2] = json!({
        "type": "hole", "id": "holes", "intent": "i-1", "on": { "face": "body.end" },
        "kind": "plain", "diameter": "3 mm", "depth": "4 mm",
        "at": [{ "id": "a", "at": ["-25 mm", "-15 mm"] }],
        "fit_correction": { "printer": "bambu-lab-p1s", "material": "pla",
                            "value": "hole_shrink", "per_side": "0.15 mm" }
    });
    let correction = graph["features"][2]["fit_correction"].clone();
    let mut model = Model::new(ChangeSet::default().set_part("plate", graph));
    let fields: Vec<String> = sizes(&model.feature("holes"))
        .into_iter()
        .map(|s| s.field)
        .collect();
    assert!(!fields.contains(&"diameter_mm".to_string()), "{fields:?}");
    let make = |field: &str, name: &str| json!({ "part": "plate", "id": "holes", "field": field, "name": name });
    let error = model.refused("make_parameter", make("diameter_mm", "bore"));
    assert!(
        error.message.contains("correction from a print"),
        "{}",
        error.message
    );
    model.done("make_parameter", make("depth_mm", "deep"));
    assert_eq!(model.feature("holes")["depth"], "deep");
    assert_eq!(model.feature("holes")["fit_correction"], correction);
}

/// F-904: a correction holds at the size it was made at alone, so a slider
/// leaves it behind. The size may have a name, and nothing moves by it.
#[test]
fn a_corrected_size_becomes_a_parameter() {
    let mut graph = plate();
    graph["features"][2] = json!({
        "type": "hole", "id": "holes", "intent": "i-1", "on": { "face": "body.end" },
        "kind": "plain", "diameter": "3 mm", "depth": "4 mm",
        "at": [{ "id": "a", "at": ["-25 mm", "-15 mm"] }],
        "fit_correction": { "printer": "bambu-lab-p1s", "material": "pla", "value": "hole_shrink",
                            "per_side": "0.15 mm", "at_size": "3 mm" }
    });
    let correction = graph["features"][2]["fit_correction"].clone();
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material("pla").unwrap().unwrap(),
        "fit_table": acw_rules::fit::default_table("bambu-lab-p1s", "pla").unwrap().unwrap(),
    });
    let mut model = Model::new(
        ChangeSet::default()
            .set_target("p1s_pla", target)
            .set_default_target(Some("p1s_pla"))
            .set_part("plate", graph),
    );
    let build = model.build();
    assert_eq!(build["features"][2]["diameter_mm"], 3.3);
    model.done(
        "make_parameter",
        json!({ "part": "plate", "id": "holes", "field": "diameter_mm", "name": "bore" }),
    );
    assert_eq!(model.feature("holes")["diameter"], "bore");
    assert_eq!(model.feature("holes")["fit_correction"], correction);
    assert_eq!(model.build(), build, "the model stays");
    model.done("set_parameter", json!({ "name": "bore", "value": "4 mm" }));
    assert_eq!(model.build()["features"][2]["diameter_mm"], 4.0);
}

/// How many copies a pattern makes is a size too, without a unit.
#[test]
fn a_count_becomes_a_parameter() {
    let mut graph = plate();
    graph["features"].as_array_mut().unwrap().push(json!({
        "type": "pattern", "id": "row", "intent": "i-1", "features": ["holes"],
        "linear": { "direction": { "axis": "X" }, "count": 3, "spacing": "4 mm" }
    }));
    let mut model = Model::new(ChangeSet::default().set_part("plate", graph));
    let build = model.build();
    let measure = model.done(
        "make_parameter",
        json!({ "part": "plate", "id": "row", "field": "linear.count", "name": "copies" }),
    );
    assert_eq!(measure["unit"], "1");
    assert_eq!(measure["value_resolved"], 3.0);
    assert_eq!(model.state().params().source("copies"), Some("3"));
    assert_eq!(model.build(), build, "the model stays");
    model.done("set_parameter", json!({ "name": "copies", "value": "5" }));
    assert_eq!(model.build()["features"][3]["linear"]["count"], 5);
}

/// The sizes of a sketch's shapes are named like any other (ACW-93). Two equal
/// slots keep one width and one length, and move apart by one distance.
#[test]
fn the_sizes_of_a_sketch_s_shapes_become_parameters() {
    let slot = |id: &str, x: &str| {
        json!({ "id": id, "slot": {
            "centre": [x, "0 mm"], "between_centres": "10 mm", "width": "3.4 mm", "angle": "90 deg" } })
    };
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  { "id": "plate", "rect": { "centre": ["0 mm", "0 mm"], "length": "60 mm",
                    "width": "40 mm", "corner_radius": "5 mm" } },
                  slot("left", "-18 mm"),
                  slot("right", "18 mm"),
                  { "id": "nut", "polygon": { "centre": ["0 mm", "0 mm"], "sides": 6,
                    "across_flats": "10 mm" } } ] },
            { "type": "extrude", "id": "body", "intent": "i-1", "profile": "outline",
              "distance": "5 mm", "operation": "new" },
        ]
    });
    let mut model = Model::new(ChangeSet::default().set_part("plate", graph));
    let build = model.build();
    let sizes = sizes(&model.feature("outline"));
    let found: Vec<(&str, &str, usize)> = sizes
        .iter()
        .map(|s| (s.field.as_str(), s.value.as_str(), s.places))
        .collect();
    assert_eq!(
        found,
        [
            ("entities[plate].rect.corner_radius_mm", "5 mm", 1),
            ("entities[plate].rect.length_mm", "60 mm", 1),
            ("entities[plate].rect.width_mm", "40 mm", 1),
            ("entities[left].slot.angle_deg", "90 deg", 2),
            ("entities[left].slot.between_centres_mm", "10 mm", 2),
            ("entities[left].slot.centre_mm[0]", "36 mm", 2),
            ("entities[left].slot.width_mm", "3.4 mm", 2),
            ("entities[nut].polygon.across_flats_mm", "10 mm", 1),
            ("entities[nut].polygon.sides", "6", 1),
        ]
    );
    for (field, name) in [
        ("entities[plate].rect.corner_radius_mm", "corner"),
        ("entities[left].slot.between_centres_mm", "travel"),
        ("entities[left].slot.centre_mm[0]", "apart"),
        ("entities[nut].polygon.sides", "flats"),
    ] {
        model.done(
            "make_parameter",
            json!({ "part": "plate", "id": "outline", "field": field, "name": name }),
        );
    }
    assert_eq!(model.build(), build, "the model stays");
    let entities = model.feature("outline")["entities"].clone();
    assert_eq!(entities[1]["slot"]["between_centres"], "travel");
    assert_eq!(entities[2]["slot"]["between_centres"], "travel");
    assert_eq!(entities[1]["slot"]["centre"][0], "-apart / 2");
    assert_eq!(entities[2]["slot"]["centre"][0], "apart / 2");
    assert_eq!(entities[3]["polygon"]["sides"], "flats");
    model.done(
        "set_parameter",
        json!({ "name": "travel", "value": "14 mm" }),
    );
    assert_ne!(model.build(), build);
}

/// How a sketch's plane leans, and where its hinge is, are sizes like any
/// other (F-101). A shape turned as far on it is another matter.
#[test]
fn the_tilt_of_a_sketch_becomes_a_parameter() {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "section", "intent": "i-1",
              "on": { "plane": "XY", "offset": "8 mm",
                      "tilt": { "about": "Y", "angle": "30 deg", "hinge": "40 mm" } },
              "entities": [{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"], "length": "9 mm",
                             "width": "6 mm", "angle": "30 deg" } }] },
        ]
    });
    let mut model = Model::new(ChangeSet::default().set_part("plate", graph));
    let build = model.build();
    let sizes = sizes(&model.feature("section"));
    let on: Vec<(&str, &str, usize)> = sizes
        .iter()
        .filter(|s| s.field.starts_with("on."))
        .map(|s| (s.field.as_str(), s.value.as_str(), s.places))
        .collect();
    assert_eq!(
        on,
        [
            ("on.offset_mm", "8 mm", 1),
            ("on.tilt.angle_deg", "30 deg", 1),
            ("on.tilt.hinge_mm", "40 mm", 1),
        ]
    );
    for (field, name) in [("angle_deg", "bend"), ("hinge_mm", "bend_r")] {
        model.done(
            "make_parameter",
            json!({ "part": "plate", "id": "section", "field": format!("on.tilt.{field}"),
                    "name": name }),
        );
    }
    assert_eq!(model.build(), build, "the model stays");
    let section = model.feature("section");
    assert_eq!(
        section["on"]["tilt"],
        json!({ "about": "Y", "angle": "bend", "hinge": "bend_r" })
    );
    assert_eq!(section["entities"][0]["rect"]["angle"], "30 deg");
    model.done(
        "set_parameter",
        json!({ "name": "bend", "value": "45 deg" }),
    );
    assert_ne!(model.build(), build, "the plane turns with its parameter");
}

/// ACW-208: the ends of a slot between two points are points like a line's.
/// What they share with another shape moves with it.
#[test]
fn the_ends_of_a_slot_become_parameters() {
    let graph = json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "arms", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  { "id": "rear", "slot": { "from": ["0 mm", "25 mm"], "to": ["70 mm", "0 mm"],
                    "width": "6 mm" } },
                  { "id": "front", "slot": { "from": ["0 mm", "-25 mm"], "to": ["70 mm", "-50 mm"],
                    "width": "6 mm" } } ] },
        ]
    });
    let mut model = Model::new(ChangeSet::default().set_part("plate", graph));
    let build = model.build();
    for (field, name) in [
        ("entities[rear].slot.to_mm[0]", "reach"),
        ("entities[rear].slot.from_mm[1]", "apart"),
    ] {
        model.done(
            "make_parameter",
            json!({ "part": "plate", "id": "arms", "field": field, "name": name }),
        );
    }
    assert_eq!(model.build(), build, "the model stays");
    let entities = model.feature("arms")["entities"].clone();
    for arm in [&entities[0]["slot"], &entities[1]["slot"]] {
        assert_eq!(arm["to"][0], "reach");
    }
    assert_eq!(entities[0]["slot"]["from"][1], "apart / 2");
    assert_eq!(entities[1]["slot"]["from"][1], "-apart / 2");
}

#[test]
fn a_parameter_in_use_is_never_lost() {
    let mut model = named();
    let error = model.refused("delete_parameter", json!({ "name": "length" }));
    assert!(
        error.message.contains("plate/outline, plate/holes"),
        "{}",
        error.message
    );
    let error = model.refused("delete_parameter", json!({ "name": "margin" }));
    assert!(
        error.message.contains("the parameter edge"),
        "{}",
        error.message
    );

    // Once nothing uses it, it goes, and one undo brings it back.
    model.done("set_parameter", json!({ "name": "edge", "value": "5 mm" }));
    let before = model.state().clone();
    let measure = model.done("delete_parameter", json!({ "name": "margin" }));
    assert_eq!(measure, json!({ "name": "margin", "value": "10 mm" }));
    assert_eq!(model.state().params().source("margin"), None);
    model.undo();
    assert_eq!(model.state(), &before);
}

/// F-207: the reason of a parameter goes with it, so a later one of the name
/// does not take it over.
#[test]
fn a_deleted_parameter_takes_its_reason_along() {
    let mut model = named();
    let set = |value: &str| json!({ "name": "wall", "value": value });
    let mut first = set("2 mm");
    first["intent"] = json!("Two perimeters more than the least");
    model.done("set_parameter", first);
    let before = model.state().clone();
    assert!(before.intent("parameter.wall").is_some());
    model.done("delete_parameter", json!({ "name": "wall" }));
    assert_eq!(model.state().intent("parameter.wall"), None);
    model.undo();
    assert_eq!(model.state(), &before);
    model.done("delete_parameter", json!({ "name": "wall" }));
    model.done("set_parameter", set("3 mm"));
    assert_eq!(model.state().intent("parameter.wall"), None);
}

#[test]
fn a_suppressed_feature_still_uses_its_parameters() {
    let mut model = named();
    model.done(
        "set_feature",
        json!({ "part": "plate", "id": "holes", "suppressed": true }),
    );
    model.done("rename_parameter", json!({ "name": "edge", "to": "rim" }));
    assert_eq!(model.feature("holes")["at"][1]["at"][0], "length / 2 - rim");
    let error = model.refused("delete_parameter", json!({ "name": "rim" }));
    assert!(error.message.contains("plate/holes"), "{}", error.message);
}

/// F-117: the skeleton and the places of parts use the same parameters.
#[test]
fn the_skeleton_and_the_places_of_parts_follow() {
    let mut model = named();
    for element in [
        json!({ "name": "deck", "plane": { "plane": "XY", "offset_mm": { "expr": "edge * 2" } } }),
        json!({ "name": "mast", "axis": { "axis": "Z", "through_mm": [{ "expr": "edge" }, 0, 0] } }),
    ] {
        model.done("set_skeleton", element);
    }
    model.done(
        "place_part",
        json!({ "place": "plate_1", "part": "plate", "on": { "skeleton": "deck" },
                "offset_mm": [{ "expr": "length / 2 + edge" }, 0, 0] }),
    );
    let before = model.state().clone();
    let measure = model.done("rename_parameter", json!({ "name": "edge", "to": "rim" }));
    assert_eq!(measure["elements"], json!(["deck", "mast"]));
    assert_eq!(measure["places"], json!(["plate_1"]));
    let texts = |quantities: Vec<(String, &str)>| -> Vec<String> {
        quantities
            .into_iter()
            .map(|(_, text)| text.to_string())
            .collect()
    };
    let state = model.state();
    assert_eq!(
        texts(state.skeleton_element("deck").unwrap().quantities()),
        ["rim * 2"]
    );
    assert_eq!(
        texts(state.skeleton_element("mast").unwrap().quantities())[0],
        "rim"
    );
    assert_eq!(
        texts(state.placement("plate_1").unwrap().quantities())[0],
        "length / 2 + rim"
    );

    let error = model.refused("delete_parameter", json!({ "name": "rim" }));
    for user in ["plate/holes", "the skeleton's deck", "the place plate_1"] {
        assert!(error.message.contains(user), "{}", error.message);
    }
    model.undo();
    assert_eq!(model.state(), &before);
}

/// Every number the tools take is looked at for parameters: one that is
/// missed would lose its parameter on a rename.
#[test]
fn every_quantity_of_a_tool_is_known() {
    fn keys(schema: &Value, out: &mut Vec<String>) {
        match schema {
            Value::Object(map) => {
                if let Some(properties) = map.get("properties").and_then(Value::as_object) {
                    out.extend(properties.keys().cloned());
                }
                map.values().for_each(|v| keys(v, out));
            }
            Value::Array(items) => items.iter().for_each(|v| keys(v, out)),
            _ => {}
        }
    }
    let all = catalogue::generate(&Registry::new());
    let mut seen = 0;
    for tool in all["tools"].as_array().unwrap() {
        let name = tool["name"].as_str().unwrap();
        // `add_body_over` and `add_traced_body` have no feature of their own:
        // the wall becomes a shell's `thickness`, and the other lengths take
        // no parameter.
        let own = !["add_body_over", "add_traced_body"].contains(&name);
        if !name.starts_with("add_") || !own {
            continue;
        }
        let mut found = Vec::new();
        keys(&tool["input"], &mut found);
        for key in found {
            let plain = key.strip_suffix("_mm").or_else(|| key.strip_suffix("_deg"));
            let count = ["count", "sides"].into_iter().find(|c| *c == key);
            if let Some(field) = plain.or(count) {
                assert!(QUANTITY_FIELDS.contains(&field), "{name}: {key}");
                seen += 1;
            }
        }
    }
    assert!(seen > 30, "only {seen} quantities were found");
}

/// AD-04, F-507: the rules engine sizes both ends of a joint between two
/// pieces, so a slider on one of them would pull it from the other.
#[test]
fn a_joint_between_two_pieces_has_no_size_of_its_own() {
    let end = |kind: &str| {
        json!({ "id": "seam", "type": kind, "on": { "face": "body.end" }, "shape": "tenon",
            "end": "plug", "at": [{ "id": "a", "at": ["6 mm", "0 mm"], "toward": "90 deg" }],
            "length": "8 mm", "width": "10 mm" })
    };
    assert!(sizes(&end("split_joint")).is_empty());
    // The same fields of another type have sizes.
    assert!(!sizes(&end("dovetail")).is_empty());
}

/// ACW-217: a number without a unit is in the unit the parameter has, and is
/// stored with it (F-102, F-107, NF-21).
#[test]
fn a_plain_number_takes_the_unit_the_parameter_has() {
    let mut model = Model::new(
        ChangeSet::default()
            .set_parameter("rib_t", "2 mm")
            .set_parameter("tilt", "30 deg")
            .set_parameter("teeth", "20")
            .set_parameter("half", "rib_t / 2"),
    );
    for (name, typed, stored, value, unit) in [
        ("rib_t", "0.3", "0.3 mm", 0.3, "mm"),
        ("rib_t", "1 / 2", "(1 / 2) * 1 mm", 0.5, "mm"),
        ("rib_t", "1.2 mm", "1.2 mm", 1.2, "mm"),
        // One that follows another keeps its kind too.
        ("half", "4", "4 mm", 4.0, "mm"),
        ("tilt", "45", "45 deg", 45.0, "deg"),
        // A plain number stays one, and so does a new parameter's.
        ("teeth", "24", "24", 24.0, "1"),
        ("fresh", "3", "3", 3.0, "1"),
        ("fresh", "3 mm", "3 mm", 3.0, "mm"),
    ] {
        let undo = model.path.transactions().revision();
        let set = model.done("set_parameter", json!({ "name": name, "value": typed }));
        assert_eq!(set["value_resolved"], json!(value), "{name} = {typed}");
        assert_eq!(set["unit"], json!(unit), "{name} = {typed}");
        let source = |model: &Model| {
            let params = model.path.transactions().state().params();
            params.source(name).map(str::to_string)
        };
        assert_eq!(source(&model).as_deref(), Some(stored), "{name} = {typed}");
        assert_eq!(model.path.transactions().revision(), undo + 1);
    }
}
