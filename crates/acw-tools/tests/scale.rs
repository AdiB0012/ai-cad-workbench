//! ACW-123 (F-103, F-411): one scale for the whole project, on the command
//! path. What follows it moves in one step, and every wall, hole and screw
//! stays as it was.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use acw_checks::vehicle::Measure;
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::catalogue;
use acw_tools::scale::{KEPT, ToScale, to_scale};
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase, Registry,
    Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T18:00:00Z";

/// A worker that builds everything it is asked for.
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let features = request["features"].as_array().unwrap();
        let made: Vec<Value> = features
            .iter()
            .map(|f| json!({ "id": f["id"], "faces_made": [] }))
            .collect();
        let size = [60.0, 40.0, 5.0];
        Ok(json!({
            "part": request["part"],
            "bodies": { "main": { "volume_mm3": 1.0,
                "bbox_mm": { "min": [0, 0, 0], "max": size, "size": size } } },
            "features": made,
            "references": []
        }))
    }
}

/// A test vehicle of 1:7: a tray whose length hangs on the wheelbase, with a
/// wall, a hole and a screw, that stands on its floor.
fn vehicle() -> ProjectState {
    let catalog = Catalog::builtin().unwrap();
    let selection = catalog.default_selection("bambu-lab-p1s").unwrap();
    let target = serde_json::to_value(catalog.resolve(&selection).unwrap()).unwrap();
    let tray = json!({
        "schema_version": 1, "part": "tray", "bodies": ["main"], "aliases": {},
        "features": [
            { "type": "sketch", "id": "outline", "intent": "i", "on": { "plane": "XY" },
              "entities": [{ "id": "r", "rect": { "centre": ["0 mm", "0 mm"],
                  "length": "wheelbase / 2", "width": "80 mm" } }] },
            { "type": "extrude", "id": "body", "intent": "i", "profile": "outline",
              "distance": "tray_h", "operation": "new" },
            { "type": "shell", "id": "hollow", "intent": "i", "open": [{ "face": "body.end" }],
              "thickness": "wall_t" },
            { "type": "hole", "id": "mount", "intent": "i", "on": { "face": "body.start" },
              "at": [{ "id": "a", "at": ["wheelbase / 8", "0 mm"] }],
              "kind": "clearance", "size": "M3", "depth": "through" },
            { "type": "hole", "id": "wire", "intent": "i", "on": { "face": "body.start" },
              "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }],
              "kind": "plain", "diameter": "wire_d", "depth": "through" },
            { "type": "standard_part", "id": "screws", "intent": "i", "on": { "plane": "XY" },
              "at": { "hole": "mount" }, "kind": "screw", "size": "M3", "length": "10 mm" }
        ]
    });
    let mut state = ProjectState::new();
    let change = ChangeSet::default()
        .set_target("pla", target)
        .set_default_target(Some("pla"))
        .set_scale(1.0 / 7.0)
        .set_parameter("wheelbase", "486 mm")
        .set_parameter("front_track", "230 mm")
        .set_parameter("half_track", "front_track / 2")
        .set_parameter("tray_h", "20 mm")
        .set_parameter("wall_t", "2 mm")
        .set_parameter("wire_d", "5 mm")
        .set_parameter("tilt", "10 deg")
        .set_part("tray", tray)
        .add_intent(
            "i",
            serde_json::from_value(json!({ "text": "Why", "author": "user",
            "at": AT }))
            .unwrap(),
        );
    state.apply(&change).unwrap();
    state
}

struct Bench {
    path: CommandPath,
}

impl Bench {
    fn new() -> Self {
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(Kernel),
            Transactions::new(vehicle(), 1),
        );
        let mut bench = Self { path };
        let axle = |x: &str| {
            json!({ "name": "rear_axle", "axis": { "axis": "Y",
            "through_mm": [{ "expr": x }, 0, 30] }, "intent": "The wheels turn on it" })
        };
        bench.done("set_skeleton", axle("-wheelbase / 2"));
        let floor = json!({ "name": "floor", "plane": { "plane": "XY", "offset_mm": 6 },
            "intent": "The tray lies on it" });
        bench.done("set_skeleton", floor);
        let place = json!({ "part": "tray", "on": { "skeleton": "floor" },
            "offset_mm": [{ "expr": "wheelbase / 10" }, 0, 0], "intent": "In the middle" });
        bench.done("place_part", place);
        bench
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let request = Request {
            tool,
            input: &input,
            confirmation: None,
            at: AT,
        };
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        let envelope = self.path.hand(request, tool, based_on, &mut sinks);
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let envelope = self.hand(tool, input);
        assert!(!envelope.ok, "{tool} went through");
        envelope.error.unwrap()
    }

    /// A call of the assistant in a turn of its own.
    fn asks(&mut self, tool: &str, input: &Value) -> Envelope {
        let agent = Context::agent(Phase::Act);
        let mut log = MemoryLog::default();
        if !self.path.transactions().is_staging() {
            let revision = self.path.transactions().revision();
            self.path.begin(&agent, revision, AT, &mut log).unwrap();
        }
        let request = Request {
            tool,
            input,
            confirmation: None,
            at: AT,
        };
        self.path.call(&agent, request, &mut log)
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    /// The features of the tray as the worker gets them.
    fn built(&self) -> Vec<Value> {
        let state = self.state();
        let values = state.params().evaluate();
        let build = acw_core::rebuild::part_build(state, "tray", &values);
        let request = build.unwrap().unwrap().request.clone();
        request["features"].as_array().unwrap().clone()
    }

    fn mm(&self, name: &str) -> f64 {
        self.state().params().evaluate().value(name).unwrap().value
    }
}

/// "Done when: from 1:7 to 1:8 the body and the skeleton shrink, and every
/// hole, screw and wall stays as it was."
#[test]
fn a_smaller_scale_shrinks_the_skeleton_and_the_body_and_no_wall_hole_or_screw() {
    let mut bench = Bench::new();
    let before = bench.built();
    let start = bench.state().clone();
    let steps = bench.path.transactions().undo_labels().count();
    let ask = json!({ "one_to": 8, "follow": ["wheelbase"] });

    // What moves is known before anything does.
    let revision = bench.path.transactions().revision();
    let request = Request {
        tool: "set_scale",
        input: &ask,
        confirmation: None,
        at: AT,
    };
    let shown = bench.path.preview(request, revision);
    assert!(shown.ok, "{:?}", shown.error);
    assert_eq!(bench.state(), &start);
    let made = bench.done("set_scale", ask);
    assert_eq!(shown.measure, made.measure);
    assert_eq!(
        Value::Object(made.measure.clone()),
        json!({
            "one_to": 8.0, "was_one_to": 7.0,
            "parameters": [{ "name": "wheelbase", "was": 486.0, "now": 425.25, "unit": "mm" }],
            "used_by": ["tray/mount", "tray/outline"],
            "elements": ["rear_axle"],
            "places": ["tray"],
            "import_count": 0, "blueprint_count": 0,
            "stays": ["front_track"]
        })
    );
    assert_eq!(made.affected, ["tray"]);
    assert_eq!(made.moves.len(), 1, "{:?}", made.moves);

    // One step, and what was typed is a size of the real thing now.
    assert_eq!(bench.path.transactions().undo_labels().count(), steps + 1);
    let params = bench.state().params();
    assert_eq!(params.source("wheelbase"), Some("3402 mm / scale"));
    assert_eq!(bench.mm("wheelbase"), 425.25);
    assert_eq!(bench.mm("front_track"), 230.0);
    let after = bench.built();
    let of = |features: &[Value], id: &str| {
        let feature = features.iter().find(|f| f["id"] == id);
        feature.unwrap().clone()
    };
    assert_ne!(of(&before, "outline"), of(&after, "outline"));
    for same in ["body", "hollow", "wire", "screws"] {
        assert_eq!(of(&before, same), of(&after, same), "{same}");
    }
    // The screw's hole moved along with the body, and is as wide as it was.
    let (mut was, mut now) = (of(&before, "mount"), of(&after, "mount"));
    assert_ne!(was["points"], now["points"]);
    for one in [&mut was, &mut now] {
        let fields = one.as_object_mut().unwrap();
        fields.remove("points");
        fields.remove("hash");
    }
    assert_eq!(was, now);
}

#[test]
fn a_size_that_follows_already_goes_on_from_where_it_is() {
    let mut bench = Bench::new();
    let tie = json!({ "one_to": 7, "follow": ["wheelbase", "front_track"] });
    let tied = bench.done("set_scale", tie.clone());
    // Nothing moves by that alone.
    for left_out in ["parameters", "used_by", "elements", "places", "stays"] {
        assert!(
            !tied.measure.contains_key(left_out),
            "{left_out}: {:?}",
            tied.measure
        );
    }
    assert_eq!(tied.affected, Vec::<String>::new());
    assert_eq!(bench.mm("wheelbase"), 486.0);
    let source = |bench: &Bench, name: &str| {
        let params = bench.state().params();
        params.source(name).unwrap().to_string()
    };
    assert_eq!(source(&bench, "front_track"), "1610 mm / scale");

    // Once more it is no change, and at another scale all of it moves.
    bench.done("set_scale", tie);
    assert_eq!(source(&bench, "wheelbase"), "3402 mm / scale");
    let smaller = bench.done("set_scale", json!({ "one_to": 10 }));
    let moved: Vec<&str> = smaller.measure["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["name"].as_str().unwrap())
        .collect();
    assert_eq!(moved, ["front_track", "half_track", "wheelbase"]);
    assert_eq!(bench.mm("half_track"), 80.5);

    // A size of the real thing needs nobody's arithmetic.
    bench.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "3400 mm / scale" }),
    );
    assert_eq!(bench.mm("wheelbase"), 340.0);
}

#[test]
fn what_cannot_follow_says_why() {
    let mut bench = Bench::new();
    for (follow, says) in [
        (json!(["none"]), "no parameter"),
        (json!(["half_track"]), "worked out from front_track"),
        (json!(["tilt"]), "no length"),
        (json!(["wall_t"]), "the wall of tray/hollow hangs on wall_t"),
        (
            json!(["wheelbase", "wire_d"]),
            "the hole's diameter of tray/wire",
        ),
    ] {
        let err = bench.refused("set_scale", json!({ "one_to": 8, "follow": follow }));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert!(err.message.contains(says), "{}", err.message);
        let last = follow.as_array().unwrap().len() - 1;
        assert_eq!(err.field, Some(format!("follow.{last}")));
    }
    let known = to_scale(bench.state());
    let known: Vec<(&str, ToScale)> = known.iter().map(|(name, is)| (&**name, *is)).collect();
    assert_eq!(
        known,
        [
            ("front_track", ToScale::Proposed),
            ("tray_h", ToScale::Can),
            ("wheelbase", ToScale::Proposed)
        ]
    );
    let follow = json!({ "one_to": 7, "follow": ["wheelbase"] });
    bench.done("set_scale", follow);
    assert_eq!(to_scale(bench.state())["wheelbase"], ToScale::Follows);
    // The name is taken, whatever makes a parameter.
    let size = json!({ "part": "tray", "id": "screws", "field": "length", "name": "scale" });
    for (tool, input) in [
        ("set_parameter", json!({ "name": "scale", "value": "7" })),
        ("rename_parameter", json!({ "name": "tilt", "to": "scale" })),
        ("make_parameter", size),
    ] {
        let err = bench.refused(tool, input);
        assert!(
            err.message.contains("set_scale sets"),
            "{tool}: {}",
            err.message
        );
    }
}

/// A size of a feature that no list has fails here, so that whoever adds one
/// says whether it goes with the body or stays.
#[test]
fn every_size_of_a_feature_follows_or_is_kept() {
    let follows = [
        // Where something stands, or goes from and to.
        "alignment_pin.at.at",
        "component.at",
        "component.offset",
        "dovetail.from",
        "dovetail.to",
        "gear.at",
        "gear.offset",
        "hole.at.at",
        "import.at",
        "import.offset",
        "pattern.linear.spacing",
        "pin.at.at",
        "sketch.on.offset",
        "sketch.on.tilt.hinge",
        "snap_fit.at.at",
        "standard_part.at.at",
        "standard_part.offset",
        "text.at",
        // How large the body and what is written on it are.
        "chamfer.distance",
        "chamfer.distance2",
        "extrude.distance",
        "fillet.radius",
        "text.depth",
        "text.height",
        // A shaft is cut to fit.
        "component.length",
        "standard_part.length",
    ];
    let all = catalogue::generate(&Registry::new());
    let mut open = BTreeSet::new();
    for tool in all["tools"].as_array().unwrap() {
        let kind = tool["name"].as_str().unwrap().strip_prefix("add_");
        let Some(kind) =
            kind.filter(|kind| !["body_over", "traced_body", "drawing"].contains(kind))
        else {
            continue;
        };
        let mut sizes = BTreeSet::new();
        sizes_in(&tool["input"], "", &mut sizes);
        for size in sizes {
            let kept = KEPT
                .iter()
                .any(|(of, field, _)| *of == kind && *field == size);
            let known = format!("{kind}.{size}");
            if !kept && !follows.contains(&known.as_str()) {
                open.insert(known);
            }
        }
    }
    assert_eq!(open, BTreeSet::new());
}

/// The lengths that the input `schema` takes, by the fields that lead there.
fn sizes_in(schema: &Value, at: &str, found: &mut BTreeSet<String>) {
    match schema {
        Value::Object(map) => {
            for (key, inner) in map {
                if key == "properties" {
                    for (name, inner) in inner.as_object().unwrap() {
                        match name.strip_suffix("_mm") {
                            Some(size) => found.insert(format!("{at}{size}")),
                            None => {
                                sizes_in(inner, &format!("{at}{name}."), found);
                                false
                            }
                        };
                    }
                } else {
                    sizes_in(inner, at, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|one| sizes_in(one, at, found)),
        _ => {}
    }
}

/// F-103, AD-17: the assistant cannot tie a wall to the scale, whichever tool
/// it takes. The user can, and is told.
#[test]
fn no_step_of_the_assistant_makes_a_wall_follow_the_scale() {
    let mut bench = Bench::new();
    for (tool, input, feature) in [
        (
            "set_parameter",
            json!({ "name": "wall_t", "value": "14 mm / scale" }),
            "hollow",
        ),
        (
            "set_feature",
            json!({ "part": "tray", "id": "wire", "set": { "diameter_mm": { "expr": "35 mm / scale" } } }),
            "wire",
        ),
        (
            "set_feature",
            json!({ "part": "tray", "id": "wire", "set": { "depth_mm": { "expr": "14 mm / scale" } } }),
            "wire",
        ),
    ] {
        let err = bench.asks(tool, &input).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(err.feature.as_deref(), Some(feature));
        assert!(
            err.message.contains("keep their real size"),
            "{}",
            err.message
        );
    }
    // It reads the scale, and sets it with what follows.
    let scaled = bench.asks(
        "set_scale",
        &json!({ "one_to": 8, "follow": ["wheelbase"] }),
    );
    assert!(scaled.ok, "{:?}", scaled.error);
    let summary = bench.asks("get_model_summary", &json!({}));
    assert_eq!(summary.measure["scale"], "1:8");

    let mut bench = Bench::new();
    let thin = json!({ "name": "wall_t", "value": "14 mm / scale" });
    let made = bench.done("set_parameter", thin);
    let codes: Vec<&str> = made.warnings.iter().map(|w| w.code.as_str()).collect();
    assert_eq!(codes, ["SCALED_SIZE"]);
    assert!(
        made.warnings[0]
            .message
            .as_deref()
            .unwrap()
            .contains("through wall_t")
    );
    // It is known now, and nothing keeps the next step from going through.
    let next = bench.done(
        "set_parameter",
        json!({ "name": "tray_h", "value": "25 mm" }),
    );
    assert_eq!(next.warnings, []);
}

/// A round cut may be the hole of an axle or a wheel arch, so one that follows
/// the scale is told, to the assistant as well, and goes through.
#[test]
fn a_hole_drawn_for_a_cut_is_told_when_it_follows() {
    let mut bench = Bench::new();
    let sketch = json!({ "part": "tray", "id": "axle", "intent": "The hole of the axle",
        "on": { "face": "body.start" },
        "entities": [{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": { "expr": "56 mm / scale" } } }] });
    let drawn = bench.asks("add_sketch", &sketch);
    assert!(drawn.ok, "{:?}", drawn.error);
    assert_eq!(drawn.warnings, []);
    let cut = json!({ "part": "tray", "id": "axle_cut", "intent": "It goes through",
        "profile": "axle", "distance_mm": "through", "direction": "reverse", "operation": "cut" });
    let cut = bench.asks("add_extrude", &cut);
    assert!(cut.ok, "{:?}", cut.error);
    let told = |envelope: &Envelope| -> Vec<(String, Option<String>)> {
        let warnings = envelope.warnings.iter();
        let warnings = warnings.filter(|w| w.code == "SCALED_SIZE");
        warnings
            .map(|w| (w.code.clone(), w.feature.clone()))
            .collect()
    };
    assert_eq!(told(&cut), [("SCALED_SIZE".into(), Some("axle".into()))]);

    // The same for a parameter that is to follow.
    let mut bench = Bench::new();
    bench.done(
        "set_parameter",
        json!({ "name": "axle_d", "value": "8 mm" }),
    );
    let mut sketch = sketch;
    sketch["entities"][0]["circle"]["d_mm"] = json!({ "expr": "axle_d" });
    bench.done("add_sketch", sketch);
    bench.done(
        "add_extrude",
        json!({ "part": "tray", "id": "axle_cut", "intent": "It goes through",
        "profile": "axle", "distance_mm": "through", "direction": "reverse", "operation": "cut" }),
    );
    assert_eq!(to_scale(bench.state())["axle_d"], ToScale::Can);
    let tied = bench.done("set_scale", json!({ "one_to": 8, "follow": ["axle_d"] }));
    assert_eq!(told(&tied), [("SCALED_SIZE".into(), Some("axle".into()))]);
}

/// Every parameter that can hold a limit of the vehicle is one of its own
/// measures (F-411).
#[test]
fn the_limits_of_the_vehicle_are_proposed_to_follow() {
    let mut bench = Bench::new();
    let limits = Measure::ALL.iter().flat_map(|measure| measure.limits());
    for name in limits {
        if bench.state().params().source(name).is_none() {
            bench.done("set_parameter", json!({ "name": name, "value": "9 mm" }));
        }
        assert_eq!(to_scale(bench.state())[*name], ToScale::Proposed, "{name}");
    }
}
