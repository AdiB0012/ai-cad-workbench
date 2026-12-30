//! `trace_line` and `add_traced_body` on the command path (F-700, F-101,
//! F-103, F-709, AD-04): the user's points on a blueprint become a sketch at
//! the project's scale, and a body along the lines is one undo step of ordinary
//! features whose sizes the core reads from the lines. How near the finished
//! solid stays to them is tested with the worker, in
//! `crates/acw-app/tests/traced_body.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_tools::tools::export::{Exported, Format};
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Executor, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";
const IMAGE: &str = "3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855a.png";
const OTHER: &str = "4b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855a.png";

/// A stand-in for the worker: a body where a feature makes one, and a loft
/// that lies 0.02 mm from each of its guides.
#[derive(Clone, Default)]
struct Kernel;

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let bbox =
            json!({ "min": [0.0, 0.0, 0.0], "max": [9.0, 9.0, 9.0], "size": [9.0, 9.0, 9.0] });
        let (mut bodies, mut made) = (json!({}), vec![]);
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let mut entry = json!({ "id": id, "faces_made": [] });
            if feature["type"] == "loft" {
                let body = feature["body"].as_str().unwrap();
                bodies[body] = json!({ "volume_mm3": 9000.0, "bbox_mm": bbox });
                entry["faces_made"] = json!([format!("{id}.end"), format!("{id}.start")]);
                let guides = feature["guides"].as_array().into_iter().flatten();
                entry["guides"] = guides
                    .map(|g| json!({ "line": g["line"], "side": g["side"], "mm": 0.02, "at_mm": 7.5 }))
                    .collect();
            }
            made.push(entry);
        }
        Ok(
            json!({ "part": request["part"], "bodies": bodies, "features": made,
            "references": [] }),
        )
    }

    fn query(&mut self, _request: &Value) -> Result<Value, ToolError> {
        unreachable!("the core reads the sizes from the lines")
    }

    fn export(
        &mut self,
        _request: &Value,
        _format: Format,
        _label: &acw_tools::geometry::FileLabel,
    ) -> Result<Exported, ToolError> {
        unreachable!("nothing is exported here")
    }
}

fn call(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let based_on = path.transactions().revision();
    let request = Request {
        tool,
        input: &input,
        confirmation: None,
        at: AT,
    };
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.hand(request, tool, based_on, &mut sinks)
}

fn done(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let made = call(path, tool, input);
    assert!(made.ok, "{tool}: {:?}", made.error);
    made
}

fn error(envelope: Envelope) -> ToolError {
    assert!(!envelope.ok, "{:?}", envelope.measure);
    envelope.error.unwrap()
}

/// How many pixels show a millimetre of the model, 1:7 of the real thing.
const PX: f64 = 5.0;

/// A project at 1:7 with a side view on XZ, a top view on XY and a front view
/// on YZ. Each has its point (0, 0) at the pixel (100, 400).
fn project() -> CommandPath {
    let mut state = ProjectState::new();
    let empty = json!({ "schema_version": 1, "part": "nose", "bodies": [], "features": [] });
    state
        .apply(
            &ChangeSet::default()
                .set_part("nose", empty)
                .set_scale(1.0 / 7.0),
        )
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel),
        Transactions::new(state, 1),
    );
    for (id, plane, file) in [
        ("side_view", "XZ", IMAGE),
        ("top_view", "XY", IMAGE),
        ("front_view", "YZ", OTHER),
    ] {
        let kept = json!({ "file": file, "name": "car.png", "bytes": 1200,
            "size_px": [1300, 800], "may_share": true });
        done(&mut path, "keep_reference", kept);
        done(
            &mut path,
            "set_blueprint",
            blueprint(id, plane, file, json!({})),
        );
    }
    path
}

/// A blueprint whose 1,000 pixels show 1,400 mm of the real thing.
fn blueprint(id: &str, plane: &str, file: &str, more: Value) -> Value {
    let mut laid = json!({ "file": file, "plane": plane, "from_px": [100, 400],
        "to_px": [1100, 400], "apart_mm": 1400, "full_size": true, "opacity_pct": 60 });
    for (key, value) in more.as_object().unwrap() {
        laid[key] = value.clone();
    }
    json!({ "id": id, "blueprint": laid })
}

/// Places of the model as the pixels that show them.
fn px(points: &[[f64; 2]]) -> Value {
    json!(
        points
            .iter()
            .map(|[x, y]| [100.0 + x * PX, 400.0 - y * PX])
            .collect::<Vec<_>>()
    )
}

const TOP: [[f64; 2]; 5] = [
    [0.0, 14.0],
    [2.0, 19.0],
    [25.0, 30.0],
    [110.0, 50.0],
    [200.0, 62.0],
];
const BOTTOM: [[f64; 2]; 4] = [[0.0, 14.0], [2.0, 10.0], [25.0, 7.0], [200.0, 10.0]];
const SIDE: [[f64; 2]; 5] = [
    [0.0, 0.0],
    [1.5, 9.0],
    [20.0, 20.0],
    [110.0, 34.0],
    [200.0, 55.0],
];

/// Half a tall outline, clicked from the bottom up: narrow at the top, its
/// widest place low.
const HALF: [[f64; 2]; 5] = [
    [0.0, 0.0],
    [30.0, 2.0],
    [40.0, 15.0],
    [20.0, 45.0],
    [0.0, 60.0],
];

fn line(id: &str, edge: &str, points: &[[f64; 2]]) -> Value {
    let view = match edge {
        "top" | "bottom" => "side_view",
        "front" => "front_view",
        _ => "top_view",
    };
    json!({ "part": "nose", "id": id, "intent": format!("The {edge} edge"), "blueprint": view,
        "edge": edge, "points_px": px(points) })
}

/// The project with the three lines of a nose.
fn traced() -> CommandPath {
    let mut path = project();
    done(&mut path, "trace_line", line("upper", "top", &TOP));
    done(&mut path, "trace_line", line("lower", "bottom", &BOTTOM));
    done(&mut path, "trace_line", line("left", "side", &SIDE));
    path
}

fn body(more: Value) -> Value {
    let mut input = json!({ "part": "nose", "id": "skin", "intent": "The nose" });
    for (key, value) in more.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

fn features(path: &CommandPath) -> Vec<Value> {
    let graph = path.transactions().state().part("nose").unwrap();
    graph["features"].as_array().unwrap().clone()
}

fn feature(path: &CommandPath, id: &str) -> Value {
    let all = features(path);
    all.into_iter().find(|f| f["id"] == id).unwrap()
}

/// The feature as the worker gets it, in millimetres.
fn resolved(path: &CommandPath, id: &str) -> Value {
    let state = path.transactions().state();
    let values = state.params().evaluate();
    let request = acw_core::rebuild::part_request(state, "nose", &values)
        .unwrap()
        .unwrap();
    let features = request["features"].as_array().unwrap();
    features.iter().find(|f| f["id"] == id).unwrap().clone()
}

/// The places the resolved closed curve of the sketch `id` runs through.
fn points(path: &CommandPath, id: &str) -> Vec<[f64; 2]> {
    let curve = &resolved(path, id)["entities"][0]["spline"];
    let curve = acw_core::spline::Spline::from_request(curve).unwrap();
    curve.pieces().iter().map(|piece| piece[0]).collect()
}

/// How far the resolved sketch `id` reaches: from where to where, each way.
fn span(path: &CommandPath, id: &str) -> [[f64; 2]; 2] {
    let entities = resolved(path, id)["entities"].clone();
    let spline = acw_core::spline::Spline::from_request(&entities[0]["spline"]).unwrap();
    let ends: Vec<[f64; 2]> = (spline.pieces().iter())
        .flat_map(|piece| [piece[0], piece[3]])
        .collect();
    [0, 1].map(|i| {
        let all = ends.iter().map(|at| at[i]);
        [
            all.clone().fold(f64::INFINITY, f64::min),
            all.fold(f64::NEG_INFINITY, f64::max),
        ]
    })
}

fn near(a: f64, b: f64, within: f64) -> bool {
    (a - b).abs() <= within
}

// ---- The lines ------------------------------------------------------------

#[test]
fn the_points_of_a_line_lie_where_the_blueprint_shows_them() {
    let mut path = project();
    let steps = path.transactions().undo_labels().count();
    // Clicked in any order: the line runs along the body.
    let mut mixed = TOP;
    mixed.swap(1, 3);
    let made = done(&mut path, "trace_line", line("upper", "top", &mixed));

    assert_eq!(path.transactions().undo_labels().count(), steps + 1);
    let sketch = feature(&path, "upper");
    assert_eq!(sketch["on"], json!({ "plane": "XZ" }));
    assert_eq!(sketch["traced"], "top");
    assert_eq!(sketch["drawn_over"], IMAGE);
    // F-103: the sizes of the real thing, divided by the scale.
    assert_eq!(
        sketch["entities"][0]["spline"]["points"],
        json!([
            ["0 mm", "98 mm / scale"],
            ["14 mm / scale", "133 mm / scale"],
            ["175 mm / scale", "210 mm / scale"],
            ["770 mm / scale", "350 mm / scale"],
            ["1400 mm / scale", "434 mm / scale"]
        ])
    );
    let measure = made.measure;
    assert_eq!(measure["point_count"], 5);
    assert_eq!(measure["span_mm"], json!([[0.0, 200.0], [14.0, 62.0]]));

    done(&mut path, "set_scale", json!({ "one_to": 10 }));
    assert!(near(span(&path, "upper")[0][1], 140.0, 1e-6));
}

#[test]
fn a_line_drawn_anew_keeps_its_name_and_its_place() {
    let mut path = traced();
    let flat = [[0.0, 20.0], [200.0, 40.0]];
    done(&mut path, "trace_line", line("upper", "top", &flat));
    let ids: Vec<Value> = features(&path).iter().map(|f| f["id"].clone()).collect();
    assert_eq!(ids, ["upper", "lower", "left"]);
    // Two points are a straight line.
    let sketch = feature(&path, "upper");
    assert_eq!(
        sketch["entities"],
        json!([{ "id": "edge", "line": {
            "from": ["0 mm", "140 mm / scale"], "to": ["1400 mm / scale", "280 mm / scale"] } }])
    );
    assert_eq!(sketch["intent"], "feature.nose.upper");
    let state = path.transactions().state();
    assert!(state.intent("edit.nose.upper.1").is_some());
}

#[test]
fn a_blunt_end_stands_upright_instead_of_swinging_out() {
    let mut path = project();
    let blunt = [[0.0, 10.0], [3.0, 28.0], [20.0, 32.0], [200.0, 36.0]];
    done(&mut path, "trace_line", line("upper", "top", &blunt));
    let spline = &feature(&path, "upper")["entities"][0]["spline"];
    assert_eq!(spline["start_angle"], "90 deg");
    assert_eq!(spline.get("end_angle"), None);
    let [[first, last], _] = span(&path, "upper");
    assert!(first >= 0.0 && last <= 200.0 + 1e-6);
}

#[test]
fn a_blueprint_that_is_no_real_thing_keeps_its_numbers() {
    let mut path = project();
    let drawn = json!({ "full_size": false, "apart_mm": 200, "at_mm": [30, 5], "offset_mm": -60 });
    done(
        &mut path,
        "set_blueprint",
        blueprint("side_view", "XZ", IMAGE, drawn),
    );
    done(
        &mut path,
        "trace_line",
        line("upper", "top", &[[0.0, 0.0], [100.0, 20.0]]),
    );
    let sketch = feature(&path, "upper");
    assert_eq!(sketch["on"], json!({ "plane": "XZ", "offset": "-60 mm" }));
    assert_eq!(
        sketch["entities"][0]["line"],
        json!({ "from": ["30 mm", "5 mm"], "to": ["130 mm", "25 mm"] })
    );
}

#[test]
fn a_line_that_cannot_be_one_says_why() {
    let mut path = traced();
    let mut refused = |input: Value| {
        let err = error(call(&mut path, "trace_line", input));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        let why = serde_json::to_value(&err.why).unwrap();
        (
            err.field.clone().unwrap_or_default(),
            why,
            err.message.clone(),
        )
    };

    // Two places above each other.
    let (field, why, message) = refused(line(
        "a",
        "top",
        &[[0.0, 10.0], [50.0, 20.0], [50.0, 30.0], [90.0, 20.0]],
    ));
    assert_eq!(field, "points_px");
    assert_eq!(
        why,
        json!({ "kind": "turns_round", "first": 2, "second": 3 })
    );
    assert!(message.contains("between its points 2 and 3"), "{message}");

    let mut wrong = line("a", "top", &TOP);
    wrong["blueprint"] = json!("top_view");
    let (field, why, _) = refused(wrong);
    assert_eq!(
        (field.as_str(), why),
        ("edge", json!({ "kind": "other_view", "needs": "side" }))
    );
    // The side view of this part lies on XZ, so its front view does not.
    let mut wrong = line("a", "front", &[[0.0, 60.0], [40.0, 30.0], [0.0, 0.0]]);
    wrong["blueprint"] = json!("side_view");
    assert_eq!(
        refused(wrong).1,
        json!({ "kind": "other_view", "needs": "front" })
    );

    let (_, why, _) = refused(line(
        "a",
        "front",
        &[[30.0, 60.0], [40.0, 30.0], [0.0, 0.0]],
    ));
    assert_eq!(why, json!({ "kind": "not_from_the_middle" }));

    let mut wrong = line("a", "top", &TOP);
    wrong["points_px"][2] = json!([1301, 20]);
    assert_eq!(refused(wrong).0, "points_px[2]");
    let mut wrong = line("a", "top", &TOP);
    wrong["blueprint"] = json!("rear_view");
    assert_eq!(refused(wrong).0, "blueprint");
    // The name of something else is not taken.
    done(&mut path, "add_traced_body", body(json!({})));
    let err = error(call(&mut path, "trace_line", line("skin", "top", &TOP)));
    assert!(err.message.contains("no traced line"), "{}", err.message);
}

/// The points are the user's: a model neither traces a line nor moves one.
#[test]
fn a_model_moves_no_point_of_a_traced_line() {
    let mut path = traced();
    done(&mut path, "trace_line", line("nose_on", "front", &HALF));
    let state = path.transactions().state();
    let registry = Registry::new();
    let agent = Context::agent(Phase::Act);
    let run = |tool: &str, input: Value| {
        let core: &dyn Executor = &CoreExecutor;
        error(registry.call(&agent, tool, &input, None, core, state))
    };
    let err = run("trace_line", line("upper", "top", &TOP));
    assert_eq!(err.code, ErrorCode::Denied);
    let moved = json!({ "part": "nose", "id": "upper", "upsert": [
        { "id": "edge", "line": { "from_mm": [0, 0], "to_mm": [200, 0] } }] });
    assert!(run("edit_sketch", moved).message.contains("ask the user"));
    let set = json!({ "part": "nose", "id": "upper", "set": { "on": { "plane": "XY" } } });
    assert!(run("set_feature", set).message.contains("ask the user"));
    // Nor by way of a slider, which it could move afterwards.
    let slider = json!({ "part": "nose", "id": "nose_on", "name": "lower_end",
        "field": "entities[edge].spline.end_angle_deg" });
    let err = run("make_parameter", slider.clone());
    assert!(err.message.contains("ask the user"), "{}", err.message);
    done(&mut path, "make_parameter", slider);
}

#[test]
fn the_summary_names_the_lines_and_no_file() {
    let path = traced();
    let state = path.transactions().state();
    let registry = Registry::new();
    let agent = Context::agent(Phase::Act);
    let made = registry.call(
        &agent,
        "get_model_summary",
        &json!({}),
        None,
        &CoreExecutor,
        state,
    );
    let traced = &made.measure["parts"][0]["traced"];
    assert_eq!(
        *traced,
        json!({ "upper": "top edge, X 0 to 200, Z 14 to 62 mm",
                "lower": "bottom edge, X 0 to 200, Z 6.63 to 14 mm",
                "left": "side edge, X 0 to 200, Y 0 to 55 mm" })
    );
    // NF-12: nothing of the file, not even its name.
    let asked = json!({ "part": "nose", "feature": "upper" });
    let made = registry.call(
        &agent,
        "get_model_summary",
        &asked,
        None,
        &CoreExecutor,
        state,
    );
    let text = serde_json::to_string(&made).unwrap();
    assert!(
        !text.contains(&IMAGE[..16]) && !text.contains("car.png"),
        "{text}"
    );
}

// ---- A body along them ----------------------------------------------------

#[test]
fn a_body_has_its_sizes_from_the_lines_in_one_undo_step() {
    let mut path = traced();
    let steps = path.transactions().undo_labels().count();
    let sections = json!([
        { "id": "front_of_cockpit", "at_mm": 110, "shape": "boxy" },
        { "id": "tip", "at_mm": 4, "shape": "round" }
    ]);
    let made = done(
        &mut path,
        "add_traced_body",
        body(json!({ "sections": sections, "wall_mm": 1.2 })),
    );

    assert_eq!(path.transactions().undo_labels().count(), steps + 1);
    let kinds: Vec<(Value, Value)> = features(&path)[3..]
        .iter()
        .map(|f| (f["type"].clone(), f["id"].clone()))
        .collect();
    let kinds: Vec<(&str, &str)> = (kinds.iter())
        .map(|(kind, id)| (kind.as_str().unwrap(), id.as_str().unwrap()))
        .collect();
    assert_eq!(
        kinds,
        [
            ("sketch", "skin_start"),
            ("sketch", "skin_tip"),
            ("sketch", "skin_front_of_cockpit"),
            ("sketch", "skin_end"),
            ("loft", "skin"),
            ("shell", "skin_hollow")
        ]
    );
    let loft = feature(&path, "skin");
    assert_eq!(
        loft["guides"],
        json!([{ "line": "upper", "side": "+Z" }, { "line": "lower", "side": "-Z" },
               { "line": "left", "side": "+Y", "mirrored": true }])
    );
    assert_eq!(
        feature(&path, "skin_hollow")["open"],
        json!([{ "face": "skin.end" }])
    );
    // At X 110 the lines were clicked, so the sizes are known to the last bit.
    let cockpit = feature(&path, "skin_front_of_cockpit");
    assert_eq!(
        cockpit["on"],
        json!({ "plane": "YZ", "offset": "770 mm / scale" })
    );
    let [wide, tall] = span(&path, "skin_front_of_cockpit");
    assert!(
        near(wide[1], 34.0, 0.01) && near(wide[0], -34.0, 0.01),
        "{wide:?}"
    );
    assert!(near(tall[1], 50.0, 0.01), "{tall:?}");

    let measure = made.measure;
    // Three walls of 1.2 mm have room from here on.
    let from = measure["from_mm"].as_f64().unwrap();
    assert!(from > 0.1 && from < 2.0, "{from}");
    assert_eq!(measure["left_out_mm"], json!(from));
    assert_eq!(measure["to_mm"], 200.0);
    assert_eq!(measure["along"], "X");
    let third = &measure["sections"][2];
    assert_eq!(third["sketch"], "skin_front_of_cockpit");
    assert_eq!(
        (&third["at_mm"], &third["width_mm"]),
        (&json!(110.0), &json!(68.0))
    );
    assert_eq!(
        measure["lines"][0],
        json!({ "line": "upper", "off_mm": 0.02, "at_mm": 7.5 })
    );

    // F-103: the body follows the scale with the lines, the wall does not.
    let [wide, _] = span(&path, "skin_front_of_cockpit");
    done(&mut path, "set_scale", json!({ "one_to": 14 }));
    let [half, _] = span(&path, "skin_front_of_cockpit");
    assert!(near(half[1] * 2.0, wide[1], 1e-6));
    assert_eq!(
        resolved(&path, "skin_front_of_cockpit")["on"]["offset_mm"],
        55.0
    );
    assert_eq!(resolved(&path, "skin_hollow")["thickness_mm"], 1.2);
}

#[test]
fn a_flat_underside_takes_the_place_of_a_traced_one() {
    let mut path = traced();
    let made = done(
        &mut path,
        "add_traced_body",
        body(json!({ "flat_at_mm": 5, "wall_mm": 1.2 })),
    );
    let loft = feature(&path, "skin");
    let lines: Vec<&Value> = loft["guides"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| &g["line"])
        .collect();
    assert_eq!(lines, ["upper", "left"]);
    assert_eq!(
        feature(&path, "skin_hollow")["open"],
        json!([{ "face": "skin.side[under]" }])
    );
    let section = feature(&path, "skin_end");
    assert_eq!(section["entities"][1]["id"], "under");
    // Upright where the skin meets the underside.
    assert_eq!(section["entities"][0]["spline"]["start_angle"], "90 deg");
    let [_, tall] = span(&path, "skin_end");
    assert!(
        near(tall[0], 5.0, 1e-3) && near(tall[1], 62.0, 0.01),
        "{tall:?}"
    );
    assert_eq!(made.measure["sections"][1]["height_mm"], 57.0);

    // Named beside it, the traced one stands against it.
    let both = json!({ "id": "again", "flat_at_mm": 5, "lines": ["upper", "lower", "left"] });
    let err = error(call(&mut path, "add_traced_body", body(both)));
    assert_eq!(err.field.as_deref(), Some("flat_at_mm"));
}

#[test]
fn a_traced_front_view_shapes_the_sections() {
    let mut path = traced();
    done(&mut path, "trace_line", line("nose_on", "front", &HALF));
    let spline = &feature(&path, "nose_on")["entities"][0]["spline"];
    assert_eq!(spline["points"][0], json!(["0 mm", "420 mm / scale"]));
    assert_eq!(
        (&spline["start_angle"], &spline["end_angle"]),
        (&json!("0 deg"), &json!("180 deg"))
    );

    done(&mut path, "add_traced_body", body(json!({})));
    let points = points(&path, "skin_end");
    // As wide and as high as the lines say, and widest where the front view
    // is: a quarter of the way up.
    let [wide, tall] = span(&path, "skin_end");
    assert!(
        near(wide[1], 55.0, 0.8) && near(wide[0], -55.0, 0.8),
        "{wide:?}"
    );
    assert!(
        near(tall[0], 10.0, 0.1) && near(tall[1], 62.0, 0.1),
        "{tall:?}"
    );
    let widest = points.iter().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
    assert!(near(widest[1], 10.0 + 52.0 / 4.0, 4.0), "{widest:?}");
    // Both halves are alike.
    for [x, y] in &points {
        assert!(
            points
                .iter()
                .any(|[a, b]| near(*a, -x, 1e-6) && near(*b, *y, 1e-6))
        );
    }
}

#[test]
fn the_other_side_may_have_a_line_of_its_own() {
    let mut path = traced();
    let other = [[0.0, 0.0], [20.0, -10.0], [200.0, -30.0]];
    done(&mut path, "trace_line", line("right", "other_side", &other));
    done(&mut path, "add_traced_body", body(json!({})));
    let loft = feature(&path, "skin");
    assert_eq!(
        loft["guides"].as_array().unwrap()[2..],
        [
            json!({ "line": "left", "side": "+Y" }),
            json!({ "line": "right", "side": "-Y" })
        ]
    );
    let [wide, _] = span(&path, "skin_end");
    assert!(
        near(wide[0], -30.0, 0.01) && near(wide[1], 55.0, 0.01),
        "{wide:?}"
    );
}

#[test]
fn a_body_along_y_stands_on_the_other_planes() {
    let mut path = project();
    for (id, plane) in [("side_view", "YZ"), ("front_view", "XZ")] {
        done(
            &mut path,
            "set_blueprint",
            blueprint(id, plane, IMAGE, json!({})),
        );
    }
    done(&mut path, "trace_line", line("upper", "top", &TOP));
    done(&mut path, "trace_line", line("lower", "bottom", &BOTTOM));
    // In the top view it runs up the image, 60 mm of it.
    let side = [[-2.0, 0.0], [-10.0, 10.0], [-15.0, 60.0]];
    done(&mut path, "trace_line", line("left", "side", &side));
    let made = done(&mut path, "add_traced_body", body(json!({})));
    assert_eq!(made.measure["along"], "Y");
    assert_eq!(made.measure["to_mm"], 60.0);
    assert_eq!(
        feature(&path, "skin")["guides"][2],
        json!({ "line": "left", "side": "-X", "mirrored": true })
    );
    // XZ faces against Y.
    assert_eq!(
        feature(&path, "skin_end")["on"],
        json!({ "plane": "XZ", "offset": "-420 mm / scale" })
    );
    let [wide, _] = span(&path, "skin_end");
    assert!(
        near(wide[0], -15.0, 0.01) && near(wide[1], 15.0, 0.01),
        "{wide:?}"
    );
}

#[test]
fn a_body_needs_lines_that_say_how_large_it_is() {
    let refused = |path: &mut CommandPath, more: Value| {
        let err = error(call(path, "add_traced_body", body(more)));
        assert_eq!(err.code, ErrorCode::InvalidInput);
        let why = serde_json::to_value(&err.why).unwrap();
        (
            err.field.clone().unwrap_or_default(),
            why,
            err.message.clone(),
        )
    };
    let mut path = project();
    let missing = |edge: &str| json!({ "kind": "no_line", "edge": edge });
    let (field, why, message) = refused(&mut path, json!({}));
    assert_eq!((field.as_str(), why), ("lines", missing("top")));
    assert!(message.contains("ask the user"), "{message}");
    done(&mut path, "trace_line", line("upper", "top", &TOP));
    assert_eq!(refused(&mut path, json!({})).1, missing("side"));
    done(&mut path, "trace_line", line("left", "side", &SIDE));
    assert_eq!(refused(&mut path, json!({})).1, missing("bottom"));
    done(&mut path, "trace_line", line("lower", "bottom", &BOTTOM));

    // A sketch of the assistant's own is no line of the user's.
    let drawn = json!({ "part": "nose", "id": "mine", "intent": "An edge of my own", "on": { "plane": "XZ" },
        "entities": [{ "id": "l", "line": { "from_mm": [0, 60], "to_mm": [200, 60] } }] });
    done(&mut path, "add_sketch", drawn);
    let (field, _, message) = refused(&mut path, json!({ "lines": ["mine", "lower", "left"] }));
    assert_eq!(field, "lines[0]");
    assert!(message.contains("user's own lines"), "{message}");

    done(
        &mut path,
        "trace_line",
        line("higher", "top", &[[0.0, 20.0], [200.0, 70.0]]),
    );
    assert_eq!(
        refused(&mut path, json!({})).1,
        json!({ "kind": "several_lines", "edge": "top", "lines": "upper, higher" })
    );
    let named = json!(["upper", "lower", "left"]);
    let with = |more: Value| {
        let mut input = json!({ "lines": named });
        for (key, value) in more.as_object().unwrap() {
            input[key] = value.clone();
        }
        input
    };

    let (field, why, _) = refused(&mut path, with(json!({ "to_mm": 230 })));
    assert_eq!(
        (field.as_str(), why),
        (
            "to_mm",
            json!({ "kind": "out_of_range", "least": "0", "most": "200" })
        )
    );
    let far = json!({ "sections": [{ "id": "tail", "at_mm": 260 }] });
    assert_eq!(refused(&mut path, with(far)).0, "sections[0].at_mm");
    let twice = json!({ "sections": [{ "id": "a", "at_mm": 80 }, { "id": "b", "at_mm": 81 }] });
    assert_eq!(refused(&mut path, with(twice)).0, "sections");

    // Lines that come together half way.
    let waist = [[0.0, 14.0], [100.0, 47.5], [200.0, 10.0]];
    done(&mut path, "trace_line", line("lower", "bottom", &waist));
    let (_, why, _) = refused(&mut path, with(json!({})));
    assert_eq!(why["kind"], "lines_too_close");
    assert_eq!((&why["along"], &why["least"]), (&json!("X"), &json!("2")));

    done(
        &mut path,
        "trace_line",
        line("lower", "bottom", &[[210.0, 0.0], [230.0, 0.0]]),
    );
    assert_eq!(
        refused(&mut path, with(json!({}))).1,
        json!({ "kind": "no_shared_stretch" })
    );

    let same = [[0.0, 0.0], [20.0, 10.0], [200.0, 30.0]];
    done(&mut path, "trace_line", line("lower", "bottom", &BOTTOM));
    done(&mut path, "trace_line", line("right", "other_side", &same));
    let four = json!({ "lines": ["upper", "lower", "left", "right"] });
    assert_eq!(
        refused(&mut path, four).1,
        json!({ "kind": "same_side", "first": "left", "second": "right" })
    );
}

/// The second body of a part takes the lines the first left over.
#[test]
fn a_line_that_a_body_follows_is_not_taken_again() {
    let mut path = traced();
    done(&mut path, "add_traced_body", body(json!({})));
    let err = error(call(
        &mut path,
        "add_traced_body",
        body(json!({ "id": "more" })),
    ));
    let why = serde_json::to_value(&err.why).unwrap();
    assert_eq!(why, json!({ "kind": "no_line", "edge": "top" }));
    let again = json!({ "id": "more", "lines": ["upper", "lower", "left"] });
    done(&mut path, "add_traced_body", body(again));
    assert_eq!(feature(&path, "more")["body"], "more");
}

/// F-709: the license of the image goes with the line, also after the
/// blueprint is gone, and what nothing uses goes.
#[test]
fn the_image_is_known_as_long_as_a_line_was_drawn_over_it() {
    let mut path = traced();
    let known = |path: &CommandPath| {
        let state = path.transactions().state();
        let files: Vec<String> = state
            .references()
            .map(|(file, _)| file.to_owned())
            .collect();
        files
    };
    for id in ["side_view", "top_view", "front_view"] {
        done(&mut path, "set_blueprint", json!({ "id": id }));
    }
    assert_eq!(known(&path), [IMAGE]);
    // The body stays on its lines.
    done(&mut path, "add_traced_body", body(json!({})));
}

/// What a loft follows stays with it when it is edited.
#[test]
fn an_edit_of_the_body_keeps_its_lines_and_says_how_near_it_is() {
    let mut path = traced();
    done(&mut path, "add_traced_body", body(json!({})));
    let set = json!({ "part": "nose", "id": "skin", "set": { "operation": "new" } });
    let made = done(&mut path, "set_feature", set);
    assert_eq!(
        feature(&path, "skin")["guides"].as_array().unwrap().len(),
        3
    );
    assert_eq!(made.measure["lines"][2]["line"], "left");
}

/// The names the app gives by itself make room for the caller's.
#[test]
fn a_section_may_have_any_name() {
    let mut path = traced();
    let sections = json!([
        { "id": "end", "at_mm": 40 },
        { "id": "start", "at_mm": 80 },
        { "id": "hollow", "at_mm": 120 },
        { "id": "end_2", "at_mm": 160 }
    ]);
    let more = json!({ "sections": sections, "wall_mm": 1.2 });
    done(&mut path, "add_traced_body", body(more));
    assert_eq!(
        feature(&path, "skin")["profiles"],
        json!([
            "skin_start_2",
            "skin_end",
            "skin_start",
            "skin_hollow",
            "skin_end_2",
            "skin_end_3"
        ])
    );
    assert_eq!(feature(&path, "skin_hollow_2")["type"], "shell");
}

/// A mirror image and the pieces a part is printed in have its lines too, and
/// they are listed once.
#[test]
fn a_part_that_follows_another_has_no_lines_of_its_own() {
    let mut path = traced();
    done(&mut path, "add_traced_body", body(json!({})));
    let mirrored = json!({ "part": "nose_right", "of": "nose", "intent": "The other one" });
    done(&mut path, "mirror_part", mirrored);
    let state = path.transactions().state();
    assert_eq!(acw_tools::traced::lines(state, "nose").len(), 3);
    assert!(acw_tools::traced::lines(state, "nose_right").is_empty());

    let mut split = state.clone();
    let mut whole = state.part("nose").unwrap().clone();
    whole["split"] = json!({ "cuts": [{ "id": "c1", "across": "X", "at": "100 mm" }] });
    let piece = |id: &str, number: u32, side: &str| {
        json!({ "schema_version": 1, "part": id, "bodies": [], "features": [], "piece": {
            "of": "nose", "number": number, "sides": { "c1": side }, "intent": "i-2" } })
    };
    let change = ChangeSet::default()
        .set_part("nose", whole)
        .set_part("nose_1", piece("nose_1", 1, "before"))
        .set_part("nose_2", piece("nose_2", 2, "after"));
    split.apply(&change).unwrap();
    let copied = split.part("nose_1").unwrap()["features"].as_array();
    assert!(copied.unwrap().iter().any(|f| f["id"] == "upper"));
    let listed = ["nose", "nose_1"].map(|id| acw_tools::traced::lines(&split, id).len());
    assert_eq!(listed, [3, 0]);
}

// ---- A line drawn anew under a body ---------------------------------------

/// Where the section `id` stands along X, in millimetres.
fn stands(path: &CommandPath, id: &str) -> f64 {
    resolved(path, id)["on"]["offset_mm"].as_f64().unwrap()
}

/// The upper and the lower edge, with their last point at `end` in place of
/// 200 mm.
fn until(end: f64) -> [Value; 2] {
    let ending = |points: &[[f64; 2]]| {
        let mut points = points.to_vec();
        points.last_mut().unwrap()[0] = end;
        points
    };
    [
        line("upper", "top", &ending(&TOP)),
        line("lower", "bottom", &ending(&BOTTOM)),
    ]
}

/// The end of a body goes with the lines, inward and out again, and each
/// section keeps the shape it had.
#[test]
fn the_ends_of_a_body_go_with_a_line_that_is_drawn_anew() {
    let mut path = traced();
    let sections = json!([{ "id": "cockpit", "at_mm": 100, "shape": "boxy" }]);
    let more = json!({ "sections": sections, "wall_mm": 1.2 });
    done(&mut path, "add_traced_body", body(more));
    let was = features(&path);
    let start = stands(&path, "skin_start");
    let height = |path: &CommandPath, x: f64| {
        let lines = acw_tools::traced::lines(path.transactions().state(), "nose");
        let mut curve = lines[0].curve.iter();
        curve.find(|at| at[0] >= x).unwrap()[1]
    };
    let before = height(&path, 100.0);
    let steps = path.transactions().undo_labels().count();

    let [upper, lower] = until(150.0);
    done(&mut path, "trace_line", upper);
    assert_eq!(path.transactions().undo_labels().count(), steps + 1);
    assert_eq!(stands(&path, "skin_end"), 150.0);
    assert_eq!(stands(&path, "skin_cockpit"), 100.0);
    assert_eq!(stands(&path, "skin_start"), start);
    // It ends as high as the line does, and as wide as the side is there.
    let [wide, tall] = span(&path, "skin_end");
    assert!(near(tall[1], 62.0, 0.01), "{tall:?}");
    assert!(wide[1] > 34.0 && wide[1] < 50.0, "{wide:?}");
    // The section that stays is as high as the new line, still a box, and
    // still follows the scale.
    let [_, tall] = span(&path, "skin_cockpit");
    assert!(near(tall[1], height(&path, 100.0), 0.1), "{tall:?}");
    assert!((tall[1] - before).abs() > 0.3, "{tall:?}, {before}");
    let corner = points(&path, "skin_cockpit")[2];
    let share = (corner[1] - (tall[0] + tall[1]) / 2.0) * 2.0;
    assert!(near(
        share / (tall[1] - tall[0]),
        0.5f64.sqrt().sqrt(),
        0.01
    ));
    let end = feature(&path, "skin_end");
    assert_eq!(end["on"]["offset"], "1050 mm / scale");

    // Out again: the lower edge is the longer one now, then both.
    done(&mut path, "trace_line", lower);
    assert_eq!(stands(&path, "skin_end"), 150.0);
    for again in until(200.0) {
        done(&mut path, "trace_line", again);
    }
    assert_eq!(features(&path), was);
}

/// The user's own end of a body stays where it is, as long as the lines reach
/// it, and so does what the user changed in a section.
#[test]
fn what_the_user_set_stays_when_a_line_is_drawn_anew() {
    let mut path = traced();
    let sections = json!([{ "id": "mount", "at_mm": 60 }, { "id": "cockpit", "at_mm": 90 }]);
    let more = json!({ "from_mm": 30, "to_mm": 160, "sections": sections });
    done(&mut path, "add_traced_body", body(more));
    let square = json!({ "part": "nose", "id": "skin_mount", "set": {
        "entities": [{ "id": "box", "rect": { "centre_mm": [0, 20], "length_mm": 30, "width_mm": 20 } }] } });
    done(&mut path, "set_feature", square);
    done(
        &mut path,
        "set_parameter",
        json!({ "name": "cockpit_at", "value": "90 mm", "intent": "Where it is" }),
    );
    let follows = json!({ "part": "nose", "id": "skin_cockpit", "set": {
        "on": { "plane": "YZ", "offset_mm": { "expr": "cockpit_at" } } } });
    done(&mut path, "set_feature", follows);
    let mount = feature(&path, "skin_mount");

    let [upper, _] = until(170.0);
    done(&mut path, "trace_line", upper);
    assert_eq!(
        (stands(&path, "skin_start"), stands(&path, "skin_end")),
        (30.0, 160.0)
    );
    let [upper, _] = until(130.0);
    done(&mut path, "trace_line", upper);
    assert_eq!(stands(&path, "skin_end"), 130.0);
    assert_eq!(feature(&path, "skin_mount"), mount);
    assert_eq!(feature(&path, "skin_cockpit")["on"]["offset"], "cockpit_at");
}

/// A line that ends before a section the user named is refused, and says
/// which section.
#[test]
fn a_line_is_not_drawn_shorter_than_to_the_last_section() {
    let mut path = traced();
    let sections = json!([{ "id": "cockpit", "at_mm": 180 }]);
    done(
        &mut path,
        "add_traced_body",
        body(json!({ "sections": sections })),
    );
    let was = features(&path);
    let [upper, _] = until(150.0);
    let err = error(call(&mut path, "trace_line", upper));
    assert_eq!(err.field.as_deref(), Some("points_px"));
    assert_eq!(
        serde_json::to_value(&err.why).unwrap(),
        json!({ "kind": "section_beyond", "section": "skin_cockpit" })
    );
    assert_eq!(features(&path), was);
    // Lines that leave no body between them say so, at the points too.
    let low: Vec<[f64; 2]> = TOP.iter().map(|[x, y]| [*x, y / 6.0]).collect();
    let err = error(call(&mut path, "trace_line", line("upper", "top", &low)));
    assert_eq!(err.field.as_deref(), Some("points_px"));
    let why = serde_json::to_value(&err.why).unwrap();
    assert_eq!(why["kind"], "lines_too_close");
}

/// No guide of the loft follows a line in the front view, so its new outline
/// goes into the sections that had the old one.
#[test]
fn a_front_view_drawn_anew_shapes_the_sections_again() {
    for flat in [false, true] {
        let mut path = traced();
        done(&mut path, "trace_line", line("nose_on", "front", &HALF));
        let sections = json!([
            { "id": "front", "at_mm": 40 },
            { "id": "cockpit", "at_mm": 100, "shape": "boxy" },
            { "id": "back", "at_mm": 160 }
        ]);
        let mut more = json!({ "sections": sections });
        if flat {
            more["flat_at_mm"] = json!(2);
        }
        done(&mut path, "add_traced_body", body(more));
        let followed = |path: &CommandPath| {
            let lines = acw_tools::traced::lines(path.transactions().state(), "nose");
            let followed = lines.iter().filter(|line| line.followed);
            followed
                .map(|line| line.feature.clone())
                .collect::<Vec<_>>()
        };
        let all: &[&str] = if flat {
            &["upper", "left", "nose_on"]
        } else {
            &["upper", "lower", "left", "nose_on"]
        };
        assert_eq!(followed(&path), all);
        let was = features(&path);

        // The widest place goes up from a quarter to three.
        let high: Vec<[f64; 2]> = HALF.iter().map(|[y, z]| [*y, 60.0 - z]).collect();
        done(&mut path, "trace_line", line("nose_on", "front", &high));
        let widest = |path: &CommandPath| {
            let points = points(path, "skin_end");
            let widest = points.iter().max_by(|a, b| a[0].total_cmp(&b[0]));
            widest.unwrap()[1]
        };
        if !flat {
            assert!(widest(&path) > 40.0, "{}", widest(&path));
        }
        assert_ne!(feature(&path, "skin_end"), was[was.len() - 2]);
        assert_eq!(followed(&path), all);
        // The one the caller gave another shape keeps it.
        let cockpit = was.iter().find(|f| f["id"] == "skin_cockpit").unwrap();
        assert_eq!(&feature(&path, "skin_cockpit"), cockpit);
        done(&mut path, "trace_line", line("nose_on", "front", &HALF));
        assert_eq!(features(&path), was);
    }
}

/// Along Y the planes face the other way.
#[test]
fn a_body_along_y_goes_with_its_lines_too() {
    let mut path = project();
    let turned = blueprint("side_view", "YZ", IMAGE, json!({}));
    done(&mut path, "set_blueprint", turned);
    done(&mut path, "trace_line", line("upper", "top", &TOP));
    let side = |end: f64| line("left", "side", &[[-2.0, 0.0], [-10.0, 10.0], [-15.0, end]]);
    done(&mut path, "trace_line", side(60.0));
    done(
        &mut path,
        "add_traced_body",
        body(json!({ "flat_at_mm": 5, "wall_mm": 1.2 })),
    );
    done(&mut path, "trace_line", side(48.0));
    assert_eq!(stands(&path, "skin_end"), -48.0);
    let [wide, tall] = span(&path, "skin_end");
    assert!(near(wide[1], 15.0, 0.01), "{wide:?}");
    assert!(near(tall[0], 5.0, 1e-6) && tall[1] < 40.0, "{tall:?}");
}
