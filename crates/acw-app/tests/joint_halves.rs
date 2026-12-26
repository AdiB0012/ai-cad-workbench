//! Joints between two pieces, planned and built through the core on the
//! real geometry worker (F-507): `suggest_joints` and `add_joint` on cuts
//! of several forms, and whether the two halves then go together.
//!
//! The tests need the geometry worker's Python in `ACW_PYTHON`, as those of
//! `rebuild.rs` do.

// Tests may unwrap (.claude/rules/rust.md).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::io::Write as _;
use std::process::{Command, Stdio};

use acw_core::rebuild::part_build;
use acw_core::transaction::NoJournal;
use acw_tools::{CommandPath, Confirmation, Context, Envelope, MemoryLog, Phase, Request, Sinks};
use common::open;
use serde_json::{Map, Value, json};

const AT: &str = "2026-12-23T10:00:00Z";

/// A project with one turn of the agent open, so each joint can be taken
/// back again.
struct Bench {
    path: CommandPath,
    agent: Context,
    log: MemoryLog,
    _scratch: tempfile::TempDir,
}

impl Bench {
    /// The golden bracket's project, made for PLA on a P1S, whose default
    /// fit table gives the clearances (sliding 0.2 mm).
    fn new() -> Self {
        Self::made_with(0.4)
    }

    /// The same with a nozzle `nozzle_mm` wide.
    fn made_with(nozzle_mm: f64) -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let mut path = open("bracket", scratch.path());
        let target = json!({
            "printer": "bambu-lab-p1s", "material": "pla", "nozzle_mm": nozzle_mm,
        });
        let checked = path
            .registry()
            .check(&Context::user(), "set_target", &target)
            .unwrap();
        let confirmation = Confirmation::user_clicked(&checked);
        let targeted = path.hand(
            Request {
                tool: "set_target",
                input: &target,
                confirmation: Some(&confirmation),
                at: AT,
            },
            "Target",
            path.transactions().revision(),
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        assert!(targeted.ok, "{targeted:?}");
        let agent = Context::agent(Phase::Act);
        let mut log = MemoryLog::default();
        path.begin(&agent, path.transactions().revision(), AT, &mut log)
            .unwrap();
        Self {
            path,
            agent,
            log,
            _scratch: scratch,
        }
    }

    fn run(&mut self, tool: &str, input: &Value) -> Envelope {
        self.path.call(
            &self.agent,
            Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            },
            &mut self.log,
        )
    }

    fn call(&mut self, tool: &str, input: Value) -> Map<String, Value> {
        let envelope = self.run(tool, &input);
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        envelope.measure
    }

    /// The `rebuild_part` request of `part` as the turn leaves it, for one
    /// of its bodies.
    fn half(&self, part: &str, body: &str) -> Value {
        let state = self.path.transactions().view();
        let built = part_build(state, part, &state.params().evaluate());
        json!({ "request": built.unwrap().unwrap().request, "body": body })
    }

    /// Two parts, `<name>_a` and `<name>_b`, with the section `lines` and
    /// 60 mm long each. They meet on the plane x = 0; with `apart`, both
    /// are drawn on the same side of it.
    fn pieces(&mut self, name: &str, lines: &[Vec<[f64; 2]>], apart: bool) {
        for (piece, reverse) in [("a", true), ("b", apart)] {
            let part = format!("{name}_{piece}");
            let direction = if reverse { "reverse" } else { "normal" };
            self.call("create_part", json!({ "part": part }));
            let entities: Vec<Value> = lines
                .iter()
                .enumerate()
                .flat_map(|(l, line)| {
                    line.iter()
                        .zip(line.iter().cycle().skip(1))
                        .enumerate()
                        .map(move |(i, (p, q))| {
                            json!({ "id": format!("l{l}_{i}"), "line": { "from_mm": p, "to_mm": q } })
                        })
                })
                .collect();
            self.call(
                "add_sketch",
                json!({ "part": part, "id": "section", "intent": "The section at the cut",
                    "on": { "plane": "YZ" }, "entities": entities }),
            );
            self.call(
                "add_extrude",
                json!({ "part": part, "id": "base", "intent": "One half", "profile": "section",
                    "distance_mm": 60, "direction": direction, "operation": "new" }),
            );
        }
    }

    /// A part 90 mm long with the section `corners` in the XZ plane. Its
    /// line `l1` runs from the second corner to the third.
    fn slab(&mut self, part: &str, corners: &[[f64; 2]; 4]) {
        self.call("create_part", json!({ "part": part }));
        let entities: Vec<Value> = (0..4)
            .map(|i| {
                json!({ "id": format!("l{i}"),
                        "line": { "from_mm": corners[i], "to_mm": corners[(i + 1) % 4] } })
            })
            .collect();
        self.call(
            "add_sketch",
            json!({ "part": part, "id": "section", "intent": "The slab from its side",
                    "on": { "plane": "XZ" }, "entities": entities }),
        );
        self.call(
            "add_extrude",
            json!({ "part": part, "id": "base", "intent": "One half", "profile": "section",
                    "distance_mm": 90, "operation": "new" }),
        );
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// A wing's section, 90 mm long and 9 mm thick.
fn wing() -> Vec<[f64; 2]> {
    let half = |up: f64| {
        (0..12).map(move |i| {
            let t = f64::from(i) / 12.0;
            let x = if up > 0.0 { t } else { 1.0 - t };
            [90.0 * x, up * 4.5 * (4.0 * x * (1.0 - x)).powf(0.6)]
        })
    };
    half(1.0).chain(half(-1.0)).collect()
}

/// A cut, the joints that fit it with how many places each gets, and the
/// one recommended when the call does not say whether it comes apart.
struct Form {
    name: &'static str,
    section: Vec<Vec<[f64; 2]>>,
    fits: &'static [(&'static str, u64)],
    best: &'static str,
}

fn forms() -> Vec<Form> {
    vec![
        Form {
            name: "plate",
            section: vec![rect(-45.0, 0.0, 45.0, 6.0)],
            fits: &[
                ("screw_flange", 2),
                ("pins", 2),
                ("glue_tabs", 2),
                ("lap", 1),
                ("scarf", 1),
                ("finger", 7),
                ("puzzle", 2),
                ("bow_tie", 2),
                ("dovetail", 2),
                ("tongue_groove", 1),
            ],
            best: "screw_flange",
        },
        Form {
            name: "sheet",
            section: vec![rect(-45.0, 0.0, 45.0, 2.0)],
            fits: &[
                ("screw_flange", 2),
                ("glue_tabs", 2),
                ("finger", 7),
                ("puzzle", 2),
            ],
            best: "screw_flange",
        },
        Form {
            name: "block",
            section: vec![rect(-40.0, 0.0, 40.0, 40.0)],
            fits: &[
                ("screw_flange", 2),
                ("pins", 2),
                ("glue_tabs", 2),
                ("bow_tie", 2),
                ("dovetail", 2),
                ("slide_catch", 1),
                ("v_guide", 1),
                ("tongue_groove", 1),
            ],
            best: "screw_flange",
        },
        // A closed shell, such as a side pod.
        Form {
            name: "box",
            section: vec![rect(-45.0, 0.0, 45.0, 60.0), rect(-42.6, 2.4, 42.6, 57.6)],
            fits: &[("screw_flange", 5), ("glue_tabs", 5)],
            best: "screw_flange",
        },
        // An open one, such as a chassis tub.
        Form {
            name: "tub",
            section: vec![vec![
                [-45.0, 0.0],
                [45.0, 0.0],
                [45.0, 40.0],
                [42.0, 40.0],
                [42.0, 3.0],
                [-42.0, 3.0],
                [-42.0, 40.0],
                [-45.0, 40.0],
            ]],
            fits: &[("screw_flange", 3), ("glue_tabs", 3)],
            best: "screw_flange",
        },
        Form {
            name: "wing",
            section: vec![wing()],
            fits: &[
                ("screw_flange", 2),
                ("pins", 2),
                ("glue_tabs", 2),
                ("finger", 4),
                ("puzzle", 2),
            ],
            best: "pins",
        },
    ]
}

/// How far a half may move before it meets the other one: less than the
/// sliding fit of 0.2 mm lets it, and more, but less than twice the fit,
/// would. A V's flanks at 45 degrees let it move by 0.28 mm.
const PLAY_MM: [f64; 2] = [0.15, 0.35];
/// The same for a loose pin, which the first piece holds at a press fit,
/// 0.1 mm.
const PIN_PLAY_MM: [f64; 2] = [0.08, 0.15];

/// The halves of `kind` on a cut named `name`, as [`go_together`] takes
/// them.
fn pair(bench: &Bench, name: &str, kind: &str, a: Value, b: Value) -> (String, Value) {
    let mut pair = json!({ "a": a, "b": b, "play": PLAY_MM });
    if kind == "bow_tie" {
        // The slot in piece a starts at the plate's top, at x = 0: its place
        // is (y, z) there.
        let features = pair["a"]["request"]["features"].as_array().unwrap();
        let slot = features.iter().find(|f| f["id"] == "j_slot_a1").unwrap();
        let [y, z] = [0, 1].map(|i| slot["from_mm"][i].as_f64().unwrap());
        let mut key = bench.half("j_key", "main");
        key["top_mm"] = json!([0.0, y, z]);
        pair["key"] = key;
    }
    if kind == "pins" {
        // The pin lies along Y on its flat, as it prints. A quarter turn
        // brings it along X, into the first hole.
        let features = pair["a"]["request"]["features"].as_array().unwrap();
        let holes = features.iter().find(|f| f["id"] == "j_holes_a").unwrap();
        let [y, z] = [0, 1].map(|i| holes["points"][0]["at_mm"][i].as_f64().unwrap());
        let across = holes["diameter_mm"].as_f64().unwrap() - 2.0 * 0.1;
        let mut pin = bench.half("j_pin", "main");
        pin["turn"] = json!({ "at_mm": [0.0, 0.0, 0.0], "axis": [0.0, 0.0, 1.0], "deg": 90.0 });
        pin["top_mm"] = json!([0.0, y, z + across / 2.0]);
        pair["key"] = pin;
        pair["play"] = json!(PIN_PLAY_MM);
    }
    (format!("{name}: {kind}"), pair)
}

/// Whether the halves of each pair go together: no material of one inside
/// the other, each piece still one solid, the clearance of the fit between
/// them, and the holes for pins and screws on one axis with their other half.
fn go_together(pairs: &[(String, Value)]) {
    let python = std::env::var_os("ACW_PYTHON").expect("set ACW_PYTHON to the worker's Python");
    let mut child = Command::new(python)
        .args(["-I", "-c", include_str!("common/joint_halves.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let asked: Vec<&Value> = pairs.iter().map(|(_, pair)| pair).collect();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(json!(asked).to_string().as_bytes())
        .unwrap();
    drop(stdin);
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success(), "the halves could not be compared");
    let answers: Vec<Value> = serde_json::from_slice(&done.stdout).unwrap();
    assert_eq!(answers.len(), pairs.len());
    for ((name, _), answer) in pairs.iter().zip(answers) {
        let overlap = answer["overlap_mm3"].as_f64().unwrap();
        assert!(
            overlap < 1e-3,
            "{name}: {overlap} mm3 of the halves overlap"
        );
        assert_eq!(answer["solids"], json!([1, 1]), "{name}");
        let moved: Vec<Vec<f64>> = serde_json::from_value(answer["moved"].clone()).unwrap();
        let [near, far] = &moved[..] else {
            panic!("{name}: {moved:?}");
        };
        assert!(
            near.iter().all(|mm3| *mm3 < 1e-3),
            "{name}: less than the fit's clearance: {near:?}"
        );
        assert!(
            far.iter().any(|mm3| *mm3 > 1e-3),
            "{name}: more than the fit's clearance: {far:?}"
        );
        if name.ends_with("screw_flange") || name.ends_with(" pins") {
            assert_eq!(answer["axes"][0], answer["axes"][1], "{name}");
            assert_ne!(answer["axes"][0], json!([]), "{name}");
        }
    }
}

fn joint(kind: &str, a: &Value, b: &Value) -> Value {
    json!({ "id": "j", "intent": "Joins the halves", "a": a, "b": b, "kind": kind })
}

/// Every joint `suggest_joints` offers on a cut can be built there, and its
/// halves go together.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn every_joint_offered_on_a_cut_is_built_and_its_halves_go_together() {
    let mut bench = Bench::new();
    let mut pairs = Vec::new();
    for form in forms() {
        let name = form.name;
        bench.pieces(name, &form.section, false);
        let parts = ["a", "b"].map(|piece| format!("{name}_{piece}"));
        let [a, b] = parts
            .each_ref()
            .map(|part| json!({ "part": part, "face": "base.start" }));
        let found = bench.call("suggest_joints", json!({ "a": a, "b": b }));
        assert_eq!(found["in_place"], json!(true), "{name}");
        let joints = found["joints"].as_array().unwrap();
        let of = |key: &str| -> Vec<&Value> {
            joints.iter().filter(|j| j[key] == json!(true)).collect()
        };
        let fits: Vec<(&str, u64)> = of("fits")
            .into_iter()
            .map(|j| (j["kind"].as_str().unwrap(), j["count"].as_u64().unwrap()))
            .collect();
        assert_eq!(fits, form.fits, "{name}");
        let best: Vec<&str> = of("recommended")
            .into_iter()
            .map(|j| j["kind"].as_str().unwrap())
            .collect();
        assert_eq!(best, [form.best], "{name}");
        for (kind, count) in fits {
            let made = bench.call("add_joint", joint(kind, &a, &b));
            assert_eq!(made["count"], json!(count), "{name}: {kind}");
            let [a, b] = parts.each_ref().map(|part| bench.half(part, "main"));
            pairs.push(pair(&bench, name, kind, a, b));
            bench
                .path
                .step_back(&bench.agent, AT, &mut bench.log)
                .unwrap();
        }
    }
    go_together(&pairs);
}

/// Two parts drawn each for itself are joined with the middles of their
/// faces on each other, half a turn apart.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn pieces_drawn_apart_are_joined_middle_on_middle() {
    let mut bench = Bench::new();
    let mut pairs = Vec::new();
    bench.pieces("floor", &[rect(-30.0, 0.0, 60.0, 6.0)], true);
    let [a, b] = ["floor_a", "floor_b"].map(|part| json!({ "part": part, "face": "base.start" }));
    // One of each way a joint lies on the cut.
    for kind in [
        "screw_flange",
        "pins",
        "scarf",
        "finger",
        "dovetail",
        "bow_tie",
    ] {
        let made = bench.call("add_joint", joint(kind, &a, &b));
        assert_eq!(made["in_place"], json!(false), "{kind}");
        let mut b = bench.half("floor_b", "main");
        // Both faces look along +X, so half a turn about their middle's Y
        // axis lays the second one on the first.
        b["turn"] = json!({ "at_mm": [0.0, 0.0, 3.0], "axis": [0.0, 1.0, 0.0] });
        let a = bench.half("floor_a", "main");
        pairs.push(pair(&bench, "apart", kind, a, b));
        bench
            .path
            .step_back(&bench.agent, AT, &mut bench.log)
            .unwrap();
    }
    go_together(&pairs);
}

/// The pieces can be two bodies of one part, as a split may leave them. The
/// face says which body a piece is.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn two_bodies_of_one_part_are_joined() {
    let mut bench = Bench::new();
    bench.call("create_part", json!({ "part": "beam" }));
    let corners = rect(-20.0, 0.0, 20.0, 12.0);
    let entities: Vec<Value> = (0..4)
        .map(|i| {
            json!({ "id": format!("l{i}"),
                    "line": { "from_mm": corners[i], "to_mm": corners[(i + 1) % 4] } })
        })
        .collect();
    bench.call(
        "add_sketch",
        json!({ "part": "beam", "id": "section", "intent": "The beam's section",
                "on": { "plane": "YZ" }, "entities": entities }),
    );
    for (id, direction) in [("left", "reverse"), ("right", "normal")] {
        bench.call(
            "add_extrude",
            json!({ "part": "beam", "id": id, "intent": "One half", "profile": "section",
                    "distance_mm": 50, "direction": direction, "operation": "new", "body": id }),
        );
    }
    let [a, b] =
        ["left", "right"].map(|id| json!({ "part": "beam", "face": format!("{id}.start") }));
    let found = bench.call("suggest_joints", json!({ "a": a, "b": b }));
    let fits: Vec<String> = found["joints"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|joint| joint["fits"] == json!(true))
        .map(|joint| joint["kind"].as_str().unwrap().to_string())
        .collect();
    assert!(fits.len() > 7, "{fits:?}");
    let mut pairs = Vec::new();
    for kind in &fits {
        bench.call("add_joint", joint(kind, &a, &b));
        let [a, b] = ["left", "right"].map(|id| bench.half("beam", id));
        pairs.push(pair(&bench, "beam", kind, a, b));
        bench
            .path
            .step_back(&bench.agent, AT, &mut bench.log)
            .unwrap();
    }
    go_together(&pairs);

    // Two faces of one body are no two pieces.
    let twice = json!({ "part": "beam", "face": "left.end" });
    let refused = bench.run("add_joint", &joint("lap", &a, &twice));
    assert_eq!(refused.error.unwrap().field.as_deref(), Some("b.face"));
}

/// A screwdriver cannot get into a closed box, however far and thin its end
/// wall is: the lugs stand outside, and no screw hole goes through that wall.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn a_wall_behind_the_lugs_keeps_the_screws_out() {
    let mut bench = Bench::new();
    bench.pieces("can", &[rect(-30.0, 0.0, 30.0, 40.0)], false);
    for part in ["can_a", "can_b"] {
        bench.call(
            "add_shell",
            json!({ "part": part, "id": "hollow", "intent": "Hollow, open at the cut",
                    "thickness_mm": 2.4, "open": [{ "face": "base.start" }] }),
        );
    }
    let [a, b] = ["can_a", "can_b"].map(|part| json!({ "part": part, "face": "base.start" }));
    bench.call("add_joint", joint("screw_flange", &a, &b));
    let [a, b] = ["can_a", "can_b"].map(|part| bench.half(part, "main"));
    let features = a["request"]["features"].as_array().unwrap();
    let screws = features
        .iter()
        .find(|f| f["id"] == "j_screw_holes")
        .unwrap();
    for point in screws["points"].as_array().unwrap() {
        let [y, z] = [0, 1].map(|i| point["at_mm"][i].as_f64().unwrap());
        assert!(y.abs() > 30.0 || !(0.0..=40.0).contains(&z), "{point}");
    }
    go_together(&[pair(&bench, "can", "screw_flange", a, b)]);
}

/// What the print checks find on `part` as it lies: every result that does
/// not pass, or that the part no longer lies there.
fn findings(bench: &mut Bench, part: &str) -> Vec<Value> {
    let checked = bench.run("check_printability", &json!({ "part": part }));
    if let Some(error) = checked.error {
        let message = error.message.clone();
        assert!(message.contains("cannot lie on"), "{part}: {message}");
        return vec![json!({ "check": "lies", "message": message })];
    }
    let results = checked.measure["results"].as_array().unwrap().iter();
    results
        .filter(|result| result["status"] != "pass")
        .cloned()
        .collect()
}

/// Whether `found` was there `before` the joint: the same check at no other
/// face.
fn known(before: &[Value], found: &Value) -> bool {
    let faces = |result: &Value| result["faces"].as_array().cloned().unwrap_or_default();
    before.iter().any(|old| {
        old["check"] == found["check"] && faces(found).iter().all(|f| faces(old).contains(f))
    })
}

/// The way up opposite to `up`, such as `-Z` for `+Z`.
fn turned_over(up: &str) -> String {
    let sign = if up.starts_with('+') { '-' } else { '+' };
    format!("{sign}{}", &up[1..])
}

/// Adds every joint that fits the cut between two pieces, on either side of
/// it, and holds what the picker said about supports against the print checks
/// of the pieces that are there then: a piece has a new finding exactly where
/// the picker says that it needs support, and a part printed beside them has
/// none. Where the picker says that a piece needs none once it is turned over,
/// it is laid down that way, and has none. `up` is the way up of each piece;
/// None when it lies on a face that is square to no axis. Returns what the
/// picker said, by kind.
fn supports_are_foretold(
    bench: &mut Bench,
    cut: &str,
    faces: [(&str, &str); 2],
    up: [Option<&str>; 2],
) -> Vec<(String, Value, Value)> {
    let before = faces.map(|(part, _)| findings(bench, part));
    let over = up.map(|up| up.map(turned_over));
    let lay = |bench: &mut Bench, part: &str, up: &str| {
        bench.call("set_orientation", json!({ "part": part, "up": up }));
    };
    let back = |bench: &mut Bench| {
        let Bench {
            path, agent, log, ..
        } = bench;
        path.step_back(agent, AT, log).unwrap();
    };
    let mut turned = Vec::new();
    for ((part, _), over) in faces.into_iter().zip(&over) {
        let mut found = Vec::new();
        if let Some(over) = over {
            lay(bench, part, over);
            found = findings(bench, part);
            back(bench);
        }
        turned.push((over, found));
    }
    let [a, b] = faces.map(|(part, face)| json!({ "part": part, "face": face }));
    let found = bench.call("suggest_joints", json!({ "a": a, "b": b }));
    let mut said = Vec::new();
    for option in found["joints"].as_array().unwrap() {
        if option["fits"] != json!(true) {
            continue;
        }
        let kind = option["kind"].as_str().unwrap();
        let sides = [&option["needs_support"], &option["needs_support_flipped"]];
        for (flip, needs) in [false, true].into_iter().zip(sides) {
            // A joint that is the same on both sides has no other one.
            if needs.is_null() {
                continue;
            }
            let mut input = joint(kind, &a, &b);
            input["flip"] = json!(flip);
            let made = bench.call("add_joint", input);
            let name = format!("{cut}: {kind}, flip {flip}");
            assert_eq!(&made["needs_support"], needs, "{name}");
            let pieces = ["a", "b"].iter().zip(faces).zip(before.iter().zip(&turned));
            for ((side, (part, _)), (before, turned)) in pieces {
                let mut new = findings(bench, part);
                new.retain(|result| !known(before, result));
                let needs = needs.as_array().unwrap().iter();
                let need = needs.clone().find(|need| need["piece"] == json!(side));
                assert_eq!(!new.is_empty(), need.is_some(), "{name}: {part}: {new:?}");
                // No reason of the picker's stands for a wall that is too thin.
                let thin = |found: &&Value| {
                    ["min_wall", "smallest_feature"].contains(&found["check"].as_str().unwrap())
                };
                assert_eq!(new.iter().find(thin), None, "{name}: {part}");
                if need.is_some_and(|need| need["turn_over"] == json!(true)) {
                    let (over, before) = turned;
                    lay(bench, part, over.as_ref().unwrap());
                    let mut new = findings(bench, part);
                    new.retain(|result| !known(before, result));
                    assert_eq!(new, Vec::<Value>::new(), "{name}: {part}, turned over");
                    back(bench);
                }
            }
            for loose in made["print"].as_array().unwrap() {
                let own = findings(bench, loose["part"].as_str().unwrap());
                assert_eq!(own, Vec::<Value>::new(), "{name}");
            }
            back(bench);
        }
        said.push((kind.to_string(), sides[0].clone(), sides[1].clone()));
    }
    said
}

/// [`supports_are_foretold`] on two pieces with the section `section` and an
/// upright cut, that print with `up` upward from a nozzle `nozzle_mm` wide.
fn on_a_straight_cut(
    section: &[Vec<[f64; 2]>],
    up: &str,
    nozzle_mm: f64,
) -> Vec<(String, Value, Value)> {
    let mut bench = Bench::made_with(nozzle_mm);
    bench.pieces("cut", section, false);
    for part in ["cut_a", "cut_b"] {
        bench.call("set_orientation", json!({ "part": part, "up": up }));
    }
    let faces = [("cut_a", "base.start"), ("cut_b", "base.start")];
    let cut = format!("{section:?}, up {up}, nozzle {nozzle_mm}");
    supports_are_foretold(&mut bench, &cut, faces, [Some(up); 2])
}

/// [`supports_are_foretold`] on two pieces 60 mm long and `thick` mm thick,
/// cut `deg` degrees off upright, so that the first one's face looks down
/// and the second one's up, or the other way round below zero.
fn on_a_slanted_cut(thick: f64, deg: f64) {
    let mut bench = Bench::made_with(0.4);
    let over = thick * deg.to_radians().tan();
    bench.slab(
        "cut_a",
        &[[-60.0, 0.0], [0.0, 0.0], [over, thick], [-60.0, thick]],
    );
    bench.slab(
        "cut_b",
        &[[60.0, 0.0], [0.0, 0.0], [over, thick], [60.0, thick]],
    );
    let faces = [("cut_a", "base.side[l1]"), ("cut_b", "base.side[l1]")];
    let cut = format!("{thick} mm thick, cut at {deg} degrees");
    supports_are_foretold(&mut bench, &cut, faces, [Some("+Z"); 2]);
}

/// [`supports_are_foretold`] on a flat plate and one that lies on an
/// underside which leans by `deg` degrees, so its upright cut leans over: it
/// looks down, or up below zero. The leaning plate is the first piece or the
/// second.
fn on_a_leaning_piece(thick: f64, deg: f64, first: bool) {
    let mut bench = Bench::made_with(0.4);
    let low = -80.0 * deg.to_radians().tan();
    let high = low.max(0.0) + thick;
    let (leans, flat) = if first {
        ("cut_a", "cut_b")
    } else {
        ("cut_b", "cut_a")
    };
    let way = if first { 1.0 } else { -1.0 };
    let slab = |corners: [[f64; 2]; 4]| corners.map(|[x, z]| [way * x, z]);
    bench.slab(
        leans,
        &slab([[-80.0, low], [0.0, 0.0], [0.0, thick], [-80.0, high]]),
    );
    bench.slab(
        flat,
        &slab([[60.0, 0.0], [0.0, 0.0], [0.0, thick], [60.0, thick]]),
    );
    bench.call(
        "set_orientation",
        json!({ "part": leans, "face": "base.side[l0]" }),
    );
    let faces = [("cut_a", "base.side[l1]"), ("cut_b", "base.side[l1]")];
    let cut = format!("{thick} mm thick, {leans} leaning by {deg} degrees");
    let up = faces.map(|(part, _)| (part == flat).then_some("+Z"));
    supports_are_foretold(&mut bench, &cut, faces, up);
}

/// The two plates of ACW-219, 5 mm thick and flat on the bed. The flange
/// the app recommends and six more print without support; the others say on
/// which piece they do not.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_between_flat_plates_say_what_needs_support() {
    let plate = [rect(-45.0, 0.0, 45.0, 5.0)];
    let said = on_a_straight_cut(&plate, "+Z", 0.4);
    let said: Vec<(&str, Value, Value)> = said
        .iter()
        .map(|(kind, needs, flipped)| (kind.as_str(), needs.clone(), flipped.clone()))
        .collect();
    let none = || Value::Null;
    let one = |side: &str, why: &str| json!([{ "piece": side, "why": why }]);
    // A plate prints as well on its other side, and some joints only there.
    let turned = |sides: &[&str], why: &str| -> Value {
        let side = |side| json!({ "piece": side, "why": why, "turn_over": true });
        sides.iter().map(side).collect()
    };
    assert_eq!(
        said,
        [
            ("screw_flange", json!([]), turned(&["a", "b"], "below")),
            ("pins", json!([]), none()),
            ("glue_tabs", one("a", "over"), one("a", "below")),
            ("lap", turned(&["a"], "over"), turned(&["b"], "over")),
            ("scarf", turned(&["a"], "over"), turned(&["b"], "over")),
            ("finger", json!([]), none()),
            ("puzzle", json!([]), none()),
            ("bow_tie", json!([]), turned(&["a", "b"], "over")),
            ("dovetail", json!([]), none()),
            (
                "tongue_groove",
                json!([{ "piece": "a", "why": "over" }, { "piece": "b", "why": "over" }]),
                none()
            ),
        ]
    );
}

/// The same plates on their long side, on their end and upside down, where
/// other faces of a joint hang over.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_between_standing_plates_say_what_needs_support() {
    let plate = [rect(-45.0, 0.0, 45.0, 5.0)];
    std::thread::scope(|scope| {
        for up in ["+Y", "+X", "-Z"] {
            let plate = &plate;
            scope.spawn(move || on_a_straight_cut(plate, up, 0.4));
        }
    });
}

/// Every form of the other tests as it is modeled, and the block, which
/// takes the joints that only a thick cut does, on its side too.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_on_any_cut_say_what_needs_support() {
    let forms = forms();
    std::thread::scope(|scope| {
        for form in &forms {
            scope.spawn(move || on_a_straight_cut(&form.section, "+Z", 0.4));
            if form.name == "block" {
                scope.spawn(move || on_a_straight_cut(&form.section, "+Y", 0.4));
            }
        }
    });
}

/// The two plates from a wide nozzle, whose walls are thicker, and from a
/// fine one.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_from_other_nozzles_say_what_needs_support() {
    let (plate, thicker) = (rect(-45.0, 0.0, 45.0, 5.0), rect(-45.0, 0.0, 45.0, 6.5));
    std::thread::scope(|scope| {
        for (section, nozzle_mm) in [(&plate, 0.2), (&plate, 0.6), (&thicker, 0.8)] {
            scope.spawn(move || on_a_straight_cut(std::slice::from_ref(section), "+Z", nozzle_mm));
        }
    });
}

/// Pieces from wide nozzles that print on their side or on their end, where
/// the tips and the walls of a joint are walls of the print, and forms with
/// lugs on their side walls. A wall that is too thin would be a new finding
/// the picker did not name.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_from_wide_nozzles_leave_no_wall_too_thin() {
    let (plate, thicker) = (rect(-45.0, 0.0, 45.0, 6.0), rect(-45.0, 0.0, 45.0, 7.5));
    let forms = forms();
    let section = |name: &str| {
        let form = forms.iter().find(|form| form.name == name);
        form.unwrap().section.clone()
    };
    let cases = [
        (vec![plate.clone()], "+Y", 0.6),
        (vec![plate.clone()], "+X", 0.6),
        // Its lugs come within a micrometre of the plate.
        (vec![plate], "+Y", 0.8),
        (vec![thicker.clone()], "+Y", 0.8),
        (vec![thicker], "+X", 0.8),
        (section("block"), "+Z", 0.8),
        (section("block"), "+Y", 0.6),
        (section("block"), "+Y", 0.8),
        (section("block"), "+X", 0.8),
        (section("tub"), "+Z", 0.6),
        (section("tub"), "+Z", 0.8),
        // Its surface curves away behind the end of a lug that leans.
        (section("wing"), "+Y", 0.4),
    ];
    std::thread::scope(|scope| {
        for (section, up, nozzle_mm) in &cases {
            scope.spawn(move || on_a_straight_cut(section, up, *nozzle_mm));
        }
    });
}

/// A thick block cut on a slant, whose slots stop short of its surface at
/// their floor, and plates that lean as they print, either way and either
/// piece.
#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn joints_on_slanted_and_leaning_cuts_say_what_needs_support() {
    std::thread::scope(|scope| {
        for deg in [3.0, 20.0, -20.0] {
            scope.spawn(move || on_a_slanted_cut(40.0, deg));
        }
        for (deg, first) in [(11.0, true), (11.0, false), (-11.0, true)] {
            scope.spawn(move || on_a_leaning_piece(6.0, deg, first));
        }
    });
}
