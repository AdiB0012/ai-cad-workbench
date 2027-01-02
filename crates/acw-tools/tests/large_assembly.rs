//! ACW-282 (F-112, NF-05): whether an assembly of 100 places can be put
//! together is known soon, also where some of it is locked in and each part
//! suggests ways of its own. The stand-in for the worker answers at once, so
//! what this measures is the core's own work.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::geometry::NoWay;
use acw_tools::{
    CommandPath, CoreExecutor, Gate, Geometry, MemoryLog, Registry, Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2027-01-02T14:00:00Z";

/// How far the middles of two places are from each other (mm).
const APART_MM: f64 = 90.0;

/// A body: a ball about this point, this wide.
type Ball = ([f64; 3], f64);

/// A stand-in for the worker, for parts that are balls: one about the part's
/// origin, or, for a cage, balls all around a room in its middle.
#[derive(Clone, Default)]
struct Kernel {
    /// The questions it was asked, each once if all goes well.
    asked: Arc<Mutex<BTreeSet<String>>>,
    twice: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn balls_of(request: &Value) -> Vec<Ball> {
    let r = number(&request["features"][0]["entities"][0]["circle"]["d_mm"]) / 2.0;
    if !request["part"].as_str().unwrap().starts_with("cage") {
        return vec![([0.0; 3], r)];
    }
    let steps = [-1.0, 0.0, 1.0];
    let all = steps
        .iter()
        .flat_map(|x| steps.iter().map(move |y| (*x, *y)))
        .flat_map(|(x, y)| steps.iter().map(move |z| [x, y, *z]));
    all.filter_map(|at| {
        let long = at.iter().map(|c: &f64| c * c).sum::<f64>().sqrt();
        (long > 0.5).then(|| (at.map(|c| c / long * 25.0), r))
    })
    .collect()
}

/// Five lines of its own for each part, as its slopes would suggest.
fn slopes(part: &str) -> Value {
    let seed: usize = part.bytes().map(usize::from).sum();
    let slope = |n: usize| {
        let (a, b) = ((seed * 7 + n * 31) as f64, (seed * 13 + n * 17) as f64);
        let way = [a.sin() * b.cos(), a.sin() * b.sin(), a.cos()];
        json!({ "kind": "plane", "point": [0, 0, 0], "direction": way })
    };
    (0..5).map(|n| (format!("slope_{n}"), slope(n))).collect()
}

fn moved(pose: &Value, at: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| {
        let turned: f64 = (0..3)
            .map(|j| number(&pose["rotation"][i][j]) * at[j])
            .sum();
        turned + number(&pose["move_mm"][i])
    })
}

fn along(way: [f64; 3], at: [f64; 3]) -> f64 {
    (0..3).map(|i| way[i] * at[i]).sum()
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        let bodies: serde_json::Map<String, Value> = balls_of(request)
            .into_iter()
            .enumerate()
            .map(|(n, (at, r))| {
                let body = json!({ "volume_mm3": r.powi(3) * 4.0, "names": {},
                    "frames": if n == 0 { slopes(part) } else { json!({}) },
                    "bbox_mm": { "min": at.map(|c| c - r), "max": at.map(|c| c + r) } });
                (format!("ball_{n:02}"), body)
            })
            .collect();
        Ok(json!({ "part": part, "references": [], "bodies": bodies }))
    }

    fn collide(&mut self, request: &Value) -> Result<Value, ToolError> {
        let pairs = request["pairs"].as_array().unwrap().iter();
        Ok(json!({ "pairs": pairs.map(|_| json!({ "found": [] })).collect::<Vec<_>>() }))
    }

    fn apart(&mut self, request: &Value) -> Result<Value, ToolError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let asks = request["asks"].as_array().unwrap().iter().map(|ask| {
            if !self.asked.lock().unwrap().insert(ask.to_string()) {
                self.twice.fetch_add(1, Ordering::Relaxed);
            }
            let balls = |key: &str| balls_of(&request["parts"][ask[key].as_str().unwrap()]);
            let way: [f64; 3] = std::array::from_fn(|i| number(&ask["along"][i]));
            let (ones, others) = match ask.get("b") {
                Some(_) => (balls("a"), balls("b")),
                // Inside a cage all hangs together.
                None => return json!({ "found": [] }),
            };
            let mut found = Vec::new();
            for (n, (a, a_r)) in ones.iter().enumerate() {
                for (m, (b, b_r)) in others.iter().enumerate() {
                    let b = moved(&ask["at"], *b);
                    let by: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
                    let far = along(way, by);
                    let beside = (along(by, by) - far * far).max(0.0).sqrt();
                    if beside < a_r + b_r - 0.5 {
                        found.push(json!({ "a": null, "a_body": format!("ball_{n:02}"),
                            "b": null, "b_body": format!("ball_{m:02}"),
                            "stops_a": far > 0.0, "stops_b": far < 0.0 }));
                    }
                }
            }
            json!({ "found": found })
        });
        Ok(json!({ "asks": asks.collect::<Vec<_>>() }))
    }
}

fn ball(part: &str, wide: f64) -> Value {
    json!({ "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
        { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
          "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": format!("{wide} mm") } }] },
        { "type": "extrude", "id": "core", "intent": "why", "profile": "outline",
          "distance": "5 mm", "operation": "new" }
    ] })
}

/// An assembly of `cages` cages with a ball locked into each, and as many
/// balls around them as make `places` places, each turned its own way. No two
/// stand in one spot as long as seven does not divide what is not in a cage.
fn assembly(kernel: &Kernel, places: usize, cages: usize) -> CommandPath {
    let intent = Intent {
        part: None,
        feature: None,
        text: "A part of the test".into(),
        author: Author::User,
        at: AT.into(),
    };
    let mut change = ChangeSet::default().add_intent("why", intent);
    let mut stand: Vec<(String, String, usize)> = Vec::new();
    for n in 0..places - cages {
        let (part, wide) = if n < cages {
            (format!("cage_{n}"), 24.0)
        } else {
            (format!("ball_{}", n % 40), 20.0 + (n % 40) as f64 / 4.0)
        };
        change = change.set_part(&part, ball(&part, wide));
        // The cages stand in between the others.
        stand.push((format!("place_{n:03}"), part, (n * 7) % (places - cages)));
    }
    for n in 0..cages {
        let part = format!("inside_{n}");
        change = change.set_part(&part, ball(&part, 18.0));
        stand.push((part.clone(), part, (n * 7) % (places - cages)));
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
    for (n, (place, part, spot)) in stand.into_iter().enumerate() {
        let at = [spot % 5, spot / 5 % 5, spot / 25].map(|c| c as f64 * APART_MM);
        let turn = [n * 11 % 90, n * 17 % 90, n * 23 % 90];
        hand(
            &mut path,
            "place_part",
            json!({ "part": part, "place": place, "on": { "skeleton": "home" },
                    "offset_mm": at, "turn_deg": turn }),
        );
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

/// A few seconds here. Before the search went on where it waited, and with a
/// memory of answers that was gone through for each of them, a quarter of
/// these places took minutes: the time grew with more than their cube.
const SOON: Duration = Duration::from_secs(60);

#[test]
fn an_assembly_of_a_hundred_places_is_taken_apart_soon() {
    let kernel = Kernel::default();
    let path = assembly(&kernel, 100, 4);
    let state = path.transactions().state().clone();
    let mut gate = Gate::new(Box::new(kernel.clone()));
    gate.collisions(&state, None, None, true);
    let started = Instant::now();
    let order = gate.taken_apart(&state);
    let took = started.elapsed();

    // Every ball in a cage is stuck there, and nothing else is.
    let found: Vec<(NoWay, &str, BTreeSet<&str>)> = (order.findings.iter())
        .map(|one| {
            let by = one.by.iter().map(|by| by.part.as_str()).collect();
            (one.kind, one.what.part.as_str(), by)
        })
        .collect();
    let cages = ["cage_0", "cage_1", "cage_2", "cage_3"];
    let inside = ["inside_0", "inside_1", "inside_2", "inside_3"];
    let stuck: Vec<_> = (inside.iter().zip(cages))
        .map(|(inside, cage)| (NoWay::Part, *inside, BTreeSet::from([cage])))
        .collect();
    assert_eq!(found, stuck);
    assert!(!order.waits && order.not_looked_at.is_empty(), "{order:?}");
    assert_eq!(order.part_count, 100);
    assert!(took < SOON, "it took {took:?}");

    // The worker heard each question once, and none when somebody looks again.
    let calls = || kernel.calls.load(Ordering::Relaxed);
    assert_eq!(kernel.twice.load(Ordering::Relaxed), 0);
    let before = calls();
    assert_eq!(gate.taken_apart(&state), order);
    assert_eq!(gate.assembly_order(&state, &BTreeSet::new()), order);
    assert_eq!(calls(), before);
}
