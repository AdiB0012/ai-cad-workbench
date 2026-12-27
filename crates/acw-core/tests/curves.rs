//! Smooth curves in a sketch (F-101): a spline through points and a wing by
//! its NACA number reach the worker as the control points the core worked out
//! (AD-04), keep the names of their sides (F-106; Appendix B, 5.1), and are
//! refused when they cannot be.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::explain::Rule;
use acw_core::fits::{TailUse, moved_sizes};
use acw_core::rebuild::{Build, part_build};
use acw_core::spline::Spline;
use acw_core::{ChangeSet, Error, Intent, ProjectState, Why};
use acw_rules::fit::default_table;
use acw_rules::worked::What;
use serde_json::{Value, json};

type P = [f64; 2];

/// A target as `targets.lock` pins it. `line_mm` is how wide its printer lays
/// a line; an imported printer does not say.
fn target(material: &str, line_mm: Option<f64>) -> Value {
    let table = default_table("bambu-lab-p1s", material).unwrap().unwrap();
    let defaults = line_mm
        .map(|mm| json!([{ "nozzle_mm": 0.4, "layer_height_mm": 0.2, "line_width_mm": mm }]));
    json!({
        "printer": { "id": "bambu-lab-p1s", "print_defaults": defaults.unwrap_or(json!([])) },
        "material": acw_rules::builtin_material(material).unwrap().unwrap(),
        "nozzle": { "diameter_mm": 0.4 }, "fit_table": table,
    })
}

/// A part whose sketch `s` holds `entities`, extruded 6 mm, then `more`.
fn state(entities: Value, more: Vec<Value>, target: Option<Value>) -> ProjectState {
    let mut features = vec![
        json!({ "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" },
                "entities": entities }),
        json!({ "type": "extrude", "id": "body", "intent": "i", "profile": "s",
                "distance": "6 mm", "operation": "new" }),
    ];
    features.extend(more);
    let intent = Intent {
        part: Some("wing".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-27T00:00:00Z".into(),
    };
    let mut change = ChangeSet::default()
        .set_parameter("chord", "45 mm")
        .set_part(
            "wing",
            json!({ "schema_version": 1, "part": "wing", "bodies": ["main"],
                    "features": features }),
        )
        .add_intent("i", intent);
    if let Some(target) = target {
        change = change
            .set_target("mine", target)
            .set_default_target(Some("mine"));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn build(state: &ProjectState) -> Result<Arc<Build>, Error> {
    let values = state.params().evaluate();
    part_build(state, "wing", &values).map(Option::unwrap)
}

/// The curves the worker gets for `entities`.
fn curves(entities: Value) -> Vec<Value> {
    let build = build(&state(entities, vec![], None)).unwrap();
    let curves = &build.request["features"][0]["entities"];
    curves.as_array().unwrap().clone()
}

/// The field, the message and the reason of a refused sketch.
fn refused(entities: Value) -> (String, String, Option<Why>) {
    match build(&state(entities, vec![], None)) {
        Err(Error::Feature {
            field,
            message,
            why,
            ..
        }) => (field, message, why.map(|why| *why)),
        other => panic!("not refused: {other:?}"),
    }
}

fn spline(patch: Value) -> Value {
    let points = json!([["0 mm", "0 mm"], ["20 mm", "10 mm"], ["40 mm", "0 mm"]]);
    entity("c", "spline", json!({ "points": points }), patch)
}

fn wing(patch: Value) -> Value {
    let base = json!({ "naca": "6412", "leading_edge": ["0 mm", "0 mm"], "chord": "chord" });
    entity("w", "wing", base, patch)
}

fn entity(id: &str, kind: &str, mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        base[key] = value.clone();
    }
    json!({ "id": id, kind: base })
}

fn drawn(curve: &Value) -> Spline {
    Spline::from_request(&curve["spline"]).unwrap()
}

/// Where a curve starts and ends, and which way it runs there, one long.
fn ends(curve: &Spline) -> [(P, P); 2] {
    let way = |a: P, b: P| {
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        [(b[0] - a[0]) / long, (b[1] - a[1]) / long]
    };
    let pieces = curve.pieces();
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    [
        (first[0], way(first[0], first[1])),
        (last[3], way(last[2], last[3])),
    ]
}

fn close(a: P, b: P) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
}

/// The area inside a closed outline of splines and lines, exact for cubics.
fn area(curves: &[Value]) -> f64 {
    let cross = |a: P, b: P| a[0] * b[1] - a[1] * b[0];
    let line = |curve: &Value| -> f64 {
        let at = |key: &str| -> P { serde_json::from_value(curve["line"][key].clone()).unwrap() };
        cross(at("from_mm"), at("to_mm")) / 2.0
    };
    let smooth = |[a, b, c, d]: [P; 4]| {
        (6.0 * cross(a, b)
            + 3.0 * cross(a, c)
            + cross(a, d)
            + 3.0 * cross(b, c)
            + 3.0 * cross(b, d)
            + 6.0 * cross(c, d))
            / 20.0
    };
    let of = |curve: &Value| match curve.get("spline") {
        Some(_) => drawn(curve).pieces().into_iter().map(smooth).sum(),
        None => line(curve),
    };
    curves.iter().map(of).sum()
}

#[test]
fn a_spline_reaches_the_worker_as_one_curve_through_its_points() {
    let curves = curves(json!([spline(json!({}))]));
    assert_eq!(curves.len(), 1);
    assert_eq!(curves[0]["id"], "c");
    let curve = drawn(&curves[0]);
    assert!(!curve.closed);
    assert_eq!(curve.pieces()[0][0], [0.0, 0.0]);
    assert!(close(curve.pieces()[0][3], [20.0, 10.0]));
    assert!(close(curve.pieces()[1][3], [40.0, 0.0]));
}

#[test]
fn a_closed_spline_is_a_profile_by_itself() {
    let points = json!([
        ["-20 mm", "0 mm"],
        ["0 mm", "-chord / 3"],
        ["20 mm", "0 mm"],
        ["0 mm", "15 mm"]
    ]);
    let curves = curves(json!([spline(json!({ "points": points, "closed": true }))]));
    let curve = drawn(&curves[0]);
    assert!(curve.closed);
    assert_eq!((curve.poles.len(), curve.knots.len()), (4, 5));
    // The parameter moves the point.
    assert!(close(curve.pieces()[1][0], [0.0, -15.0]));
}

#[test]
fn an_end_takes_an_angle() {
    let given = json!({ "start_angle": "90 deg", "end_angle": "-90 deg" });
    let curve = drawn(&curves(json!([spline(given)]))[0]);
    let [(_, start), (_, end)] = ends(&curve);
    assert!(close(start, [0.0, 1.0]), "{start:?}");
    assert!(close(end, [0.0, -1.0]), "{end:?}");
}

/// The curve leaves a line, and runs into an arc, without a kink, whichever
/// way round these are drawn.
#[test]
fn a_smooth_end_carries_on_the_line_or_the_arc_it_meets() {
    let (from, to) = (["-30 mm", "-40 mm"], ["0 mm", "0 mm"]);
    let lines = [
        json!({ "id": "l", "line": { "from": from, "to": to } }),
        json!({ "id": "l", "line": { "from": to, "to": from } }),
    ];
    // A half circle about (50, 0): from the left over the top, so upward at
    // its left end.
    let (left, top, right) = (["40 mm", "0 mm"], ["50 mm", "10 mm"], ["60 mm", "0 mm"]);
    let arcs = [
        json!({ "id": "a", "arc": { "from": left, "through": top, "to": right } }),
        json!({ "id": "a", "arc": { "from": right, "through": top, "to": left } }),
    ];
    for (line, arc) in lines.iter().zip(&arcs) {
        let drawn = |smooth: &str| {
            let curves = curves(json!([line, spline(json!({ "smooth": smooth })), arc]));
            ends(&drawn(&curves[1]))
        };
        let [(_, start), (_, end)] = drawn("both");
        assert!(close(start, [0.6, 0.8]), "{start:?}");
        assert!(close(end, [0.0, 1.0]), "{end:?}");
        let [(_, start), (_, free)] = drawn("start");
        assert!(close(start, [0.6, 0.8]) && !close(free, end));
        let [(_, free), (_, end)] = drawn("end");
        assert!(close(end, [0.0, 1.0]) && !close(free, start));
    }
    // With a direction, two points are enough.
    let two = json!({ "points": [["0 mm", "0 mm"], ["40 mm", "0 mm"]], "smooth": "start" });
    let curves = curves(json!([lines[0], spline(two)]));
    assert!(close(ends(&drawn(&curves[1]))[0].1, [0.6, 0.8]));
}

#[test]
fn a_spline_that_cannot_be_names_its_field() {
    let points = |points: Value| json!({ "points": points });
    let line = json!({ "id": "l", "line": { "from": ["0 mm", "0 mm"], "to": ["0 mm", "-9 mm"] } });
    let other = json!({ "id": "d", "spline": { "points": [["0 mm", "0 mm"], ["-9 mm", "4 mm"],
                        ["-20 mm", "0 mm"]] } });
    let cases = [
        (
            json!([spline(points(json!([["0 mm", "0 mm"], ["1 mm", "0 mm"]])))]),
            "entities[0].spline.points",
            "through 3 to 100 points",
        ),
        (
            json!([spline(points(json!([
                ["0 mm", "0 mm"],
                ["0 mm", "0 mm"],
                ["1 mm", "0 mm"]
            ])))]),
            "entities[0].spline.points[1]",
            "points[0] and points[1] are one place",
        ),
        (
            json!([spline(
                json!({ "closed": true, "points": [["0 mm", "0 mm"], ["9 mm", "0 mm"],
                    ["9 mm", "9 mm"], ["0 mm", "0 mm"]] })
            )]),
            "entities[0].spline.points[3]",
            "leave the last one out",
        ),
        (
            json!([spline(points(json!([
                ["0 mm", "0 mm"],
                ["20 mm", "0 mm"],
                ["20 mm", "10 mm"],
                ["10 mm", "10 mm"],
                ["10 mm", "-10 mm"]
            ])))]),
            "entities[0].spline.points",
            "between points[0] and points[1] it meets the stretch between points[3] and points[4]",
        ),
        (
            json!([spline(json!({ "closed": true, "start_angle": "0 deg" }))]),
            "entities[0].spline",
            "a closed curve has no ends",
        ),
        (
            json!([
                line,
                spline(json!({ "smooth": "start", "start_angle": "0 deg" }))
            ]),
            "entities[1].spline.start_angle",
            "give one of the two",
        ),
        (
            json!([line, spline(json!({ "smooth": "end" }))]),
            "entities[1].spline.smooth",
            "no line or arc ends at its end at (40, 0) mm",
        ),
        (
            json!([line, { "id": "m", "line": { "from": ["0 mm", "0 mm"], "to": ["-9 mm", "0 mm"] } },
                   spline(json!({ "smooth": "start" }))]),
            "entities[2].spline.smooth",
            "more than one line or arc ends at its end at (0, 0) mm",
        ),
        (
            json!([other, spline(json!({ "smooth": "start" }))]),
            "entities[1].spline.smooth",
            "draw both as one spline",
        ),
        (
            json!([spline(json!({ "end_angle": "3 mm" }))]),
            "entities[0].spline.end_angle",
            "3 mm",
        ),
    ];
    for (entities, field, says) in cases {
        let (at, message, _) = refused(entities);
        assert_eq!(at, field, "{message}");
        assert!(message.contains(says), "{message}");
    }
}

#[test]
fn a_wing_reaches_the_worker_as_its_three_sides() {
    let curves = curves(json!([wing(json!({}))]));
    let ids: Vec<&str> = curves.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["w.upper", "w.lower", "w.trailing"]);
    let (upper, lower) = (drawn(&curves[0]), drawn(&curves[1]));
    let ([(tail, _), (nose, down)], [(start, on), (end, _)]) = (ends(&upper), ends(&lower));
    // Smooth round the nose, which stands square to the middle line there:
    // it leaves with a slope of 2 m / p = 0.3.
    assert_eq!((nose, start), ([0.0, 0.0], [0.0, 0.0]));
    assert!(close(down, on));
    let long = 1.09f64.sqrt();
    assert!((down[0] - 0.3 / long).abs() < 1e-4 && (down[1] + 1.0 / long).abs() < 1e-4);
    // The tail is flat, and closes the outline exactly.
    assert_eq!(curves[2]["line"]["from_mm"], json!(end));
    assert_eq!(curves[2]["line"]["to_mm"], json!(tail));
    // Without a target it is as thick as the published one: 0.0252 % of the
    // chord for each percent of thickness.
    let apart = (tail[0] - end[0]).hypot(tail[1] - end[1]);
    assert!((apart - 0.00252 * 45.0).abs() < 1e-9, "{apart}");
}

/// The area is the thickness times the integral of the published terms, a
/// little more for the bow of the middle line; the smooth curves hold it.
#[test]
fn a_wing_has_the_area_of_the_published_profile() {
    let of = |naca: &str| {
        area(&curves(json!([wing(
            json!({ "naca": naca, "chord": "100 mm" })
        )])))
    };
    let terms = 0.2969 / 1.5 - 0.1260 / 2.0 - 0.3516 / 3.0 + 0.2843 / 4.0 - 0.1015 / 5.0;
    for (naca, thickness) in [("0012", 0.12), ("0006", 0.06), ("0021", 0.21)] {
        let want = 10.0 * thickness * terms * 1e4;
        assert!((of(naca) / want - 1.0).abs() < 1e-5, "{naca}: {}", of(naca));
    }
    let bowed = of("6412") / (1.2 * terms * 1e4);
    assert!((1.0..1.02).contains(&bowed), "{bowed}");
}

#[test]
fn a_wing_turns_about_its_nose_and_lies_upside_down() {
    let corner = |patch: Value| {
        let curves = curves(json!([wing(patch)]));
        let up = curves
            .iter()
            .find(|c| c["id"] == "w.upper")
            .unwrap()
            .clone();
        let points: Vec<P> = drawn(&up).pieces().iter().map(|piece| piece[0]).collect();
        (area(&curves), points[points.len() / 2])
    };
    let (plain, top) = corner(json!({}));
    assert!(plain > 0.0 && top[1] > 0.0);
    let turned = json!({ "angle": "90 deg", "leading_edge": ["3 mm", "4 mm"] });
    let (same, side) = corner(turned);
    assert!((same - plain).abs() < 1e-9);
    assert!(close(side, [3.0 - top[1], 4.0 + top[0]]), "{side:?}");
    // The published upper side then lies below, and the outline still runs
    // counter-clockwise.
    let (flipped, below) = corner(json!({ "flipped": true }));
    assert!((flipped - plain).abs() < 1e-9);
    assert!(below[1] < 0.0);
}

fn tail(patch: Value, target: Option<Value>) -> TailUse {
    let build = build(&state(json!([wing(patch)]), vec![], target)).unwrap();
    assert_eq!(build.tails.len(), 1);
    build.tails[0].clone()
}

#[test]
fn the_tail_is_the_thinnest_wall_the_target_prints() {
    let p1s = || Some(target("pla", Some(0.42)));
    let free = tail(json!({}), p1s());
    // Two lines of 0.42 mm for PLA.
    assert!((free.thickness_mm - 0.84).abs() < 1e-9, "{free:?}");
    assert_eq!((free.feature.as_str(), free.wing.as_str()), ("s", "w"));
    assert_eq!((free.given, free.too_thin_for()), (false, None));
    // An imported printer does not say how wide its lines are: as the nozzle.
    let imported = tail(json!({}), Some(target("pla", None)));
    assert!((imported.thickness_mm - 0.8).abs() < 1e-9, "{imported:?}");
    // A large wing keeps the published tail, which is thicker.
    let large = tail(json!({ "chord": "500 mm" }), p1s());
    assert!((large.thickness_mm - 1.26).abs() < 1e-9, "{large:?}");
    // On a small one it stays at half the profile's thickness, and says so.
    let small = tail(json!({ "chord": "10 mm" }), p1s());
    assert!((small.thickness_mm - 0.6).abs() < 1e-9, "{small:?}");
    assert!((small.too_thin_for().unwrap() - 0.84).abs() < 1e-9);
    // A given one is taken, and may be too thin to print.
    let given = tail(json!({ "trailing_edge": "0.5 mm" }), p1s());
    assert_eq!((given.thickness_mm, given.given), (0.5, true));
    assert!(given.too_thin_for().is_some());
    assert_eq!(
        tail(json!({ "trailing_edge": "0.5 mm" }), None).too_thin_for(),
        None
    );
}

/// F-208: a tail that is the thinnest wall says so. One number stands for a
/// sketch, and none for a tail that the design gives.
#[test]
fn the_tail_says_what_it_is_made_of() {
    let why = |entities: Value| {
        let state = state(entities, vec![], Some(target("pla", Some(0.42))));
        acw_core::explain::drawn(&state, "wing", &state.params().evaluate()).unwrap()
    };
    let small = json!({ "chord": "10 mm", "leading_edge": ["0 mm", "50 mm"] });
    let mut second = wing(small.clone());
    second["id"] = json!("w2");
    let all = why(json!([second, wing(json!({}))]));
    assert_eq!(all.len(), 1);
    assert_eq!(
        (all[0].feature.as_str(), all[0].rule),
        ("s", Rule::WingTail)
    );
    let [tail] = &all[0].numbers[..] else {
        panic!("{all:?}");
    };
    assert_eq!(tail.name, "trailing_edge_mm");
    let line = &tail.terms[0];
    assert_eq!(
        (line.what, line.times, line.value),
        (What::LineWidth, 2.0, 0.42)
    );
    assert!(!line.sources.is_empty());
    assert!(why(json!([wing(small)]))[0].numbers[0].terms.is_empty());
    assert!(why(json!([wing(json!({ "trailing_edge": "1 mm" }))])).is_empty());
}

/// F-805: another target moves the tail nobody gave a thickness.
#[test]
fn another_target_moves_the_tail() {
    let moved = |patch: Value| {
        let before = state(
            json!([wing(patch)]),
            vec![],
            Some(target("pla", Some(0.42))),
        );
        let mut after = before.clone();
        let wider = ChangeSet::default().set_target("mine", target("pla", Some(0.6)));
        after.apply(&wider).unwrap();
        moved_sizes(&before, &after)
    };
    let sizes = moved(json!({}));
    assert_eq!(sizes.len(), 1);
    assert_eq!(sizes[0].feature, "s");
    assert_eq!(sizes[0].sizes[0].size, "trailing_edge_mm");
    assert!(moved(json!({ "trailing_edge": "1 mm" })).is_empty());

    // Two wings in one sketch are one size, the thicker tail of the two, and
    // nothing moves when nothing changed.
    let mut flap = wing(json!({ "naca": "0006", "chord": "20 mm",
                                "leading_edge": ["0 mm", "50 mm"] }));
    flap["id"] = json!("flap");
    for entities in [[wing(json!({})), flap.clone()], [flap, wing(json!({}))]] {
        let before = state(json!(entities), vec![], Some(target("pla", Some(0.42))));
        assert_eq!(moved_sizes(&before, &before), vec![]);
        let mut after = before.clone();
        let wider = ChangeSet::default().set_target("mine", target("pla", Some(0.6)));
        after.apply(&wider).unwrap();
        let sizes = moved_sizes(&before, &after);
        assert_eq!((sizes.len(), sizes[0].sizes.len()), (1, 1));
        let size = &sizes[0].sizes[0];
        assert_eq!((size.was_mm, size.now_mm), (0.84, 1.2));
    }
}

#[test]
fn a_wing_that_cannot_be_names_its_field() {
    for naca in ["641", "23012", "6400", "0412", "naca"] {
        let (at, message, why) = refused(json!([wing(json!({ "naca": naca }))]));
        assert_eq!(at, "entities[0].wing.naca");
        assert!(message.contains(naca), "{message}");
        assert_eq!(why, Some(Why::NotAProfile));
    }
    let (at, message, why) = refused(json!([wing(json!({ "trailing_edge": "3 mm" }))]));
    assert_eq!(at, "entities[0].wing.trailing_edge");
    assert!(message.contains("it takes 2.7 mm at most"), "{message}");
    let (least, most) = ("0".to_string(), "2.7".to_string());
    assert_eq!(why, Some(Why::OutOfRange { least, most }));
    assert!(
        build(&state(
            json!([wing(json!({ "trailing_edge": "2.7 mm" }))]),
            vec![],
            None
        ))
        .is_ok()
    );
    let (at, _, _) = refused(json!([wing(json!({ "chord": "0 mm" }))]));
    assert_eq!(at, "entities[0].wing.chord");
}

/// A side that runs over itself is no outline, though the kernel builds it.
/// Among all numbers only a thick tail on a profile that bows out at nine
/// tenths does that, and the published tail never does.
#[test]
fn a_wing_whose_side_crosses_itself_is_refused() {
    let thick = wing(json!({ "naca": "8935", "trailing_edge": "7.8 mm" }));
    let (at, message, why) = refused(json!([thick]));
    assert_eq!((at.as_str(), why), ("entities[0].wing.trailing_edge", None));
    assert!(message.contains("a NACA 8935"), "{message}");
    assert!(message.contains("take a thinner tail"), "{message}");
    // The tail that prints is as much too thick on a very small wing.
    let small = state(
        json!([wing(json!({ "naca": "8935", "chord": "4 mm" }))]),
        vec![],
        Some(target("pla", Some(0.42))),
    );
    let message = build(&small).unwrap_err().to_string();
    assert!(message.contains("take a longer chord"), "{message}");
    for naca in ["8935", "9999", "9199", "1101", "6412"] {
        let published = json!([wing(json!({ "naca": naca, "chord": "500 mm" }))]);
        assert!(build(&state(published, vec![], None)).is_ok(), "{naca}");
    }
}

/// F-106: the sides have names of their own, so a later feature finds them.
#[test]
fn a_face_is_named_after_the_side_of_a_wing_and_after_a_spline() {
    let on = |face: &str| {
        vec![
            json!({ "type": "sketch", "id": "t", "intent": "i", "on": { "face": face },
                     "entities": [{ "id": "q", "point": { "at": ["0 mm", "0 mm"] } }] }),
        ]
    };
    let entities = || json!([wing(json!({}))]);
    let named = |entities: Value, face: &str| build(&state(entities, on(face), None));
    for side in ["upper", "lower", "trailing"] {
        assert!(
            named(entities(), &format!("body.side[w.{side}]")).is_ok(),
            "{side}"
        );
    }
    let wrong = named(entities(), "body.side[w]").unwrap_err().to_string();
    assert!(wrong.contains("\"w\" is a wing"), "{wrong}");
    assert!(wrong.contains("upper, lower, trailing"), "{wrong}");
    let round = || json!([spline(json!({ "closed": true }))]);
    assert!(named(round(), "body.side[c]").is_ok());
    assert!(named(round(), "body.side[c.upper]").is_err());
}

#[test]
fn a_path_is_an_open_spline_and_never_a_closed_curve() {
    let sweep = |path: Value| {
        let sketch = json!({ "type": "sketch", "id": "p", "intent": "i", "on": { "plane": "XZ" },
                             "entities": [path] });
        let sweep = json!({ "type": "sweep", "id": "swept", "intent": "i", "profile": "s",
                            "path": "p", "operation": "add" });
        build(&state(json!([wing(json!({}))]), vec![sketch, sweep], None))
    };
    assert!(sweep(spline(json!({}))).is_ok());
    for closed in [spline(json!({ "closed": true })), wing(json!({}))] {
        let refused = sweep(closed).unwrap_err().to_string();
        assert!(refused.contains("which is closed"), "{refused}");
    }
}
