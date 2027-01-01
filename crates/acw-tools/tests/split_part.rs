//! ACW-105 (F-803, F-804, F-507): `split_part` on the command path. A plate
//! that is longer than its printer's falls into pieces of their own, each
//! laid down, joined to its neighbour and numbered, in one undo step; what
//! the pieces take from the whole plate is changed there and nowhere else;
//! and joints follow the cut. Where a part is cut is tested in
//! `src/split/plan.rs`, and what the kernel makes of it in
//! `crates/acw-app/tests/split_parts.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use acw_core::pieces::{self, Side, Split};
use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions, Why};
use acw_tools::split::{cuts_of, has_own, picked};
use acw_tools::ties::Kind;
use acw_tools::tools::submit_plan::SubmitPlanInput;
use acw_tools::verify::Depth;
use acw_tools::{
    CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Phase, Registry,
    Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-30T10:00:00Z";
const PLATE: &str = "deck";

type Corners = [[f64; 3]; 2];

/// A stand-in for the worker: a part is the box of its first extrude, between
/// the cuts of a piece. Holes and letters have names and take nothing away,
/// and a hole goes where its face is.
#[derive(Clone, Default)]
struct Kernel {
    /// Answers every question about the cuts with this in place of the box.
    stations: Arc<Mutex<Option<Value>>>,
}

/// The numbers of a list.
fn numbers(value: &Value) -> Vec<f64> {
    let list = value.as_array().unwrap();
    list.iter().map(|v| v.as_f64().unwrap()).collect()
}

/// The box a request makes, and the cuts it lies between.
fn shape(request: &Value) -> (Corners, Vec<(String, usize, f64)>) {
    let mut corners = [[0.0; 3]; 2];
    let mut cuts = Vec::new();
    for feature in request["features"].as_array().unwrap() {
        match feature["type"].as_str().unwrap() {
            "sketch" => {
                let lines = feature["entities"].as_array().unwrap().iter();
                let points = lines.filter_map(|e| e["line"]["from_mm"].as_array());
                for (n, point) in points.enumerate() {
                    for i in 0..2 {
                        let at = point[i].as_f64().unwrap();
                        let ends = [corners[0][i], corners[1][i]];
                        let [low, high] = if n == 0 { [at; 2] } else { ends };
                        corners[0][i] = low.min(at);
                        corners[1][i] = high.max(at);
                    }
                }
            }
            "extrude" => corners[1][2] = feature["distance_mm"].as_f64().unwrap(),
            "cut_piece" => {
                for side in feature["sides"].as_array().unwrap() {
                    let axis = "XYZ".find(side["across"].as_str().unwrap()).unwrap();
                    let at = side["at_mm"].as_f64().unwrap();
                    let end = usize::from(side["side"] == "before");
                    corners[end][axis] = match end {
                        0 => corners[0][axis].max(at),
                        _ => corners[1][axis].min(at),
                    };
                    cuts.push((side["cut"].as_str().unwrap().to_string(), end, at));
                }
            }
            _ => {}
        }
    }
    (corners, cuts)
}

/// The frame of a face of the box: a point on it, its two ways and the way it
/// looks (Appendix B, 4.1).
fn frame(request: &Value, face: &str) -> ([f64; 3], [[f64; 3]; 3]) {
    let (corners, cuts) = shape(request);
    if let Some((_, end, at)) = cuts
        .iter()
        .find(|(cut, _, _)| face == format!("cut_piece[{cut}].face"))
    {
        let way = if *end == 1 { 1.0 } else { -1.0 };
        return (
            [*at, 0.0, 0.0],
            [[0.0, 1.0, 0.0], [0.0, 0.0, way], [way, 0.0, 0.0]],
        );
    }
    let up = if face.ends_with(".end") { 1.0 } else { -1.0 };
    let z = if up > 0.0 { corners[1][2] } else { 0.0 };
    (
        [0.0, 0.0, z],
        [[1.0, 0.0, 0.0], [0.0, up, 0.0], [0.0, 0.0, up]],
    )
}

/// Where the point of a hole lies, given in the frame of its face.
fn spot(request: &Value, hole: &Value, point: &Value) -> [f64; 3] {
    let (at, [x, y, _]) = frame(request, hole["on"]["face"].as_str().unwrap());
    let point = numbers(&point["at_mm"]);
    std::array::from_fn(|i| at[i] + point[0] * x[i] + point[1] * y[i])
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        let ([low, high], _) = shape(request);
        let size: [f64; 3] = std::array::from_fn(|i| high[i] - low[i]);
        let mut made = Vec::new();
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            let list = |key: &str| feature[key].as_array().into_iter().flatten();
            let names: Vec<String> = match feature["type"].as_str().unwrap() {
                "extrude" => vec![format!("{id}.start"), format!("{id}.end")],
                "cut_piece" => {
                    if size.iter().any(|mm| *mm <= 0.0) {
                        return Err(ToolError::invalid("sides", "nothing lies between the cuts")
                            .in_part(part)
                            .at_feature(id));
                    }
                    list("sides")
                        .map(|s| format!("{id}[{}].face", s["cut"].as_str().unwrap()))
                        .collect()
                }
                kind => {
                    let on = |at: [f64; 3]| (0..3).all(|i| at[i] >= low[i] && at[i] <= high[i]);
                    let mut points = list("points");
                    // A joint may put a flange beside a cut, which the box does not know.
                    let face = feature["on"]["face"].as_str().unwrap_or_default();
                    let known = face.starts_with("body.");
                    if kind == "hole" && known && points.any(|p| !on(spot(request, feature, p))) {
                        return Err(ToolError::invalid("points", "a point lies off the face")
                            .in_part(part)
                            .at_feature(id));
                    }
                    list("points")
                        .map(|p| format!("{id}[{}].wall", p["id"].as_str().unwrap()))
                        .collect()
                }
            };
            made.push(json!({ "id": id, "faces_made": names }));
        }
        let mut answer = json!({
            "part": part, "features": made, "references": [],
            "bodies": { "main": { "volume_mm3": size.iter().product::<f64>(),
                "bbox_mm": { "min": low, "max": high, "size": size } } }
        });
        if let Some(up) = request["orientation"]["up"].as_str() {
            let axis = "XYZ".find(&up[1..]).unwrap();
            let mut way = [0.0; 3];
            way[axis] = if up.starts_with('-') { -1.0 } else { 1.0 };
            let lies = [size[(axis + 1) % 3], size[(axis + 2) % 3], size[axis]];
            answer["orientation"] = json!({ "up": way,
                "bbox_mm": { "min": [0.0, 0.0, 0.0], "max": lies, "size": lies } });
        }
        Ok(answer)
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let measure = &request["measure"];
        let ([low, high], cuts) = shape(request);
        let size: [f64; 3] = std::array::from_fn(|i| high[i] - low[i]);
        let what = measure["what"].as_str().unwrap();
        let on = |points: &str| -> Vec<bool> {
            let (at, ways) = frame(request, measure["refs"][0]["face"].as_str().unwrap());
            let points = measure[points].as_array().into_iter().flatten();
            points
                .map(|point| {
                    let point = numbers(point);
                    (0..3).all(|i| {
                        let c = at[i] + (0..3).map(|k| point[k] * ways[k][i]).sum::<f64>();
                        c > low[i] - 1e-9 && c < high[i] + 1e-9
                    })
                })
                .collect()
        };
        Ok(match what {
            "cuts" => {
                if let Some(given) = self.stations.lock().unwrap().clone() {
                    return Ok(given);
                }
                let axis = "XYZ".find(measure["across"].as_str().unwrap()).unwrap();
                let between = measure["between_mm"].as_array().unwrap();
                let bound = |i: usize, end: usize, own: f64| match between[i][end].as_f64() {
                    Some(at) if end == 0 => at.max(own),
                    Some(at) => at.min(own),
                    None => own,
                };
                let low: [f64; 3] = std::array::from_fn(|i| bound(i, 0, low[i]));
                let high: [f64; 3] = std::array::from_fn(|i| bound(i, 1, high[i]));
                let places: Vec<Value> = numbers(&measure["at_mm"])
                    .into_iter()
                    .map(|at| {
                        let meets = low[axis] < at && at < high[axis];
                        let (mut end, mut start) = (high, low);
                        end[axis] = at;
                        start[axis] = at;
                        json!({ "at_mm": at, "details": [],
                            "area_mm2": if meets { 600.0 } else { 0.0 },
                            "islands": usize::from(meets), "lumps": [1, 1],
                            "boxes_mm": if meets { json!([[low, end], [start, high]]) }
                                        else { json!([null, null]) } })
                    })
                    .collect();
                json!({ "cuts": { "box_mm": [low, high], "cuts": places } })
            }
            "orientations" => {
                let way = |axis: usize, sign: f64| {
                    let mut up = [0.0; 3];
                    up[axis] = sign;
                    let lies = [size[(axis + 1) % 3], size[(axis + 2) % 3], size[axis]];
                    let name = format!(
                        "{}{}",
                        if sign < 0.0 { '-' } else { '+' },
                        ["X", "Y", "Z"][axis]
                    );
                    json!({ "up": up, "axis": name, "size_mm": lies, "contact_mm2": 540.0,
                            "foot_mm": 9.0, "overhang_deg": 0.0, "support_mm3": 0.0,
                            "rough_share": 0.0 })
                };
                let ways: Vec<Value> = (0..3).flat_map(|i| [way(i, 1.0), way(i, -1.0)]).collect();
                json!({ "volume_mm3": 1.0, "size_mm": size, "orientations": ways })
            }
            "faces" => {
                let mut faces: Vec<Value> = cuts
                    .iter()
                    .map(|(cut, end, _)| {
                        let way = if *end == 1 { 1.0 } else { -1.0 };
                        json!({ "name": format!("cut_piece[{cut}].face"), "kind": "plane",
                                "area_mm2": size[1] * size[2], "facing": [way, 0.0, 0.0] })
                    })
                    .collect();
                faces.extend([("start", -1.0), ("end", 1.0)].map(|(role, up)| {
                    json!({ "name": format!("body.{role}"), "kind": "plane",
                            "area_mm2": size[0] * size[1], "facing": [0.0, 0.0, up] })
                }));
                json!({ "faces": faces })
            }
            "outline" => {
                let (at, ways) = frame(request, measure["refs"][0]["face"].as_str().unwrap());
                let ends = [ways[0], ways[1]].map(|way| {
                    let (a, b) = (dot(low, way), dot(high, way));
                    [a.min(b), a.max(b)]
                });
                let [[u0, u1], [v0, v1]] = ends;
                json!({ "outline": { "origin_mm": at, "x": ways[0], "y": ways[1],
                    "normal": ways[2], "body": "main",
                    "loops_mm": [[[u0, v0], [u1, v0], [u1, v1], [u0, v1]]],
                    "bbox_mm": { "min": low, "max": high } } })
            }
            "bbox" => {
                let face = measure["refs"][0]["face"].as_str().unwrap();
                let features = request["features"].as_array().unwrap().iter();
                let mut points = features.flat_map(|feature| {
                    let points = feature["points"].as_array().into_iter().flatten();
                    points.map(move |point| (feature, point))
                });
                let (hole, point) = points
                    .find(|(feature, point)| {
                        let [id, at] = [&feature["id"], &point["id"]].map(|v| v.as_str().unwrap());
                        face == format!("{id}[{at}].wall")
                    })
                    .unwrap();
                let at = spot(request, hole, point);
                json!({ "bbox_mm": { "min": at, "max": at } })
            }
            "inside" => json!({ "inside": on("points_mm"), "onward": on("onward_mm") }),
            other => panic!("the stand-in does not know the question {other}"),
        })
    }
}

struct Bench {
    path: CommandPath,
    kernel: Kernel,
}

impl Bench {
    fn new() -> Self {
        Self::with(plate())
    }

    fn with(calls: Vec<(&str, Value)>) -> Self {
        let kernel = Kernel::default();
        let path = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(kernel.clone()),
            Transactions::new(ProjectState::new(), 1),
        );
        let mut bench = Self { path, kernel };
        for (tool, input) in calls {
            bench.done(tool, input);
        }
        bench
    }

    /// The same with the plate cut by the app.
    fn split() -> Self {
        let mut bench = Self::new();
        bench.done("split_part", json!({ "part": PLATE }));
        bench
    }

    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let click = self.path.user_clicked(&Context::user(), tool, &input);
        let envelope = self.path.hand(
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
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input.clone());
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let before = self.state().clone();
        let envelope = self.hand(tool, input.clone());
        let err = envelope.error;
        let err = err.unwrap_or_else(|| panic!("{tool} {input} went through"));
        assert_eq!(self.state(), &before);
        err
    }

    /// What the joint picker shows for `cut`, once the deck is split as `input` says.
    fn joints_at(&mut self, input: &Value, cut: &str, comes_apart: Option<bool>) -> Envelope {
        let based_on = self.path.transactions().revision();
        let request = Request {
            tool: "split_part",
            input,
            confirmation: None,
            at: AT,
        };
        self.path
            .joints_at_cut(&[request], based_on, (PLATE, cut), comes_apart)
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        let mut log = MemoryLog::default();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut log,
        };
        let user = acw_tools::Actor::User;
        self.path.undo(user, based_on, AT, &mut sinks).unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn parts(&self) -> Vec<&str> {
        self.state().part_ids().collect()
    }

    fn split_of(&self, part: &str) -> Split {
        Split::read(self.state().part(part).unwrap()).unwrap()
    }

    /// The ids of what is written in `part` itself.
    fn own(&self, part: &str) -> Vec<&str> {
        let own = pieces::own(self.state(), part).iter();
        own.map(|f| f["id"].as_str().unwrap()).collect()
    }
}

/// A deck 486 mm long, 100 mm wide and as thick as `wall`, for a P1S.
fn plate() -> Vec<(&'static str, Value)> {
    let size = |name: &str, value: &str| {
        (
            "set_parameter",
            json!({ "name": name, "value": value, "intent": "A size of the deck" }),
        )
    };
    vec![
        (
            "set_target",
            json!({ "printer": "bambu-lab-p1s", "material": "petg" }),
        ),
        size("wall", "6 mm"),
        size("length", "486 mm"),
        ("create_part", json!({ "part": PLATE, "name": "Deck" })),
        (
            "add_sketch",
            json!({ "part": PLATE, "id": "outline", "on": { "plane": "XY" },
                "intent": "Its outline", "entities": [{ "id": "all", "rect": {
                    "centre_mm": [{ "expr": "length / 2" }, 0],
                    "length_mm": { "expr": "length" }, "width_mm": 100 } }] }),
        ),
        (
            "add_extrude",
            json!({ "part": PLATE, "id": "body", "profile": "outline", "operation": "new",
                "distance_mm": { "expr": "wall" }, "intent": "Its body" }),
        ),
    ]
}

fn codes(envelope: &Envelope) -> Vec<&str> {
    envelope.warnings.iter().map(|w| w.code.as_str()).collect()
}

const PIECES: [&str; 2] = ["deck_1", "deck_2"];
const PIN: &str = "deck_joint_1_2_pin";

#[test]
fn a_long_plate_falls_into_pieces_that_are_laid_joined_and_numbered_in_one_step() {
    let mut bench = Bench::new();
    let before = bench.state().clone();
    let steps = bench.path.transactions().revision();
    let done = bench.done("split_part", json!({ "part": PLATE }));
    assert_eq!(bench.path.transactions().revision(), steps + 1);
    assert_eq!(bench.parts(), [PLATE, "deck_1", "deck_2", PIN]);
    assert_eq!(done.affected, [PLATE, "deck_1", "deck_2", PIN]);

    // One cut in the middle, and the joint there with a pin of its own.
    let split = bench.split_of(PLATE);
    assert_eq!(split.cuts.len(), 1);
    assert_eq!(
        (split.cuts[0].id.as_str(), split.cuts[0].at.as_str()),
        ("c1", "243 mm")
    );
    let [joint] = split.joints.as_slice() else {
        panic!("{split:?}")
    };
    assert_eq!(joint.between, PIECES);
    assert_eq!((joint.named, joint.loose.as_deref()), (false, Some(PIN)));
    for (part, side) in PIECES.into_iter().zip([Side::Before, Side::After]) {
        let link = pieces::PieceOf::read(bench.state().part(part).unwrap()).unwrap();
        assert_eq!((link.of.as_str(), link.sides["c1"]), (PLATE, side));
        assert_eq!(bench.own(part).last(), Some(&"piece_number"));
        assert_eq!(bench.own(part).len(), 2, "{:?}", bench.own(part));
        let lies = &bench.state().part(part).unwrap()["orientation"];
        assert!(lies["up"].is_string() || lies["face"].is_string(), "{lies}");
    }
    let measure = Value::Object(done.measure);
    assert_eq!(measure["pieces"][1]["number"], 2);
    assert_eq!(measure["pieces"][1]["fits"], true);
    assert_eq!(measure["joints"][0]["kind"], "pins");
    assert_eq!(measure["print"][0]["part"], PIN);

    bench.undo();
    assert_eq!(bench.state(), &before);
}

#[test]
fn cuts_of_the_call_follow_their_sizes_and_go_where_it_says() {
    let mut bench = Bench::new();
    bench.done(
        "split_part",
        json!({ "part": PLATE, "intent": "Two halves, and one of them in two", "cuts": [
            { "id": "middle", "across": "X", "at_mm": { "expr": "length / 2" } },
            { "id": "quarter", "across": "X", "at_mm": 100,
              "within": [{ "cut": "middle", "side": "before" }] },
        ] }),
    );
    let split = bench.split_of(PLATE);
    assert_eq!(split.cuts[0].at, "length / 2");
    assert_eq!(split.cuts[1].within["middle"], Side::Before);
    assert_eq!(
        pieces::of(bench.state(), PLATE),
        ["deck_1", "deck_2", "deck_3"]
    );
    let pairs: Vec<[String; 2]> = split.joints.into_iter().map(|j| j.between).collect();
    // The first piece ends at the second cut, and the two others meet at the
    // first one.
    assert_eq!(pairs.len(), 2, "{pairs:?}");
    let why = bench.state().intents();
    let said = why.filter(|(_, r)| r.text == "Two halves, and one of them in two");
    assert!(said.count() >= 1);
}

/// What the window's form starts with: the cuts a part has go back into the
/// same call, and leave it cut and joined as it was.
#[test]
fn the_cuts_a_part_has_can_be_asked_for_again() {
    let mut bench = Bench::new();
    assert_eq!(cuts_of(bench.state(), PLATE), []);
    let cuts = json!([
        { "id": "middle", "across": "X", "at_mm": { "expr": "length / 2" },
          "joint": "screw_flange", "count": 3, "screw": "M4", "flip": true },
        { "id": "quarter", "across": "X", "at_mm": 100,
          "within": [{ "cut": "middle", "side": "before" }] },
    ]);
    let made = bench.done("split_part", json!({ "part": PLATE, "cuts": cuts }));
    assert_eq!(json!(cuts_of(bench.state(), PLATE)), cuts);
    assert!(picked(bench.state(), PLATE));
    let measure = Value::Object(made.measure);
    assert_eq!(measure["cuts"][0]["within"], Value::Null);
    assert_eq!(measure["cuts"][1]["within"], cuts[1]["within"]);

    let before = (bench.split_of(PLATE), bench.parts().join(" "));
    bench.done("split_part", json!({ "part": PLATE, "cuts": cuts }));
    assert_eq!((bench.split_of(PLATE), bench.parts().join(" ")), before);

    // A cut that only has a place is somebody's too, and one the app found is not.
    let only = json!([{ "id": "c", "across": "X", "at_mm": 243 }]);
    bench.done("split_part", json!({ "part": PLATE, "cuts": only }));
    assert!(picked(bench.state(), PLATE));
    bench.done("split_part", json!({ "part": PLATE }));
    assert!(!picked(bench.state(), PLATE));
}

/// The joint picker of a cut: every kind that fits there, before anybody
/// makes the cut, and also where a joint stands already.
#[test]
fn a_cut_says_which_joints_fit_it_before_it_is_made() {
    let mut bench = Bench::new();
    let before = bench.state().clone();
    let whole = json!({ "part": PLATE });
    let found = bench.joints_at(&whole, "c1", None);
    assert!(found.ok, "{:?}", found.error);
    let measure = Value::Object(found.measure);
    assert_eq!(measure["between"][0]["part"], "deck_1");
    assert_eq!(measure["between"][1]["part"], "deck_2");
    let options = measure["joints"].as_array().unwrap();
    assert_eq!(options.len(), 12);
    let fits = |kind: &str| options.iter().find(|o| o["kind"] == kind).unwrap()["fits"].clone();
    assert_eq!((fits("pins"), fits("lap")), (json!(true), json!(true)));
    let best = options.iter().filter(|o| o["recommended"] == true);
    assert_eq!(best.count(), 1);
    assert_eq!(bench.state(), &before);

    // The same answer once the joint stands: it is taken off first.
    bench.done("split_part", whole.clone());
    let again = bench.joints_at(&whole, "c1", None);
    assert_eq!(Value::Object(again.measure), measure);

    // One cut that parts two pairs answers for both.
    let cross = json!({ "part": PLATE, "cuts": [
        { "id": "long", "across": "Y", "at_mm": 0 },
        { "id": "short", "across": "X", "at_mm": 243 },
    ] });
    let both = bench.joints_at(&cross, "short", Some(true));
    assert!(both.ok, "{:?}", both.error);

    // Between the ends of a rim 1.2 mm wide no kind has room. Those two are only
    // cut, and what the picker says goes for the others, also in the call.
    let rim = |joint: &str| {
        json!({ "part": PLATE, "cuts": [
            { "id": "rim", "across": "Y", "at_mm": 48.8 },
            { "id": "short", "across": "X", "at_mm": 243, "joint": joint },
        ] })
    };
    let found = bench.joints_at(&rim("pins"), "short", None);
    assert!(found.ok, "{:?}", found.error);
    let found = Value::Object(found.measure);
    let options = found["joints"].as_array().unwrap();
    let pins = options.iter().find(|o| o["kind"] == "pins").unwrap();
    assert_eq!(pins["fits"], true);
    let done = bench.done("split_part", rim("pins"));
    assert!(
        codes(&done).contains(&"JOINT_LEFT_OUT"),
        "{:?}",
        codes(&done)
    );
    let joints = bench.split_of(PLATE).joints;
    assert_eq!(joints.iter().filter(|j| j.cut == "short").count(), 1);
    bench.done("split_part", json!({ "part": PLATE, "cuts": [] }));

    // A call that is refused says why, and so does a cut that is not there.
    let outside = json!({ "part": PLATE, "cuts": [{ "id": "c1", "across": "X", "at_mm": 900 }] });
    let refused = bench.joints_at(&outside, "c1", None).error.unwrap();
    assert_eq!(refused.why, Some(Why::CutMisses));
    let nowhere = bench.joints_at(&whole, "c7", None).error.unwrap();
    assert_eq!(nowhere.field.as_deref(), Some("cut"));
}

#[test]
fn a_change_of_the_whole_plate_reaches_its_pieces_and_their_joints() {
    let mut bench = Bench::split();
    let pins = |bench: &Bench| pieces::own(bench.state(), "deck_1")[0].clone();
    let was = pins(&bench);

    // The cut is where it was and looks the same: nothing else moves.
    let done = bench.done(
        "set_parameter",
        json!({ "name": "length", "value": "480 mm" }),
    );
    assert_eq!(codes(&done), [""; 0]);
    assert_eq!(pins(&bench), was);

    // A thicker plate gives the pins another place.
    let steps = bench.path.transactions().revision();
    let done = bench.done("set_parameter", json!({ "name": "wall", "value": "10 mm" }));
    assert_eq!(bench.path.transactions().revision(), steps + 1);
    assert!(
        codes(&done).contains(&"JOINT_PLACED_ANEW"),
        "{:?}",
        codes(&done)
    );
    assert_ne!(pins(&bench), was);
    assert_eq!(bench.split_of(PLATE).joints.len(), 1);
    // Every record made on the way has the time of the step.
    assert!(bench.state().intents().all(|(_, record)| record.at == AT));
    bench.undo();
    assert_eq!(pins(&bench), was);

    // One that ends before the cut leaves the second piece empty.
    let err = bench.refused(
        "set_parameter",
        json!({ "name": "length", "value": "200 mm" }),
    );
    assert_eq!(err.part.as_deref(), Some(PLATE));
    assert_eq!(
        err.why,
        Some(Why::CutsNoMore {
            piece: "deck_2".into()
        })
    );
}

#[test]
fn what_a_piece_takes_from_the_whole_plate_is_changed_there() {
    let mut bench = Bench::split();
    let whole = |why: Option<Why>| match why {
        Some(Why::PieceOf { whole }) => whole,
        other => panic!("{other:?}"),
    };
    let refusals = [
        ("delete_feature", json!({ "part": "deck_1", "id": "body" })),
        ("delete_part", json!({ "part": "deck_2" })),
        ("split_part", json!({ "part": "deck_1" })),
        ("mirror_part", json!({ "part": "other", "of": "deck_1" })),
        (
            "set_skeleton",
            json!({ "name": "table", "plane": { "plane": "XY", "offset_mm": 5 }, "intent": "A place" }),
        ),
        (
            "place_part",
            json!({ "part": "deck_1", "on": { "skeleton": "table" } }),
        ),
        // A joint that is laid out again may do without its pin.
        (
            "place_part",
            json!({ "part": PIN, "on": { "skeleton": "table" } }),
        ),
        ("mirror_part", json!({ "part": "other", "of": PIN })),
        ("split_part", json!({ "part": PIN })),
    ];
    for (tool, input) in refusals {
        if tool == "set_skeleton" {
            bench.done(tool, input);
            continue;
        }
        let err = bench.refused(tool, input);
        assert_eq!(err.code, ErrorCode::InvalidInput);
        assert_eq!(whole(err.why.clone()), PLATE, "{tool}");
    }
    // What a piece has for itself is its own: a hole, and the way it lies.
    bench.done(
        "add_hole",
        json!({ "part": "deck_1", "id": "peg", "intent": "Hangs it up", "kind": "plain",
            "diameter_mm": 4, "on": { "face": "body.end" }, "at": [{ "id": "a", "at_mm": [40, 0] }] }),
    );
    assert!(bench.own("deck_1").contains(&"peg"));
    bench.done("set_orientation", json!({ "part": "deck_1", "up": "-Z" }));
    // Split again, it keeps the hole, and the joint and number are there once.
    bench.done("split_part", json!({ "part": PLATE }));
    assert_eq!(bench.own("deck_1").len(), 3, "{:?}", bench.own("deck_1"));
}

/// F-804: a piece between the same cuts is the same piece, and what somebody
/// added to one piece alone stays where it is in the part.
#[test]
fn what_a_piece_has_for_itself_stays_in_its_place_when_the_cuts_move() {
    let mut bench = Bench::split();
    assert!(!has_own(bench.state(), PLATE));
    let peg = |part: &str, id: &str, x: f64| {
        json!({ "part": part, "id": id, "intent": "Hangs it up", "kind": "plain",
            "diameter_mm": 4, "on": { "face": "body.end" }, "at": [{ "id": "a", "at_mm": [x, 0] }] })
    };
    let number = |bench: &Bench, part: &str| {
        pieces::PieceOf::read(bench.state().part(part).unwrap())
            .unwrap()
            .number
    };
    let cuts = |at: &[f64]| {
        let cuts = at.iter().enumerate();
        let cuts = cuts
            .map(|(n, at)| json!({ "id": format!("n{n}"), "across": "X", "at_mm": at }))
            .collect::<Vec<_>>();
        json!({ "part": PLATE, "cuts": cuts })
    };
    bench.done("add_hole", peg("deck_2", "peg", 460.0));
    bench.done("add_hole", peg("deck_2", "hook", 260.0));
    bench.done("set_name", json!({ "part": "deck_2", "name": "Rear end" }));
    let name = |bench: &Bench, part: &str| bench.state().part(part).unwrap()["name"].clone();

    // The front half in two: the rear one is what it was, with its number.
    bench.done("split_part", cuts(&[100.0, 243.0]));
    assert_eq!(
        pieces::of(bench.state(), PLATE),
        ["deck_1", "deck_2", "deck_3"]
    );
    assert_eq!((number(&bench, "deck_2"), number(&bench, "deck_3")), (2, 3));
    assert_eq!(name(&bench, "deck_2"), "Rear end");
    let has = |bench: &Bench, part: &str| -> Vec<String> {
        let own = bench.own(part).into_iter();
        own.filter(|id| ["peg", "hook"].contains(id))
            .map(String::from)
            .collect()
    };
    assert_eq!(has(&bench, "deck_2"), ["peg", "hook"]);
    assert!(has_own(bench.state(), PLATE));
    let joints = bench.split_of(PLATE).joints;
    let pairs: Vec<(&str, [&str; 2])> = joints
        .iter()
        .map(|j| (j.id.as_str(), j.between.each_ref().map(String::as_str)))
        .collect();
    assert!(
        pairs.contains(&("deck_joint_3_2", ["deck_3", "deck_2"])),
        "{pairs:?}"
    );

    // Other cuts: the name goes to the piece that lies there most, and each
    // hole to the one it is in.
    bench.undo();
    let done = bench.done("split_part", cuts(&[100.0, 300.0]));
    assert!(!codes(&done).contains(&"FEATURE_LEFT_OUT"));
    assert_eq!(name(&bench, "deck_3"), "Rear end");
    assert_eq!(name(&bench, "deck_2"), "");
    assert_eq!(has(&bench, "deck_2"), ["hook"]);
    assert_eq!(has(&bench, "deck_3"), ["peg"]);

    // Two of one name in one piece: the second one has no place.
    bench.undo();
    bench.done("add_hole", peg("deck_1", "peg", 200.0));
    let done = bench.done("split_part", cuts(&[100.0]));
    let left: Vec<_> = done
        .warnings
        .iter()
        .filter(|w| w.code == "FEATURE_LEFT_OUT")
        .map(|w| (w.part.as_deref(), w.feature.as_deref()))
        .collect();
    assert_eq!(left, [(Some(PLATE), Some("peg"))]);
    assert_eq!(has(&bench, "deck_2"), ["peg", "hook"]);
}

/// The whole deck lies on no build plate once its pieces do.
#[test]
fn a_part_in_pieces_leaves_the_build_plates() {
    let mut bench = Bench::new();
    bench.done(
        "set_parameter",
        json!({ "name": "length", "value": "200 mm" }),
    );
    let arrange = |part: &str| json!({ "pieces": [{ "part": part, "count": 1 }] });
    let on = |bench: &Bench| -> Vec<String> {
        let state = bench.state();
        let plates = state.plates().standing(state);
        let pieces = plates.iter().flat_map(|plate| &plate.pieces);
        pieces.map(|piece| piece.part.clone()).collect()
    };
    bench.done("arrange_plates", arrange(PLATE));
    assert_eq!(on(&bench), [PLATE]);
    bench.done(
        "split_part",
        json!({ "part": PLATE, "cuts": [{ "id": "c", "across": "X", "at_mm": 100 }] }),
    );
    assert_eq!(on(&bench), [""; 0]);
    let in_pieces = Some(Why::InPieces {
        pieces: PIECES.map(String::from).to_vec(),
    });
    let err = bench.refused("arrange_plates", arrange(PLATE));
    assert_eq!(err.why, in_pieces);
    let err = bench.refused("change_plates", json!({ "place": { "part": PLATE } }));
    assert_eq!(err.why, in_pieces);
    bench.done("arrange_plates", arrange("deck_1"));
    assert_eq!(on(&bench), ["deck_1"]);
}

#[test]
fn a_parameter_that_a_cut_goes_by_can_be_renamed() {
    let mut bench = Bench::new();
    let half = json!({ "expr": "length / 2" });
    bench.done(
        "split_part",
        json!({ "part": PLATE, "cuts": [{ "id": "c", "across": "X", "at_mm": half }] }),
    );
    bench.done(
        "add_hole",
        json!({ "part": "deck_1", "id": "peg", "intent": "Hangs it up", "kind": "plain",
            "diameter_mm": 4, "on": { "face": "body.end" },
            "at": [{ "id": "a", "at_mm": [{ "expr": "length / 8" }, 0] }] }),
    );
    let done = bench.done(
        "rename_parameter",
        json!({ "name": "length", "to": "span" }),
    );
    assert_eq!(
        done.measure["used_by"],
        json!(["deck/outline", "deck/c", "deck_1/peg"])
    );
    assert_eq!(bench.split_of(PLATE).cuts[0].at, "span / 2");
    bench.done(
        "set_parameter",
        json!({ "name": "span", "value": "480 mm" }),
    );
}

/// A joint that found no room is there again once there is some.
#[test]
fn a_joint_goes_and_comes_with_the_room_for_it() {
    let mut bench = Bench::split();
    let mut wall = |value: &str| {
        let done = bench.done("set_parameter", json!({ "name": "wall", "value": value }));
        let joints = bench.split_of(PLATE).joints.len();
        let pin = bench.parts().contains(&PIN);
        let codes: Vec<String> = codes(&done).into_iter().map(String::from).collect();
        (codes, joints, pin)
    };
    let (codes, joints, pin) = wall("0.8 mm");
    assert!(codes.contains(&"JOINT_LEFT_OUT".to_string()), "{codes:?}");
    assert_eq!((joints, pin), (0, false));
    // Still none: that was said before.
    let (codes, joints, _) = wall("0.7 mm");
    assert!(!codes.contains(&"JOINT_LEFT_OUT".to_string()), "{codes:?}");
    assert_eq!(joints, 0);
    let (codes, joints, pin) = wall("6 mm");
    assert!(
        codes.contains(&"JOINT_PLACED_ANEW".to_string()),
        "{codes:?}"
    );
    assert_eq!((joints, pin), (1, true));
}

#[test]
fn the_split_is_taken_back_and_goes_with_the_part() {
    let mut bench = Bench::new();
    let before = bench.state().part(PLATE).cloned();
    let err = bench.refused("split_part", json!({ "part": PLATE, "cuts": [] }));
    assert_eq!(err.field.as_deref(), Some("cuts"));
    bench.done("split_part", json!({ "part": PLATE }));
    bench.done(
        "split_part",
        json!({ "part": PLATE, "cuts": [], "intent": "It is glued to a board after all" }),
    );
    assert_eq!(bench.parts(), [PLATE]);
    assert_eq!(bench.state().part(PLATE).cloned(), before);
    bench.undo();
    let gone = bench.done("delete_part", json!({ "part": PLATE }));
    assert_eq!(bench.parts(), [""; 0]);
    assert_eq!(
        gone.measure["pieces_removed"],
        json!(["deck_1", "deck_2", PIN])
    );
}

/// The names of the pieces are those of nobody else.
/// ACW-274 (F-404): a mirror image that is cut into pieces is printed, though
/// its original is bought. The shopping list asks for the original alone.
#[test]
fn a_mirror_image_in_pieces_is_printed_though_its_original_is_bought() {
    let mut bench = Bench::new();
    bench.done(
        "mirror_part",
        json!({ "part": "other", "of": PLATE, "across": "XZ" }),
    );
    bench.done("split_part", json!({ "part": "other" }));
    let done = bench.done("set_target", json!({ "part": PLATE, "bought": true }));
    assert_eq!(done.affected, [PLATE]);
    let state = bench.state();
    let bought: Vec<&str> = state.part_ids().filter(|id| state.is_bought(id)).collect();
    assert_eq!(bought, [PLATE]);

    // Whole again, it follows its original.
    bench.undo();
    bench.undo();
    bench.done("set_target", json!({ "part": PLATE, "bought": true }));
    assert!(bench.state().is_bought("other"));
    let err = bench.refused("split_part", json!({ "part": "other" }));
    assert!(err.message.contains("nobody prints it"), "{err:?}");
}

#[test]
fn pieces_take_no_other_parts_name() {
    let mut bench = Bench::new();
    bench.done("create_part", json!({ "part": "deck_1" }));
    bench.done("split_part", json!({ "part": PLATE }));
    let pieces = pieces::of(bench.state(), PLATE);
    assert_eq!(pieces, ["deck_piece_1", "deck_2"]);
    let left = bench.state().part("deck_1").unwrap();
    assert_eq!(left["features"], json!([]));
}

/// ACW-273: a plan names the halves of a part before there are any, so the
/// call gives them their ids. They keep them when the cuts move.
#[test]
fn the_call_names_the_pieces() {
    let mut bench = Bench::new();
    let named = |ids: &[&str]| json!({ "part": PLATE, "pieces": ids });
    let halves = ["deck_rear", "deck_front"];

    let err = bench.refused("split_part", named(&["deck_rear"]));
    assert_eq!(err.field.as_deref(), Some("pieces"));
    assert!(err.message.contains("make 2 pieces"), "{}", err.message);
    for taken in [PLATE, "lid"] {
        bench.done("create_part", json!({ "part": "lid" }));
        let err = bench.refused("split_part", named(&["deck_rear", taken]));
        assert_eq!(err.field.as_deref(), Some("pieces[1]"));
        bench.undo();
    }

    let done = bench.done("split_part", named(&halves));
    assert_eq!(pieces::of(bench.state(), PLATE), halves);
    assert_eq!(done.measure["pieces"][0]["part"], "deck_rear");
    assert_eq!(bench.split_of(PLATE).joints[0].between, halves);
    for (part, side) in halves.into_iter().zip([Side::Before, Side::After]) {
        let link = pieces::PieceOf::read(bench.state().part(part).unwrap()).unwrap();
        assert_eq!(link.sides["c1"], side, "in order along the part");
    }

    // The cut moves, and then there is one more.
    let cuts = |at: &[f64]| {
        let cuts = at.iter().enumerate();
        let cuts = cuts.map(|(n, at)| json!({ "id": format!("n{n}"), "across": "X", "at_mm": at }));
        json!({ "part": PLATE, "cuts": cuts.collect::<Vec<_>>() })
    };
    bench.done("split_part", cuts(&[250.0]));
    assert_eq!(pieces::of(bench.state(), PLATE), halves);
    bench.done("split_part", cuts(&[200.0, 300.0]));
    let three = pieces::of(bench.state(), PLATE);
    assert!(halves.iter().all(|id| three.contains(id)), "{three:?}");
    assert_eq!(three.len(), 3);

    // A number in a given id is not taken for the app's own.
    let mut bench = Bench::new();
    bench.done("split_part", named(&["deck_3", "deck_1"]));
    let mut more = cuts(&[100.0]);
    more["cuts"][0]["id"] = json!("c0");
    let kept = json!({ "id": "c1", "across": "X", "at_mm": 243 });
    more["cuts"].as_array_mut().unwrap().push(kept);
    bench.done("split_part", more);
    let mut ids = pieces::of(bench.state(), PLATE);
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3, "{ids:?}");
}

/// A print and a place on a build plate go by the id of a piece, so a call that
/// names the pieces takes it from none that has one (F-804).
#[test]
fn a_piece_with_a_place_on_a_plate_keeps_its_id() {
    let mut bench = Bench::new();
    let named = |ids: [&str; 2]| json!({ "part": PLATE, "pieces": ids });
    bench.done("split_part", json!({ "part": PLATE }));
    let front = json!({ "pieces": [{ "part": "deck_2", "count": 1 }] });
    bench.done("arrange_plates", front);
    let taken_away = |bench: &mut Bench, ids: [&str; 2], n: usize| {
        let err = bench.refused("split_part", named(ids));
        assert_eq!(err.field, Some(format!("pieces[{n}]")));
        err.message.clone()
    };
    let said = taken_away(&mut bench, ["deck_rear", "deck_front"], 1);
    assert!(said.contains("give it \"deck_2\""), "{said}");
    // Nor does another piece get it.
    let said = taken_away(&mut bench, ["deck_2", "deck_1"], 0);
    assert!(said.contains("is another piece now"), "{said}");

    // The piece without one is called anew, and the other stays where it is.
    bench.done("split_part", named(["deck_rear", "deck_2"]));
    assert_eq!(pieces::of(bench.state(), PLATE), ["deck_rear", "deck_2"]);
    let state = bench.state();
    let plates = state.plates().standing(state);
    let on: Vec<&str> = plates
        .iter()
        .flat_map(|plate| &plate.pieces)
        .map(|piece| piece.part.as_str())
        .collect();
    assert_eq!(on, ["deck_2"]);
}

/// F-120: no piece is called what another part is called.
#[test]
fn a_given_id_reads_like_no_other_part() {
    let mut bench = Bench::new();
    let named = |ids: [&str; 2]| json!({ "part": PLATE, "pieces": ids });
    bench.done("create_part", json!({ "part": "lid" }));
    bench.done("set_name", json!({ "part": "lid", "name": "Deck front" }));
    let err = bench.refused("split_part", named(["deck_rear", "deck_front"]));
    assert_eq!(err.field.as_deref(), Some("pieces[1]"));
    assert!(err.message.contains("\"lid\""), "{}", err.message);
    // The names the pieces have are free for the pieces that come after them.
    bench.done("split_part", named(["deck_rear", "deck_nose"]));
    bench.done("split_part", named(["deck_nose", "deck_rear"]));
    assert_eq!(pieces::of(bench.state(), PLATE), ["deck_nose", "deck_rear"]);
}

/// F-209: the approved plan's material needs no click on a piece of a part that
/// the same build made. A piece of a part the user had is the user's part too.
#[test]
fn a_piece_of_the_users_part_waits_for_a_click_on_its_material() {
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["The deck in two halves"],
        "assertions": [{ "id": "rear_fits", "kind": "fits_target", "part": "deck_rear",
                         "material": "asa" }]
    }))
    .unwrap();
    let split = || json!({ "part": PLATE, "pieces": ["deck_rear", "deck_front"] });
    let agent = Context::agent(Phase::Act);
    let approved = |bench: &mut Bench, calls: Vec<(&str, Value)>| {
        let mut log = MemoryLog::default();
        let now = bench.path.transactions().revision();
        bench.path.begin(&agent, now, AT, &mut log).unwrap();
        for (tool, input) in calls {
            let click = bench.path.user_clicked(&agent, tool, &input);
            let request = Request {
                tool,
                input: &input,
                confirmation: click.as_ref(),
                at: AT,
            };
            let done = bench.path.call(&agent, request, &mut log);
            assert!(done.ok, "{tool}: {:?}", done.error);
        }
        let set = json!({ "part": "deck_rear", "material": "asa" });
        assert!(
            bench
                .path
                .confirm_needed(&agent, "set_target", &set)
                .is_some()
        );
        bench.path.is_approved(&plan, "set_target", &set)
    };
    let all = plate().into_iter().chain([("split_part", split())]);
    assert!(approved(&mut Bench::with(Vec::new()), all.collect()));
    assert!(!approved(&mut Bench::new(), vec![("split_part", split())]));
}

/// A plan that names the halves and a build that did not: the check says what
/// there is, and how to mend it.
#[test]
fn a_piece_that_is_called_something_else_is_named_in_the_check() {
    let mut bench = Bench::new();
    let plan: SubmitPlanInput = serde_json::from_value(json!({
        "steps": ["The deck in two halves"],
        "assertions": [
            { "id": "rear_fits", "kind": "fits_target", "part": "deck_rear" },
            { "id": "rear_prints", "kind": "checks_pass", "part": "deck_rear" }
        ]
    }))
    .unwrap();
    let said = |bench: &mut Bench| {
        let checks = bench.path.verify(&plan, Depth::Full, None).checks;
        checks
            .into_iter()
            .map(|c| c.detail.unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(said(&mut bench), ["there is no part \"deck_rear\""; 2]);
    bench.done("split_part", json!({ "part": PLATE }));
    assert_eq!(
        said(&mut bench),
        ["there is no part \"deck_rear\"; deck is in the pieces deck_1, deck_2: split_part with \
          `pieces` gives them other ids"; 2]
    );
}

#[test]
fn a_cut_that_does_nothing_good_is_refused_with_the_reason() {
    let mut bench = Bench::new();
    let cut = |across: &str, at: f64| json!({ "part": PLATE, "cuts": [{ "id": "c", "across": across, "at_mm": at }] });
    let err = bench.refused("split_part", cut("X", 900.0));
    assert_eq!(err.field.as_deref(), Some("cuts[0].at_mm"));
    assert_eq!(err.why, Some(Why::CutMisses));
    *bench.kernel.stations.lock().unwrap() = Some(json!({ "cuts": {
        "box_mm": [[0.0, -50.0, 0.0], [486.0, 50.0, 6.0]],
        "cuts": [{ "at_mm": 20.0, "area_mm2": 50.0, "islands": 2, "lumps": [1, 3],
                   "boxes_mm": [[[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]], [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]]],
                   "details": [] }] } }));
    let err = bench.refused("split_part", cut("X", 20.0));
    assert_eq!(err.why, Some(Why::CutLoose));
    assert!(err.message.contains("3 lumps"), "{}", err.message);
    // Nor does the app cut it so.
    let err = bench.refused("split_part", json!({ "part": PLATE }));
    assert_eq!(err.why, Some(Why::NoCut));
    *bench.kernel.stations.lock().unwrap() = None;

    // Nor in more pieces than its file holds cuts for.
    bench.done(
        "set_parameter",
        json!({ "name": "length", "value": "3500 mm" }),
    );
    let err = bench.refused("split_part", json!({ "part": PLATE }));
    assert!(err.message.contains("12 cuts"), "{}", err.message);

    // A part that fits in one piece is only split when somebody says where.
    bench.done(
        "set_parameter",
        json!({ "name": "length", "value": "200 mm" }),
    );
    let err = bench.refused("split_part", json!({ "part": PLATE }));
    assert_eq!(err.why, Some(Why::FitsWhole));
    bench.done("split_part", cut("X", 100.0));

    // A kind of joint that does not fit is refused at the cut that names it.
    let err = bench.refused(
        "split_part",
        json!({ "part": PLATE, "cuts": [
            { "id": "c", "across": "X", "at_mm": 100, "joint": "pins", "screw": "M3" }] }),
    );
    assert_eq!(err.field.as_deref(), Some("cuts[0].screw"));
    let twice = json!({ "part": PLATE, "cuts": [
        { "id": "c", "across": "X", "at_mm": 90 }, { "id": "c", "across": "X", "at_mm": 100 }] });
    assert_eq!(
        bench.refused("split_part", twice).field.as_deref(),
        Some("cuts[1].id")
    );
}

/// F-215: a stage that cuts a part, or changes one of its pieces, cannot stay
/// without the one that made the part.
#[test]
fn a_piece_rests_on_the_whole_part() {
    let mut calls = plate();
    let target = calls.remove(0);
    let mut path = Bench::with(vec![target]).path;
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let mut stages = Vec::new();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let mut stage = |calls: &[(&'static str, Value)]| {
        let from = path.changes();
        for (tool, input) in calls {
            let request = Request {
                tool,
                input,
                confirmation: None,
                at: AT,
            };
            let answer = path.call(&agent, request, &mut log);
            assert!(answer.ok, "{tool} {input}: {:?}", answer.error);
        }
        stages.push(from..path.changes());
        path.stages(&stages).unwrap()
    };
    stage(&calls);
    stage(&[(
        "split_part",
        json!({ "part": PLATE, "intent": "It is too long" }),
    )]);
    let staged = stage(&[("set_orientation", json!({ "part": "deck_2", "up": "-Z" }))]);
    let on =
        |stage: usize| -> Vec<usize> { staged[stage].rests_on.iter().map(|(at, _)| *at).collect() };
    assert_eq!((on(1), on(2)), (vec![0], vec![0, 1]));
    let (_, first) = &staged[2].rests_on[0];
    assert!(
        first
            .iter()
            .any(|t| t.kind == Kind::Part && t.name == PLATE),
        "{first:?}"
    );
}
