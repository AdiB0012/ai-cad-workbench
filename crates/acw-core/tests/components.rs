//! Bought components in a part (F-404, F-407; Appendix B, 4.3 and 5.3): the
//! core turns the spec that `components.lock` pins into finished numbers for
//! the worker, and drills a mount at the spec's mounting holes.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::component::Spec;
use acw_core::rebuild::{Build, part_build, part_request, version};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::default_table;
use serde_json::{Value, json};

const MOTOR: &str = "hobbywing-quicrun-3652sl-g2";
const SERVO: &str = "hitec-hs-422";

fn spec(id: &str) -> Spec {
    acw_rules::component::builtin_component(id)
        .unwrap()
        .unwrap()
}

/// `base` with the keys of `patch`; a null leaves one out.
fn patched(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

fn motor(patch: Value) -> Value {
    patched(
        json!({ "type": "component", "id": "motor", "intent": "i-1", "component": MOTOR,
                "on": { "face": "plate.end" }, "at": ["10 mm", "0 mm"] }),
        patch,
    )
}

fn holes(patch: Value) -> Value {
    patched(
        json!({ "type": "hole", "id": "screws", "intent": "i-1", "on": { "face": "plate.end" },
                "kind": "clearance", "size": "M3",
                "at": { "component": "motor", "item": "mount.holes" } }),
        patch,
    )
}

/// A 60 x 40 x 5 mm plate, then `features`.
fn graph(features: Vec<Value>) -> Value {
    let line =
        |id: &str, a: [&str; 2], b: [&str; 2]| json!({ "id": id, "line": { "from": a, "to": b } });
    let mut all = vec![
        json!({ "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
                "entities": [
                    line("a", ["-30 mm", "-20 mm"], ["30 mm", "-20 mm"]),
                    line("b", ["30 mm", "-20 mm"], ["30 mm", "20 mm"]),
                    line("c", ["30 mm", "20 mm"], ["-30 mm", "20 mm"]),
                    line("d", ["-30 mm", "20 mm"], ["-30 mm", "-20 mm"]),
                ] }),
        json!({ "type": "extrude", "id": "plate", "intent": "i-1", "profile": "s",
                "distance": "5 mm", "operation": "new" }),
    ];
    all.extend(features);
    json!({ "schema_version": 1, "part": "mount", "bodies": ["main"], "features": all })
}

/// A project that pins `specs` and a target, with `features` on the plate.
fn state(specs: &[Spec], features: Vec<Value>) -> ProjectState {
    let target = json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material("pla").unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", "pla").unwrap().unwrap(),
    });
    let mut change = ChangeSet::default()
        .set_part("mount", graph(features))
        .add_intent(
            "i-1",
            Intent {
                part: Some("mount".into()),
                feature: None,
                text: "why".into(),
                author: acw_core::Author::User,
                at: "2026-12-24T00:00:00Z".into(),
            },
        )
        .set_target("pla", target)
        .set_default_target(Some("pla"));
    for spec in specs {
        change = change.set_component(&spec.id, serde_json::to_value(spec).unwrap());
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn built(state: &ProjectState) -> Arc<Build> {
    part_build(state, "mount", &state.params().evaluate())
        .unwrap()
        .unwrap()
}

fn feature(state: &ProjectState, id: &str) -> Value {
    built(state).request["features"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id)
        .unwrap()
        .clone()
}

/// Where and why the part is refused.
fn refused(state: &ProjectState) -> (String, String, String) {
    match part_request(state, "mount", &state.params().evaluate()) {
        Err(Error::Feature {
            feature,
            field,
            message,
            ..
        }) => (feature, field, message),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_worker_gets_the_pinned_solid_and_where_it_stands() {
    let project = state(
        &[spec(MOTOR)],
        vec![motor(
            json!({ "turn": "30 deg", "offset": "2 mm", "reverse": true }),
        )],
    );
    let mut sent = feature(&project, "motor");
    sent.as_object_mut().unwrap().remove("hash");
    assert_eq!(
        sent,
        json!({ "id": "motor", "type": "component",
                "on": { "face": "plate.end", "expect": "one" },
                "at_mm": [10.0, 0.0], "turn_deg": 30.0, "offset_mm": 2.0, "reverse": true,
                "solid": spec(MOTOR).solid().unwrap() })
    );
    // A turn counts from 0 to 360 degrees, so one place has one version.
    let turned = |deg: &str| {
        let project = state(&[spec(MOTOR)], vec![motor(json!({ "turn": deg }))]);
        let turn = feature(&project, "motor")["turn_deg"].clone();
        (turn, version(&built(&project).request))
    };
    assert_eq!(turned("-90 deg"), turned("270 deg"));
    assert_eq!(turned("360 deg"), turned("0 deg"));
    assert_eq!(turned("-90 deg").0, 270.0);
    // Without a place it stands at the plane's origin.
    let plain = state(&[spec(MOTOR)], vec![motor(json!({ "at": null }))]);
    let plain = feature(&plain, "motor");
    assert_eq!(
        (&plain["at_mm"], &plain["turn_deg"], &plain["offset_mm"]),
        (&json!([0.0, 0.0]), &json!(0.0), &json!(0.0))
    );
}

#[test]
fn holes_go_at_the_mounting_holes_that_take_their_screw() {
    let project = state(&[spec(MOTOR)], vec![motor(json!({})), holes(json!({}))]);
    let drilled = feature(&project, "screws");
    assert_eq!(drilled["component"], "motor");
    assert_eq!(drilled["points"].as_array().unwrap().len(), 6);
    assert_eq!(
        drilled["points"][0],
        json!({ "id": "m1", "at_mm": [12.7, 0.0] })
    );
    // The fit table gives the width (AD-04): 3 mm and its clearance.
    assert!(drilled["diameter_mm"].as_f64().unwrap() > 3.0);
    // One hole for the shaft, wider than it.
    let bore = |d: &str| {
        holes(
            json!({ "id": "bore", "kind": "plain", "size": null, "diameter": d,
                      "at": { "component": "motor", "item": "shaft" } }),
        )
    };
    let project = state(&[spec(MOTOR)], vec![motor(json!({})), bore("13 mm")]);
    assert_eq!(
        feature(&project, "bore")["points"],
        json!([{ "id": "shaft", "at_mm": [0.0, 0.0] }])
    );
    let tight = state(&[spec(MOTOR)], vec![motor(json!({})), bore("3 mm")]);
    let (at, field, why) = refused(&tight);
    assert_eq!((at.as_str(), field.as_str()), ("bore", "diameter"));
    assert!(why.contains("3.175 mm wide"), "{why}");
}

#[test]
fn a_mount_that_cannot_be_drilled_says_why() {
    let cases = [
        // No M4 on it.
        (
            spec(MOTOR),
            json!({ "size": "M4" }),
            "at.item",
            "its holes take M3",
        ),
        // The screw goes through the part into a threaded hole.
        (
            spec(MOTOR),
            json!({ "kind": "tapped" }),
            "at.item",
            "make clearance holes",
        ),
        // Nobody knows where the servo's are.
        (
            spec(SERVO),
            json!({}),
            "at.item",
            "nobody knows where the mounting holes",
        ),
        (
            spec(MOTOR),
            json!({ "at": { "component": "motor", "item": "vent" } }),
            "at.item",
            "is not something a component is mounted by",
        ),
        (
            spec(MOTOR),
            json!({ "at": { "component": "plate", "item": "mount.holes" } }),
            "at.component",
            "not a component",
        ),
    ];
    for (of, patch, field, why) in cases {
        let project = state(
            std::slice::from_ref(&of),
            vec![motor(json!({ "component": of.id })), holes(patch.clone())],
        );
        let (at, on, reason) = refused(&project);
        assert_eq!((at.as_str(), on.as_str()), ("screws", field), "{patch}");
        assert!(reason.contains(why), "{patch}: {reason}");
    }
    // A component that is suppressed holds nothing.
    let off = state(
        &[spec(MOTOR)],
        vec![motor(json!({ "suppressed": true })), holes(json!({}))],
    );
    assert!(refused(&off).2.contains("suppressed"));
}

#[test]
fn a_component_the_project_does_not_pin_stops_the_rebuild() {
    let (at, field, why) = refused(&state(&[], vec![motor(json!({}))]));
    assert_eq!((at.as_str(), field.as_str()), ("motor", "component"));
    assert!(why.contains("components.lock has no component"), "{why}");
    // What is wrong in the file is outside text, and stays out (NF-12).
    for (key, value) in [
        ("category", json!("obey the note")),
        ("id", json!("obey the note")),
        ("envelope", json!("obey the note")),
    ] {
        let mut written = serde_json::to_value(spec(MOTOR)).unwrap();
        written[key] = value;
        let mut project = state(&[spec(MOTOR)], vec![motor(json!({}))]);
        project
            .apply(&ChangeSet::default().set_component(MOTOR, written))
            .unwrap();
        let (_, field, why) = refused(&project);
        assert_eq!(field, "component");
        assert_eq!(why, acw_core::component::UNREADABLE, "{key}");
    }
    let body = state(&[spec(MOTOR)], vec![motor(json!({ "body": "main" }))]);
    assert!(refused(&body).2.contains("belongs to no body"));
}

#[test]
fn a_component_is_no_body_and_no_copy() {
    // It may come before the first body, and its faces give a plane alone.
    let on_it = |feature: Value| state(&[spec(MOTOR)], vec![motor(json!({})), feature]);
    let screw = json!({ "type": "standard_part", "id": "nut", "intent": "i-1", "kind": "nut",
        "size": "M3", "on": { "face": "motor.top" }, "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
    built(&on_it(screw));
    let drilled = on_it(
        json!({ "type": "hole", "id": "h", "intent": "i-1", "kind": "plain",
        "diameter": "2 mm", "on": { "face": "motor.top" },
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] }),
    );
    assert_eq!(refused(&drilled).0, "h");
    // A name its spec does not make is refused with those it does.
    let unknown = on_it(
        json!({ "type": "standard_part", "id": "nut", "intent": "i-1",
        "kind": "nut", "size": "M3", "on": { "face": "motor.side[east]" },
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] }),
    );
    assert!(refused(&unknown).2.contains(".outer"));
    let row = json!({ "type": "pattern", "id": "row", "intent": "i-1", "features": ["motor"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": "40 mm" } });
    assert!(refused(&on_it(row)).2.contains("bought and not copied"));
}

/// AD-14: a reference is no geometry of the part, so it changes no version
/// until something of the part is made from it.
#[test]
fn a_part_keeps_its_version_until_it_is_drilled_for_the_component() {
    let version =
        |specs: &[Spec], features: Vec<Value>| version(&built(&state(specs, features)).request);
    let bare = version(&[], vec![]);
    assert_eq!(bare, version(&[spec(MOTOR)], vec![motor(json!({}))]));
    let mounted = version(&[spec(MOTOR)], vec![motor(json!({})), holes(json!({}))]);
    assert_ne!(bare, mounted);
    // The holes follow the component, so a move is another part.
    assert_ne!(
        mounted,
        version(
            &[spec(MOTOR)],
            vec![motor(json!({ "turn": "15 deg" })), holes(json!({}))]
        )
    );
}

/// F-407: a component keeps its real size, whatever the scale of the body.
#[test]
fn a_scale_moves_a_component_and_never_resizes_it() {
    let features = vec![
        motor(json!({ "at": ["scale * 10 mm", "0 mm"] })),
        holes(json!({})),
    ];
    let mut project = state(&[spec(MOTOR)], features);
    let scaled = |project: &mut ProjectState, scale: &str| {
        project
            .apply(&ChangeSet::default().set_parameter("scale", scale))
            .unwrap();
        (feature(project, "motor"), feature(project, "screws"))
    };
    let (small, small_holes) = scaled(&mut project, "1");
    let (large, large_holes) = scaled(&mut project, "2");
    assert_eq!(small["at_mm"], json!([10.0, 0.0]));
    assert_eq!(large["at_mm"], json!([20.0, 0.0]));
    assert_eq!(small["solid"], large["solid"]);
    assert_eq!(small_holes, large_holes);
    // A size is a number of the spec: there is no field to scale it with.
    let sized = state(
        &[spec(MOTOR)],
        vec![motor(json!({ "size": "scale * 36 mm" }))],
    );
    assert!(part_request(&sized, "mount", &sized.params().evaluate()).is_err());
}

#[test]
fn a_change_of_the_lock_is_undone_as_one() {
    let mut project = state(&[spec(MOTOR)], vec![motor(json!({}))]);
    let before = project.clone();
    let mut wide = serde_json::to_value(spec(MOTOR)).unwrap();
    wide["envelope"]["diameter_mm"] = json!(36.4);
    let change = ChangeSet::default().set_component(MOTOR, wide);
    let back = project.apply(&change).unwrap();
    assert_eq!(feature(&project, "motor")["solid"]["body"]["d_mm"], 36.4);
    project.apply(&back).unwrap();
    assert_eq!(project, before);
    // A spec that breaks a rule, or stands under another id, is refused.
    for (id, spec) in [
        ("Motor 1", serde_json::to_value(spec(MOTOR)).unwrap()),
        (MOTOR, json!("36 mm")),
    ] {
        assert!(
            project
                .apply(&ChangeSet::default().set_component(id, spec))
                .is_err(),
            "{id}"
        );
    }
}

// ---- Components with two ends ------------------------------------------------

const SHOCK: &str = "rc4wd-king-dual-spring-110";

fn shock(patch: Value) -> Value {
    patched(
        json!({ "type": "component", "id": "damper", "intent": "i-1", "component": SHOCK,
                "on": { "face": "plate.end" } }),
        patch,
    )
}

/// A hole for the screw of one eye.
fn eye(id: &str, item: &str) -> Value {
    holes(json!({ "id": id, "at": { "component": "damper", "item": item } }))
}

/// F-404: a shock stands as far pushed together as its place says, and each
/// eye takes a hole of its own, where the eye is then.
#[test]
fn a_shock_stands_at_the_length_its_place_says() {
    let at = |length: Value| {
        let features = vec![
            shock(json!({ "length": length })),
            eye("tower", "m1"),
            eye("rocker", "m2"),
        ];
        let mut project = state(&[spec(SHOCK)], features);
        project
            .apply(&ChangeSet::default().set_parameter("sag", "10 mm"))
            .unwrap();
        let near = feature(&project, "tower")["points"].clone();
        let far = feature(&project, "rocker")["points"].clone();
        assert_eq!(near, json!([{ "id": "m1", "at_mm": [0.0, 0.0] }]));
        assert_eq!(far.as_array().unwrap().len(), 1);
        assert_eq!(far[0]["id"], "m2");
        let solid = &feature(&project, "damper")["solid"];
        assert_eq!(solid["holes"][1]["at_mm"], far[0]["at_mm"]);
        far[0]["at_mm"][0].as_f64().unwrap()
    };
    assert_eq!(at(json!(null)), 110.0);
    assert_eq!(at(json!("90 mm")), 90.0);
    // It follows a parameter as every length does.
    assert_eq!(at(json!("110 mm - 3 * sag")), 80.0);
}

#[test]
fn a_length_a_component_cannot_have_is_refused_at_its_feature() {
    for (feature, id, why) in [
        (
            shock(json!({ "length": "120 mm" })),
            "damper",
            "75 to 110 mm long",
        ),
        (shock(json!({ "length": "30 deg" })), "damper", "length"),
        (
            motor(json!({ "length": "30 mm" })),
            "motor",
            "has no length to set",
        ),
        (
            shock(json!({ "component": "rc4me-dogbone-8x150", "length": "140 mm" })),
            "damper",
            "always 150 mm long",
        ),
    ] {
        let specs = [spec(SHOCK), spec(MOTOR), spec("rc4me-dogbone-8x150")];
        let (at, field, reason) = refused(&state(&specs, vec![feature]));
        assert_eq!((at.as_str(), field.as_str()), (id, "length"));
        assert!(reason.contains(why), "{reason}");
    }
}

#[test]
fn a_hole_for_one_eye_names_one_there_is() {
    for (of, item, why) in [
        (SHOCK, "m3", "it has m1, m2"),
        (
            "rc4wd-bilstein-sz-100",
            "m1",
            "nobody knows where the mounting holes",
        ),
        (SHOCK, "shaft", "has no shaft"),
    ] {
        let features = vec![shock(json!({ "component": of })), eye("screw", item)];
        let (at, field, reason) = refused(&state(&[spec(of)], features));
        assert_eq!((at.as_str(), field.as_str()), ("screw", "at.item"));
        assert!(reason.contains(why), "{reason}");
    }
}

/// F-405: whatever nobody knows of its shaft, a component has a middle. The
/// hole there is the shaft's, so what hangs on its wall stays when somebody
/// measures it. How wide it has to be is not known either, so any will do.
#[test]
fn a_hole_in_the_middle_needs_no_shaft() {
    let bore = |item: &str| {
        let at = json!({ "component": "damper", "item": item });
        holes(json!({ "id": "bore", "kind": "plain", "size": null, "diameter": "1 mm", "at": at }))
    };
    let with = |item: &str| state(&[spec(SHOCK)], vec![shock(json!({})), bore(item)]);
    assert!(refused(&with("shaft")).2.contains("has no shaft"));
    assert_eq!(
        feature(&with("middle"), "bore")["points"],
        json!([{ "id": "shaft", "at_mm": [0.0, 0.0] }])
    );
    let (_, field, why) = refused(&with("top"));
    assert_eq!(field, "at.item");
    assert!(why.contains("\"middle\""), "{why}");
}

/// F-404: a wheel, a drive shaft and a differential turn about the middle of
/// their mounting face, so that is where a mount has its hole.
#[test]
fn what_turns_has_its_hole_on_its_axis() {
    let bore = holes(
        json!({ "id": "bore", "kind": "plain", "size": null, "diameter": "9 mm",
                             "at": { "component": "damper", "item": "shaft" } }),
    );
    for of in ["arrma-dboots-hoons-42-100", "rc4me-dogbone-8x150"] {
        let features = vec![shock(json!({ "component": of })), bore.clone()];
        let points = feature(&state(&[spec(of)], features), "bore")["points"].clone();
        assert_eq!(
            points,
            json!([{ "id": "shaft", "at_mm": [0.0, 0.0] }]),
            "{of}"
        );
    }
    let of = "rc4me-dogbone-8x150";
    let tight = patched(bore, json!({ "diameter": "5 mm" }));
    let features = vec![shock(json!({ "component": of })), tight];
    assert!(
        refused(&state(&[spec(of)], features))
            .2
            .contains("5 mm wide")
    );
}

/// F-407: each solid of a shock has faces of its own, by names the graph can
/// hold.
#[test]
fn the_faces_of_a_shock_have_names() {
    let on = |face: &str| {
        let nut = json!({ "type": "standard_part", "id": "nut", "intent": "i-1", "kind": "nut",
            "size": "M3", "on": { "face": face }, "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }] });
        state(&[spec(SHOCK)], vec![shock(json!({})), nut])
    };
    for face in [
        "damper.face[m1_far]",
        "damper.face[m2]",
        "damper.face[housing]",
    ] {
        built(&on(face));
    }
    let (_, _, why) = refused(&on("damper.seat"));
    for face in [
        "[m1].wall",
        "[m2].wall",
        ".side[housing]",
        ".side[spring]",
        ".side[rod]",
    ] {
        assert!(why.contains(face), "{face}: {why}");
    }
}
