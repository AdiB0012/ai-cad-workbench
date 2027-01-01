//! ACW-165 (F-113): what the placed parts meet while the joints move, on the
//! gate: which ways the worker is asked about, what is kept, and what the
//! tools and Verify say of it.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acw_core::motion::Asked;
use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::{Method, OnTheWay, OnTheWays, Passes};
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::{Depth, Status};
use acw_tools::{
    Actor, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase,
    Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-29T18:00:00Z";

type Corners = ([f64; 3], [f64; 3]);

/// A stand-in for the worker, for parts that are square blocks about the Z
/// axis and only slide: as wide as the circle of their sketch, and as high as
/// their extrude.
#[derive(Clone, Default)]
struct Kernel {
    /// The two parts of each way it was asked about.
    asked: Arc<Mutex<Vec<String>>>,
    /// A question about this part stops it.
    stops_at: Arc<Mutex<Option<String>>>,
    /// Two that overlap are a ring and what it is stretched over.
    ring: Arc<Mutex<Option<Value>>>,
    /// The part that does not rebuild.
    broken: Option<String>,
}

fn block_of(request: &Value) -> Corners {
    let features = &request["features"];
    let wide = features[0]["entities"][0]["circle"]["d_mm"].as_f64();
    let half = wide.unwrap() / 2.0;
    let high = features[1]["distance_mm"].as_f64().unwrap();
    ([-half, -half, 0.0], [half, half, high])
}

fn at(pose: &Value) -> [f64; 3] {
    std::array::from_fn(|i| pose["move_mm"][i].as_f64().unwrap())
}

/// The box between two boxes, with the second moved: turned inside out along
/// each axis they share.
fn between(a: Corners, b: Corners, by: [f64; 3]) -> (Corners, f64) {
    let from = std::array::from_fn(|i| f64::max(a.0[i], b.0[i] + by[i]));
    let to = std::array::from_fn(|i| f64::min(a.1[i], b.1[i] + by[i]));
    let air = (0..3).map(|i| f64::max(from[i] - to[i], 0.0).powi(2));
    ((from, to), air.sum::<f64>().sqrt())
}

/// How fine it looks between two steps.
const FINE: usize = 400;

impl Kernel {
    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn way(a: Corners, b: Corners, way: &Value) -> Value {
        let steps = way["at"].as_array().unwrap();
        let from = way["from"].as_u64().unwrap() as usize * FINE;
        let there = |fine: usize| {
            let (step, part) = (fine / FINE, (fine % FINE) as f64 / FINE as f64);
            let low = at(&steps[step]);
            let high = at(&steps[(step + 1).min(steps.len() - 1)]);
            let by = std::array::from_fn(|i| low[i] + (high[i] - low[i]) * part);
            (fine as f64 / FINE as f64, between(a, b, by))
        };
        let last = (steps.len() - 1) * FINE;
        let runs_in = |((from, to), _): &(Corners, f64)| (0..3).all(|i| to[i] - from[i] > 1e-6);
        let item = json!({ "a": null, "b": null, "a_body": "main", "b_body": "main",
                           "a_faces": ["core.side"], "b_faces": ["core.end"] });
        let with = |more: Value| {
            let mut item = item.clone();
            let more = more.as_object().unwrap().clone();
            item.as_object_mut().unwrap().extend(more);
            item
        };
        let here = there(from).1;
        if runs_in(&here) {
            return json!({ "met": [], "standing": [{ "a": null, "b": null }] });
        }
        let up = (from..=last).map(there).find(|(_, now)| runs_in(now));
        let down = (0..=from).rev().map(there).find(|(_, now)| runs_in(now));
        let met: Vec<Value> = [down, up]
            .into_iter()
            .flatten()
            .map(|(step, ((low, high), _))| {
                let at: [f64; 3] = std::array::from_fn(|i| f64::midpoint(low[i], high[i]));
                with(json!({ "step": step, "at_mm": at }))
            })
            .collect();
        let nearest = (0..=last)
            .map(there)
            .min_by(|(_, x), (_, y)| x.1.total_cmp(&y.1))
            .filter(|(_, (_, gap))| met.is_empty() && *gap < way["within_mm"].as_f64().unwrap())
            // One that is there from the beginning is none of the way.
            .filter(|(_, (_, gap))| *gap < here.1 - 0.1);
        let gap = nearest.map(|(step, ((low, high), gap))| {
            with(json!({ "step": step, "gap_mm": gap, "from_mm": high, "to_mm": low }))
        });
        json!({ "met": met, "standing": [], "gap": gap, "failed": [] })
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        if self.broken.as_deref() == request["part"].as_str() {
            return Err(ToolError::new(ErrorCode::KernelFailed, "it does not build"));
        }
        let (min, max) = block_of(request);
        let size: Vec<f64> = (0..3).map(|i| max[i] - min[i]).collect();
        let frames = json!({ "core.end": {
            "kind": "plane", "point": [0.0, 0.0, max[2]], "direction": [0.0, 0.0, 1.0] } });
        Ok(
            json!({ "part": request["part"], "standard_parts": {}, "references": [],
            "bodies": { "main": { "volume_mm3": 1.0, "names": { "core.end": 1 }, "frames": frames,
                                  "bbox_mm": { "min": min, "max": max, "size": size } } } }),
        )
    }

    /// Two that share a box overlap; `collisions.rs` has the rest.
    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = |key: &Value| block_of(&request["parts"][key.as_str().unwrap()]);
        let pairs = request["pairs"].as_array().unwrap().iter();
        let answers = pairs.map(|pair| {
            let by = at(&pair["at"]);
            let ((low, high), _) = between(part(&pair["a"]), part(&pair["b"]), by);
            let size: Vec<f64> = (0..3).map(|i| high[i] - low[i]).collect();
            if size.iter().any(|s| *s <= 0.0) {
                return json!({ "found": [] });
            }
            json!({ "found": [{ "a": null, "b": null, "kind": "overlap", "size_mm": size,
                "volume_mm3": size[0] * size[1] * size[2], "at_mm": low, "deep_mm": 1,
                "a_faces": [], "b_faces": [], "mesh": "0f",
                "stretched": self.ring.lock().unwrap().clone() }] })
        });
        Ok(json!({ "pairs": answers.collect::<Vec<_>>() }))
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

    fn motion(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = |key: &Value| &request["parts"][key.as_str().unwrap()];
        let ways = request["ways"].as_array().unwrap();
        let name = |key: &Value| part(key)["part"].as_str().unwrap().to_string();
        let asked = ways
            .iter()
            .map(|way| format!("{} {}", name(&way["a"]), name(&way["b"])));
        let asked: Vec<String> = asked.collect();
        self.asked.lock().unwrap().extend(asked.clone());
        if let Some(stop) = &*self.stops_at.lock().unwrap()
            && asked.iter().any(|name| name.contains(stop))
        {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        let ways = ways.iter();
        let answers =
            ways.map(|way| Self::way(block_of(part(&way["a"])), block_of(part(&way["b"])), way));
        Ok(json!({ "ways": answers.collect::<Vec<_>>() }))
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

/// A table with a cart that slides along X, from -30 mm to 30 mm, towards a
/// post at 25 mm that is as wide as it is, 10 mm. The lid is far above.
fn project(kernel: &Kernel) -> CommandPath {
    let intent = Intent {
        part: None,
        feature: None,
        text: "A part of the test".into(),
        author: Author::User,
        at: AT.into(),
    };
    let change = ChangeSet::default()
        .set_part("cart", block("cart", "10 mm", "10 mm"))
        .set_part("lid", block("lid", "100 mm", "5 mm"))
        .set_part("post", block("post", "10 mm", "20 mm"))
        .set_part("table", block("table", "100 mm", "5 mm"))
        .add_intent("why", intent);
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    for (name, how) in [
        ("home", json!({ "point_mm": [0, 0, 0] })),
        (
            "along",
            json!({ "axis": { "axis": "X", "through_mm": [0, 0, 0] } }),
        ),
        (
            "across",
            json!({ "axis": { "axis": "Y", "through_mm": [0, 0, 0] } }),
        ),
        (
            "up",
            json!({ "axis": { "axis": "Z", "through_mm": [0, 0, 0] } }),
        ),
    ] {
        let mut input = json!({ "name": name });
        let how = how.as_object().unwrap().clone();
        input.as_object_mut().unwrap().extend(how);
        hand(&mut path, "set_skeleton", input);
    }
    place(&mut path, "table", "table", [0.0, 0.0, 0.0]);
    place(&mut path, "lid", "lid", [0.0, 0.0, 80.0]);
    place(&mut path, "cart", "cart", [0.0, 0.0, 7.0]);
    place(&mut path, "post", "post", [25.0, 0.0, 6.0]);
    path
}

fn slide(path: &mut CommandPath, name: &str, moves: &str, along: &str, range: [f64; 2]) {
    hand(
        path,
        "set_moving_joint",
        json!({ "name": name, "kind": "slider", "moves": moves, "on": "table",
                "at": { "skeleton": along }, "range_mm": range }),
    );
}

fn hand(path: &mut CommandPath, tool: &str, input: Value) {
    let based_on = path.transactions().revision();
    let click = path.user_clicked(&Context::user(), tool, &input);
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

fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

fn place(path: &mut CommandPath, part: &str, place: &str, at: [f64; 3]) {
    hand(
        path,
        "place_part",
        json!({ "part": part, "place": place, "on": { "skeleton": "home" }, "offset_mm": at }),
    );
}

fn nobody() -> BTreeSet<String> {
    BTreeSet::new()
}

/// What shows once every way was looked at.
fn settled(path: &mut CommandPath) -> OnTheWays {
    while path.move_next(&nobody()) {}
    let all = path.on_the_way(&nobody());
    assert!(all.done(), "{all:?}");
    all
}

/// The two places of a finding, and where the joints are then.
fn told(found: &OnTheWay) -> (&str, &str, Vec<Asked>) {
    (&found.a.place, &found.b.place, found.asked.clone())
}

fn near(asked: &[Asked], wanted: &[(&str, f64)]) {
    assert_eq!(asked.len(), wanted.len(), "{asked:?}");
    for (one, (name, at)) in asked.iter().zip(wanted) {
        let Asked::Joint { joint, position } = one else {
            panic!("{one:?}");
        };
        assert_eq!(joint, name);
        assert!((position[0] - at).abs() < 0.2, "{one:?} and not {at}");
    }
}

fn check(path: &mut CommandPath, input: Value) -> Envelope {
    let request = Request {
        tool: "check_collisions",
        input: &input,
        confirmation: None,
        at: AT,
    };
    let envelope = path.read(request, &mut MemoryLog::default());
    path.registry()
        .conforms("check_collisions", &envelope)
        .unwrap();
    assert!(envelope.ok, "{:?}", envelope.error);
    envelope
}

fn codes(envelope: &Envelope) -> Vec<&str> {
    let warnings = envelope.warnings.iter();
    warnings.map(|warning| warning.code.as_str()).collect()
}

#[test]
fn a_joint_that_takes_a_part_into_another_is_found_and_only_what_changed_is_asked_again() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let still = path.on_the_way(&nobody());
    assert_eq!(still, OnTheWays::default(), "nothing moves yet");
    assert!(!path.move_next(&nobody()));

    slide(&mut path, "slide", "cart", "along", [-30.0, 30.0]);
    let before = path.on_the_way(&nobody());
    assert!(!before.done() && before.findings.is_empty());
    let found = settled(&mut path);
    assert_eq!(found.moving_count, 1);
    // The table is 2 mm under the cart all the way, which is no news.
    assert_eq!(found.nearest, None);
    let [hit] = found.findings.as_slice() else {
        panic!("{found:?}");
    };
    let (a, b, asked) = told(hit);
    assert_eq!((a, b), ("cart", "post"));
    near(&asked, &[("slide", 15.0)]);
    let Passes::Hit { at_mm } = hit.how else {
        panic!("{hit:?}");
    };
    assert!(
        (at_mm[0] - 20.0).abs() < 0.2 && at_mm[1] == 0.0,
        "{at_mm:?}"
    );
    assert_eq!(hit.b.faces, ["core.end"]);
    // The lid is far from everything.
    assert_eq!(kernel.asked(), ["cart post", "cart table"]);

    // What the cart does not come near changes nothing for it.
    place(&mut path, "lid", "lid", [0.0, 0.0, 90.0]);
    assert_eq!(settled(&mut path).findings, found.findings);
    assert_eq!(kernel.asked(), Vec::<String>::new());

    // A post beside the way: how near the cart comes is told.
    place(&mut path, "post", "post", [25.0, 13.0, 6.0]);
    let free = settled(&mut path);
    assert_eq!(free.findings, []);
    let nearest = free.nearest.expect("they come near");
    let Passes::Close { gap_mm, .. } = nearest.how else {
        panic!("{nearest:?}");
    };
    assert!((gap_mm - 3.0).abs() < 1e-9, "{gap_mm}");
    assert_eq!(kernel.asked(), ["cart post"]);

    // Less than the clearance is a finding, and exactly as much is none.
    for (clearance, findings) in [(3.0, 0), (4.0, 1)] {
        hand(
            &mut path,
            "set_clearance",
            json!({ "clearance_mm": clearance }),
        );
        let close = settled(&mut path);
        assert_eq!(close.findings.len(), findings, "{clearance}: {close:?}");
    }
    kernel.asked();
    for _ in 0..3 {
        undo(&mut path);
    }
    assert_eq!(settled(&mut path).findings, found.findings);
    assert_eq!(kernel.asked(), Vec::<String>::new(), "an undo asks nothing");
}

/// Alone neither gets to where the other stands: the one that goes last is
/// told last.
#[test]
fn what_only_two_joints_together_bring_about_is_found() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "post", "post", [25.0, 30.0, 6.0]);
    slide(&mut path, "cross", "post", "across", [-30.0, 0.0]);
    slide(&mut path, "slide", "cart", "along", [0.0, 25.0]);
    let found = settled(&mut path);
    let [hit] = found.findings.as_slice() else {
        panic!("{found:?}");
    };
    let (a, b, asked) = told(hit);
    assert_eq!((a, b), ("cart", "post"));
    // One goes all the way, and then the other until they touch.
    let near_end = |name: &str, end: f64| {
        let at = asked.iter().find_map(|one| match one {
            Asked::Joint { joint, position } if joint == name => Some(position[0]),
            _ => None,
        });
        (at.unwrap() - end).abs() < 0.2
    };
    assert_eq!(asked.len(), 2);
    let slides_last = near_end("cross", -30.0) && near_end("slide", 15.0);
    let crosses_last = near_end("slide", 25.0) && near_end("cross", -20.0);
    assert!(slides_last || crosses_last, "{asked:?}");
}

fn gap(of: &OnTheWay) -> f64 {
    let Passes::Close { gap_mm, .. } = of.how else {
        panic!("{of:?}");
    };
    gap_mm
}

/// A table that turns all the way round has no end to stay at, so it turns
/// while what it carries is at either end.
#[test]
fn what_turns_all_the_way_round_goes_with_the_others_too() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    place(&mut path, "cart", "cart", [20.0, 0.0, 7.0]);
    place(&mut path, "post", "post", [0.0, 34.0, 6.0]);
    hand(
        &mut path,
        "set_moving_joint",
        json!({ "name": "turn", "kind": "revolute", "moves": "table", "at": { "skeleton": "up" } }),
    );
    slide(&mut path, "reach", "cart", "along", [0.0, 0.5]);
    // All the way out, a corner of the cart passes the post by 2 mm.
    let near_it = settled(&mut path);
    assert_eq!(near_it.findings, []);
    let nearest = near_it.nearest.expect("it goes past the post");
    assert_eq!(told(&nearest).2.len(), 2);
    assert!((1.7..2.1).contains(&gap(&nearest)), "{nearest:?}");

    slide(&mut path, "reach", "cart", "along", [0.0, 12.0]);
    let found = settled(&mut path);
    let [hit] = found.findings.as_slice() else {
        panic!("{found:?}");
    };
    let (a, b, asked) = told(hit);
    assert_eq!((a, b), ("cart", "post"));
    let held = Asked::joint("reach", &[12.0]);
    assert!(asked.len() == 2 && asked.contains(&held), "{asked:?}");
}

/// What a joint holds together is near each other as it is made, so only a
/// clearance makes a gap between the two worth telling.
#[test]
fn two_parts_of_one_joint_are_held_to_the_clearance() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    hand(
        &mut path,
        "set_moving_joint",
        json!({ "name": "slide", "kind": "slider", "moves": "cart", "on": "post",
                "at": { "skeleton": "along" }, "range_mm": [-30, 13] }),
    );
    let free = settled(&mut path);
    assert_eq!((free.findings.len(), free.nearest), (0, None));
    for (clearance, findings) in [(2.0, 0), (3.0, 1)] {
        hand(
            &mut path,
            "set_clearance",
            json!({ "clearance_mm": clearance }),
        );
        let found = settled(&mut path).findings;
        assert_eq!(found.len(), findings, "{clearance}: {found:?}");
        if let [close] = found.as_slice() {
            assert_eq!(
                (close.a.place.as_str(), close.b.place.as_str()),
                ("cart", "post")
            );
            assert!((gap(close) - 2.0).abs() < 1e-9, "{close:?}");
            near(&close.asked, &[("slide", 13.0)]);
        }
    }
}

/// ACW-275: a rim shares space with its tyre, and only turns in it. What takes
/// it out of there is not looked at, and named.
#[test]
fn a_rim_may_turn_in_its_tyre_and_not_leave_it() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let on = json!({ "of": "b", "round_mm": 55.0, "tight_mm": 0.5, "past_mm3": 0.0,
                     "axis_mm": [[0, 0, 1], [0, 0, 9]] });
    *kernel.ring.lock().unwrap() = Some(on);
    place(&mut path, "post", "post", [0.0, 0.0, 7.0]);
    hand(
        &mut path,
        "set_target",
        json!({ "printer": "bambu-lab-p1s", "material": "tpu", "part": "post" }),
    );
    while path.compare_next() {}
    let moving = [
        ("revolute", "up", true),
        ("revolute", "across", false),
        ("slider", "up", false),
    ];
    for (kind, about, turns) in moving {
        let mut joint = json!({ "name": "roll", "kind": kind, "moves": "cart",
                                "at": { "skeleton": about } });
        if kind == "slider" {
            joint["range_mm"] = json!([0, 1]);
        }
        hand(&mut path, "set_moving_joint", joint);
        let all = settled(&mut path);
        assert_eq!(all.findings, [], "{kind} {about}");
        let named: Vec<&[String]> = (all.not_compared.iter())
            .filter(|one| one.message.starts_with("some of their pieces share space"))
            .map(|one| one.places.as_slice())
            .collect();
        let both = ["cart".to_string(), "post".to_string()];
        let wanted: &[&[String]] = if turns { &[] } else { &[&both] };
        assert_eq!(named, wanted, "{kind} {about}");
    }
}

#[test]
fn the_window_asks_aside_and_what_changed_meanwhile_is_not_asked_twice() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    slide(&mut path, "slide", "cart", "along", [-30.0, 30.0]);
    // Working out where the parts go is a step of its own, and asks nobody.
    let question = loop {
        match path.on_the_way_next(&nobody()).expect("there is more") {
            Some(question) => break question,
            None => assert_eq!(kernel.asked(), Vec::<String>::new()),
        }
    };
    assert_eq!(question.method(), Method::Motion);
    let answer = kernel.clone().motion(question.call());
    assert!(path.still_asked(&question));
    path.answered(&question, answer).unwrap();
    assert_eq!(settled(&mut path).findings.len(), 1);
    // Without the joint, nobody waits for the answer any more.
    undo(&mut path);
    path.on_the_way(&nobody());
    assert!(!path.still_asked(&question));
}

#[test]
fn a_way_the_worker_cannot_look_at_is_named_and_not_called_free() {
    let kernel = Kernel::default();
    *kernel.stops_at.lock().unwrap() = Some("post".into());
    let mut path = project(&kernel);
    slide(&mut path, "slide", "cart", "along", [-30.0, 30.0]);
    let found = settled(&mut path);
    assert_eq!(found.findings, []);
    let [unknown] = found.not_compared.as_slice() else {
        panic!("{found:?}");
    };
    assert_eq!(unknown.places, ["cart", "post"]);
    assert_eq!(unknown.message, "the worker died");
    // The tool tries again.
    *kernel.stops_at.lock().unwrap() = None;
    let now = check(&mut path, json!({ "moving": true }));
    assert_eq!(now.measure["on_the_way"]["finding_count"], 1);
}

/// A joint at a face of a part that does not rebuild is there, and moves
/// nothing: the window names it. It neither waits for it nor says that no
/// joint moves anything (ACW-278).
#[test]
fn a_joint_at_a_part_that_does_not_rebuild_is_named() {
    let face = json!({ "face": "core.end" });
    for (moves, on, at) in [("post", "table", "at"), ("cart", "post", "on_at")] {
        let mut whole = project(&Kernel::default());
        let mut joint = json!({ "name": "lift", "kind": "slider", "moves": moves, "on": on,
                                "at": { "skeleton": "up" }, "range_mm": [0, 5] });
        joint[at] = face.clone();
        hand(&mut whole, "set_moving_joint", joint.clone());
        // A second one between the two is in the same line.
        joint["name"] = json!("rail");
        hand(&mut whole, "set_moving_joint", joint);
        let post = Kernel {
            broken: Some("post".into()),
            ..Kernel::default()
        };
        let mut path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(post),
            Transactions::new(whole.transactions().state().clone(), 1),
        );
        // While the others are rebuilt, the joint waits with them.
        let failed = BTreeSet::from(["post".to_string()]);
        assert!(!path.on_the_way(&failed).done());
        path.shown(&["cart", "lid", "table"]);
        while path.move_next(&failed) {}
        let found = path.on_the_way(&failed);
        assert!(found.done(), "{found:?}");
        assert_eq!(found.moving_count, 0);
        let named = found.not_compared.iter();
        let named = named.filter(|one| one.places == [moves, on]);
        let [named] = named.collect::<Vec<_>>()[..] else {
            panic!("{found:?}");
        };
        let said = "the joint lift moves nothing";
        assert!(named.message.contains(said), "{found:?}");
    }
}

/// The cart slides on the table and hangs on the post by a ball. As long as no
/// joint moves the post, it stands still and holds the cart (ACW-278).
#[test]
fn a_joint_that_the_other_parts_hold_is_named_and_not_called_free() {
    let mut path = project(&Kernel::default());
    slide(&mut path, "slide", "cart", "along", [-3.0, 3.0]);
    let free = json!([{ "id": "all", "kind": "moves_freely" }]);
    let hold = |path: &mut CommandPath, moves: &str, on: &str| {
        let ball = json!({ "name": "hold", "kind": "ball", "moves": moves, "on": on,
                           "at": { "skeleton": "home" }, "tilt_deg": 20 });
        hand(path, "set_moving_joint", ball);
    };
    hold(&mut path, "cart", "post");
    let said = "the joint slide cannot move, since the parts there hold each other. post and \
                table stand still, since no joint moves them: a part that should go along, such \
                as a push rod, needs a joint that names it under `moves`";
    let (status, detail) = verified(&mut path, free, Depth::Full).remove(0);
    assert_eq!(status, Status::Unchecked, "{detail:?}");
    assert_eq!(
        detail.unwrap(),
        format!("cart and post and table could not be moved: {said}")
    );
    let now = check(&mut path, json!({ "moving": true }));
    let way = &now.measure["on_the_way"];
    assert_eq!(way["moving_count"], 0);
    assert_eq!(way["not_compared"][0]["reason"], said);
    assert!(codes(&now).contains(&"NOTHING_MOVED"), "{now:?}");

    // The same ball moves the post, so it goes along with the cart.
    hold(&mut path, "post", "cart");
    let found = settled(&mut path);
    assert_eq!(found.moving_count, 2);
    assert_eq!(found.not_compared, []);
}

#[test]
fn check_collisions_moves_the_joints_when_it_is_asked_to() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let still = check(&mut path, json!({}));
    assert_eq!(codes(&still), Vec::<&str>::new());

    // Asked to move what no joint moves, it says so instead of finding
    // nothing (ACW-278), also when a joint only holds two parts together.
    let nothing_moved = |path: &mut CommandPath| {
        let asked = check(path, json!({ "moving": true }));
        assert_eq!(codes(&asked), ["NOTHING_MOVED"]);
        let why = asked.warnings[0].message.as_deref().unwrap();
        assert!(why.contains("nothing was moved"), "{why}");
        let ways = &asked.measure["on_the_way"];
        assert_eq!(
            (&ways["moving_count"], &ways["finding_count"]),
            (&json!(0), &json!(0))
        );
    };
    nothing_moved(&mut path);
    hand(
        &mut path,
        "set_moving_joint",
        json!({ "name": "glue", "kind": "fixed", "moves": "cart", "on": "table" }),
    );
    nothing_moved(&mut path);
    undo(&mut path);
    slide(&mut path, "slide", "cart", "along", [-30.0, 30.0]);

    // Without being asked, it says that nothing was moved.
    let in_place = check(&mut path, json!({}));
    assert_eq!(codes(&in_place), ["COMPARED_IN_PLACE"]);
    assert_eq!(in_place.measure.get("on_the_way"), None);
    assert_eq!(kernel.asked(), Vec::<String>::new());

    let moved = check(&mut path, json!({ "moving": true }));
    assert_eq!(codes(&moved), Vec::<&str>::new());
    let ways = &moved.measure["on_the_way"];
    assert_eq!(ways["moving_count"], 1);
    assert_eq!(ways["finding_count"], 1);
    let hit = &ways["findings"][0];
    assert_eq!(
        (&hit["a"]["place"], &hit["b"]["place"]),
        (&json!("cart"), &json!("post"))
    );
    assert_eq!(hit.get("gap_mm"), None);
    assert_eq!(hit["moved"][0]["joint"], "slide");
    let at = hit["moved"][0]["position"][0].as_f64().unwrap();
    assert!((at - 15.0).abs() < 0.2, "{at}");

    // Only what the table has to do with. The slide holds the cart 2 mm above
    // it, so that is no gap to tell of, whatever the clearance.
    let table = check(
        &mut path,
        json!({ "moving": true, "places": ["table"], "clearance_mm": 6 }),
    );
    assert_eq!(table.measure["on_the_way"]["finding_count"], 0);
    assert_eq!(table.measure["on_the_way"].get("nearest"), None);
}

fn turn(path: &mut CommandPath) {
    let revision = path.transactions().revision();
    let log = &mut MemoryLog::default();
    path.begin(&Context::agent(Phase::Act), revision, AT, log)
        .unwrap();
}

/// What Verify says of the assertions, without the build's own checks.
fn verified(
    path: &mut CommandPath,
    assertions: Value,
    depth: Depth,
) -> Vec<(Status, Option<String>)> {
    let plan: SubmitPlanInput =
        serde_json::from_value(json!({ "steps": ["Let it slide"], "assertions": assertions }))
            .unwrap();
    let checks = path.verify(&plan, depth, None).checks.into_iter();
    let own = checks.filter(|check| !check.id.contains('.'));
    own.map(|check| (check.status, check.detail)).collect()
}

#[test]
fn a_plan_can_ask_that_what_moves_goes_free() {
    let kernel = Kernel::default();
    let mut path = project(&kernel);
    let all = json!([
        { "id": "all", "kind": "moves_freely" },
        { "id": "lid", "kind": "moves_freely", "part": "lid" },
        { "id": "air", "kind": "moves_freely", "part": "table", "min_mm": 2.5 },
    ]);
    turn(&mut path);
    let nothing = verified(&mut path, all.clone(), Depth::Full);
    let why = "nothing moves in the project: set_moving_joint says what does";
    assert_eq!(nothing[0], (Status::Failed, Some(why.into())));

    let log = &mut MemoryLog::default();
    let input = json!({ "name": "slide", "kind": "slider", "moves": "cart", "on": "table",
                        "at": { "skeleton": "along" }, "range_mm": [-30, 30] });
    let request = Request {
        tool: "set_moving_joint",
        input: &input,
        confirmation: None,
        at: AT,
    };
    assert!(path.call(&Context::agent(Phase::Act), request, log).ok);
    let quick = verified(&mut path, all.clone(), Depth::Quick);
    assert!(quick.iter().all(|(status, _)| *status == Status::Pending));
    let hit = verified(&mut path, all.clone(), Depth::Full);
    let why = hit[0].1.as_deref().unwrap();
    assert_eq!(hit[0].0, Status::Failed);
    assert!(
        why.starts_with("cart and post run into each other at 20.")
            && why.contains(", with slide at 15."),
        "{why}"
    );
    assert_eq!(hit[1], (Status::Passed, None));
    assert_eq!(hit[2].0, Status::Passed);

    // With more air than the look before, the worker is asked again.
    *kernel.stops_at.lock().unwrap() = Some("post".into());
    let unknown = verified(
        &mut path,
        json!([{ "id": "post", "kind": "moves_freely", "part": "post", "min_mm": 7 }]),
        Depth::Full,
    );
    let why = "cart and post could not be moved: the worker died";
    assert_eq!(unknown[0], (Status::Unchecked, Some(why.into())));
}
