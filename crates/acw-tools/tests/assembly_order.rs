//! ACW-159 (F-112, F-708): whether the placed parts can be put together, on
//! the gate: what the worker is asked about, what is kept, and what its
//! answers come to.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::{AssemblyOrder, Method, NoWay, NotCompared, OrderStep};
use acw_tools::{
    Actor, CommandPath, CoreExecutor, ErrorCode, Geometry, MemoryLog, Registry, Request, Sinks,
    ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T14:00:00Z";

type Corners = ([f64; 3], [f64; 3]);

/// A stand-in for the worker, for parts that are square blocks about the Z
/// axis, as wide as the circle of their sketch, with at most one screw down
/// the middle of their top.
#[derive(Clone, Default)]
struct Kernel {
    /// What it was asked, one question after the other: the parts of each
    /// ask, and whether it was along a way.
    asked: Arc<Mutex<Vec<Vec<String>>>>,
    /// A question about this part stops it.
    stops_at: Arc<Mutex<Option<String>>>,
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn block_of(request: &Value) -> Corners {
    if !has_body(request) {
        return ([0.0; 3], [0.0; 3]);
    }
    let features = &request["features"];
    let half = number(&features[0]["entities"][0]["circle"]["d_mm"]) / 2.0;
    let height = number(&features[1]["distance_mm"]);
    ([-half, -half, 0.0], [half, half, height])
}

/// A part that is only a sketch so far has none.
fn has_body(request: &Value) -> bool {
    !request["features"][1].is_null()
}

/// The length of the part's screw, if it has one.
fn screw_of(request: &Value) -> Option<f64> {
    let features = request["features"].as_array().unwrap();
    let screw = features.iter().find(|f| f["type"] == "standard_part")?;
    Some(number(&screw["nominal"]["length_mm"]))
}

/// The box of a screw of `length` in a part of `height`, with its head.
fn screw_box(height: f64, length: f64) -> Corners {
    ([-1.5, -1.5, height - length], [1.5, 1.5, height + 2.0])
}

/// The box `corners` at `pose`, which turns by right angles.
fn at(pose: &Value, corners: Corners) -> Corners {
    let to = |p: [f64; 3]| -> [f64; 3] {
        std::array::from_fn(|i| {
            let turned: f64 = (0..3).map(|j| number(&pose["rotation"][i][j]) * p[j]).sum();
            turned + number(&pose["move_mm"][i])
        })
    };
    let (a, b) = (to(corners.0), to(corners.1));
    (
        std::array::from_fn(|i| a[i].min(b[i])),
        std::array::from_fn(|i| a[i].max(b[i])),
    )
}

fn shares(a: &Corners, b: &Corners, but: usize) -> bool {
    (0..3)
        .filter(|i| *i != but)
        .all(|i| a.0[i].max(b.0[i]) < a.1[i].min(b.1[i]) - 1e-9)
}

impl Kernel {
    fn asked(&self) -> Vec<Vec<String>> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// The things of a part: its body, then its screw.
    fn things(part: &Value) -> Vec<(Value, Value, Corners)> {
        let block = block_of(part);
        let screw = screw_of(part).map(|length| {
            let of = screw_box(block.1[2], length);
            (json!("s[a]"), Value::Null, of)
        });
        let body = has_body(part).then(|| (Value::Null, json!("main"), block));
        body.into_iter().chain(screw).collect()
    }

    fn along(ask: &Value, a: &Value, b: Option<&Value>) -> Value {
        let way: Vec<f64> = (0..3).map(|i| number(&ask["along"][i])).collect();
        let axis = way.iter().position(|c| c.abs() > 0.5).unwrap();
        assert!(way[axis] > 0.0, "one end of each line is enough: {way:?}");
        let ones = Self::things(a);
        let mut found = Vec::new();
        for (n, one) in ones.iter().enumerate() {
            let others = match b {
                None => ones[n + 1..].to_vec(),
                Some(b) => Self::things(b)
                    .into_iter()
                    .map(|(item, body, of)| (item, body, at(&ask["at"], of)))
                    .collect(),
            };
            for other in others {
                if shares(&one.2, &other.2, axis) {
                    let (stops_a, stops_b) = (
                        other.2.1[axis] > one.2.0[axis] + 1e-9,
                        one.2.1[axis] > other.2.0[axis] + 1e-9,
                    );
                    found.push(json!({ "a": one.0, "a_body": one.1, "b": other.0,
                        "b_body": other.1, "stops_a": stops_a, "stops_b": stops_b }));
                }
            }
        }
        json!({ "found": found })
    }

    /// What is over the screws of either part, and what they go through.
    fn tools(ask: &Value, a: &Value, b: Option<&Value>) -> Value {
        let (mut reach, mut holds) = (Vec::new(), Vec::new());
        let here = json!({ "rotation": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "move_mm": [0, 0, 0] });
        let pose = if b.is_some() { &ask["at"] } else { &here };
        let b = b.unwrap_or(a);
        for (of, own, own_at, other, other_at) in
            [("a", a, &here, b, pose), ("b", b, pose, a, &here)]
        {
            let (block, Some(length)) = (block_of(own), screw_of(own)) else {
                continue;
            };
            if of == "b" && ask["b"].is_null() {
                continue;
            }
            // A turned screw is not looked at here.
            assert!(number(&own_at["rotation"][2][2]) > 0.0);
            let screw = at(own_at, screw_box(block.1[2], length));
            let bars = own["tools"]["s"].as_array().unwrap();
            let needs = bars
                .iter()
                .fold(0.0, |most, bar| number(&bar["length_mm"]).max(most));
            let body = at(other_at, block_of(other));
            let ends = |mut more: Value| {
                more["of"] = json!(of);
                more["item"] = json!("s[a]");
                more["by"] = Value::Null;
                more["by_body"] = json!("main");
                more
            };
            if !shares(&screw, &body, 2) {
                continue;
            }
            let free = body.0[2] - screw.1[2];
            if free > -1e-9 && free < needs {
                reach.push(ends(
                    json!({ "free_mm": free, "at_mm": [0, 0, screw.1[2] + free] }),
                ));
            }
            if screw.0[2] < body.1[2] && body.0[2] < screw.1[2] {
                holds.push(ends(json!({})));
            }
        }
        json!({ "reach": reach, "holds": holds })
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let block = block_of(request);
        let boxed = |(min, max): Corners| json!({ "min": min, "max": max });
        let volume: f64 = (0..3).map(|i| block.1[i] - block.0[i]).product();
        let mut out = json!({
            "part": request["part"], "references": [],
            "bodies": { "main": { "volume_mm3": volume, "names": {}, "frames": {},
                                  "bbox_mm": boxed(block) } },
        });
        if !has_body(request) {
            out["bodies"] = json!({});
        }
        if let Some(length) = screw_of(request) {
            let height = block.1[2];
            out["standard_parts"] = json!({ "s": {
                "names": { "s[a].top": 1, "s[a].shank": 1 },
                "frames": {
                    "s[a].top": { "kind": "plane", "point": [9, 9, height + 2.0], "direction": [0, 0, 1] },
                    "s[a].shank": { "kind": "axis", "point": [0, 0, 0], "direction": [0, 0, 1] }
                },
                "bbox_mm": boxed(screw_box(height, length)),
            } });
        }
        Ok(out)
    }

    /// Two blocks that share room overlap.
    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = |key: &Value| &request["parts"][key.as_str().unwrap()];
        let compared = request["pairs"].as_array().unwrap().iter().map(|pair| {
            if pair["b"].is_null() {
                return json!({ "found": [] });
            }
            let one = block_of(part(&pair["a"]));
            let other = at(&pair["at"], block_of(part(&pair["b"])));
            if shares(&one, &other, 3) {
                json!({ "found": [{ "a": null, "a_body": "main", "b": null, "b_body": "main",
                    "kind": "overlap", "volume_mm3": 100.0, "at_mm": [0, 0, 0],
                    "size_mm": [5, 5, 4], "deep_mm": 4, "a_faces": [], "b_faces": [] }] })
            } else {
                json!({ "found": [] })
            }
        });
        Ok(json!({ "pairs": compared.collect::<Vec<_>>() }))
    }

    fn apart(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = |key: &Value| key.as_str().map(|key| &request["parts"][key]);
        let asks = request["asks"].as_array().unwrap();
        let named = |ask: &Value| {
            let of = |key: &str| part(&ask[key]).map(|part| part["part"].as_str().unwrap());
            let what = if ask["along"].is_null() {
                "tools"
            } else {
                "along"
            };
            let parts: Vec<&str> = [of("a"), of("b"), Some(what)]
                .into_iter()
                .flatten()
                .collect();
            parts.join(" ")
        };
        let asked: Vec<String> = asks.iter().map(named).collect();
        self.asked.lock().unwrap().push(asked.clone());
        if let Some(stop) = &*self.stops_at.lock().unwrap()
            && asked.iter().any(|name| name.contains(stop))
        {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let answers = asks.iter().map(|ask| {
            let (a, b) = (part(&ask["a"]).unwrap(), part(&ask["b"]));
            if ask["along"].is_null() {
                Self::tools(ask, a, b)
            } else {
                Self::along(ask, a, b)
            }
        });
        Ok(json!({ "asks": answers.collect::<Vec<_>>() }))
    }
}

/// A block, with an M3 screw of `screw` mm down its middle when there is one.
fn block(part: &str, wide: &str, high: &str, screw: Option<&str>) -> Value {
    let mut features = vec![
        json!({ "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": wide } }] }),
        json!({ "type": "extrude", "id": "core", "intent": "why", "profile": "outline",
          "distance": high, "operation": "new" }),
    ];
    features.extend(screw.map(|length| {
        json!({ "type": "standard_part", "id": "s", "intent": "why", "on": { "plane": "XY" },
                "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }], "kind": "screw",
                "size": "M3", "length": length })
    }));
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": features })
}

/// A plate, a post 10 mm wide that stands at three places on it, and a lid
/// far above, which a screw holds to nothing yet.
fn project(kernel: &Kernel) -> CommandPath {
    let intent = Intent {
        part: None,
        feature: None,
        text: "A part of the test".into(),
        author: Author::User,
        at: AT.into(),
    };
    let change = ChangeSet::default()
        .set_part("lid", block("lid", "90 mm", "5 mm", Some("12 mm")))
        .set_part("plate", block("plate", "100 mm", "5 mm", None))
        .set_part("post", block("post", "10 mm", "20 mm", None))
        .add_intent("why", intent);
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
    place(&mut path, "plate", "plate", [0.0, 0.0, 0.0]);
    place(&mut path, "lid", "lid", [0.0, 0.0, 80.0]);
    for (post, x) in [("post_l", -30.0), ("post_m", 0.0), ("post_r", 30.0)] {
        place(&mut path, "post", post, [x, 0.0, 5.0]);
    }
    path
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) {
    let based_on = path.transactions().revision();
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
    let envelope = path.hand(request, "edit", based_on, &mut sinks);
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
}

fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

fn place(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3]) {
    turned(path, part, place, at, [0.0; 3]);
}

fn turned(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3], turn: [f64; 3]) {
    hand(
        path,
        "place_part",
        json!({ "part": part, "place": place, "on": { "skeleton": "home" }, "offset_mm": at,
                "turn_deg": turn }),
    );
}

fn none() -> BTreeSet<String> {
    BTreeSet::new()
}

/// What shows once everything was looked at.
fn settled(path: &mut CommandPath) -> AssemblyOrder {
    while path.compare_next() || path.look_apart_next(&none()) {}
    let order = path.assembly_order(&none());
    assert!(!order.waits, "{order:?}");
    order
}

/// Which places leave, step by step.
fn leaves(order: &AssemblyOrder) -> Vec<String> {
    let step = |step: &OrderStep| match step {
        OrderStep::Screws { screws } => screws.iter().map(|s| s.item.clone().unwrap()).collect(),
        OrderStep::Parts { parts, way } => {
            let mut said: Vec<String> = parts.iter().map(|p| p.place.clone()).collect();
            said.push(format!("{way:?}"));
            said
        }
        OrderStep::Bought { item, .. } => vec![item.item.clone().unwrap()],
    };
    order.steps.iter().map(|one| step(one).join(" ")).collect()
}

/// What does not come out, and the places in its way.
fn stuck(order: &AssemblyOrder) -> Vec<(NoWay, &str, Vec<&str>)> {
    order
        .findings
        .iter()
        .map(|one| {
            let by = one.by.iter().map(|by| by.place.as_str()).collect();
            (one.kind, one.what.place.as_str(), by)
        })
        .collect()
}

const UP: &str = "[0.0, 0.0, 1.0]";

#[test]
fn only_a_part_that_moved_is_asked_about_again_and_undo_asks_nothing() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    // The collisions come first.
    let before = path.assembly_order(&none());
    assert!(before.waits && before.open_count == 0);
    assert!(path.assembly_question(&none()).is_none());
    while path.compare_next() {}
    assert!(path.assembly_order(&none()).open_count > 0);

    let order = settled(&mut path);
    assert_eq!(stuck(&order), []);
    // The posts are under the lid. The plate, the largest, stays.
    let gone: Vec<String> = ["lid", "post_l", "post_m", "post_r"]
        .iter()
        .map(|place| format!("{place} {UP}"))
        .chain(["s[a]".to_string()])
        .collect();
    assert_eq!(leaves(&order), gone);
    assert_eq!(
        (order.screw_count, order.insert_count, order.part_count),
        (1, 0, 5)
    );
    let asked: Vec<String> = kernel.asked().into_iter().flatten().collect();
    // The lid's screw by itself and over the plate and the posts, and seven
    // couples that cover each other seen from above. The posts do not.
    let count = |what: &str| asked.iter().filter(|a| *a == what).count();
    assert_eq!(count("lid tools"), 1, "{asked:?}");
    assert_eq!(count("lid post along") + count("lid plate along"), 4);
    assert_eq!(count("plate post along"), 3);
    assert_eq!(count("post post along"), 0);

    place(&mut path, "post", "post_r", [31.0, 0.0, 5.0]);
    assert!(path.assembly_order(&none()).waits);
    assert_eq!(leaves(&settled(&mut path)), gone);
    let again: Vec<String> = kernel.asked().into_iter().flatten().collect();
    assert_eq!(again, ["lid post along", "plate post along"]);
    undo(&mut path);
    assert_eq!(path.assembly_order(&none()), order);
    // Two that move together stand to each other as before.
    hand(
        &mut path,
        "set_skeleton",
        json!({ "name": "home", "point_mm": [1.0 / 3.0, 70.1, -2.7] }),
    );
    settled(&mut path);
    assert_eq!(kernel.asked(), Vec::<Vec<String>>::new());
}

#[test]
fn a_screw_waits_for_what_its_key_goes_through() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    // The screw of the lid goes 7 mm into the post under it.
    place(&mut path, "lid", "lid", [0.0, 0.0, 25.0]);
    let screwed = settled(&mut path);
    assert_eq!(
        leaves(&screwed)[..2],
        ["s[a]".to_string(), format!("lid {UP}")]
    );
    // A post hangs 20 mm over its head: the key needs 57 mm.
    place(&mut path, "post", "post_r", [0.0, 0.0, 52.0]);
    let covered = settled(&mut path);
    assert_eq!(stuck(&covered), []);
    let first = [
        format!("post_r {UP}"),
        "s[a]".to_string(),
        format!("lid {UP}"),
    ];
    assert_eq!(leaves(&covered)[..3], first);
    // Far above, it is in nobody's way: its turn comes after the screw's.
    place(&mut path, "post", "post_r", [0.0, 0.0, 100.0]);
    assert_eq!(leaves(&settled(&mut path))[0], "s[a]");
}

#[test]
fn a_placed_part_that_is_a_sketch_so_far_is_no_obstacle() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let order = settled(&mut path);
    let intent = "Its shape comes later";
    hand(&mut path, "create_part", json!({ "part": "idea" }));
    hand(
        &mut path,
        "add_sketch",
        json!({ "part": "idea", "id": "outline", "on": { "plane": "XY" }, "intent": intent,
                "entities": [{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": 8 } }] }),
    );
    place(&mut path, "idea", "idea", [0.0, 0.0, 30.0]);
    assert_eq!(settled(&mut path), order);
}

#[test]
fn a_part_that_is_in_another_is_a_collision_and_not_stuck_as_well() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "post", "post_m", [0.0, 0.0, 1.0]);
    let order = settled(&mut path);
    assert_eq!(path.collisions().findings.len(), 1);
    assert_eq!(stuck(&order), []);
}

/// A part that stands upside down gets the same answer, whichever end of the
/// line the worker was asked about.
#[test]
fn a_turned_part_goes_the_way_it_stands() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let upright = leaves(&settled(&mut path));
    turned(
        &mut path,
        "plate",
        "plate",
        [0.0, 0.0, 5.0],
        [180.0, 0.0, 0.0],
    );
    for (post, x) in [("post_l", -30.0), ("post_m", 0.0), ("post_r", 30.0)] {
        turned(&mut path, "post", post, [x, 0.0, 25.0], [180.0, 0.0, 0.0]);
    }
    assert_eq!(leaves(&settled(&mut path)), upright);
}

#[test]
fn a_question_that_stops_the_worker_takes_no_other_with_it() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    *kernel.stops_at.lock().unwrap() = Some("plate post along".into());
    let order = settled(&mut path);
    let asked = kernel.asked();
    let failed = |one: &&Vec<String>| one.iter().any(|a| a == "plate post along");
    assert!(
        asked
            .iter()
            .filter(failed)
            .filter(|one| one.len() == 1)
            .count()
            == 3,
        "{asked:?}"
    );
    let not = |post: &str| NotCompared {
        places: vec!["plate".into(), post.into()],
        message: "the worker died".into(),
    };
    assert_eq!(
        order.not_looked_at,
        [not("post_l"), not("post_m"), not("post_r")]
    );
    // What is known of the others stands.
    assert_eq!(leaves(&order).len(), 5);
}

#[test]
fn a_question_is_of_use_until_it_has_its_answer() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    while path.compare_next() {}
    // The first is about the screw alone, and the next about several couples.
    assert!(path.look_apart_next(&none()));
    let question = path.assembly_question(&none()).unwrap();
    assert_eq!(question.method(), Method::Apart);
    // It is about shapes, and they come back with the next undo.
    place(&mut path, "lid", "lid", [0.0, 0.0, 90.0]);
    assert!(path.still_asked(&question));
    let short = path.answered(&question, Ok(json!({ "asks": [] })));
    assert_eq!(short.unwrap_err().code, ErrorCode::WorkerCrashed);
    assert!(path.still_asked(&question));
    let answer = kernel.clone().apart(question.call());
    path.answered(&question, answer).unwrap();
    assert!(!path.still_asked(&question));
}

#[test]
fn a_part_that_never_rebuilds_is_left_out() {
    let kernel = Kernel::default();
    let path = project(&kernel);
    let state = path.transactions().state().clone();
    let mut gate = acw_tools::Gate::new(Box::new(kernel));
    // No part was rebuilt yet.
    assert!(gate.assembly_order(&state, &none()).waits);
    let all = ["lid", "plate", "post"].map(String::from).into();
    let order = gate.assembly_order(&state, &all);
    assert!(!order.waits);
    assert_eq!((order.part_count, order.left_out), (0, all));
}
