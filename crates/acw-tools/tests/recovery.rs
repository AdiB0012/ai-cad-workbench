//! Guided recovery (F-214, AC-18): what the core offers when a change
//! fails, on a stand-in for the kernel. The same set runs on the real one
//! in `crates/acw-app/tests/recovery.rs`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::transaction::NoJournal;
use acw_core::{Author, ChangeSet, Intent, ProjectState, Transactions};
use acw_tools::error::MAX_FIXES;
use acw_tools::{
    ActionLog, ChangeFate, CommandPath, Context, CoreExecutor, Envelope, ErrorCode, Event, Fix,
    FixAction, Geometry, MemoryLog, Phase, Registry, ReplayPolicy, Request, Search, Side, Sinks,
    ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";

/// A stand-in for the worker. It keeps the faces a part has and refuses
/// what the real kernel refuses:
///
/// - a fillet above 3 mm, a boolean with a tool body of 10 mm or more, and
///   a shell after a fillet;
/// - a text above 6 mm on the plate's side, which is 5 mm high and lets no
///   text through that is cut 10 mm deep or more;
/// - a reference to a face no feature made, or to one edge of a top that a
///   groove split in two;
/// - two extrusions of a rectangle `r` each that meet only at a corner, seen
///   from above;
/// - a smooth loft through three profiles or more, one of them less than 3 mm
///   from its front to its back.
#[derive(Clone, Default)]
struct Kernel {
    /// The features each rebuild was asked for, in order.
    asked: Arc<Mutex<Vec<Vec<String>>>>,
    /// Crashes from this many rebuilds on.
    crash_after: Arc<Mutex<Option<usize>>>,
    /// Crashes on the next query about this, such as `bbox`.
    crash_on: Arc<Mutex<Option<&'static str>>>,
}

/// A planar face: the way it faces, and its centre.
type Face = ([f64; 3], [f64; 3]);

/// The sides a sketch's lines give an extrude, by the line's id.
type Sides = Vec<(String, Face)>;

impl Kernel {
    fn rebuilds(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    fn crash_after(&self, rebuilds: usize) {
        *self.crash_after.lock().unwrap() = Some(self.rebuilds() + rebuilds);
    }

    /// The faces of the part, or the feature where it stops.
    fn build(request: &Value) -> Result<BTreeMap<String, Face>, ToolError> {
        let mut faces: BTreeMap<String, Face> = BTreeMap::new();
        let mut lines: BTreeMap<String, Sides> = BTreeMap::new();
        let mut depth: BTreeMap<String, f64> = BTreeMap::new();
        let mut boxes: Vec<(String, [f64; 4])> = Vec::new();
        let (mut rounded, mut split) = (false, false);
        for feature in request["features"].as_array().into_iter().flatten() {
            let id = feature["id"].as_str().unwrap();
            let fail = |message: &str| {
                Err(ToolError::new(ErrorCode::KernelFailed, message).at_feature(id))
            };
            for name in references(feature) {
                if !faces.contains_key(&name) {
                    return Err(ToolError::new(
                        ErrorCode::RefNotFound,
                        "no feature made a face with this name",
                    )
                    .at_feature(id)
                    .at_reference(name));
                }
            }
            if feature["type"] == "extrude"
                && let Some(own) = rectangle_of(&lines[feature["profile"].as_str().unwrap()])
            {
                if let Some(pair) = boxes.iter().find_map(|other| corner((id, own), other)) {
                    return fail("two sides of the part meet only along an edge")
                        .map_err(|err| err.at_reference(pair));
                }
                boxes.push((id.to_string(), own));
            }
            match feature["type"].as_str().unwrap() {
                "sketch" => {
                    let sides = feature["entities"].as_array().unwrap().iter();
                    let sides = sides.filter_map(|e| {
                        let point = |key: &str| {
                            let p = e["line"][key].as_array()?;
                            Some([p[0].as_f64()?, p[1].as_f64()?])
                        };
                        let ([x0, y0], [x1, y1]) = (point("from_mm")?, point("to_mm")?);
                        let long = (x1 - x0).hypot(y1 - y0);
                        Some((
                            e["id"].as_str()?.to_string(),
                            (
                                [(y1 - y0) / long, (x0 - x1) / long, 0.0],
                                [(x0 + x1) / 2.0, (y0 + y1) / 2.0, 0.0],
                            ),
                        ))
                    });
                    lines.insert(id.to_string(), sides.collect());
                }
                "extrude" if feature["operation"] == "cut" => split = true,
                "extrude" => {
                    let high = feature["distance_mm"].as_f64().unwrap();
                    depth.insert(feature["body"].as_str().unwrap().to_string(), high);
                    let base = faces.get(&format!("{id}.start")).map_or(0.0, |f| f.1[2]);
                    faces.insert(
                        format!("{id}.end"),
                        ([0.0, 0.0, 1.0], [0.0, 0.0, base + high]),
                    );
                    for (side, face) in &lines[feature["profile"].as_str().unwrap()] {
                        faces.insert(format!("{id}.side[{side}]"), *face);
                    }
                }
                "loft" if feature["ruled"] != true => {
                    let profiles = feature["profiles"].as_array().unwrap();
                    let thin = |profile: &Value| {
                        let ys = lines[profile.as_str().unwrap()].iter().map(|(_, f)| f.1[1]);
                        ys.clone().fold(f64::MIN, f64::max) - ys.fold(f64::MAX, f64::min) < 3.0
                    };
                    if profiles.len() > 2 && profiles.iter().any(thin) {
                        return fail("the loft runs through itself");
                    }
                }
                "fillet" => {
                    if feature["radius_mm"].as_f64().unwrap() > 3.0 {
                        return fail("the fillet failed in the kernel");
                    }
                    let one = |e: &&Value| e["expect"] == "one";
                    if split
                        && let Some(edge) = feature["edges"].as_array().unwrap().iter().find(one)
                    {
                        let pair = edge["edge"].as_array().unwrap();
                        let name = |i: usize| pair[i].as_str().unwrap();
                        return Err(ToolError::new(
                            ErrorCode::RefAmbiguous,
                            "expected one edge, found 2",
                        )
                        .at_feature(id)
                        .at_reference(format!(
                            "edge({}, {})",
                            name(0),
                            name(1)
                        )));
                    }
                    rounded = true;
                }
                "text" => {
                    let size = |key: &str| feature[key].as_f64().unwrap();
                    let refuse = |message: &str| {
                        Err(ToolError::new(ErrorCode::InvalidInput, message).at_feature(id))
                    };
                    if size("height_mm") > 6.0 {
                        return refuse("the text does not fit on its face");
                    }
                    if size("depth_mm") >= 10.0 {
                        return refuse("the text is deeper than the part");
                    }
                }
                "shell" if rounded => return fail("the kernel cannot open a rounded rim"),
                "boolean" if depth[feature["tool"].as_str().unwrap()] >= 10.0 => {
                    return fail("the result has no solid left");
                }
                _ => {}
            }
        }
        Ok(faces)
    }
}

/// Where the rectangle `r` among `sides` starts and ends: west, east, south
/// and north.
fn rectangle_of(sides: &Sides) -> Option<[f64; 4]> {
    let centre = |name: &str| Some(sides.iter().find(|(id, _)| id == name)?.1.1);
    Some([
        centre("r.west")?[0],
        centre("r.east")?[0],
        centre("r.south")?[1],
        centre("r.north")?[1],
    ])
}

/// The edge at the corner where the two rectangles alone meet, as the worker
/// names it.
fn corner((id, own): (&str, [f64; 4]), (other, theirs): &(String, [f64; 4])) -> Option<String> {
    let same = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let meet = |low: usize, high: usize, names: [&'static str; 2]| {
        if same(own[low], theirs[high]) {
            Some([names[0], names[1]])
        } else if same(own[high], theirs[low]) {
            Some([names[1], names[0]])
        } else {
            None
        }
    };
    let ([_, across], [along, _]) = (
        meet(0, 1, ["r.west", "r.east"])?,
        meet(2, 3, ["r.south", "r.north"])?,
    );
    Some(format!("edge({id}.side[{along}], {other}.side[{across}])"))
}

/// The faces a feature refers to.
fn references(feature: &Value) -> Vec<String> {
    let name = |v: &Value| v.as_str().map(str::to_string);
    let edges = feature["edges"].as_array().into_iter().flatten();
    let pairs = edges.filter_map(|e| e["edge"].as_array()).flatten();
    let open = feature["open"].as_array().into_iter().flatten();
    pairs
        .filter_map(name)
        .chain(open.filter_map(|o| name(&o["face"])))
        .chain(name(&feature["on"]["face"]))
        .collect()
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let features = request["features"].as_array().into_iter().flatten();
        let ids = features.filter_map(|f| f["id"].as_str().map(str::to_string));
        self.asked.lock().unwrap().push(ids.collect());
        if self
            .crash_after
            .lock()
            .unwrap()
            .is_some_and(|n| self.rebuilds() > n)
        {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        Self::build(request)?;
        Ok(json!({ "part": request["part"], "bodies": {}, "references": [] }))
    }

    fn query(&mut self, request: &Value) -> Result<Value, ToolError> {
        let faces = Self::build(request)?;
        let measure = &request["measure"];
        let crashes = |on: &mut &str| measure["what"] == **on;
        if self.crash_on.lock().unwrap().take_if(crashes).is_some() {
            return Err(ToolError::new(ErrorCode::WorkerCrashed, "the worker died"));
        }
        if measure["what"] == "bbox" {
            let centre = faces[measure["refs"][0]["face"].as_str().unwrap()].1;
            return Ok(json!({ "bbox_mm": { "min": centre, "max": centre } }));
        }
        let near: Option<Vec<f64>> = measure["near_mm"]
            .as_array()
            .map(|p| p.iter().filter_map(Value::as_f64).collect());
        let listed = faces.iter().map(|(name, (facing, centre))| {
            let mut face = json!({ "name": name, "kind": "plane", "facing": facing });
            if let Some(near) = &near {
                let square: f64 = near.iter().zip(centre).map(|(a, b)| (a - b).powi(2)).sum();
                face["distance_mm"] = json!(square.sqrt());
            }
            face
        });
        Ok(json!({ "faces": listed.collect::<Vec<_>>() }))
    }
}

fn line(id: &str, from: [f64; 2], to: [f64; 2]) -> Value {
    json!({ "id": id, "line": { "from_mm": from, "to_mm": to } })
}

/// A 20 x 10 mm rectangle whose sides carry `ids`: front, right, back, left.
fn rectangle(ids: [&str; 4]) -> Value {
    json!([
        line(ids[0], [0.0, 0.0], [20.0, 0.0]),
        line(ids[1], [20.0, 0.0], [20.0, 10.0]),
        line(ids[2], [20.0, 10.0], [0.0, 10.0]),
        line(ids[3], [0.0, 10.0], [0.0, 0.0]),
    ])
}

const SIDES: [&str; 4] = ["front", "right", "back", "left"];

/// The features a call adds to the plate, by a short name.
fn feature(which: &str) -> (&'static str, Value) {
    let edge =
        |side: &str| json!([{ "id": "e", "edge": ["body.end", format!("body.side[{side}]")] }]);
    // A sketch on a face is the smallest feature that needs it.
    let mark =
        |face: &str| json!({ "on": { "face": face }, "entities": rectangle(["a", "b", "c", "d"]) });
    let (tool, id, mut input) = match which {
        "rim" => (
            "add_fillet",
            "rim",
            json!({ "edges": edge("front"), "radius_mm": { "expr": "rim_r" } }),
        ),
        "back_rim" => (
            "add_fillet",
            "back_rim",
            json!({ "edges": edge("back"), "radius_mm": { "expr": "rim_r" } }),
        ),
        "hollow" => (
            "add_shell",
            "hollow",
            json!({ "open": [{ "face": "body.end" }], "thickness_mm": 1 }),
        ),
        "front_mark" => ("add_sketch", "front_mark", mark("body.side[front]")),
        "front_text" => ("add_sketch", "front_text", mark("body.side[front]")),
        "label" => (
            "add_text",
            "label",
            json!({ "on": { "face": "body.side[front]" }, "text": "front", "style": "engraved",
                    "height_mm": 3, "depth_mm": 0.6, "at_mm": [0, 0] }),
        ),
        "groove_s" => ("add_sketch", "groove_s", mark("body.end")),
        "groove" => (
            "add_extrude",
            "groove",
            json!({ "profile": "groove_s", "distance_mm": 1, "operation": "cut", "direction": "reverse" }),
        ),
        "drum" => (
            "add_extrude",
            "drum",
            json!({ "profile": "outline", "distance_mm": 4, "operation": "new", "body": "cutter" }),
        ),
        "bite" => (
            "add_boolean",
            "bite",
            json!({ "operation": "cut", "tool": "cutter" }),
        ),
        other => panic!("no feature {other}"),
    };
    input["part"] = json!("plate");
    input["id"] = json!(id);
    input["intent"] = json!("Needed for the test");
    (tool, input)
}

/// A plate, 5 mm thick, with `features` on it, and `rim_r` at 2 mm.
fn plate(kernel: &Kernel, features: &[&str]) -> CommandPath {
    let mut state = ProjectState::new();
    let why = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "A plate to test with".into(),
        author: Author::User,
        at: AT.into(),
    };
    let graph = json!({ "schema_version": 1, "part": "plate", "bodies": [], "aliases": {},
                        "features": [] });
    let change = ChangeSet::default()
        .set_parameter("rim_r", "2 mm")
        .set_part("plate", graph)
        .add_intent("i-1", why);
    state.apply(&change).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    let outline = json!({ "part": "plate", "id": "outline", "intent": "The plate's outline",
                          "on": { "plane": "XY" }, "entities": rectangle(SIDES) });
    let body = json!({ "part": "plate", "id": "body", "intent": "The plate itself",
                       "profile": "outline", "distance_mm": 5, "operation": "new" });
    made(&mut path, "add_sketch", &outline);
    made(&mut path, "add_extrude", &body);
    for which in features {
        let (tool, input) = feature(which);
        made(&mut path, tool, &input);
    }
    path
}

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
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.hand(request(tool, input), "edit", based_on, &mut sinks)
}

fn made(path: &mut CommandPath, tool: &str, input: &Value) {
    let envelope = hand(path, tool, input);
    assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
}

/// The error of a hand edit that is refused, and its search run to the end.
fn refused(path: &mut CommandPath, tool: &str, input: &Value) -> (ToolError, Search) {
    let before = path.transactions().state().clone();
    let revision = path.transactions().revision();
    let err = hand(path, tool, input).error.expect("the edit is refused");
    let mut search = path.take_search().expect("a search starts");
    while path.search(&mut search) {}
    // The last good state is the model, before and after the search.
    assert_eq!(path.transactions().state(), &before);
    assert_eq!(path.transactions().revision(), revision);
    assert!(!path.transactions().is_staging());
    (err, search)
}

fn labels(fixes: &[Fix]) -> Vec<&str> {
    fixes.iter().map(|fix| fix.label.as_str()).collect()
}

/// Makes each fix in a workspace of its own and takes it back, then makes
/// the first one for good.
fn every_fix_works(path: &mut CommandPath, search: &Search) {
    let good = path.transactions().state().clone();
    let fixes = search.fixes();
    assert!((1..=MAX_FIXES).contains(&fixes.len()), "{fixes:?}");
    let mut log = MemoryLog::default();
    for fix in &fixes {
        open_fix(path, fix, &mut log);
        path.reject(&Context::user(), AT, &mut log).unwrap();
        assert_eq!(path.transactions().state(), &good);
    }
    let revision = path.transactions().revision();
    open_fix(path, &fixes[0], &mut log);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    let accepted = path
        .accept(&Context::user(), "The fix", AT, &mut sinks)
        .unwrap();
    assert_eq!(accepted, Some(revision + 1));
}

fn open_fix(path: &mut CommandPath, fix: &Fix, log: &mut dyn ActionLog) {
    let revision = path.transactions().revision();
    path.begin_recovery(revision, AT, log).unwrap();
    for call in &fix.calls {
        let envelope = path.call(&Context::user(), request(&call.tool, &call.input), log);
        assert!(envelope.ok, "{}: {:?}", fix.label, envelope.error);
    }
}

fn rim_r(value: &str) -> Value {
    json!({ "name": "rim_r", "value": value })
}

#[test]
fn a_fillet_too_large_gets_a_smaller_one_or_none() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    let (err, search) = refused(&mut path, "set_parameter", &rim_r("8 mm"));
    assert_eq!(err.code, ErrorCode::KernelFailed);
    assert_eq!(err.part.as_deref(), Some("plate"));
    assert_eq!(err.feature.as_deref(), Some("rim"));
    // A hand edit's own answer comes at once; its fixes follow.
    assert!(err.fixes.is_empty());
    let fixes = search.fixes();
    // The largest tried that works, above the 2 mm that worked before.
    assert_eq!(
        labels(&fixes),
        [
            "Set rim_r to 2.6 mm instead of 8 mm",
            "Remove rim, and make the change"
        ]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    assert_eq!(fixes[1].change, Some(ChangeFate::Kept));
    assert_eq!(fixes[0].calls[0].input, rim_r("2.6 mm"));
    every_fix_works(&mut path, &search);
    let rim = path.transactions().state().params().source("rim_r");
    assert_eq!(rim, Some("2.6 mm"));
}

#[test]
fn a_new_fillet_too_large_gets_a_smaller_one() {
    let mut path = plate(&Kernel::default(), &[]);
    let (tool, mut input) = feature("rim");
    input["radius_mm"] = json!(8);
    let (_, search) = refused(&mut path, tool, &input);
    // The last good state is the part without the fillet already.
    assert_eq!(
        labels(&search.fixes()),
        ["Set rim's radius to 2 mm instead of 8 mm"]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn a_size_two_features_share_changes_only_at_the_one_that_fails() {
    let mut path = plate(&Kernel::default(), &["rim", "back_rim"]);
    let edit =
        json!({ "part": "plate", "id": "rim", "set": { "radius_mm": { "expr": "rim_r * 4" } } });
    let (_, search) = refused(&mut path, "set_feature", &edit);
    assert_eq!(
        labels(&search.fixes()),
        [
            "Set rim's radius to 2.6 mm instead of rim_r * 4 (8 mm)",
            "Remove rim, and leave the change out"
        ]
    );
    assert_eq!(search.fixes()[1].change, Some(ChangeFate::Dropped));
    // Both fail when the shared parameter grows: it is made smaller for
    // both, or both go.
    let (_, search) = refused(&mut path, "set_parameter", &rim_r("8 mm"));
    assert_eq!(
        labels(&search.fixes()),
        [
            "Set rim_r to 2.6 mm instead of 8 mm",
            "Remove rim and back_rim, and make the change"
        ]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn a_shell_that_fails_after_a_fillet_is_built_before_it() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    let (tool, input) = feature("hollow");
    let (err, search) = refused(&mut path, tool, &input);
    assert_eq!(err.feature.as_deref(), Some("hollow"));
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        ["Build rim after hollow, and make the change"]
    );
    assert_eq!(
        fixes[0].action,
        FixAction::Order {
            feature: "rim".into(),
            place: Side::After,
            other: "hollow".into(),
        }
    );
    every_fix_works(&mut path, &search);
    let part = path.transactions().state().part("plate").unwrap().clone();
    let ids: Vec<&str> = part["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["outline", "body", "hollow", "rim"]);
}

#[test]
fn a_boolean_that_leaves_nothing_gets_a_smaller_tool_body() {
    let mut path = plate(&Kernel::default(), &["drum", "bite"]);
    let edit = json!({ "part": "plate", "id": "drum", "set": { "distance_mm": 24 } });
    let (err, search) = refused(&mut path, "set_feature", &edit);
    assert_eq!(err.feature.as_deref(), Some("bite"));
    assert_eq!(
        labels(&search.fixes()),
        [
            "Set drum's distance to 9 mm instead of 24 mm",
            "Remove bite, and make the change"
        ]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn a_text_too_large_or_too_deep_gets_a_smaller_one() {
    // ACW-99: the worker refuses a text that runs off its face as an input
    // that cannot be, not as a failure of the kernel.
    let mut path = plate(&Kernel::default(), &[]);
    let (tool, mut input) = feature("label");
    input["height_mm"] = json!(16);
    let (err, search) = refused(&mut path, tool, &input);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(
        labels(&search.fixes()),
        ["Set label's height to 4 mm instead of 16 mm"]
    );
    every_fix_works(&mut path, &search);

    // An edit starts from the size that worked. The other size stays.
    let edit = json!({ "part": "plate", "id": "label", "set": { "depth_mm": 40.6 } });
    let (_, search) = refused(&mut path, "set_feature", &edit);
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Set label's depth to 4.6 mm instead of 40.6 mm",
            "Remove label, and leave the change out"
        ]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    every_fix_works(&mut path, &search);
}

#[test]
fn a_redrawn_edge_offers_the_new_one_to_every_feature_that_lost_it() {
    let mut path = plate(&Kernel::default(), &["front_mark", "front_text"]);
    let edit = json!({ "part": "plate", "id": "outline",
                       "set": { "entities": rectangle(["nose", "right", "back", "left"]) } });
    let (err, search) = refused(&mut path, "set_feature", &edit);
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert_eq!(err.feature.as_deref(), Some("front_mark"));
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Put front_mark and front_text on body.side[nose] instead of body.side[front], and \
             make the change",
            "Remove front_mark and front_text, and make the change"
        ]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn an_edge_split_in_two_offers_all_its_pieces() {
    let mut path = plate(&Kernel::default(), &["groove_s", "groove"]);
    let (tool, input) = feature("rim");
    let (err, search) = refused(&mut path, tool, &input);
    assert_eq!(err.code, ErrorCode::RefAmbiguous);
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Let rim take every piece of edge(body.end, body.side[front])",
            "Build groove after rim, and make the change"
        ]
    );
    assert_eq!(fixes[0].calls[0].input["edges"][0]["expect"], "all");
    every_fix_works(&mut path, &search);
}

#[test]
fn a_feature_others_stand_on_goes_with_them() {
    let mut path = plate(&Kernel::default(), &["rim", "front_mark"]);
    let gone = json!({ "part": "plate", "id": "body" });
    let (err, search) = refused(&mut path, "delete_feature", &gone);
    assert_eq!(err.feature.as_deref(), Some("rim"));
    assert_eq!(
        labels(&search.fixes()),
        ["Remove rim and front_mark, and make the change"]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn a_fix_that_changes_nothing_is_not_offered() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    // Between 2 mm, which works, and 3.005 mm there is room for a fix.
    let (_, search) = refused(&mut path, "set_parameter", &rim_r("3.005 mm"));
    let fixes = search.fixes();
    assert_eq!(fixes[0].calls[0].input, rim_r("2.5 mm"));
    // Between 3 mm and 3.004 mm there is none: hundredths are the finest.
    made(&mut path, "set_parameter", &rim_r("3 mm"));
    let (_, search) = refused(&mut path, "set_parameter", &rim_r("3.004 mm"));
    assert_eq!(labels(&search.fixes()), ["Remove rim, and make the change"]);
}

#[test]
fn the_search_takes_one_call_a_step_and_starts_only_for_a_part_s_failure() {
    let kernel = Kernel::default();
    let mut path = plate(&kernel, &["rim"]);
    let before = kernel.rebuilds();
    assert!(!hand(&mut path, "set_parameter", &rim_r("8 mm")).ok);
    // The refusal is the edit's one rebuild; no fix was tried yet.
    assert_eq!(kernel.rebuilds(), before + 1);
    let mut search = path.take_search().unwrap();
    assert!(search.is_searching() && search.fixes().is_empty());
    assert!(path.take_search().is_none());
    loop {
        let before = kernel.rebuilds();
        let more = path.search(&mut search);
        assert!(kernel.rebuilds() <= before + 1);
        if !more {
            break;
        }
    }
    // A call that is wrong in itself has only its own input to correct.
    let wrong = json!({ "name": "rim_r", "value": "wide" });
    assert!(!hand(&mut path, "set_parameter", &wrong).ok);
    assert!(path.take_search().is_none());
    // Neither has a value no fillet could take, though the fillet is what
    // refuses it: a fix could only remove it (F-107).
    for slip in ["0 mm", "-3 mm", "30 deg", "0"] {
        let answer = hand(&mut path, "set_parameter", &rim_r(slip));
        let err = answer.error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{slip}: {err}");
        assert_eq!(err.feature.as_deref(), Some("rim"), "{slip}");
        assert!(path.take_search().is_none(), "{slip}");
    }
    // A slider's preview asks for no fixes, and neither does an edit made
    // on an older model.
    let revision = path.transactions().revision();
    let eight = rim_r("8 mm");
    assert!(!path.preview(request("set_parameter", &eight), revision).ok);
    assert!(path.take_search().is_none());
}

#[test]
fn a_crash_ends_the_search_with_the_fixes_found() {
    let kernel = Kernel::default();
    let mut path = plate(&kernel, &["rim", "front_mark"]);
    assert!(!hand(&mut path, "set_parameter", &rim_r("8 mm")).ok);
    let mut search = path.take_search().unwrap();
    // 5 mm, 3.5 mm and 2.6 mm are tried; the next rebuild crashes.
    kernel.crash_after(3);
    while path.search(&mut search) {}
    assert_eq!(
        labels(&search.fixes()),
        ["Set rim_r to 2.6 mm instead of 8 mm"]
    );
}

/// Asked again, the worker might have named another face, so the search
/// stops there instead of going on without it (NF-09).
#[test]
fn a_crash_while_it_looks_for_faces_ends_the_search_too() {
    let redrawn = json!({ "part": "plate", "id": "outline",
        "set": { "entities": rectangle(["front2", "right", "back", "left"]) } });
    for on in ["faces", "bbox"] {
        let kernel = Kernel::default();
        let mut path = plate(&kernel, &["rim"]);
        assert!(!hand(&mut path, "set_feature", &redrawn).ok);
        let mut search = path.take_search().unwrap();
        *kernel.crash_on.lock().unwrap() = Some(on);
        let before = kernel.rebuilds();
        while path.search(&mut search) {}
        assert!(kernel.crash_on.lock().unwrap().is_none(), "{on}");
        assert!(search.fixes().is_empty(), "{on}: {:?}", search.fixes());
        assert_eq!(kernel.rebuilds(), before, "{on}");
    }
}

/// F-102: a size that follows the changed parameter keeps following it.
#[test]
fn a_size_that_follows_the_changed_parameter_is_fixed_there() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    let half = json!({ "expr": "rim_r / 2" });
    let edit = json!({ "part": "plate", "id": "rim", "set": { "radius_mm": half } });
    made(&mut path, "set_feature", &edit);
    let (_, search) = refused(&mut path, "set_parameter", &rim_r("16 mm"));
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Set rim_r to 5.5 mm instead of 16 mm",
            "Remove rim, and make the change"
        ]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    every_fix_works(&mut path, &search);
}

/// A number that takes an expression's place says so.
#[test]
fn a_fix_names_the_expression_it_replaces() {
    let kernel = Kernel::default();
    let whole = plate(&kernel, &["rim"]);
    let mut state = whole.transactions().state().clone();
    let broken = ChangeSet::default()
        .set_parameter("wall", "4 mm")
        .set_parameter("rim_r", "wall * 2");
    state.apply(&broken).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel),
        Transactions::new(state, 1),
    );
    let mut search = path.broken("plate").unwrap();
    while path.search(&mut search) {}
    assert_eq!(
        labels(&search.fixes()),
        ["Set rim_r to 2 mm instead of wall * 2 (8 mm)", "Remove rim"]
    );
    every_fix_works(&mut path, &search);
}

#[test]
fn a_part_broken_in_the_model_gets_fixes_without_a_change() {
    let kernel = Kernel::default();
    let whole = plate(&kernel, &["rim"]);
    let mut state = whole.transactions().state().clone();
    state
        .apply(&ChangeSet::default().set_parameter("rim_r", "8 mm"))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel),
        Transactions::new(state, 1),
    );
    assert!(path.broken("nowhere").is_none());
    let mut search = path.broken("plate").unwrap();
    assert_eq!(search.error().feature.as_deref(), Some("rim"));
    while path.search(&mut search) {}
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        ["Set rim_r to 2 mm instead of 8 mm", "Remove rim"]
    );
    assert!(fixes.iter().all(|fix| fix.change.is_none()));
    every_fix_works(&mut path, &search);
    assert!(path.broken("plate").is_none());
}

/// Three bars above each other, `bar_w` wide, and the loft through them.
fn bottle(bar_w: &str, ruled: Option<bool>) -> Vec<(&'static str, Value)> {
    let bar = json!({ "centre_mm": [0, 0], "length_mm": 40, "width_mm": { "expr": "bar_w" } });
    let mut calls = vec![("set_parameter", parameter("bar_w", bar_w))];
    calls.extend(
        ["foot", "belly", "neck"]
            .into_iter()
            .enumerate()
            .map(|(i, id)| {
                let on = json!({ "plane": "XY", "offset_mm": 30 * i });
                (
                    "add_sketch",
                    json!({ "part": "plate", "id": id, "intent": "Needed for the test",
                               "on": on, "entities": [{ "id": "r", "rect": bar }] }),
                )
            }),
    );
    let mut loft = json!({ "part": "plate", "id": "bottle", "intent": "Needed for the test",
                           "profiles": ["foot", "belly", "neck"], "operation": "new",
                           "body": "bottle" });
    if let Some(ruled) = ruled {
        loft["ruled"] = json!(ruled);
    }
    calls.push(("add_loft", loft));
    calls
}

/// ACW-228: straight sides come before a loft goes.
#[test]
fn a_smooth_loft_that_fails_gets_straight_sides() {
    const STRAIGHT: &str = "Give bottle straight sides from each profile to the next";
    let with = |calls: &[(&'static str, Value)]| {
        let mut path = plate(&Kernel::default(), &[]);
        for (tool, input) in calls {
            made(&mut path, tool, input);
        }
        path
    };

    // A new one is made with straight sides at once.
    let calls = bottle("2 mm", None);
    let ((tool, loft), before) = calls.split_last().unwrap();
    let mut path = with(before);
    let (_, search) = refused(&mut path, tool, loft);
    let fixes = search.fixes();
    assert_eq!(labels(&fixes), [STRAIGHT]);
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    assert_eq!(fixes[0].calls.len(), 1);
    assert_eq!(fixes[0].calls[0].input["ruled"], true);
    every_fix_works(&mut path, &search);

    // One that another edit makes fail gets them first, then the edit.
    let mut path = with(&bottle("4 mm", Some(false)));
    let (_, search) = refused(&mut path, "set_parameter", &parameter("bar_w", "2 mm"));
    let fixes = search.fixes();
    let kept = format!("{STRAIGHT}, and make the change");
    assert_eq!(
        labels(&fixes),
        [&kept, "Remove bottle, and make the change"]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Kept));
    every_fix_works(&mut path, &search);

    // So does one that was broken when its project opened.
    let whole = with(&bottle("4 mm", None));
    let mut state = whole.transactions().state().clone();
    let thinner = ChangeSet::default().set_parameter("bar_w", "2 mm");
    state.apply(&thinner).unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Kernel::default()),
        Transactions::new(state, 1),
    );
    let mut search = path.broken("plate").unwrap();
    while path.search(&mut search) {}
    assert_eq!(labels(&search.fixes()), [STRAIGHT, "Remove bottle"]);
    every_fix_works(&mut path, &search);

    // To make a straight one smooth has no such fix: it would undo the edit.
    let mut path = with(&bottle("2 mm", Some(true)));
    let smooth = json!({ "part": "plate", "id": "bottle", "set": { "ruled": false } });
    let (_, search) = refused(&mut path, "set_feature", &smooth);
    let fixes = search.fixes();
    assert!(
        !labels(&fixes)
            .iter()
            .any(|label| label.starts_with(STRAIGHT)),
        "{fixes:?}"
    );
}

/// An AI turn: the error of the failed call carries the fixes, the
/// workspace stays in the state before it, and the turn can make a fix or
/// step back to that state.
#[test]
fn a_turn_hears_of_the_fixes_and_stays_in_its_last_good_state() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    let committed = path.transactions().state().clone();
    let revision = path.transactions().revision();
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let three = rim_r("3 mm");
    assert!(
        path.call(&agent, request("set_parameter", &three), &mut log)
            .ok
    );
    let staged = path.transactions().view().clone();
    // A value no fillet could take has no fix, for a model as for the user:
    // the message says what it must be.
    let slip = path.call(&agent, request("set_parameter", &rim_r("0 mm")), &mut log);
    let err = slip.error.unwrap();
    assert_eq!(err.feature.as_deref(), Some("rim"));
    assert!(err.message.contains("above zero"), "{}", err.message);
    assert_eq!(labels(&err.fixes), Vec::<&str>::new());
    let (tool, input) = feature("hollow");
    let failed = path.call(&agent, request(tool, &input), &mut log);
    let err = failed.error.unwrap();
    assert_eq!(err.feature.as_deref(), Some("hollow"));
    assert_eq!(
        labels(&err.fixes),
        ["Build rim after hollow, and make the change"]
    );
    assert_eq!(path.transactions().view(), &staged);
    for call in &err.fixes[0].calls {
        let done = path.call(&agent, request(&call.tool, &call.input), &mut log);
        assert!(done.ok, "{:?}", done.error);
    }
    path.reject(&Context::user(), AT, &mut log).unwrap();
    assert_eq!(path.transactions().state(), &committed);
}

/// The log of a session with a failed call and an accepted fix replays to
/// the same model, also a log from before errors carried fixes (NF-09).
#[test]
fn a_session_with_a_recovery_replays() {
    let kernel = Kernel::default();
    let mut path = plate(&kernel, &["rim"]);
    let state = path.transactions().state().clone();
    let revision = path.transactions().revision();
    let mut log = MemoryLog::default();
    let agent = Context::agent(Phase::Act);
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let eight = rim_r("8 mm");
    let failed = path.call(&agent, request("set_parameter", &eight), &mut log);
    assert_eq!(failed.error.unwrap().fixes.len(), 2);
    path.reject(&agent, AT, &mut log).unwrap();
    assert!(!hand(&mut path, "set_parameter", &eight).ok);
    let mut search = path.take_search().unwrap();
    while path.search(&mut search) {}
    open_fix(&mut path, &search.fixes()[1], &mut log);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut log,
    };
    path.accept(&Context::user(), "No rim", AT, &mut sinks)
        .unwrap();

    let begun = |event: &&Event| matches!(event, Event::Begin { source, .. } if *source == acw_core::Source::Recovery);
    assert_eq!(log.events.iter().filter(begun).count(), 1);
    let without_fixes: Vec<Event> = log
        .events
        .iter()
        .map(|event| {
            let mut plain = serde_json::to_value(event).unwrap();
            if let Some(error) = plain
                .pointer_mut("/result/error")
                .and_then(Value::as_object_mut)
            {
                error.remove("fixes");
            }
            serde_json::from_value(plain).unwrap()
        })
        .collect();
    for events in [&log.events, &without_fixes] {
        let mut again = CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(kernel.clone()),
            Transactions::new(state.clone(), revision),
        );
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        again
            .replay(events, ReplayPolicy::default(), &mut sinks)
            .unwrap();
        assert_eq!(again.transactions().state(), path.transactions().state());
    }
}

/// The sketch and the extrusion of a square `r`, 10 mm wide.
fn square(id: &str, centre: Value, operation: &str) -> [(&'static str, Value); 2] {
    let rect = json!({ "centre_mm": centre, "length_mm": 10, "width_mm": 10 });
    [
        (
            "add_sketch",
            json!({ "part": "plate", "id": format!("{id}_s"), "intent": "A square",
                    "on": { "plane": "XY" }, "entities": [{ "id": "r", "rect": rect }] }),
        ),
        (
            "add_extrude",
            json!({ "part": "plate", "id": id, "intent": "Moves the square up",
                    "profile": format!("{id}_s"), "distance_mm": 5, "operation": operation }),
        ),
    ]
}

/// The plate made for PLA on a P1S, whose thinnest wall is 0.84 mm.
fn for_the_p1s(path: &mut CommandPath) {
    let target = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    let click = path.user_clicked(&Context::user(), "set_target", &target);
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    let request = Request {
        confirmation: click.as_ref(),
        ..request("set_target", &target)
    };
    let revision = path.transactions().revision();
    let made = path.hand(request, "target", revision, &mut sinks);
    assert!(made.ok, "{:?}", made.error);
}

/// The rectangle of `sketch` as the model holds it.
fn drawn(path: &CommandPath, sketch: &str) -> Value {
    let graph = path.transactions().state().part("plate").unwrap();
    let features = graph["features"].as_array().unwrap();
    let sketch = features.iter().find(|f| f["id"] == sketch).unwrap();
    sketch["entities"][0]["rect"].clone()
}

/// ACW-197, F-101: a side that meets another only along an edge gets as much
/// more material there as the thinnest wall of the part's target needs, and
/// the sides across stay where they are.
#[test]
fn two_sides_that_meet_only_along_an_edge_get_a_joint() {
    for (operation, centre, size) in [
        ("add", "19.58 mm", "10.84 mm"),
        ("cut", "20.42 mm", "9.16 mm"),
    ] {
        let mut path = plate(&Kernel::default(), &[]);
        let [sketch, extrude] = square("one", json!([10, 10]), operation);
        made(&mut path, sketch.0, &sketch.1);
        made(&mut path, extrude.0, &extrude.1);
        let [sketch, (tool, input)] = square("two", json!([20, 20]), operation);
        made(&mut path, sketch.0, &sketch.1);

        // How wide a joint must be comes from the target's rules alone.
        let (err, search) = refused(&mut path, tool, &input);
        assert_eq!(
            err.reference.as_deref(),
            Some("edge(two.side[r.south], one.side[r.east])")
        );
        assert!(
            search.fixes().is_empty(),
            "{operation}: {:?}",
            search.fixes()
        );

        for_the_p1s(&mut path);
        let (_, search) = refused(&mut path, tool, &input);
        let fixes = search.fixes();
        assert_eq!(
            labels(&fixes),
            [
                "Add 0.84 mm of material at two.side[r.south], so that the two sides hold \
              together, and make the change"
            ],
            "{operation}"
        );
        let action = FixAction::Grow {
            face: "two.side[r.south]".into(),
            by_mm: 0.84,
        };
        assert_eq!(fixes[0].action, action);
        assert_eq!(fixes[0].change, Some(ChangeFate::Kept));
        every_fix_works(&mut path, &search);
        let rect = drawn(&path, "two_s");
        assert_eq!(rect["centre"], json!(["20 mm", centre]), "{operation}");
        assert_eq!(
            (&rect["length"], &rect["width"]),
            (&json!("10 mm"), &json!(size))
        );
    }
}

/// F-102: a rectangle that follows parameters keeps following them, and the
/// parameter that brought the two sides together is corrected itself.
#[test]
fn a_joint_keeps_the_sizes_tied_to_their_parameters() {
    let mut path = plate(&Kernel::default(), &[]);
    for_the_p1s(&mut path);
    for (name, value) in [("wide", "10 mm"), ("gap", "2 mm")] {
        made(
            &mut path,
            "set_parameter",
            &json!({ "name": name, "value": value }),
        );
    }
    let wide = |centre: Value| {
        json!([{ "id": "r", "rect": { "centre_mm": centre, "length_mm": { "expr": "wide" },
                                     "width_mm": { "expr": "wide" } } }])
    };
    let [mut sketch, extrude] = square("one", json!([10, 10]), "add");
    sketch.1["entities"] = wide(json!([10, 10]));
    made(&mut path, sketch.0, &sketch.1);
    made(&mut path, extrude.0, &extrude.1);
    let [mut sketch, extrude] = square("two", json!([20, 20]), "add");
    let beside = json!({ "expr": "wide / 2 + 15 mm + gap" });
    sketch.1["entities"] = wide(json!([beside, beside]));
    made(&mut path, sketch.0, &sketch.1);
    made(&mut path, extrude.0, &extrude.1);

    // Both squares have the size, so only the first one's place could change
    // with it: the west and the south side of the second stay at 15 mm + gap.
    let (_, search) = refused(
        &mut path,
        "set_parameter",
        &json!({ "name": "wide", "value": "14 mm" }),
    );
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Set wide to 15.68 mm instead of 14 mm, so that the two sides hold together",
            "Remove two, and make the change"
        ]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    every_fix_works(&mut path, &search);

    // A gap of zero cannot get smaller, so the side itself moves.
    made(
        &mut path,
        "set_parameter",
        &json!({ "name": "wide", "value": "10 mm" }),
    );
    let (_, search) = refused(
        &mut path,
        "set_parameter",
        &json!({ "name": "gap", "value": "0 mm" }),
    );
    assert_eq!(
        labels(&search.fixes()),
        [
            "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together, \
          and make the change",
            "Remove two, and make the change"
        ]
    );
    every_fix_works(&mut path, &search);
    let rect = drawn(&path, "two_s");
    assert_eq!(rect["length"], "wide");
    assert_eq!(rect["width"], "wide + 0.84 mm");
    assert_eq!(
        rect["centre"],
        json!(["wide / 2 + 15 mm + gap", "wide / 2 + 15 mm + gap - 0.42 mm"])
    );
}

/// A project from before the check opens with the part broken, and gets the
/// same fix on request.
#[test]
fn a_part_that_touched_itself_before_gets_a_joint() {
    let kernel = Kernel::default();
    let mut path = plate(&kernel, &[]);
    for_the_p1s(&mut path);
    for (id, centre) in [("one", 10), ("two", 24)] {
        for (tool, input) in square(id, json!([centre, centre]), "add") {
            made(&mut path, tool, &input);
        }
    }
    let mut state = path.transactions().state().clone();
    let mut graph = state.part("plate").unwrap().clone();
    let features = graph["features"].as_array_mut().unwrap();
    let sketch = features.iter_mut().find(|f| f["id"] == "two_s").unwrap();
    sketch["entities"][0]["rect"]["centre"] = json!(["20 mm", "20 mm"]);
    state
        .apply(&ChangeSet::default().set_part("plate", graph))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel),
        Transactions::new(state, 1),
    );
    let mut search = path.broken("plate").unwrap();
    while path.search(&mut search) {}
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Add 0.84 mm of material at two.side[r.south], so that the two sides hold together",
            "Remove two"
        ]
    );
    assert_eq!(fixes[0].change, None);
    every_fix_works(&mut path, &search);
}

/// The plate with a slab on it: a rectangle of 60 mm by `wide`, which is
/// 40 mm, with corners of `radius`. `corner_r` is 5 mm.
fn slab(radius: Value) -> CommandPath {
    let mut path = plate(&Kernel::default(), &[]);
    for (name, value) in [("corner_r", "5 mm"), ("wide", "40 mm")] {
        let set = json!({ "name": name, "value": value });
        made(&mut path, "set_parameter", &set);
    }
    let rect = json!({ "centre_mm": [0, 0], "length_mm": 60, "width_mm": { "expr": "wide" },
                       "corner_radius_mm": radius });
    let sketch = json!({ "part": "plate", "id": "slab_s", "intent": "A rounded slab",
                         "on": { "plane": "XY" }, "entities": [{ "id": "o", "rect": rect }] });
    let extrude = json!({ "part": "plate", "id": "slab", "intent": "Moves the slab up",
                          "profile": "slab_s", "distance_mm": 5, "operation": "add" });
    made(&mut path, "add_sketch", &sketch);
    made(&mut path, "add_extrude", &extrude);
    path
}

fn parameter(name: &str, value: &str) -> Value {
    json!({ "name": name, "value": value })
}

/// The change of `name` to `value` is refused for the slab's corners, and
/// its fixes are `wanted`. The first one stays.
fn corners_get(path: &mut CommandPath, name: &str, value: &str, wanted: &[&str]) -> Vec<Fix> {
    let (err, search) = refused(path, "set_parameter", &parameter(name, value));
    assert_eq!(err.code, ErrorCode::InvalidInput, "{err}");
    assert_eq!(err.feature.as_deref(), Some("slab_s"), "{err}");
    assert_eq!(labels(&search.fixes()), wanted);
    every_fix_works(path, &search);
    search.fixes()
}

/// ACW-218, F-101: a corner radius that is too large goes down to the largest
/// that fits, half the shorter side, by the parameter that was changed.
#[test]
fn a_corner_radius_too_large_gets_the_largest_that_fits() {
    let gone = "Remove slab_s and slab, and make the change";
    let mut path = slab(json!({ "expr": "corner_r" }));
    let set = "Set corner_r to 20 mm instead of 25 mm";
    let fixes = corners_get(&mut path, "corner_r", "25 mm", &[set, gone]);
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    assert_eq!(fixes[0].calls.len(), 1);
    assert_eq!(drawn(&path, "slab_s")["corner_radius"], "corner_r");

    // The radius need not be the parameter itself.
    let mut path = slab(json!({ "expr": "corner_r * 1.5 + 1 mm" }));
    let set = "Set corner_r to 12.66 mm instead of 14 mm";
    corners_get(&mut path, "corner_r", "14 mm", &[set, gone]);
}

/// A rectangle that got smaller keeps its new size, and its corners follow.
#[test]
fn corners_follow_a_rectangle_that_gets_smaller() {
    let gone = "Remove slab_s and slab, and make the change";
    // A parameter that is the radius and nothing else keeps being it.
    let mut path = slab(json!({ "expr": "corner_r" }));
    made(&mut path, "set_parameter", &parameter("corner_r", "15 mm"));
    let set = "Set corner_r to 12 mm instead of 15 mm, and make the change";
    let fixes = corners_get(&mut path, "wide", "24 mm", &[set, gone]);
    assert_eq!(fixes[0].change, Some(ChangeFate::Kept));
    let params = path.transactions().state().params();
    assert_eq!(params.source("wide"), Some("24 mm"));
    assert_eq!(drawn(&path, "slab_s")["corner_radius"], "corner_r");

    let mut path = slab(json!(15));
    let set = "Set slab_s's corner radius to 12 mm instead of 15 mm, and make the change";
    let fixes = corners_get(&mut path, "wide", "24 mm", &[set, gone]);
    assert_eq!(fixes[0].change, Some(ChangeFate::Kept));
    let rect = drawn(&path, "slab_s");
    assert_eq!(rect["corner_radius"], "12 mm");
    assert_eq!(rect["width"], "wide");
}

/// Every corner that a narrower rectangle makes too large follows it, in one
/// fix: in the same sketch and in another part.
#[test]
fn the_corners_of_all_rectangles_follow_a_shared_width() {
    let mut path = slab(json!(15));
    let rect = |width: &str, radius: Value| {
        json!({ "centre_mm": [0, 0], "length_mm": 50, "width_mm": { "expr": width },
                "corner_radius_mm": radius })
    };
    let hollow = json!({ "part": "plate", "id": "slab_s",
                         "upsert": [{ "id": "i", "rect": rect("wide - 10 mm", json!(12)) }] });
    made(&mut path, "edit_sketch", &hollow);
    made(&mut path, "create_part", &json!({ "part": "lid" }));
    let lid = json!({ "part": "lid", "id": "lid_s", "intent": "A lid with round corners",
                      "on": { "plane": "XY" },
                      "entities": [{ "id": "o", "rect": rect("wide", json!({ "expr": "corner_r * 3" })) }] });
    made(&mut path, "add_sketch", &lid);
    // This one still fits, so it stays.
    let small = json!({ "part": "lid", "id": "small_s", "intent": "A small one",
                        "on": { "plane": "XY" },
                        "entities": [{ "id": "o", "rect": rect("wide", json!(3)) }] });
    made(&mut path, "add_sketch", &small);

    let (_, search) = refused(&mut path, "set_parameter", &parameter("wide", "24 mm"));
    let fixes = search.fixes();
    assert_eq!(
        fixes[0].label,
        "Set lid_s's corner radius to 12 mm instead of corner_r * 3 (15 mm), slab_s's corner \
         radius to 12 mm instead of 15 mm and slab_s's corner radius to 7 mm instead of 12 mm, \
         and make the change"
    );
    // One call for each sketch, and the change.
    let tools: Vec<&str> = fixes[0].calls.iter().map(|c| c.tool.as_str()).collect();
    assert_eq!(tools, ["edit_sketch", "edit_sketch", "set_parameter"]);
    every_fix_works(&mut path, &search);
}

/// Two rectangles whose radius is one parameter stay tied to it.
#[test]
fn a_radius_two_rectangles_share_follows_the_narrower_one() {
    let mut path = slab(json!({ "expr": "corner_r" }));
    made(&mut path, "set_parameter", &parameter("corner_r", "14 mm"));
    let rect = json!({ "centre_mm": [0, 0], "length_mm": 50, "width_mm": { "expr": "wide - 10 mm" },
                       "corner_radius_mm": { "expr": "corner_r" } });
    let hollow =
        json!({ "part": "plate", "id": "slab_s", "upsert": [{ "id": "i", "rect": rect }] });
    made(&mut path, "edit_sketch", &hollow);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("wide", "24 mm"));
    let set = "Set corner_r to 7 mm instead of 14 mm, and make the change";
    assert_eq!(search.fixes()[0].label, set);
    every_fix_works(&mut path, &search);
    assert_eq!(drawn(&path, "slab_s")["corner_radius"], "corner_r");
}

/// One value for every rectangle that follows the parameter, in any part.
#[test]
fn a_radius_two_rectangles_share_fits_both() {
    let mut path = slab(json!({ "expr": "corner_r" }));
    made(&mut path, "create_part", &json!({ "part": "lid" }));
    let rect = json!({ "centre_mm": [0, 0], "length_mm": 30, "width_mm": 50,
                       "corner_radius_mm": { "expr": "corner_r" } });
    let sketch = json!({ "part": "lid", "id": "lid_s", "intent": "A lid with round corners",
                         "on": { "plane": "XY" }, "entities": [{ "id": "o", "rect": rect }] });
    made(&mut path, "add_sketch", &sketch);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("corner_r", "25 mm"));
    let fixes = search.fixes();
    assert_eq!(fixes[0].label, "Set corner_r to 15 mm instead of 25 mm");
    every_fix_works(&mut path, &search);
}

/// At the largest radius the two shorter sides are gone. A feature that uses
/// the face of one gets a radius that leaves a piece of it.
#[test]
fn a_side_that_is_used_keeps_a_straight_piece() {
    let mut path = slab(json!({ "expr": "corner_r" }));
    let edge = json!([{ "id": "e", "edge": ["slab.end", "slab.side[o.east]"] }]);
    let rim = json!({ "part": "plate", "id": "rim", "intent": "A soft edge", "edges": edge,
                      "radius_mm": 1 });
    made(&mut path, "add_fillet", &rim);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("corner_r", "25 mm"));
    let fixes = search.fixes();
    assert_eq!(fixes[0].label, "Set corner_r to 19 mm instead of 25 mm");
    every_fix_works(&mut path, &search);
}

/// The assistant hears the size that fits with the error, also for a sketch
/// it is only drawing.
#[test]
fn a_turn_hears_the_radius_that_fits() {
    let mut path = slab(json!(5));
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let rect = json!({ "centre_mm": [0, 0], "length_mm": 30, "width_mm": 50,
                       "corner_radius_mm": 16 });
    let entities = json!([{ "id": "o", "rect": rect }]);
    let new = json!({ "part": "plate", "id": "lid_s", "intent": "A lid", "on": { "plane": "XY" },
                      "entities": entities });
    let edit = json!({ "part": "plate", "id": "slab_s", "upsert": entities });
    for (tool, input, sketch) in [
        ("add_sketch", new, "lid_s"),
        ("edit_sketch", edit, "slab_s"),
    ] {
        let err = path.call(&agent, request(tool, &input), &mut log).error;
        let err = err.unwrap();
        assert_eq!(err.field.as_deref(), Some("entities[0].rect.corner_radius"));
        let set = format!("Set {sketch}'s corner radius to 15 mm instead of 16 mm");
        assert_eq!(err.fixes[0].label, set, "{tool}: {err:?}");
        assert_eq!(err.fixes[0].calls.len(), 1);
        let call = &err.fixes[0].calls[0];
        let done = path.call(&agent, request(&call.tool, &call.input), &mut log);
        assert!(done.ok, "{:?}", done.error);
    }
}

/// F-107: a value that is wrong as it was typed is told at its field. No fix
/// is looked for, since all there is would be to remove the feature.
#[test]
fn a_slip_starts_no_search_wherever_it_is_typed() {
    let mut path = plate(&Kernel::default(), &["rim"]);
    made(&mut path, "set_parameter", &parameter("between", "10 mm"));
    made(&mut path, "set_parameter", &parameter("same", "between"));
    made(&mut path, "set_parameter", &parameter("n", "6"));
    let entities = json!([
        { "id": "s", "slot": { "centre_mm": [0, 0], "between_centres_mm": { "expr": "same" },
                               "width_mm": 4 } },
        { "id": "h", "polygon": { "centre_mm": [30, 0], "sides": { "expr": "n" },
                                  "across_flats_mm": 8 } },
    ]);
    let sketch = json!({ "part": "plate", "id": "cuts", "intent": "A slot and a pocket",
                         "on": { "plane": "XY" }, "entities": entities });
    made(&mut path, "add_sketch", &sketch);
    let set = |id: &str, fields: Value| {
        (
            "set_feature",
            json!({ "part": "plate", "id": id, "set": fields }),
        )
    };
    let slips = [
        // Through the bare name of a parameter, or of one that is the same.
        (("set_parameter", parameter("between", "0 mm")), "cuts"),
        (("set_parameter", parameter("between", "30 deg")), "cuts"),
        (("set_parameter", parameter("n", "2")), "cuts"),
        (("set_parameter", parameter("n", "6.5")), "cuts"),
        // In a field of the feature, a mistyped name too.
        (set("rim", json!({ "radius_mm": 0 })), "rim"),
        (
            set("body", json!({ "distance_mm": { "expr": "tall" } })),
            "body",
        ),
        (set("body", json!({ "profile": "outlin" })), "body"),
        (set("body", json!({ "profile": "rim" })), "body"),
        (set("body", json!({ "body": "mian" })), "body"),
        (set("cuts", json!({ "on": { "face": "body.edn" } })), "cuts"),
    ];
    for ((tool, input), at) in slips {
        let err = hand(&mut path, tool, &input).error.expect("it is refused");
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}: {err}");
        assert_eq!(err.feature.as_deref(), Some(at), "{input}: {err}");
        assert!(path.take_search().is_none(), "{input}");
    }
}

/// The window says a refusal in the user's words (NF-19): it gets what is
/// wrong with the value as data, and the message without the ids before it.
/// The message itself stays as the assistant reads it.
#[test]
fn a_refusal_carries_its_reason_as_data() {
    let mut path = slab(json!({ "expr": "corner_r" }));
    let mut why = |tool: &str, input: &Value| {
        let err = hand(&mut path, tool, input).error.expect("it is refused");
        path.take_search();
        let why = serde_json::to_value(&err.why).unwrap();
        (err.message.clone(), err.bare.clone(), why)
    };
    let (message, bare, zero) = why("set_parameter", &parameter("corner_r", "0 mm"));
    assert_eq!(zero, json!({ "kind": "not_above_zero", "value": "0" }));
    let bare = bare.unwrap();
    assert!(message.starts_with("part \"plate\", feature \"slab_s\", "));
    assert!(message.ends_with(&bare), "{message} / {bare}");
    assert_eq!(bare, "\"corner_r\" is 0 mm; it must be above zero");

    let reason = |(_, _, why): (String, Option<String>, Value)| why;
    let cases = [
        (
            "25 mm",
            json!({ "kind": "radius_too_large", "largest": "20" }),
        ),
        ("30 deg", json!({ "kind": "wrong_unit", "needs": "length" })),
        ("5 mm +", json!({ "kind": "not_readable" })),
        ("wall", json!({ "kind": "no_parameter", "name": "wall" })),
        ("5 mm + 2", json!({ "kind": "mixed_units" })),
        ("5 mm / 0", json!({ "kind": "no_number" })),
        // The function takes an angle, the field a length.
        (
            "sin(5 mm) * 10 mm",
            json!({ "kind": "bad_arguments", "function": "sin" }),
        ),
        (
            "sqrt(5 mm)",
            json!({ "kind": "bad_arguments", "function": "sqrt" }),
        ),
        (
            "corner_r / 2",
            json!({ "kind": "loop", "names": ["corner_r", "corner_r"] }),
        ),
    ];
    for (value, expected) in cases {
        assert_eq!(
            reason(why("set_parameter", &parameter("corner_r", value))),
            expected,
            "{value}"
        );
    }

    let set = |fields: Value| json!({ "part": "plate", "id": "slab", "set": fields });
    for (fields, expected) in [
        (
            json!({ "distance_mm": 0 }),
            json!({ "kind": "not_above_zero", "value": "0" }),
        ),
        (
            json!({ "distance_mm": "tall" }),
            json!({ "kind": "no_parameter", "name": "tall" }),
        ),
        (
            json!({ "direction": "up" }),
            json!({ "kind": "not_a_choice", "choices": ["normal", "reverse", "symmetric"] }),
        ),
        (json!({ "body": "mian" }), Value::Null),
    ] {
        assert_eq!(
            reason(why("set_feature", &set(fields.clone()))),
            expected,
            "{fields}"
        );
    }
}

/// F-214: the same errors, where nobody typed the value that is wrong. A
/// size worked out from others is wrong for this part alone, and a name goes
/// wrong when what it names goes.
#[test]
fn a_value_that_goes_wrong_by_another_change_gets_fixes() {
    let mut path = plate(&Kernel::default(), &[]);
    made(&mut path, "set_parameter", &parameter("plate_t", "5 mm"));
    let sketch = json!({ "part": "plate", "id": "pin_s", "intent": "A round boss",
                         "on": { "plane": "XY" },
                         "entities": [{ "id": "c", "circle": { "centre_mm": [0, 0], "d_mm": 8 } }] });
    let boss = json!({ "part": "plate", "id": "pin", "intent": "The boss", "profile": "pin_s",
                       "distance_mm": { "expr": "plate_t - 3 mm" }, "operation": "add" });
    made(&mut path, "add_sketch", &sketch);
    made(&mut path, "add_extrude", &boss);
    let thin = parameter("plate_t", "2 mm");
    let (err, search) = refused(&mut path, "set_parameter", &thin);
    assert_eq!(err.feature.as_deref(), Some("pin"));
    assert_eq!(
        labels(&search.fixes()),
        [
            "Set plate_t to 3.5 mm instead of 2 mm",
            "Remove pin, and make the change"
        ]
    );
    every_fix_works(&mut path, &search);

    let gone = json!({ "part": "plate", "id": "pin_s" });
    let (err, search) = refused(&mut path, "delete_feature", &gone);
    assert_eq!(err.feature.as_deref(), Some("pin"));
    assert_eq!(err.field.as_deref(), Some("profile"));
    assert_eq!(labels(&search.fixes()), ["Remove pin, and make the change"]);

    // Suppressed, it lets the sketch go, and misses it once it is back.
    let suppressed = |yes: bool| json!({ "part": "plate", "id": "pin", "suppressed": yes });
    made(&mut path, "set_feature", &suppressed(true));
    made(&mut path, "delete_feature", &gone);
    let (err, search) = refused(&mut path, "set_feature", &suppressed(false));
    assert_eq!(err.field.as_deref(), Some("profile"));
    let left_out = "Remove pin, and leave the change out";
    assert_eq!(labels(&search.fixes()), [left_out]);
}

/// F-214: where no rule finds the size that works, a parameter goes part of
/// the way, so that removing something is not all there is.
#[test]
fn a_parameter_goes_part_of_the_way_before_a_feature_goes() {
    let mut path = plate(&Kernel::default(), &[]);
    made(&mut path, "set_parameter", &parameter("between", "14 mm"));
    let slot = json!({ "centre_mm": [0, 0], "between_centres_mm": { "expr": "between - 4 mm" },
                       "width_mm": 4 });
    let sketch = json!({ "part": "plate", "id": "slot_s", "intent": "A slot",
                         "on": { "plane": "XY" }, "entities": [{ "id": "s", "slot": slot }] });
    made(&mut path, "add_sketch", &sketch);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("between", "4 mm"));
    let fixes = search.fixes();
    assert_eq!(
        labels(&fixes),
        [
            "Set between to 9 mm instead of 4 mm",
            "Remove slot_s, and make the change"
        ]
    );
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    every_fix_works(&mut path, &search);
}

/// The same for a count, which stays whole, and for an angle.
#[test]
fn a_count_and_an_angle_go_part_of_the_way_too() {
    let mut path = plate(&Kernel::default(), &[]);
    for (name, value) in [("n", "10"), ("turn", "45 deg")] {
        made(&mut path, "set_parameter", &parameter(name, value));
    }
    let nut = json!({ "centre_mm": [0, 0], "sides": { "expr": "n - 4" }, "across_flats_mm": 8 });
    let sketch = json!({ "part": "plate", "id": "nut_s", "intent": "A pocket for a nut",
                         "on": { "plane": "XY" }, "entities": [{ "id": "h", "polygon": nut }] });
    made(&mut path, "add_sketch", &sketch);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("n", "6"));
    let fixes = search.fixes();
    let gone = "Remove nut_s, and make the change";
    assert_eq!(labels(&fixes), ["Set n to 8 instead of 6", gone]);
    assert_eq!(fixes[0].change, Some(ChangeFate::Corrected));
    assert_eq!(fixes[0].calls[0].input["value"], "8");
    every_fix_works(&mut path, &search);

    let ring = json!({ "part": "plate", "id": "ring", "intent": "A piece of a ring",
                       "profile": "nut_s", "axis": { "axis": "Y" }, "operation": "new",
                       "body": "ring", "angle_deg": { "expr": "turn * 2" } });
    made(&mut path, "add_revolve", &ring);
    let (_, search) = refused(&mut path, "set_parameter", &parameter("turn", "200 deg"));
    let fixes = search.fixes();
    let gone = "Remove ring, and make the change";
    assert_eq!(
        labels(&fixes),
        ["Set turn to 122.5 deg instead of 200 deg", gone]
    );
    assert_eq!(fixes[0].calls[0].input["value"], "122.5 deg");
    every_fix_works(&mut path, &search);
}
