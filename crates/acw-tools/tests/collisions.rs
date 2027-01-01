//! ACW-107 (F-112): which placed parts run into each other or come too near,
//! on the gate: which pairs the worker is asked about, what is kept, and what
//! the answers say of the assembly.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::{Collisions, Meets, Method, NotCompared, Question};
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Map, Value, json};

const AT: &str = "2026-12-24T18:00:00Z";

type Corners = ([f64; 3], [f64; 3]);

/// A stand-in for the worker, for parts that are square blocks about the Z
/// axis: as wide as the circle of their sketch and as high as their extrude.
/// Two blocks share the box their boxes share.
#[derive(Clone, Default)]
struct Kernel {
    /// The two parts of each pair it was asked about, one question after the
    /// other.
    asked: Arc<Mutex<Vec<Vec<String>>>>,
    /// A question about this part stops it.
    stops_at: Arc<Mutex<Option<String>>>,
    /// How many of the next rebuilds crash.
    crashes: Arc<Mutex<u32>>,
    /// What it says of every two parts, whatever stands where.
    says: Arc<Mutex<Option<Value>>>,
}

fn block_of(request: &Value) -> Corners {
    let features = request["features"].as_array().unwrap();
    // A new part has no shape yet.
    if features.is_empty() {
        return ([0.0; 3], [0.0; 3]);
    }
    let half = features[0]["entities"][0]["circle"]["d_mm"]
        .as_f64()
        .unwrap()
        / 2.0;
    let height = features[1]["distance_mm"].as_f64().unwrap();
    ([-half, -half, 0.0], [half, half, height])
}

impl Kernel {
    fn asked(&self) -> Vec<Vec<String>> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let mut crashes = self.crashes.lock().unwrap();
        if *crashes > 0 {
            *crashes -= 1;
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let (min, max) = block_of(request);
        let boxed = |min: [f64; 3], max: [f64; 3]| {
            let size: Vec<f64> = (0..3).map(|i| max[i] - min[i]).collect();
            json!({ "min": min, "max": max, "size": size })
        };
        let mut bought = Map::new();
        for feature in request["features"].as_array().unwrap() {
            if feature["type"] == "standard_part" {
                // The shaft stands on the block and sticks out by 30 mm.
                let id = feature["id"].as_str().unwrap();
                let top = max[2] + 30.0;
                bought.insert(
                    id.into(),
                    json!({ "bbox_mm": boxed([-4.0, -4.0, max[2]], [4.0, 4.0, top]) }),
                );
            }
        }
        Ok(json!({
            "part": request["part"],
            "bodies": { "main": { "volume_mm3": 1.0, "names": {}, "frames": {},
                                  "bbox_mm": boxed(min, max) } },
            "standard_parts": bought,
            "references": []
        }))
    }

    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = |key: &Value| &request["parts"][key.as_str().unwrap()];
        let pairs = request["pairs"].as_array().unwrap();
        let named = |pair: &Value| {
            let mut name = part(&pair["a"])["part"].as_str().unwrap().to_string();
            if !pair["b"].is_null() {
                name = format!("{name} {}", part(&pair["b"])["part"].as_str().unwrap());
            }
            name
        };
        let asked: Vec<String> = pairs.iter().map(named).collect();
        self.asked.lock().unwrap().push(asked.clone());
        if let Some(stop) = &*self.stops_at.lock().unwrap()
            && asked.iter().any(|name| name.contains(stop))
        {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let says = self.says.lock().unwrap().clone();
        let answers: Vec<Value> = pairs
            .iter()
            .map(|pair| {
                if let Some(says) = says.clone().filter(|_| !pair["b"].is_null()) {
                    return says;
                }
                if pair["b"].is_null() {
                    return json!({ "found": [{ "a": null, "b": "s[a]", "kind": "overlap",
                        "volume_mm3": 7.0, "at_mm": [0, 0, 1], "size_mm": [3, 2, 1], "deep_mm": 1,
                        "a_faces": ["core.end"], "b_faces": ["s[a].outer"], "past_fit_mm3": 7.0 }] });
                }
                let (low, high) = block_of(part(&pair["a"]));
                let other = block_of(part(&pair["b"]));
                let at = &pair["at"]["move_mm"];
                let by = |i: usize| at[i].as_f64().unwrap();
                let from: Vec<f64> = (0..3).map(|i| low[i].max(other.0[i] + by(i))).collect();
                let to: Vec<f64> = (0..3).map(|i| high[i].min(other.1[i] + by(i))).collect();
                let size: Vec<f64> = (0..3).map(|i| to[i] - from[i]).collect();
                let air = size.iter().fold(0.0_f64, |air, s| air.max(-s));
                let faces = (json!(["core.side"]), json!(["core.end"]));
                if size.iter().all(|s| *s > 0.0) {
                    let middle: Vec<f64> = (0..3).map(|i| (from[i] + to[i]) / 2.0).collect();
                    json!({ "found": [{ "a": null, "b": null, "kind": "overlap",
                        "volume_mm3": size[0] * size[1] * size[2], "at_mm": middle, "size_mm": size,
                        "deep_mm": size.iter().fold(f64::MAX, |deep, s| deep.min(*s)),
                        "a_faces": faces.0, "b_faces": faces.1, "mesh": "0f" }] })
                } else if air == 0.0 {
                    json!({ "found": [{ "a": null, "b": null, "kind": "gap", "gap_mm": 0 }] })
                } else if air < pair["clearance_mm"].as_f64().unwrap() {
                    json!({ "found": [{ "a": null, "b": null, "kind": "gap", "gap_mm": air,
                        "from_mm": from, "to_mm": to, "a_faces": faces.0, "b_faces": faces.1 }] })
                } else {
                    json!({ "found": [] })
                }
            })
            .collect();
        Ok(json!({ "pairs": answers }))
    }

    /// Nothing is in the way of anything: `assembly_order.rs` has the rest.
    fn apart(&mut self, request: &Value) -> Result<Value, ToolError> {
        let asks = request["asks"].as_array().unwrap().iter();
        let answers = asks.map(|ask| match ask["along"].is_null() {
            true => json!({ "reach": [], "holds": [] }),
            false => json!({ "found": [] }),
        });
        Ok(json!({ "asks": answers.collect::<Vec<_>>() }))
    }
}

fn block(part: &str, wide: &str, high: &str) -> Value {
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
        { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": wide } }] },
        { "type": "extrude", "id": "core", "intent": "why", "profile": "outline",
          "distance": high, "operation": "new" }
    ] })
}

/// A project with these blocks, each as wide and as high as it says.
fn of_blocks(kernel: &Kernel, blocks: &[[&str; 3]]) -> CommandPath {
    let intent = Intent {
        part: None,
        feature: None,
        text: "A part of the test".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut change = ChangeSet::default()
        .set_parameter("gap", "0 mm")
        .add_intent("why", intent);
    for [part, wide, high] in blocks {
        change = change.set_part(part, block(part, wide, high));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    hand(
        &mut path,
        "set_skeleton",
        json!({ "name": "home", "point_mm": [0, 0, 0] }),
    );
    path
}

/// A plate, a post 10 mm wide that stands at three places on it, and a lid
/// far above.
fn project(kernel: &Kernel) -> CommandPath {
    let blocks = [
        ["lid", "100 mm", "5 mm"],
        ["plate", "100 mm", "5 mm"],
        ["post", "10 mm", "20 mm"],
    ];
    let mut path = of_blocks(kernel, &blocks);
    place(&mut path, "plate", "plate", [0.0, 0.0, 0.0]);
    place(&mut path, "lid", "lid", [0.0, 0.0, 80.0]);
    for (post, x) in [("post_l", -30.0), ("post_m", 0.0), ("post_r", 30.0)] {
        place(&mut path, "post", post, [x, 0.0, 5.0]);
    }
    path
}

/// An edit by hand, with the user's click where one is asked for.
fn hand(path: &mut CommandPath, tool: &str, input: Value) {
    let based_on = path.transactions().revision();
    let checked = path.registry().check(&Context::user(), tool, &input);
    let click = checked.ok().as_ref().map(Confirmation::user_clicked);
    let envelope = path.hand(
        Request {
            tool,
            input: &input,
            confirmation: click.as_ref(),
            at: AT,
        },
        "edit",
        based_on,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    );
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
}

/// One undo or redo by hand.
fn step(
    path: &mut CommandPath,
    way: impl FnOnce(&mut CommandPath, Actor, u64, &str, &mut Sinks<'_>) -> Result<u64, ToolError>,
) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    way(path, Actor::User, based_on, AT, &mut sinks).unwrap();
}

fn place(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3]) {
    hand(
        path,
        "place_part",
        json!({ "part": part, "place": place, "on": { "skeleton": "home" }, "offset_mm": at }),
    );
}

/// What shows once every pair has its answer.
fn settled(path: &mut CommandPath) -> Collisions {
    while path.compare_next() {}
    let all = path.collisions();
    assert!(all.done());
    all
}

/// Which places the findings are between, the worst first.
fn between(found: &Collisions) -> Vec<(&str, &str)> {
    found
        .findings
        .iter()
        .map(|c| (c.a.place.as_str(), c.b.place.as_str()))
        .collect()
}

#[test]
fn only_what_a_move_can_change_is_compared_again_and_undo_takes_it_back() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let before = path.collisions();
    // The lid is far from everything, and the posts from each other.
    assert_eq!((before.pair_count, before.waiting_count), (3, 3));
    assert!(before.findings.is_empty() && !before.done());
    let all = settled(&mut path);
    assert!(all.findings.is_empty());
    assert_eq!(all.touching.len(), 3, "each post stands on the plate");
    assert_eq!(all.touching[0].a.place, "plate");
    assert_eq!(all.touching[0].b.place, "post_l");
    assert_eq!(kernel.asked(), [["plate post"; 3]]);

    // One post goes 1 mm into the plate: its pair alone is asked about.
    place(&mut path, "post", "post_m", [0.0, 0.0, 4.0]);
    assert_eq!(path.collisions().waiting_count, 1);
    let hit = settled(&mut path);
    assert_eq!(kernel.asked(), [["plate post"]]);
    assert_eq!(between(&hit), [("plate", "post_m")]);
    let finding = &hit.findings[0];
    assert_eq!(finding.a.faces, ["core.side"]);
    assert_eq!(finding.b.faces, ["core.end"]);
    let Meets::Overlap {
        volume_mm3,
        at_mm,
        shape: Some(shape),
        ..
    } = &finding.how
    else {
        panic!("{finding:?}");
    };
    assert_eq!((*volume_mm3, *at_mm), (100.0, [0.0, 0.0, 4.5]));
    assert_eq!(shape.mesh, "0f");

    // The other two stand as before, so their answers stay; and the undo
    // needs no worker at all.
    step(&mut path, CommandPath::undo);
    let undone = path.collisions();
    assert!(undone.done());
    assert_eq!(undone, all);
    step(&mut path, CommandPath::redo);
    assert_eq!(path.collisions(), hit);
    assert!(kernel.asked().is_empty());
}

#[test]
fn two_parts_that_move_together_are_not_compared_again() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    settled(&mut path);
    kernel.asked();
    hand(
        &mut path,
        "set_skeleton",
        json!({ "name": "home", "point_mm": [1.0 / 3.0, 70.1, -2.7] }),
    );
    assert!(path.collisions().done());
    assert!(!path.compare_next());
    // A part whose shape changed is, at each of its places.
    hand(
        &mut path,
        "set_feature",
        json!({ "part": "post", "id": "core", "set": { "distance_mm": 25 } }),
    );
    assert_eq!(path.collisions().waiting_parts.len(), 0);
    settled(&mut path);
    assert_eq!(kernel.asked(), [["plate post"; 3]]);
}

#[test]
fn a_clearance_finds_what_comes_too_near() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "post", "post_m", [0.0, 0.0, 5.3]);
    place(&mut path, "post", "post_r", [30.0, 0.0, 5.9]);
    // Without one, air is air: a pair that does not touch is not even asked.
    let all = settled(&mut path);
    assert!(all.findings.is_empty());
    assert_eq!((all.clearance_mm, all.pair_count), (None, 1));
    kernel.asked();

    let state = path.transactions().state().clone();
    let mut gate = gate_of(&kernel);
    let near = gate.collisions(&state, Some(0.5), None, true);
    assert!(near.done());
    assert_eq!(between(&near), [("plate", "post_m")]);
    let Meets::Close {
        gap_mm,
        from_mm,
        to_mm,
    } = near.findings[0].how
    else {
        panic!("{near:?}");
    };
    assert!((gap_mm - 0.3).abs() < 1e-9);
    assert!((from_mm[2] - to_mm[2]).abs() - 0.3 < 1e-9);
    let wider = gate.collisions(&state, Some(1.0), None, true);
    assert_eq!(
        between(&wider),
        [("plate", "post_m"), ("plate", "post_r")],
        "the nearest first"
    );
    // Only the pairs of the places asked about.
    let one = BTreeSet::from(["post_r".to_string()]);
    let right = gate.collisions(&state, Some(1.0), Some(&one), true);
    assert_eq!(between(&right), [("plate", "post_r")]);
    assert_eq!(right.pair_count, 1);
}

/// A gate of its own, for what the command path does not offer.
fn gate_of(kernel: &Kernel) -> acw_tools::Gate {
    acw_tools::Gate::new(Box::new(kernel.clone()))
}

#[test]
fn a_pair_that_stops_the_worker_takes_no_other_with_it() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "lid", "lid", [0.0, 0.0, 24.0]);
    *kernel.stops_at.lock().unwrap() = Some("lid".into());
    let all = settled(&mut path);
    // All six at once, then one after another.
    let asked = kernel.asked();
    assert_eq!(asked[0].len(), 6);
    assert_eq!(asked.len(), 7);
    assert!(asked[1..].iter().all(|one| one.len() == 1));
    assert_eq!(all.touching.len(), 3);
    assert_eq!(
        all.not_compared[0],
        NotCompared {
            places: vec!["lid".into(), "post_l".into()],
            message: "the worker died".into()
        }
    );
    assert_eq!(all.not_compared.len(), 3);

    // One who asks now has it tried again, and what stops the worker then is
    // not kept: the next one finds the pairs still open.
    let state = path.transactions().state().clone();
    let mut gate = gate_of(&kernel);
    assert_eq!(gate.collisions(&state, None, None, true), all);
    assert_eq!(gate.collisions(&state, None, None, false).waiting_count, 3);
    *kernel.stops_at.lock().unwrap() = None;
    let now = gate.collisions(&state, None, None, true);
    assert!(now.not_compared.is_empty());
    assert_eq!(now.findings.len(), 3, "the posts are 1 mm in the lid");
}

#[test]
fn a_part_without_its_shape_waits_or_says_why() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let state = path.transactions().state().clone();
    let mut gate = gate_of(&kernel);
    // Nothing is rebuilt for a look at what is known.
    let waits = gate.collisions(&state, None, None, false);
    assert_eq!(waits.pair_count, 0);
    assert_eq!(
        waits.waiting_parts,
        ["lid", "plate", "post"].map(String::from).into()
    );
    assert!(!waits.done());
    *kernel.crashes.lock().unwrap() = 1;
    let known = gate.collisions(&state, None, None, true);
    assert!(known.done());
    assert_eq!(known.touching.len(), 3);
    assert_eq!(known.not_compared.len(), 1);
    assert_eq!(known.not_compared[0].places, ["lid"]);
    assert!(known.not_compared[0].message.contains("the worker died"));
    // A project without places has nothing to compare.
    for (part, place) in [
        ("lid", "lid"),
        ("plate", "plate"),
        ("post", "post_l"),
        ("post", "post_m"),
        ("post", "post_r"),
    ] {
        hand(
            &mut path,
            "place_part",
            json!({ "part": part, "place": place }),
        );
    }
    let none = path.collisions();
    assert_eq!(none, Collisions::default());
}

/// A part may hold several bodies, and each may be in the way of the same
/// other thing: two findings. What could not be compared is one entry for
/// two places, however many of their screws it was.
#[test]
fn each_body_has_its_finding_and_each_pair_one_word_on_what_failed() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let hit = |body: &str, volume_mm3: f64| {
        json!({ "a": null, "b": null, "a_body": "main", "b_body": body, "kind": "overlap",
                "volume_mm3": volume_mm3, "at_mm": [0, 0, 1], "size_mm": [9, 3, 2],
                "deep_mm": 0.5, "a_faces": [], "b_faces": [] })
    };
    let failed = |item: &str| json!({ "a": null, "b": item, "message": format!("no {item}") });
    *kernel.says.lock().unwrap() = Some(json!({
        "found": [hit("main", 4.0), hit("cap", 6.0)], "failed": [failed("s[a]"), failed("s[b]")]
    }));
    place(&mut path, "lid", "lid", [0.0, 0.0, -300.0]);
    place(&mut path, "post", "post_m", [0.0, 0.0, 200.0]);
    place(&mut path, "post", "post_r", [0.0, 0.0, 400.0]);
    let all = settled(&mut path);
    let bodies: Vec<_> = all.findings.iter().map(|c| c.b.body.as_deref()).collect();
    assert_eq!(bodies, [Some("cap"), Some("main")]);
    assert_eq!(
        all.not_compared,
        [NotCompared {
            places: vec!["plate".into(), "post_l".into()],
            message: "no s[a]".into()
        }]
    );
}

#[test]
fn a_part_is_looked_into_once_for_all_its_places() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    settled(&mut path);
    kernel.asked();
    hand(
        &mut path,
        "add_standard_part",
        json!({ "part": "post", "id": "s", "intent": "A test's shaft", "kind": "shaft", "size": "8",
                "length_mm": 30, "on": { "plane": "XY", "offset_mm": 20 }, "at": [{ "id": "a", "at_mm": [0, 0] }] }),
    );
    let all = settled(&mut path);
    let asked: Vec<String> = kernel.asked().into_iter().flatten().collect();
    assert_eq!(asked.iter().filter(|a| *a == "post").count(), 1);
    assert_eq!(all.findings.len(), 1);
    let inside = &all.findings[0];
    assert_eq!(
        (inside.a.place.as_str(), inside.b.place.as_str()),
        ("post_l", "post_l")
    );
    assert_eq!(
        (&inside.a.item, inside.b.item.as_deref()),
        (&None, Some("s[a]"))
    );
}

#[test]
fn a_question_is_outdated_once_none_of_its_pairs_is_asked_for() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let question: Question = path.collisions_question().unwrap();
    assert_eq!(question.method(), Method::Collide);
    assert!(path.still_asked(&question));
    for (post, x) in [("post_l", -30.0), ("post_m", 0.0), ("post_r", 30.0)] {
        assert!(path.still_asked(&question));
        place(&mut path, "post", post, [x, 0.0, 6.0]);
    }
    assert!(!path.still_asked(&question));
    step(&mut path, CommandPath::undo);
    assert!(path.still_asked(&question));
    // Its answer is kept for the pairs it is about.
    let answer = kernel.clone().collide(question.call());
    path.answered(&question, answer).unwrap();
    assert!(!path.still_asked(&question));
    assert_eq!(path.collisions().touching.len(), 1);
    step(&mut path, CommandPath::undo);
    step(&mut path, CommandPath::undo);
    assert!(path.collisions().done());
}

#[test]
fn an_answer_that_leaves_a_pair_out_is_asked_for_again() {
    let mut path = project(&Kernel::default());
    let question = path.collisions_question().unwrap();
    let short = path.answered(&question, Ok(json!({ "pairs": [] })));
    assert_eq!(short.unwrap_err().code, ErrorCode::WorkerCrashed);
    assert_eq!(path.collisions().waiting_count, 3);
    let again = path.collisions_question().unwrap();
    assert_eq!(again.call()["pairs"].as_array().unwrap().len(), 1);
}

/// What a tool the user or the assistant calls answers.
fn read(path: &mut CommandPath, input: Value) -> Value {
    let envelope = path.read(
        Request {
            tool: "check_collisions",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    path.registry()
        .conforms("check_collisions", &envelope)
        .unwrap();
    match envelope.error {
        Some(err) => json!({ "field": err.field, "message": err.message }),
        None => {
            let mut measure = envelope.measure;
            if let [warning] = envelope.warnings.as_slice() {
                measure.insert("warning".into(), json!(warning));
            }
            Value::Object(measure)
        }
    }
}

/// Parts without a place, beside those of [`project`].
fn loose(path: &mut CommandPath, parts: &[&str]) {
    for part in parts {
        hand(path, "create_part", json!({ "part": part }));
    }
}

/// ACW-221: "none" is never all an answer says while a part has no place.
#[test]
fn an_answer_names_the_parts_that_have_no_place() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    loose(&mut path, &["nose"]);
    let why = "nose has no place yet, so nothing was compared with it: whether it runs into \
               another part is not known";
    let none = read(&mut path, json!({}));
    assert_eq!(none["finding_count"], 0);
    assert_eq!(
        (&none["not_placed"], &none["not_placed_count"]),
        (&json!(["nose"]), &json!(1))
    );
    assert_eq!(
        none["warning"],
        json!({ "code": "PARTS_NOT_PLACED", "message": why })
    );
    // Also in a call about other places, and beside what was found.
    let some = read(&mut path, json!({ "places": ["lid"] }));
    assert_eq!(some["warning"], none["warning"]);
    place(&mut path, "post", "post_m", [0.0, 0.0, 4.0]);
    let hit = read(&mut path, json!({}));
    assert_eq!(hit["finding_count"], 1);
    assert_eq!(hit["warning"], none["warning"]);

    // Several, and more than a sentence or a list should hold.
    let said = |path: &mut CommandPath| {
        let all = read(path, json!({}));
        let message = all["warning"]["message"].as_str().unwrap();
        message.split_once(':').unwrap().0.to_string()
    };
    loose(&mut path, &["wing"]);
    assert_eq!(
        said(&mut path),
        "nose and wing have no place yet, so nothing was compared with them"
    );
    let more: Vec<String> = (10..32).map(|n| format!("rib_{n}")).collect();
    loose(
        &mut path,
        &more.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    assert_eq!(
        said(&mut path),
        "nose, rib_10, rib_11, rib_12, rib_13 and 19 more have no place yet, so nothing was \
         compared with them"
    );
    let all = read(&mut path, json!({}));
    assert_eq!(all["not_placed_count"], 24);
    assert_eq!(all["not_placed"].as_array().unwrap().len(), 20);

    // Once each stands somewhere, there is nothing more to say.
    let mut path = project(&kernel);
    loose(&mut path, &["nose"]);
    place(&mut path, "nose", "nose", [0.0, 0.0, 200.0]);
    let all = read(&mut path, json!({}));
    assert_eq!(all.get("warning"), None);
    assert_eq!(all.get("not_placed"), None);
}

#[test]
fn the_tool_lists_what_collides_with_its_places_and_faces() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "post", "post_m", [0.0, 0.0, 4.0]);
    place(&mut path, "post", "post_r", [30.0, 0.0, 5.3]);
    let overlap = json!({
        "kind": "overlap",
        "a": { "place": "plate", "part": "plate", "faces": ["core.side"] },
        "b": { "place": "post_m", "part": "post", "faces": ["core.end"] },
        "at_mm": [0.0, 0.0, 4.5], "volume_mm3": 100.0, "size_mm": [10.0, 10.0, 1.0],
        "deep_mm": 1.0
    });
    let touching = json!([["plate", "post_l"]]);
    assert_eq!(
        read(&mut path, json!({})),
        json!({ "findings": [overlap], "finding_count": 1, "touching": touching,
                "touching_count": 1, "no_room_count": 0, "not_compared_count": 0,
                "not_placed_count": 0, "stuck_count": 0, "not_looked_at_count": 0 })
    );
    // The clearance of the call, for the places it names.
    let near = read(
        &mut path,
        json!({ "clearance_mm": 0.5, "places": ["post_r"] }),
    );
    assert_eq!(near["clearance_mm"], 0.5);
    assert_eq!(near["finding_count"], 1);
    let gap = &near["findings"][0];
    assert_eq!(
        (&gap["kind"], &gap["b"]["place"]),
        (&json!("too_close"), &json!("post_r"))
    );
    assert!((gap["gap_mm"].as_f64().unwrap() - 0.3).abs() < 1e-9);
    assert_eq!(gap["at_mm"][2], 5.15);
    assert_eq!(gap.get("volume_mm3"), None);
    // The project's, once the user sets one; 0 asks for overlaps alone.
    hand(&mut path, "set_clearance", json!({ "clearance_mm": 1 }));
    assert_eq!(read(&mut path, json!({}))["finding_count"], 2);
    assert_eq!(
        read(&mut path, json!({ "clearance_mm": 0 }))["finding_count"],
        1
    );
    hand(&mut path, "set_clearance", json!({}));
    assert_eq!(path.transactions().state().clearance_mm(), None);
    for (input, field) in [
        (json!({ "places": ["plate", "post"] }), "places[1]"),
        (json!({ "clearance_mm": -1 }), "clearance_mm"),
        (json!({ "clearance_mm": 101 }), "clearance_mm"),
        (json!({ "places": [] }), "places"),
    ] {
        assert_eq!(read(&mut path, input.clone())["field"], field, "{input}");
    }
}

#[test]
fn a_long_list_is_cut_and_counted() {
    let mut path = project(&Kernel::default());
    for n in 0..25 {
        let at = [
            f64::from(n % 5) * 12.0 - 30.0,
            f64::from(n / 5) * 12.0 - 30.0,
            4.0,
        ];
        place(&mut path, "post", &format!("more_{n}"), at);
    }
    let all = read(&mut path, json!({ "places": ["plate"] }));
    assert_eq!(all["finding_count"], 25);
    assert_eq!(all["findings"].as_array().unwrap().len(), 20);
    assert_eq!(all["touching_count"], 3);
}

#[test]
fn a_project_without_places_has_nothing_to_compare() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    for (part, at) in [
        ("lid", "lid"),
        ("plate", "plate"),
        ("post", "post_l"),
        ("post", "post_m"),
        ("post", "post_r"),
    ] {
        hand(
            &mut path,
            "place_part",
            json!({ "part": part, "place": at }),
        );
    }
    let none = read(&mut path, json!({}));
    assert!(
        none["message"].as_str().unwrap().contains("place_part"),
        "{none}"
    );
}

/// The clearance is the user's: no model sees or calls the tool.
#[test]
fn only_the_user_sets_the_clearance() {
    let registry = Registry::new();
    for phase in [Phase::Clarify, Phase::Plan, Phase::Act] {
        let ctx = Context::agent(phase);
        assert!(
            registry
                .offered(&ctx)
                .iter()
                .all(|spec| spec.name != "set_clearance")
        );
        let called = registry.check(&ctx, "set_clearance", &json!({ "clearance_mm": 9 }));
        assert_eq!(called.unwrap_err().code, ErrorCode::Denied);
    }
    for wrong in [json!(0), json!(-1), json!(101), json!("1 mm")] {
        let input = json!({ "clearance_mm": wrong });
        assert!(
            registry
                .check(&Context::user(), "set_clearance", &input)
                .is_err(),
            "{input}"
        );
    }
}

fn agent(path: &mut CommandPath, tool: &str, input: Value) {
    let ctx = Context::agent(Phase::Act);
    let click = path.user_clicked(&ctx, tool, &input);
    let done = path.call(
        &ctx,
        Request {
            tool,
            input: &input,
            confirmation: click.as_ref(),
            at: AT,
        },
        &mut MemoryLog::default(),
    );
    assert!(done.ok, "{tool} {input}: {:?}", done.error);
}

/// A turn of the assistant, whose build Verify measures.
fn turn(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let log = &mut MemoryLog::default();
    path.begin(&Context::agent(Phase::Act), revision, AT, log)
        .unwrap();
}

fn stand(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3]) {
    agent(
        path,
        "place_part",
        json!({ "part": part, "place": place, "on": { "skeleton": "home" }, "offset_mm": at }),
    );
}

/// What Verify says of a build whose plan has these assertions, but for the
/// build's own check of what cannot be put in (`assembly_order.rs`).
fn verified(
    path: &mut CommandPath,
    assertions: Value,
    depth: Depth,
) -> Vec<(String, Status, Option<String>)> {
    let plan: SubmitPlanInput =
        serde_json::from_value(json!({ "steps": ["Put it together"], "assertions": assertions }))
            .unwrap();
    let verdict = path.verify(&plan, depth, None);
    verdict
        .checks
        .into_iter()
        .filter(|c| c.id != "assembly.order")
        .map(|c| (c.id, c.status, c.detail))
        .collect()
}

#[test]
fn verify_holds_no_collisions_against_the_build() {
    let mut path = project(&Kernel::default());
    let clear = json!([
        { "id": "all", "kind": "no_collisions" },
        { "id": "post", "kind": "no_collisions", "part": "post" },
        { "id": "air", "kind": "no_collisions", "part": "lid", "min_mm": 50 }
    ]);
    turn(&mut path);
    stand(&mut path, "post", "post_m", [0.0, 0.0, 6.0]);
    // On the way there, a part may stand where another goes next.
    let quick = verified(&mut path, clear.clone(), Depth::Quick);
    assert!(
        quick
            .iter()
            .all(|(_, status, _)| *status == Status::Pending),
        "{quick:?}"
    );
    let held = verified(&mut path, clear.clone(), Depth::Full);
    let wanted = ["all", "post", "air"].map(|id| (id.to_string(), Status::Passed, None));
    assert_eq!(
        held, wanted,
        "an assertion about everything takes the place of the build's own"
    );

    stand(&mut path, "post", "post_m", [0.0, 0.0, 4.0]);
    stand(&mut path, "lid", "lid", [0.0, 0.0, 60.0]);
    let hit = verified(&mut path, clear, Depth::Full);
    let why = "plate and post_m overlap by 100 mm³, 1 mm deep, 10 x 10 x 1 mm, at 0, 0, 4.5";
    assert_eq!(hit[0], ("all".into(), Status::Failed, Some(why.into())));
    assert_eq!(hit[1], ("post".into(), Status::Failed, Some(why.into())));
    assert_eq!(hit[2].1, Status::Failed);
    let near = hit[2].2.as_deref().unwrap();
    assert!(
        near.starts_with("lid and post_l are only 35 mm apart at "),
        "{near}"
    );

    let wrong = json!([
        { "id": "gone", "kind": "no_collisions", "part": "wheel" },
    ]);
    let gone = verified(&mut path, wrong, Depth::Full);
    assert_eq!(gone[0].2.as_deref(), Some("there is no part \"wheel\""));
}

/// The model cannot make it easier for itself either: the user's clearance
/// counts whatever a plan writes, unless the plan asks for more.
#[test]
fn a_plan_cannot_ask_for_less_air_than_the_user() {
    let mut path = project(&Kernel::default());
    // The lid is 35 mm above the posts.
    hand(&mut path, "set_clearance", json!({ "clearance_mm": 40 }));
    turn(&mut path);
    stand(&mut path, "lid", "lid", [0.0, 0.0, 60.0]);
    for min_mm in [Some(0), Some(5), Some(45), None] {
        let mut lid = json!({ "id": "air", "kind": "no_collisions", "part": "lid" });
        if let Some(min_mm) = min_mm {
            lid["min_mm"] = json!(min_mm);
        }
        let held = verified(&mut path, json!([lid]), Depth::Full);
        assert_eq!(held[0].1, Status::Failed, "{min_mm:?}: {held:?}");
        let why = held[0].2.as_deref().unwrap();
        assert!(why.starts_with("lid and post_l are only 35 mm"), "{why}");
        // An assertion about one part leaves the build's own in place.
        assert_eq!(held[1].0, "assembly.collisions");
        assert_eq!(held[1].1, Status::Failed);
    }
}

/// ACW-275: a tyre is stretched over its rim on purpose. The worker says how
/// far, and the material of the ring whether it is meant.
#[test]
fn a_soft_ring_belongs_on_what_it_is_stretched_over() {
    let kernel = Kernel::default();
    let blocks = [["rim", "56 mm", "26 mm"], ["tyre", "71 mm", "26 mm"]];
    let mut path = of_blocks(&kernel, &blocks);
    let shares = |tight_mm: f64, past_mm3: f64| {
        json!({ "found": [{ "a": null, "b": null, "a_body": "main", "b_body": "main",
            "kind": "overlap", "volume_mm3": 900.0, "at_mm": [0, 0, 1], "size_mm": [56, 56, 18],
            "deep_mm": tight_mm, "a_faces": ["core.side"], "b_faces": ["core.side"],
            "stretched": { "of": "b", "round_mm": 55.0, "tight_mm": tight_mm,
                           "past_mm3": past_mm3, "axis_mm": [[0, 0, 4], [0, 0, 22]] } }] })
    };
    let says = |answer: Value| *kernel.says.lock().unwrap() = Some(answer);
    let target = |part: Option<&str>, material: &str| {
        let mut input = json!({ "printer": "bambu-lab-p1s", "material": material });
        if let Some(part) = part {
            input["part"] = json!(part);
        }
        input
    };
    let made_of = |path: &mut CommandPath, part: Option<&str>, material: &str| {
        hand(path, "set_target", target(part, material));
    };
    says(shares(0.5, 0.0));
    place(&mut path, "rim", "rim", [0.0; 3]);
    place(&mut path, "tyre", "tyre", [0.0; 3]);
    let on = [("rim", "tyre")];
    // Nobody has said what the ring is made of, and then it is of PLA.
    assert_eq!(between(&settled(&mut path)), on);
    made_of(&mut path, None, "pla");
    assert_eq!(between(&settled(&mut path)), on);
    // A soft rim makes no ring soft.
    made_of(&mut path, Some("rim"), "tpu");
    assert_eq!(between(&settled(&mut path)), on);

    kernel.asked();
    made_of(&mut path, Some("tyre"), "tpu");
    let soft = settled(&mut path);
    assert_eq!(between(&soft), []);
    let [touch] = soft.touching.as_slice() else {
        panic!("{soft:?}");
    };
    assert_eq!((&*touch.a.place, &*touch.b.place), on[0]);
    assert_eq!(touch.b.body.as_deref(), Some("main"));
    // No shape changed, so nobody was asked again.
    assert_eq!(kernel.asked(), Vec::<Vec<String>>::new());

    // A build that moves it passes, as long as it is on there.
    let size = json!([{ "id": "tall", "kind": "size", "part": "tyre", "axis": "Z", "min_mm": 1 }]);
    turn(&mut path);
    let of_build = |path: &mut CommandPath| {
        let all = verified(path, size.clone(), Depth::Full);
        let of_build = all.into_iter().find(|(id, ..)| id == "assembly.collisions");
        of_build.map(|(_, status, _)| status)
    };
    let mut build = |answer: Value, z: f64| {
        says(answer);
        stand(&mut path, "tyre", "tyre", [0.0, 0.0, z]);
        of_build(&mut path)
    };
    assert_eq!(build(shares(0.5, 0.0), 0.1), Some(Status::Passed));
    // Pushed off its bed, or stretched by more than 5 %.
    assert_eq!(build(shares(0.5, 40.0), 2.0), Some(Status::Failed));
    assert_eq!(build(shares(1.4, 0.0), 3.0), Some(Status::Failed));

    // A build that changes nothing but the material answers for it as well,
    // and only when that says whether the ring is soft.
    says(shares(0.5, 0.0));
    for (part, comes_to) in [
        (Some("tyre"), Some(Status::Failed)),
        (Some("rim"), Some(Status::Passed)),
        (None, None),
    ] {
        let log = &mut MemoryLog::default();
        path.reject(&Context::agent(Phase::Act), AT, log).unwrap();
        turn(&mut path);
        agent(&mut path, "set_target", target(part, "petg"));
        assert_eq!(of_build(&mut path), comes_to, "{part:?}");
    }
}

/// The model cannot leave it out: a build that moves a part is compared.
#[test]
fn a_build_answers_for_what_it_moved_and_not_for_what_it_found() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "post", "post_l", [-30.0, 0.0, 3.0]);
    let size = json!([{ "id": "tall", "kind": "size", "part": "post", "axis": "Z", "min_mm": 1 }]);
    turn(&mut path);
    // Nothing moved: Verify says nothing of the post it found in the plate.
    agent(
        &mut path,
        "set_parameter",
        json!({ "name": "other", "value": "1 mm" }),
    );
    assert_eq!(verified(&mut path, size.clone(), Depth::Full).len(), 1);
    // A new place far from everything passes, and the old post is not its.
    stand(&mut path, "lid", "high", [0.0, 0.0, 200.0]);
    let of_build =
        |path: &mut CommandPath, depth| verified(path, size.clone(), depth).pop().unwrap();
    assert_eq!(
        of_build(&mut path, Depth::Full),
        ("assembly.collisions".into(), Status::Passed, None)
    );
    // The plate moves up a little less than the post is in it: it was so
    // before, and got better.
    stand(&mut path, "plate", "plate", [0.0, 0.0, -1.0]);
    let (_, status, note) = of_build(&mut path, Depth::Full);
    assert_eq!(status, Status::Passed);
    let note = note.unwrap();
    assert!(
        note.starts_with("as before this build: plate and post_l overlap by 100 mm³"),
        "{note}"
    );
    // Now every post is in it, one deeper than before.
    stand(&mut path, "plate", "plate", [0.0, 0.0, 1.0]);
    let (_, status, why) = of_build(&mut path, Depth::Full);
    assert_eq!(status, Status::Failed);
    let why = why.unwrap();
    assert_eq!(why.matches("overlap").count(), 3, "{why}");
    // After a step, it says nothing yet.
    assert_eq!(verified(&mut path, size.clone(), Depth::Quick).len(), 1);
    // A part that cannot be compared is not passed over.
    stand(&mut path, "plate", "plate", [0.0, 0.0, -20.0]);
    stand(&mut path, "lid", "high", [0.0, 0.0, 24.0]);
    *kernel.stops_at.lock().unwrap() = Some("lid".into());
    let (_, status, why) = of_build(&mut path, Depth::Full);
    assert_eq!(status, Status::Unchecked);
    assert!(
        why.unwrap()
            .contains("could not be compared: the worker died")
    );
}

/// ACW-221: a build that makes a part without a place says so by itself, once
/// other parts stand somewhere. One that leaves such a part as it was says
/// nothing.
#[test]
fn a_build_names_the_part_it_made_without_a_place() {
    let mut path = project(&Kernel::default());
    loose(&mut path, &["nose"]);
    place(&mut path, "post", "post_l", [-30.0, 0.0, 3.0]);
    let size = json!([{ "id": "tall", "kind": "size", "part": "post", "axis": "Z", "min_mm": 1 }]);
    let of_build = |path: &mut CommandPath| verified(path, size.clone(), Depth::Full).split_off(1);
    turn(&mut path);
    agent(
        &mut path,
        "set_parameter",
        json!({ "name": "other", "value": "1 mm" }),
    );
    assert_eq!(of_build(&mut path), []);

    agent(&mut path, "create_part", json!({ "part": "wing" }));
    let said = of_build(&mut path);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].1, Status::Passed);
    let why = said[0].2.as_deref().unwrap();
    // The placed parts were compared for it, and what it did not cause is
    // no failure.
    assert!(
        why.starts_with("as before this build: plate and post_l overlap by "),
        "{why}"
    );
    assert!(
        why.ends_with(
            "; nose and wing have no place yet, so nothing was compared with them: whether they \
             run into another part is not known"
        ),
        "{why}"
    );
}

/// ACW-221: a plan's own check says as much. Beside nothing else in place,
/// it has compared nothing, so it does not pass.
#[test]
fn verify_names_the_parts_it_left_out() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    loose(&mut path, &["nose"]);
    let why = "nose has no place yet, so nothing was compared with it: whether it runs into \
               another part is not known";
    let all = json!([{ "id": "all", "kind": "no_collisions" }]);
    let lid = json!([{ "id": "lid", "kind": "no_collisions", "part": "lid" }]);
    turn(&mut path);
    stand(&mut path, "lid", "lid", [0.0, 0.0, 60.0]);
    assert_eq!(
        verified(&mut path, all.clone(), Depth::Full),
        [("all".into(), Status::Passed, Some(why.into()))]
    );
    assert_eq!(
        verified(&mut path, lid.clone(), Depth::Full),
        ["lid", "assembly.collisions"].map(|id| (id.into(), Status::Passed, Some(why.into())))
    );
    // Beside a finding, and beside one from before the build.
    stand(&mut path, "lid", "lid", [0.0, 0.0, 24.0]);
    for (id, status, said) in verified(&mut path, lid.clone(), Depth::Full) {
        assert_eq!(status, Status::Failed, "{id}");
        let said = said.unwrap();
        assert!(said.starts_with("lid and post_l overlap by "), "{said}");
        assert!(said.ends_with(&format!("; {why}")), "{said}");
    }

    // The lid alone stands, and the others do not.
    let mut path = project(&kernel);
    turn(&mut path);
    for (part, at) in [
        ("plate", "plate"),
        ("post", "post_l"),
        ("post", "post_m"),
        ("post", "post_r"),
    ] {
        agent(
            &mut path,
            "place_part",
            json!({ "part": part, "place": at }),
        );
    }
    stand(&mut path, "lid", "lid", [0.0, 0.0, 60.0]);
    for (plan, held) in [
        (&all, vec![Status::Unchecked]),
        // The build's own check holds, and says that it compared nothing.
        (&lid, vec![Status::Unchecked, Status::Passed]),
    ] {
        let alone = verified(&mut path, plan.clone(), Depth::Full);
        let status: Vec<Status> = alone.iter().map(|(_, status, _)| *status).collect();
        assert_eq!(status, held);
        for (id, _, said) in alone {
            let said = said.unwrap();
            assert!(
                said.starts_with("plate and post have no place yet"),
                "{id}: {said}"
            );
        }
    }
    // Two of one part are compared with each other, but with no other part.
    stand(&mut path, "lid", "lid_top", [0.0, 0.0, 90.0]);
    assert_eq!(verified(&mut path, all, Depth::Full)[0].1, Status::Passed);
    assert_eq!(
        verified(&mut path, lid, Depth::Full)[0].1,
        Status::Unchecked
    );
}
