//! The recovery test set (AC-18): changes that fail in the real kernel, by
//! a fillet or a shell, a boolean, and a broken reference. Each gets at
//! least one offered fix that rebuilds, and the model stays in its last
//! good state throughout (F-214, UC-11).
//!
//! The tests need the geometry worker's Python, named by `ACW_PYTHON`, as
//! the ones in `rebuild.rs` do:
//!
//! ```text
//! ACW_PYTHON=target/python-runtime/python/bin/python3 \
//!     cargo test -p acw-app --test recovery -- --ignored --nocapture
//! ```

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use acw_core::ProjectState;
use acw_core::transaction::NoJournal;
use acw_tools::{
    ChangeFate, CommandPath, Context, Envelope, ErrorCode, Fix, MemoryLog, Phase, Request, Shown,
    Sinks,
};
use common::open;
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

fn request<'a>(tool: &'a str, input: &'a Value) -> Request<'a> {
    Request {
        tool,
        input,
        confirmation: None,
        at: AT,
    }
}

fn hand(path: &mut CommandPath, tool: &str, input: &Value) -> Envelope {
    let based_on = path.transactions().revision();
    let click = path.user_clicked(&Context::user(), tool, input);
    path.hand(
        Request {
            confirmation: click.as_ref(),
            ..request(tool, input)
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

/// The solids of `part` as the committed model rebuilds it, or None when it
/// does not.
fn solids(path: &mut CommandPath, part: &str) -> Option<u64> {
    path.shown(Some(part)).into_iter().find_map(|(id, shown)| {
        let Shown::Request {
            outcome: Some(Ok(built)),
            ..
        } = shown
        else {
            return None;
        };
        (id == part).then(|| built["bodies"]["main"]["solids"].as_u64())?
    })
}

fn rebuilds(path: &mut CommandPath, part: &str) -> bool {
    solids(path, part).is_some()
}

/// A change that fails, and what the core has to offer for it.
struct Case {
    name: &'static str,
    project: &'static str,
    /// Edits made first, which work.
    before: Vec<(&'static str, Value)>,
    tool: &'static str,
    input: Value,
    code: ErrorCode,
    part: &'static str,
    feature: &'static str,
    /// The fixes, as their labels, in order.
    fixes: &'static [&'static str],
}

/// Refuses the change, checks the fixes, and tries every one of them as
/// the window does: preview, back to the last good state, and at the end
/// accept the first and undo it.
fn check(case: Case, scratch: &std::path::Path) {
    let name = case.name;
    let mut path = open(case.project, scratch);
    for (tool, input) in &case.before {
        let made = hand(&mut path, tool, input);
        assert!(made.ok, "{name}: {tool}: {:?}", made.error);
    }
    let good = path.transactions().state().clone();
    let revision = path.transactions().revision();

    let refused = hand(&mut path, case.tool, &case.input);
    let err = refused.error.expect(name);
    assert_eq!(err.code, case.code, "{name}: {err}");
    assert_eq!(err.part.as_deref(), Some(case.part), "{name}: {err}");
    assert_eq!(err.feature.as_deref(), Some(case.feature), "{name}: {err}");

    let mut search = path.take_search().expect(name);
    while path.search(&mut search) {}
    let fixes = search.fixes();
    let labels: Vec<&str> = fixes.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(labels, case.fixes, "{name}");
    // The last good state is the model all along.
    assert_eq!(path.transactions().state(), &good, "{name}");
    assert_eq!(path.transactions().revision(), revision, "{name}");
    assert!(rebuilds(&mut path, case.part), "{name}");

    for fix in &fixes {
        preview(&mut path, fix, name);
        assert_ne!(path.transactions().view(), &good, "{name}: {}", fix.label);
        path.reject(&Context::user(), AT, &mut MemoryLog::default())
            .unwrap();
        assert_eq!(path.transactions().state(), &good, "{name}");
    }

    preview(&mut path, &fixes[0], name);
    let mut log = MemoryLog::default();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let accepted = path
        .accept(&Context::user(), &fixes[0].label, AT, &mut sinks)
        .unwrap();
    let accepted = accepted.expect(name);
    // In one piece: two sides that touched hold together (ACW-197).
    assert_eq!(solids(&mut path, case.part), Some(1), "{name}");
    // One undo step takes the fix back, whatever it was made of.
    path.undo(acw_tools::Actor::User, accepted, AT, &mut sinks)
        .unwrap();
    let undone = path.transactions().state();
    assert!(same_model(undone, &good), "{name}");
    assert!(rebuilds(&mut path, case.part), "{name}");
}

fn same_model(a: &ProjectState, b: &ProjectState) -> bool {
    a.part_ids().eq(b.part_ids())
        && a.part_ids().all(|id| a.part(id) == b.part(id))
        && a.params() == b.params()
}

/// Opens the fix as a preview: its calls in a staged workspace.
fn preview(path: &mut CommandPath, fix: &Fix, name: &str) {
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin_recovery(revision, AT, &mut log).unwrap();
    for call in &fix.calls {
        let done = path.call(&Context::user(), request(&call.tool, &call.input), &mut log);
        assert!(done.ok, "{name}: {}: {:?}", fix.label, done.error);
    }
}

fn line(id: &str, from: [f64; 2], to: [f64; 2]) -> Value {
    json!({ "id": id, "line": { "from_mm": from, "to_mm": to } })
}

/// A rectangle from the origin whose sides carry `ids`: front, right, back
/// and left.
fn outline(ids: [&str; 4], [x, y]: [f64; 2]) -> Value {
    json!([
        line(ids[0], [0.0, 0.0], [x, 0.0]),
        line(ids[1], [x, 0.0], [x, y]),
        line(ids[2], [x, y], [0.0, y]),
        line(ids[3], [0.0, y], [0.0, 0.0]),
    ])
}

/// The tray with its bottom edges rounded by 2 mm before it is hollowed. The
/// corners alone would take any wall (ACW-200).
fn soft_sole() -> Vec<(&'static str, Value)> {
    vec![
        (
            "add_fillet",
            json!({ "part": "tray", "id": "sole", "intent": "A soft bottom edge",
                    "edges": [{ "id": "rim", "edge": ["box.start", "box.side[e_front]"] }],
                    "radius_mm": 2 }),
        ),
        (
            "set_feature",
            json!({ "part": "tray", "id": "sole", "move_after": "corners" }),
        ),
    ]
}

/// A new part `neck`: a smooth loft from a square foot of 20 mm through a
/// circle of the same width to one of 30 mm.
fn neck() -> Vec<(&'static str, Value)> {
    let ring = |d: f64| json!([{ "id": "c", "circle": { "centre_mm": [10, 10], "d_mm": d } }]);
    let square = outline(["e_front", "e_right", "e_back", "e_left"], [20.0, 20.0]);
    let sketch = |id: &str, z: f64, entities: Value| {
        (
            "add_sketch",
            json!({ "part": "neck", "id": id, "intent": "A section of the neck",
                    "on": { "plane": "XY", "offset_mm": z }, "entities": entities }),
        )
    };
    vec![
        ("create_part", json!({ "part": "neck" })),
        sketch("foot", 0.0, square),
        sketch("waist", 20.0, ring(20.0)),
        sketch("mouth", 40.0, ring(30.0)),
        (
            "add_loft",
            json!({ "part": "neck", "id": "body", "intent": "The neck",
                    "profiles": ["foot", "waist", "mouth"], "operation": "new" }),
        ),
    ]
}

/// A project's target, and a new part `block` in it: `length` along the
/// first axis from the origin, 20 mm the other way and 10 mm high.
fn block(length: Value, middle: Value) -> Vec<(&'static str, Value)> {
    let mut made = vec![
        (
            "set_target",
            json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
        ),
        ("create_part", json!({ "part": "block" })),
    ];
    made.extend(drawn("base", json!([middle, 10]), json!([length, 20]), 0));
    made.push(("add_extrude", extruded("base", "new")));
    made
}

/// The sketch of a rectangle `size` large at `centre`, `high` above the XY
/// plane, for [`extruded`].
fn drawn(id: &str, centre: Value, size: Value, high: i32) -> Vec<(&'static str, Value)> {
    vec![(
        "add_sketch",
        json!({ "part": "block", "id": format!("{id}_s"), "intent": "An outline",
                "on": { "plane": "XY", "offset_mm": high },
                "entities": [{ "id": "r", "rect": { "centre_mm": centre,
                               "length_mm": size[0], "width_mm": size[1] } }] }),
    )]
}

/// The outline of [`drawn`] pulled up by 10 mm.
fn extruded(id: &str, operation: &str) -> Value {
    json!({ "part": "block", "id": id, "intent": "Moves the outline up",
            "profile": format!("{id}_s"), "distance_mm": 10, "operation": operation })
}

/// `calls` one after another.
fn all(calls: Vec<Vec<(&'static str, Value)>>) -> Vec<(&'static str, Value)> {
    calls.into_iter().flatten().collect()
}

/// A drum as a helper body of its own in the `grooved` plate, `depth` deep
/// from below. The plate is 60 x 40 mm, so the drum covers all of it.
fn drum(depth: f64) -> Vec<(&'static str, Value)> {
    vec![
        (
            "add_sketch",
            json!({ "part": "grooved", "id": "drum_s", "intent": "The drum's outline",
                    "on": { "plane": "XY" },
                    "entities": [{ "id": "c", "circle": { "centre_mm": [30, 20], "d_mm": 200 } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": "grooved", "id": "drum", "intent": "A drum to cut with",
                    "profile": "drum_s", "distance_mm": depth, "operation": "new",
                    "body": "cutter" }),
        ),
    ]
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_failed_fillet_or_shell_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let cases = [
        Case {
            name: "a corner radius wider than half the deck",
            project: "fifty",
            before: vec![],
            tool: "set_parameter",
            input: json!({ "name": "corner_r", "value": "60 mm" }),
            code: ErrorCode::KernelFailed,
            part: "deck",
            feature: "corners",
            fixes: &[
                "Set corner_r to 32.5 mm instead of 60 mm",
                "Remove corners, and make the change",
            ],
        },
        Case {
            name: "a new fillet larger than its edge",
            project: "blends",
            before: vec![],
            tool: "add_fillet",
            input: json!({ "part": "cleat", "id": "back_round", "intent": "A soft back edge",
                           "edges": [{ "id": "b", "edge": ["block.end", "block.side[e_back]"] }],
                           "radius_mm": 12 }),
            code: ErrorCode::KernelFailed,
            part: "cleat",
            feature: "back_round",
            fixes: &["Set back_round's radius to 6 mm instead of 12 mm"],
        },
        Case {
            name: "a part too thin for the bevel it has",
            project: "blends",
            before: vec![],
            tool: "set_parameter",
            input: json!({ "name": "cleat_h", "value": "1.5 mm" }),
            code: ErrorCode::KernelFailed,
            part: "cleat",
            feature: "bevel",
            fixes: &[
                "Set bevel_top to 0.5 mm instead of 2 mm and bevel_front to 1 mm instead of \
                 4 mm, and make the change",
                "Remove bevel, and make the change",
            ],
        },
        Case {
            name: "a shell whose wall is thicker than the rounded sole",
            project: "blends",
            before: soft_sole(),
            tool: "set_parameter",
            input: json!({ "name": "wall_t", "value": "5 mm" }),
            code: ErrorCode::KernelFailed,
            part: "tray",
            feature: "tray",
            fixes: &[
                "Set wall_t to 1.94 mm instead of 5 mm",
                "Build tray before sole, and make the change",
                "Remove tray, post_sketch and post, and make the change",
            ],
        },
        Case {
            name: "a new shell opened at a rounded rim",
            project: "blends",
            before: vec![],
            tool: "add_shell",
            input: json!({ "part": "cleat", "id": "hollow", "intent": "Save material",
                           "open": [{ "face": "block.start" }], "thickness_mm": 1.2 }),
            code: ErrorCode::KernelFailed,
            part: "cleat",
            feature: "hollow",
            fixes: &["Build feet after hollow, and make the change"],
        },
        Case {
            // The kernel calls it valid, and it could not be exported (ACW-196).
            name: "a new fillet whose corner cannot be meshed",
            project: "blends",
            before: neck(),
            tool: "add_fillet",
            input: json!({ "part": "neck", "id": "rim", "intent": "A soft rim",
                           "edges": [{ "id": "top", "edge": ["body.end", "body.side[e_front]"],
                                       "expect": "all" }],
                           "radius_mm": 4 }),
            code: ErrorCode::KernelFailed,
            part: "neck",
            feature: "rim",
            fixes: &["Set rim's radius to 2 mm instead of 4 mm"],
        },
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_failed_boolean_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let bite = json!({ "part": "grooved", "id": "bite", "intent": "Cut the drum out",
                       "operation": "cut", "tool": "cutter" });
    let mut with_bite = drum(2.0);
    with_bite.push(("add_boolean", bite.clone()));
    let cases = [
        Case {
            name: "a cut with a helper body that leaves nothing",
            project: "split",
            before: drum(20.0),
            tool: "add_boolean",
            input: bite,
            code: ErrorCode::KernelFailed,
            part: "grooved",
            feature: "bite",
            fixes: &["Set drum's distance to 5 mm instead of 20 mm, and make the change"],
        },
        Case {
            name: "a helper body that grows past the part",
            project: "split",
            before: with_bite,
            tool: "set_feature",
            input: json!({ "part": "grooved", "id": "drum", "set": { "distance_mm": 30 } }),
            code: ErrorCode::KernelFailed,
            part: "grooved",
            feature: "bite",
            fixes: &[
                "Set drum's distance to 4.8 mm instead of 30 mm",
                "Remove bite, and make the change",
            ],
        },
        Case {
            name: "a cut extrude that leaves nothing",
            project: "split",
            before: drum(2.0),
            tool: "add_extrude",
            input: json!({ "part": "grooved", "id": "gone", "intent": "A lower plate",
                           "profile": "drum_s", "distance_mm": 20, "operation": "cut" }),
            code: ErrorCode::KernelFailed,
            part: "grooved",
            feature: "gone",
            fixes: &["Set gone's distance to 5 mm instead of 20 mm"],
        },
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// ACW-197: two sides of a part that meet only along an edge are refused
/// where they are made, and hold together after the fix. PLA on a P1S needs
/// a wall of 0.84 mm: two lines of 0.42 mm.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_joint_along_an_edge_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let touches = |name, before, tool, input, feature, fixes| Case {
        name,
        project: "blends",
        before,
        tool,
        input,
        code: ErrorCode::KernelFailed,
        part: "block",
        feature,
        fixes,
    };
    let square = || block(json!(20), json!(10));
    let first_cut = |centre: Value, size: Value| {
        let mut made = drawn("one", centre, size, 0);
        made.push(("add_extrude", extruded("one", "cut")));
        made
    };
    let cases = [
        touches(
            "a block diagonally beside a block",
            all(vec![
                square(),
                drawn("two", json!([25, 25]), json!([10, 10]), 0),
            ]),
            "add_extrude",
            extruded("two", "add"),
            "two",
            &[
                "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together, \
              and make the change",
            ],
        ),
        touches(
            "two opposite quarters cut away",
            all(vec![
                square(),
                first_cut(json!([5, 5]), json!([10, 10])),
                drawn("two", json!([15, 15]), json!([10, 10]), 0),
            ]),
            "add_extrude",
            extruded("two", "cut"),
            "two",
            &[
                "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together, \
              and make the change",
            ],
        ),
        touches(
            "two pockets that meet at one upright edge",
            all(vec![
                square(),
                first_cut(json!([7, 7]), json!([6, 6])),
                drawn("two", json!([13, 13]), json!([6, 6]), 0),
            ]),
            "add_extrude",
            extruded("two", "cut"),
            "two",
            &[
                "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together, \
              and make the change",
            ],
        ),
        touches(
            "a block lifted until it meets the other along an edge",
            all(vec![
                square(),
                drawn("two", json!([25, 10]), json!([10, 20]), 8),
                vec![("add_extrude", extruded("two", "add"))],
            ]),
            "set_feature",
            json!({ "part": "block", "id": "two_s",
                    "set": { "on": { "plane": "XY", "offset_mm": 10 } } }),
            "two",
            &[
                "Add 0.84 mm of material at two.side[r.west], so that the two sides hold together, \
              and make the change",
                "Remove two, and make the change",
            ],
        ),
        touches(
            "a length that ends at the other block's edge",
            all(vec![
                vec![(
                    "set_parameter",
                    json!({ "name": "base_l", "value": "24 mm" }),
                )],
                block(json!({ "expr": "base_l" }), json!({ "expr": "base_l / 2" })),
                drawn("two", json!([25, 25]), json!([10, 10]), 0),
                vec![("add_extrude", extruded("two", "add"))],
            ]),
            "set_parameter",
            json!({ "name": "base_l", "value": "20 mm" }),
            "two",
            &[
                "Set base_l to 20.84 mm instead of 20 mm, so that the two sides hold together",
                "Remove two, and make the change",
            ],
        ),
        touches(
            "a block slid along the other's edge to its corner",
            all(vec![
                vec![(
                    "set_parameter",
                    json!({ "name": "along", "value": "20 mm" }),
                )],
                square(),
                drawn("two", json!([{ "expr": "along" }, 25]), json!([10, 10]), 0),
                vec![("add_extrude", extruded("two", "add"))],
            ]),
            "set_parameter",
            json!({ "name": "along", "value": "25 mm" }),
            "two",
            &[
                "Set along to 24.16 mm instead of 25 mm, so that the two sides hold together",
                "Remove two, and make the change",
            ],
        ),
        touches(
            "a block moved to the other's edge",
            all(vec![
                square(),
                drawn("two", json!([24, 24]), json!([10, 10]), 0),
                vec![("add_extrude", extruded("two", "add"))],
            ]),
            "edit_sketch",
            json!({ "part": "block", "id": "two_s",
                    "upsert": [{ "id": "r", "rect": { "centre_mm": [25, 25],
                                 "length_mm": 10, "width_mm": 10 } }] }),
            "two",
            &[
                "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together",
                "Remove two, and make the change",
            ],
        ),
        touches(
            "a hole that reaches the outside",
            all(vec![
                square(),
                vec![(
                    "add_sketch",
                    json!({ "part": "block", "id": "two_s", "intent": "A hole",
                            "on": { "plane": "XY" },
                            "entities": [{ "id": "c", "circle": { "centre_mm": [10, 4],
                                           "d_mm": 8 } }] }),
                )],
            ]),
            "add_extrude",
            extruded("two", "cut"),
            "two",
            &[
                "Set two_s's d to 6.32 mm instead of 8 mm, so that the two sides hold together, \
              and make the change",
            ],
        ),
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// The sketch `<id>_s` of `entities`, `high` above the XY plane, for
/// [`extruded`].
fn sketched(id: &str, entities: Value, high: i32) -> Vec<(&'static str, Value)> {
    vec![(
        "add_sketch",
        json!({ "part": "block", "id": format!("{id}_s"), "intent": "An outline",
                "on": { "plane": "XY", "offset_mm": high }, "entities": entities }),
    )]
}

/// ACW-197: the side of a joint moves into the gap also where the part lies
/// round a shape instead of in it: a ring's inside, or a hole in a body that
/// is cut away itself. The other way would leave the part in two pieces.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_joint_inside_a_ring_or_a_cutter_fills_the_gap() {
    let scratch = tempfile::tempdir().unwrap();
    let circle = |id: &str, centre: Value, d: Value| json!({ "id": id, "circle": { "centre_mm": centre, "d_mm": d } });
    let rect = |id: &str, centre: Value, size: Value| {
        json!({ "id": id, "rect": { "centre_mm": centre,
                                    "length_mm": size[0], "width_mm": size[1] } })
    };
    let first = |entities: Value| {
        let mut made = block(json!(40), json!(20));
        made.truncate(2);
        made.extend(sketched("one", entities, 0));
        made.push(("add_extrude", extruded("one", "new")));
        made
    };
    let in_body = |mut input: Value, body: &str| {
        input["body"] = json!(body);
        input
    };
    let case = |name, before, tool, input, feature, fixes| Case {
        name,
        project: "blends",
        before,
        tool,
        input,
        code: ErrorCode::KernelFailed,
        part: "block",
        feature,
        fixes,
    };
    let rod = || first(json!([circle("c", json!([0, 0]), json!(10))]));
    let cases = [
        case(
            "a tube on a disc as wide as its hole",
            all(vec![
                rod(),
                sketched(
                    "two",
                    json!([
                        circle("o", json!([0, 0]), json!(16)),
                        circle("i", json!([0, 0]), json!(10)),
                    ]),
                    10,
                ),
            ]),
            "add_extrude",
            extruded("two", "add"),
            "two",
            &[
                "Set two_s's d to 8.32 mm instead of 10 mm, so that the two sides hold together, \
                 and make the change",
            ],
        ),
        case(
            "a frame whose window ends at a rod",
            all(vec![
                rod(),
                sketched(
                    "two",
                    json!([
                        rect("o", json!([0, 5]), json!([40, 40])),
                        rect("i", json!([0, 5]), json!([20, 20])),
                    ]),
                    0,
                ),
            ]),
            "add_extrude",
            extruded("two", "add"),
            "two",
            &[
                "Add 0.84 mm of material at two.side[i.south], so that the two sides hold \
                 together, and make the change",
            ],
        ),
        case(
            "an island that a cutter with a hole leaves at the wall",
            all(vec![
                first(json!([rect("r", json!([10, 10]), json!([20, 20]))])),
                // Lines hold no size, so the hole is what can change.
                sketched("cutter", outline(["a", "b", "c", "d"], [10.0, 20.0]), 0),
                vec![("add_extrude", in_body(extruded("cutter", "new"), "tool"))],
                sketched("two", json!([circle("c", json!([7, 10]), json!(6))]), 0),
                vec![("add_extrude", in_body(extruded("two", "cut"), "tool"))],
            ]),
            "add_boolean",
            json!({ "part": "block", "id": "away", "intent": "Leaves an island",
                    "operation": "cut", "tool": "tool" }),
            "two",
            &[
                "Set two_s's d to 7.68 mm instead of 6 mm, so that the two sides hold together, \
                 and make the change",
                "Remove two, and make the change",
            ],
        ),
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// ACW-218: two shapes of one sketch that touch get the fixes that two
/// features get. The part would be cut through between them, or its pieces
/// would hold together along an edge alone.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn shapes_of_one_sketch_that_touch_get_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let circle = |id: &str, centre: Value, d: Value| json!({ "id": id, "circle": { "centre_mm": centre, "d_mm": d } });
    let square = |id: &str, centre: Value, side: &Value| json!({ "id": id, "rect": { "centre_mm": centre, "length_mm": side, "width_mm": side } });
    // A block of 60 x 60 x 10 mm, and `size` for what stands on it.
    let slab = |value: &str| {
        let mut made = block(json!(60), json!(0));
        made.truncate(2);
        let base = json!([square("r", json!([0, 0]), &json!(60))]);
        made.extend(sketched("base", base, 0));
        made.push(("add_extrude", extruded("base", "new")));
        made.push(("set_parameter", json!({ "name": "size", "value": value })));
        made
    };
    let size = || json!({ "expr": "size" });
    let diagonal = |side: Value| {
        json!([
            square("a", json!([-10, -10]), &side),
            square("b", json!([10, 10]), &side),
        ])
    };
    let two = |value: &str, entities: Value, operation: &str| {
        let high = if operation == "add" { 10 } else { 0 };
        all(vec![
            slab(value),
            sketched("two", entities, high),
            vec![("add_extrude", extruded("two", operation))],
        ])
    };
    let set = |value: &str| json!({ "name": "size", "value": value });
    let left_out = |out: bool| json!({ "part": "block", "id": "two", "suppressed": out });
    let case = |name, before, tool, input, code, fixes| Case {
        name,
        project: "blends",
        before,
        tool,
        input,
        code,
        part: "block",
        feature: "two",
        fixes,
    };
    let touches = |name, before, value, fixes| {
        let failed = ErrorCode::KernelFailed;
        case(name, before, "set_parameter", set(value), failed, fixes)
    };
    const GONE: &str = "Remove two, and make the change";
    let cases = [
        // The case of the ticket: 0.84 mm between the two, by the parameter
        // that was changed.
        touches(
            "two square pockets that meet at a corner",
            two("16 mm", diagonal(size()), "cut"),
            "20 mm",
            &[
                "Set size to 19.16 mm instead of 20 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        touches(
            "two bosses that meet at a corner",
            two("16 mm", diagonal(size()), "add"),
            "20 mm",
            &["Set size to 19.16 mm instead of 20 mm", GONE],
        ),
        touches(
            "two holes that grow until they touch",
            two(
                "8 mm",
                json!([
                    circle("a", json!([-5, 0]), size()),
                    circle("b", json!([5, 0]), size()),
                ]),
                "cut",
            ),
            "10 mm",
            &[
                "Set size to 9.16 mm instead of 10 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        touches(
            "two holes that come closer until they touch",
            two(
                "12 mm",
                json!([
                    circle("a", json!([0, 0]), json!(10)),
                    circle("b", json!([size(), 0]), json!(10)),
                ]),
                "cut",
            ),
            "10 mm",
            &[
                "Set size to 10.84 mm instead of 10 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        // Where the two meet is worked out for a slanted way too.
        touches(
            "two holes in a row that turns until they touch",
            two(
                "16 mm",
                json!([
                    circle("a", json!([0, 0]), json!(10)),
                    circle("b", json!([{ "expr": "size / 2" }, 8]), json!(10)),
                ]),
                "cut",
            ),
            "12 mm",
            &[
                "Set size to 14.8 mm instead of 12 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        touches(
            "a hole that moves to the outline it lies in",
            two(
                "4 mm",
                json!([
                    square("o", json!([0, 0]), &json!(40)),
                    circle("h", json!([0, size()]), json!(20)),
                ]),
                "add",
            ),
            "10 mm",
            &[
                "Set size to 9.16 mm instead of 10 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        touches(
            "a hole that reaches the outline it lies in",
            two(
                "16 mm",
                json!([
                    square("o", json!([0, 0]), &json!(40)),
                    circle("h", json!([0, 10]), size()),
                ]),
                "add",
            ),
            "20 mm",
            &[
                "Set size to 18.32 mm instead of 20 mm, so that the two sides hold together",
                GONE,
            ],
        ),
        case(
            "two pockets drawn so that they meet",
            all(vec![slab("20 mm"), sketched("two", diagonal(json!(20)), 0)]),
            "add_extrude",
            extruded("two", "cut"),
            ErrorCode::KernelFailed,
            &[
                "Add 0.84 mm of material at two.side[b.south], so that the two sides hold together, \
              and make the change",
            ],
        ),
        // They were not built while they lay apart, so nobody knows whether
        // they are meant as one.
        case(
            "two bosses that were left out while they grew",
            all(vec![
                two("16 mm", diagonal(size()), "add"),
                vec![
                    ("set_feature", left_out(true)),
                    ("set_parameter", set("20 mm")),
                ],
            ]),
            "set_feature",
            left_out(false),
            ErrorCode::KernelFailed,
            &["Remove two, and leave the change out"],
        ),
        // No rule says how far two shapes that run into each other must go.
        case(
            "two pockets that run into each other",
            two("16 mm", diagonal(size()), "cut"),
            "set_parameter",
            set("22 mm"),
            ErrorCode::InvalidInput,
            &["Set size to 19 mm instead of 22 mm", GONE],
        ),
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// ACW-218: a corner radius that no longer fits its rectangle gets the
/// largest one that does, and the part stays.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_corner_radius_too_large_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let plate = |radius: Value| {
        let mut made = block(json!(60), json!(0));
        made.truncate(2);
        for (name, value) in [("round_r", "5 mm"), ("plate_w", "40 mm")] {
            made.push(("set_parameter", json!({ "name": name, "value": value })));
        }
        let rect = json!({ "centre_mm": [0, 0], "length_mm": 60,
                           "width_mm": { "expr": "plate_w" }, "corner_radius_mm": radius });
        made.extend(sketched("base", json!([{ "id": "r", "rect": rect }]), 0));
        made.push(("add_extrude", extruded("base", "new")));
        made
    };
    let soft = |side: &str| {
        let edge = json!([{ "id": "e", "edge": ["base.end", format!("base.side[r.{side}]")] }]);
        vec![(
            "add_fillet",
            json!({ "part": "block", "id": "soft", "intent": "A soft edge", "edges": edge,
                    "radius_mm": 1 }),
        )]
    };
    // The plate without its pull, with a window in it.
    let mut frame = plate(json!(15));
    frame.pop();
    let window = json!({ "centre_mm": [0, 0], "length_mm": 40, "corner_radius_mm": 12,
                         "width_mm": { "expr": "plate_w - 10 mm" } });
    frame.push((
        "edit_sketch",
        json!({ "part": "block", "id": "base_s", "upsert": [{ "id": "w", "rect": window }] }),
    ));
    const GONE: &str = "Remove base_s and base, and make the change";
    let case = |name, before, set, value, fixes| Case {
        name,
        project: "blends",
        before,
        tool: "set_parameter",
        input: json!({ "name": set, "value": value }),
        code: ErrorCode::InvalidInput,
        part: "block",
        feature: "base_s",
        fixes,
    };
    let cases = [
        // The case of the ticket: 20 mm is half the plate's width.
        case(
            "a corner radius over half the width",
            plate(json!({ "expr": "round_r" })),
            "round_r",
            "25 mm",
            &["Set round_r to 20 mm instead of 25 mm", GONE],
        ),
        case(
            "a plate too narrow for its corners",
            plate(json!(15)),
            "plate_w",
            "24 mm",
            &[
                "Set base_s's corner radius to 12 mm instead of 15 mm, and make the change",
                GONE,
            ],
        ),
        case(
            "a frame too narrow for its corners, inside and outside",
            all(vec![frame, vec![("add_extrude", extruded("base", "new"))]]),
            "plate_w",
            "24 mm",
            &[
                "Set base_s's corner radius to 12 mm instead of 15 mm and base_s's corner radius \
                 to 7 mm instead of 12 mm, and make the change",
                GONE,
            ],
        ),
        // At 20 mm the east side has no straight piece, so its edge is gone.
        case(
            "a corner radius that would take an edge that is used",
            all(vec![plate(json!({ "expr": "round_r" })), soft("east")]),
            "round_r",
            "25 mm",
            &[
                "Set round_r to 19 mm instead of 25 mm",
                "Remove base_s, base and soft, and make the change",
            ],
        ),
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// ACW-228: a smooth loft that runs through itself gets straight sides,
/// whether the loft is new or an edit elsewhere made it so.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_loft_that_runs_through_itself_gets_straight_sides() {
    let scratch = tempfile::tempdir().unwrap();
    // Round ends of 20 mm, and between them two bars of 40 mm by `bar_w`.
    // The smooth surface swings in between the bars by about 1.5 mm a side.
    let sections = |bar_w: &str| {
        let mut made = block(json!(60), json!(0));
        made.truncate(2);
        made.push(("set_parameter", json!({ "name": "bar_w", "value": bar_w })));
        let bar = json!({ "centre_mm": [0, 0], "length_mm": 40, "width_mm": { "expr": "bar_w" } });
        for (i, id) in ["foot", "low", "high", "top"].into_iter().enumerate() {
            let shape = match id {
                "foot" | "top" => {
                    json!({ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": 20 } })
                }
                _ => json!({ "id": "r", "rect": bar }),
            };
            made.extend(sketched(id, json!([shape]), 30 * i as i32));
        }
        made
    };
    let loft = json!({ "part": "block", "id": "body", "intent": "The body",
                       "profiles": ["foot_s", "low_s", "high_s", "top_s"], "operation": "new" });
    let case = |name, before, tool, input, fixes| Case {
        name,
        project: "blends",
        before,
        tool,
        input,
        code: ErrorCode::KernelFailed,
        part: "block",
        feature: "body",
        fixes,
    };
    let cases = [
        case(
            "a new smooth loft that runs through itself",
            sections("2 mm"),
            "add_loft",
            loft.clone(),
            &["Give body straight sides from each profile to the next"],
        ),
        case(
            "a parameter that makes a loft too thin for its swing",
            all(vec![sections("4 mm"), vec![("add_loft", loft)]]),
            "set_parameter",
            json!({ "name": "bar_w", "value": "2 mm" }),
            &[
                "Give body straight sides from each profile to the next, and make the change",
                "Remove body, and make the change",
            ],
        ),
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// ACW-218: a count and an angle that no rule corrects go part of the way
/// too, so that a feature does not have to go.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_count_or_an_angle_gets_a_value_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let with = |parameter: Value, entities: Value, add: Value| {
        let mut made = block(json!(60), json!(0));
        made.push(("set_parameter", parameter));
        made.extend(sketched("two", entities, 0));
        made.push(match add.get("axis") {
            Some(_) => ("add_revolve", add),
            None => ("add_extrude", add),
        });
        made
    };
    let nut = json!([{ "id": "h", "polygon": { "centre_mm": [0, 10], "across_flats_mm": 8,
                                               "sides": { "expr": "n - 4" } } }]);
    let rim = json!([{ "id": "r", "rect": { "centre_mm": [30, 40], "length_mm": 10,
                                            "width_mm": 10 } }]);
    let ring = json!({ "part": "block", "id": "two", "intent": "A round rim", "profile": "two_s",
                       "axis": { "axis": "X" }, "operation": "new", "body": "rim",
                       "angle_deg": { "expr": "turn * 2" } });
    let cases = [
        (
            "a pocket with too few sides",
            with(
                json!({ "name": "n", "value": "10" }),
                nut,
                extruded("two", "cut"),
            ),
            json!({ "name": "n", "value": "6" }),
            "two_s",
            &[
                "Set n to 8 instead of 6",
                "Remove two_s and two, and make the change",
            ][..],
        ),
        (
            "a rim that goes round more than once",
            with(json!({ "name": "turn", "value": "45 deg" }), rim, ring),
            json!({ "name": "turn", "value": "200 deg" }),
            "two",
            &[
                "Set turn to 122.5 deg instead of 200 deg",
                "Remove two, and make the change",
            ][..],
        ),
    ];
    for (name, before, input, feature, fixes) in cases {
        let case = Case {
            name,
            project: "blends",
            before,
            tool: "set_parameter",
            input,
            code: ErrorCode::InvalidInput,
            part: "block",
            feature,
            fixes,
        };
        check(case, scratch.path());
    }
}

/// ACW-99: a text that runs off its face, or through the part, is refused
/// with its size and gets one that fits.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_text_that_does_not_fit_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    // On the right side of the 60 x 40 mm plate, which is 6 mm high.
    let text = json!({ "part": "grooved", "id": "label", "intent": "Says which way is the front",
                       "on": { "face": "base.side[e_right]" }, "text": "← front",
                       "style": "engraved", "height_mm": 3, "depth_mm": 0.6, "at_mm": [20, 3] });
    let mut large = text.clone();
    large["height_mm"] = json!(9);
    let cases = [
        Case {
            name: "a text higher than its face",
            project: "split",
            before: vec![],
            tool: "add_text",
            input: large,
            code: ErrorCode::InvalidInput,
            part: "grooved",
            feature: "label",
            fixes: &["Set label's height to 4.5 mm instead of 9 mm"],
        },
        Case {
            name: "a text cut deeper than the part",
            project: "split",
            before: vec![("add_text", text)],
            tool: "set_feature",
            input: json!({ "part": "grooved", "id": "label", "set": { "depth_mm": 70 } }),
            code: ErrorCode::InvalidInput,
            part: "grooved",
            feature: "label",
            fixes: &[
                "Set label's depth to 35.3 mm instead of 70 mm",
                "Remove label, and leave the change out",
            ],
        },
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_broken_reference_gets_a_fix_that_rebuilds() {
    let scratch = tempfile::tempdir().unwrap();
    let redrawn = |ids| json!({ "part": "v0_base", "id": "outline", "set": { "entities": outline(ids, [60.0, 40.0]) } });
    let cases = [
        Case {
            name: "a redrawn front edge under a hole",
            project: "references",
            before: vec![],
            tool: "set_feature",
            input: redrawn(["front", "e_right", "e_back", "e_left"]),
            code: ErrorCode::InvalidInput,
            part: "v0_base",
            feature: "h_front",
            fixes: &[
                "Put h_front on base.side[front] instead of base.side[e_front], and make the change",
                "Remove h_front, and make the change",
            ],
        },
        Case {
            name: "a redrawn right edge under a fillet and a hole",
            project: "references",
            before: vec![],
            tool: "set_feature",
            input: redrawn(["e_front", "right", "e_back", "e_left"]),
            code: ErrorCode::InvalidInput,
            part: "v0_base",
            feature: "round",
            fixes: &[
                "Put round and h_right on base.side[right] instead of base.side[e_right], and \
                 make the change",
                "Remove round and h_right, and make the change",
            ],
        },
        Case {
            name: "a boss that goes from under its hole",
            project: "references",
            before: vec![],
            tool: "delete_feature",
            input: json!({ "part": "v0_base", "id": "boss" }),
            code: ErrorCode::InvalidInput,
            part: "v0_base",
            feature: "h_boss",
            fixes: &[
                "Put h_boss on base.end instead of boss.end, and make the change",
                "Remove h_boss, and make the change",
            ],
        },
        Case {
            name: "a boss turned off under its hole",
            project: "references",
            before: vec![],
            tool: "set_feature",
            input: json!({ "part": "v0_base", "id": "boss", "suppressed": true }),
            code: ErrorCode::RefNotFound,
            part: "v0_base",
            feature: "h_boss",
            fixes: &[
                "Put h_boss on base.end instead of boss.end, and make the change",
                "Remove h_boss, and make the change",
            ],
        },
        Case {
            name: "an edge a groove split in two",
            project: "split",
            before: vec![("delete_feature", json!({ "part": "grooved", "id": "edge" }))],
            tool: "add_chamfer",
            input: json!({ "part": "grooved", "id": "front_bevel", "intent": "Break the front edge",
                           "edges": [{ "id": "front", "edge": ["top", "base.side[e_front]"] }],
                           "distance_mm": 1 }),
            code: ErrorCode::RefAmbiguous,
            part: "grooved",
            feature: "front_bevel",
            fixes: &[
                "Let front_bevel take every piece of edge(base.end, base.side[e_front])",
                "Build slot after front_bevel, and make the change",
            ],
        },
    ];
    for case in cases {
        check(case, scratch.path());
    }
}

/// An AI turn hears of the fixes in the error itself, and its workspace is
/// still in the state before the failed call.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_turn_gets_the_fixes_with_the_error_and_can_make_one() {
    let scratch = tempfile::tempdir().unwrap();
    let mut path = open("blends", scratch.path());
    for (tool, input) in soft_sole() {
        let made = hand(&mut path, tool, &input);
        assert!(made.ok, "{tool}: {:?}", made.error);
    }
    let good = path.transactions().state().clone();
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let staged = json!({ "name": "post_h", "value": "3 mm" });
    assert!(
        path.call(&agent, request("set_parameter", &staged), &mut log)
            .ok
    );
    let before = path.transactions().view().clone();
    let thick = json!({ "name": "wall_t", "value": "5 mm" });
    let err = path
        .call(&agent, request("set_parameter", &thick), &mut log)
        .error
        .unwrap();
    assert_eq!(err.code, ErrorCode::KernelFailed, "{err}");
    assert_eq!(err.fixes.len(), 3, "{err:?}");
    assert_eq!(path.transactions().view(), &before);
    let order = &err.fixes[1];
    assert_eq!(order.change, Some(ChangeFate::Kept));
    for call in &order.calls {
        let done = path.call(&agent, request(&call.tool, &call.input), &mut log);
        assert!(done.ok, "{:?}", done.error);
    }
    path.reject(&Context::user(), AT, &mut log).unwrap();
    assert_eq!(path.transactions().state(), &good);
}
