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
    path.hand(
        request(tool, input),
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

/// Whether `part` of the committed model rebuilds.
fn rebuilds(path: &mut CommandPath, part: &str) -> bool {
    path.shown(Some(part)).iter().any(|(id, shown)| {
        id == part
            && matches!(
                shown,
                Shown::Request {
                    outcome: Some(Ok(_)),
                    ..
                }
            )
    })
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
    assert!(rebuilds(&mut path, case.part), "{name}");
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
