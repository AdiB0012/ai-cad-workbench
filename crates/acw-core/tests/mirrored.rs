//! A part that is the mirror image of another one and follows it (Appendix B,
//! section 2; architecture, "Mirrored parts").

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use acw_core::component::Spec;
use acw_core::graph::BasePlane;
use acw_core::mirrored::{self, Mirrored};
use acw_core::rebuild::{part_build, part_request, part_version};
use acw_core::transaction::{NoJournal, Source, Transactions};
use acw_core::{ChangeSet, Element, Error, Intent, Placement, Pose, ProjectState};
use acw_rules::component::InImage;
use acw_rules::fit::default_table;
use serde_json::{Value, json};

fn why() -> Intent {
    Intent {
        part: None,
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-29T00:00:00Z".into(),
    }
}

fn target(material: &str) -> Value {
    json!({
        "printer": { "id": "bambu-lab-p1s" },
        "material": acw_rules::builtin_material(material).unwrap().unwrap(),
        "fit_table": default_table("bambu-lab-p1s", material).unwrap().unwrap(),
    })
}

/// A plate of 60 x 40 x 10 mm, then `features` on it.
fn pod(features: &[Value]) -> Value {
    let mut all = vec![
        json!({ "type": "sketch", "id": "s", "intent": "why", "on": { "plane": "XY" },
                "entities": [{ "id": "p", "rect": { "centre": ["0 mm", "0 mm"],
                               "length": "60 mm", "width": "40 mm" } }] }),
        json!({ "type": "extrude", "id": "plate", "intent": "why", "profile": "s",
                "distance": "wall_t", "operation": "new" }),
    ];
    all.extend(features.iter().cloned());
    json!({ "schema_version": 1, "part": "pod_left", "name": "Left pod", "bodies": ["main"],
            "aliases": { "top": "plate.end" }, "features": all })
}

fn insert() -> Value {
    json!({ "type": "hole", "id": "seat", "intent": "why", "on": { "face": "top" },
            "kind": "heat_insert", "size": "M3x5.7",
            "at": [{ "id": "a", "at": ["10 mm", "8 mm"] }] })
}

fn text(said: &str) -> Value {
    json!({ "type": "text", "id": "side", "intent": "why", "on": { "face": "top" }, "text": said,
            "style": "engraved", "height": "6 mm", "depth": "0.6 mm", "at": ["-10 mm", "0 mm"] })
}

fn link(texts: &[(&str, &str)]) -> Mirrored {
    Mirrored {
        of: "pod_left".into(),
        plane: BasePlane::Xz,
        intent: "other_side".into(),
        texts: texts
            .iter()
            .map(|(id, said)| (id.to_string(), said.to_string()))
            .collect(),
    }
}

/// The left pod and the right one that follows it.
fn pair(left: Value, texts: &[(&str, &str)]) -> ProjectState {
    let change = ChangeSet::default()
        .set_parameter("wall_t", "10 mm")
        .add_intent("why", why())
        .add_intent("other_side", why())
        .set_target("pla", target("pla"))
        .set_target("petg", target("petg"))
        .set_default_target(Some("pla"))
        .set_part("pod_left", left)
        .set_part(
            "pod_right",
            mirrored::graph("pod_right", Some("Right pod"), &link(texts)),
        );
    changed(&ProjectState::new(), change)
}

fn changed(state: &ProjectState, change: ChangeSet) -> ProjectState {
    let mut after = state.clone();
    after.apply(&change).unwrap();
    after
}

fn request(state: &ProjectState, part: &str) -> Value {
    let values = state.params().evaluate();
    part_request(state, part, &values).unwrap().unwrap()
}

fn features(state: &ProjectState, part: &str) -> Vec<Value> {
    request(state, part)["features"].as_array().unwrap().clone()
}

fn version(state: &ProjectState, part: &str) -> String {
    let values = state.params().evaluate();
    part_version(state, part, &values).unwrap().unwrap()
}

fn refused(state: &ProjectState, part: &str) -> (String, String) {
    let values = state.params().evaluate();
    match part_request(state, part, &values).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("{other}"),
    }
}

#[test]
fn the_image_is_built_as_its_original_and_then_mirrored() {
    let state = pair(pod(&[insert()]), &[]);
    let (left, right) = (features(&state, "pod_left"), features(&state, "pod_right"));
    assert_eq!(right[..left.len()], left[..]);
    let [image] = &right[left.len()..] else {
        panic!("{right:?}")
    };
    assert_eq!(
        (&image["type"], &image["plane"], &image["id"]),
        (&json!("mirror_image"), &json!("XZ"), &json!("mirror_image"))
    );
    assert_ne!(version(&state, "pod_left"), version(&state, "pod_right"));
}

#[test]
fn a_hole_added_on_the_left_is_on_the_right_in_the_same_step() {
    let mut project = Transactions::new(pair(pod(&[]), &[]), 1);
    let before = project.state().clone();
    let change = ChangeSet::default().set_part("pod_left", pod(&[insert()]));
    let edited = project.edit(Source::Hand, "Add a seat", change, 1, &mut NoJournal);
    assert_eq!(edited.unwrap(), Some(2));
    let seat = |part| features(project.state(), part)[2].clone();
    assert_eq!(seat("pod_right"), seat("pod_left"));
    assert!(seat("pod_right")["diameter_mm"].as_f64().unwrap() > 3.0);

    assert_eq!(project.undo_labels().count(), 1);
    project.undo(Source::Hand, 2, &mut NoJournal).unwrap();
    assert_eq!(project.state(), &before);
    project.redo(Source::Hand, 3, &mut NoJournal).unwrap();
    assert_eq!(features(project.state(), "pod_right").len(), 4);
}

#[test]
fn a_change_set_says_what_it_makes_of_the_image() {
    let state = pair(pod(&[]), &[]);
    let change = ChangeSet::default().set_part("pod_left", pod(&[insert()]));
    let mut after = state.clone();
    let inverse = after.apply(&change).unwrap();
    let both = ["pod_left", "pod_right"];
    assert_eq!(inverse.parts.keys().collect::<Vec<_>>(), both);
    let net = state.diff(&after);
    assert_eq!(net.parts.keys().collect::<Vec<_>>(), both);
    // The journal's entry gives the same model again.
    assert_eq!(changed(&state, net), after);
    assert_eq!(changed(&after, inverse), state);
}

#[test]
fn a_parameter_changes_both() {
    let state = pair(pod(&[]), &[]);
    let after = changed(
        &state,
        ChangeSet::default().set_parameter("wall_t", "12 mm"),
    );
    assert_eq!(features(&after, "pod_right")[1]["distance_mm"], 12.0);
}

#[test]
fn a_seat_has_one_diameter_whatever_the_original_is_made_of() {
    let left = |material: &str| {
        let mut left = pod(&[insert()]);
        left["target"] = json!(material);
        left
    };
    let state = pair(left("petg"), &[]);
    let hole = |state: &ProjectState, part| features(state, part)[2]["diameter_mm"].clone();
    assert_eq!(state.target_of("pod_right"), Some("petg"));
    assert_eq!(state.own_target("pod_right"), None);
    assert_eq!(hole(&state, "pod_left"), hole(&state, "pod_right"));

    // The build of the image was kept, and goes with its original's target.
    let after = changed(
        &state,
        ChangeSet::default().set_part("pod_left", left("pla")),
    );
    assert_eq!(after.target_of("pod_right"), Some("pla"));
    assert_eq!(hole(&after, "pod_left"), hole(&after, "pod_right"));

    // It can be printed in a material of its own.
    let mut own = after.part("pod_right").unwrap().clone();
    own["target"] = json!("petg");
    let after = changed(&after, ChangeSet::default().set_part("pod_right", own));
    assert_eq!(after.target_of("pod_right"), Some("petg"));
}

#[test]
fn a_text_reads_right_and_says_what_the_other_side_says() {
    let state = pair(pod(&[text("L")]), &[("side", "R"), ("gone", "x")]);
    let (left, right) = (
        &features(&state, "pod_left")[2],
        &features(&state, "pod_right")[2],
    );
    assert_eq!(left["letters"][0]["char"], "L");
    assert_eq!(right["letters"][0]["char"], "R");
    assert_eq!(
        (&left["mirrored"], &right["mirrored"]),
        (&Value::Null, &json!("XZ"))
    );

    // Without a word for it, the same text stands on both sides.
    let state = pair(pod(&[text("L")]), &[]);
    let right = &features(&state, "pod_right")[2];
    assert_eq!(
        (&right["letters"][0]["char"], &right["mirrored"]),
        (&json!("L"), &json!("XZ"))
    );

    // Mirrored twice, a text reads right by itself.
    let mut twice = mirrored::set_free(state.part("pod_right").unwrap());
    let again = json!({ "type": "mirror_image", "id": "back", "intent": "why", "plane": "YZ" });
    twice["features"].as_array_mut().unwrap().push(again);
    let state = changed(&state, ChangeSet::default().set_part("pod_right", twice));
    assert_eq!(features(&state, "pod_right")[2].get("mirrored"), None);
}

/// The loop of an R leaves a piece of its own of the face it is cut into, and
/// the L of the original does not. What comes after it takes both.
#[test]
fn what_follows_another_text_takes_every_piece_of_a_face() {
    let after = [insert(), text("L"), {
        let mut second = insert();
        second["id"] = json!("second");
        second
    }];
    let expects = |texts: &[(&str, &str)]| {
        let state = pair(pod(&after), texts);
        let made = ["pod_left", "pod_right"].map(|part| features(&state, part));
        let expect = |features: &[Value], id: &str| {
            let one = features.iter().find(|f| f["id"] == id).unwrap();
            one["on"]["expect"].as_str().unwrap().to_string()
        };
        let [left, right] = &made;
        assert_eq!(expect(left, "second"), "one");
        assert_eq!(expect(right, "seat"), "one");
        expect(right, "second")
    };
    assert_eq!(expects(&[("side", "R")]), "all");
    assert_eq!(expects(&[("side", "L")]), "one");
    assert_eq!(expects(&[]), "one");
    // It keeps that when it goes its own way.
    let state = pair(pod(&after), &[("side", "R")]);
    let own = mirrored::set_free(state.part("pod_right").unwrap());
    let state = changed(&state, ChangeSet::default().set_part("pod_right", own));
    assert_eq!(features(&state, "pod_right")[4]["on"]["expect"], "all");
}

#[test]
fn an_image_keeps_what_is_its_own_and_no_features() {
    let state = pair(pod(&[insert()]), &[]);
    let right = state.part("pod_right").unwrap().clone();
    let mut own = right.clone();
    own["name"] = json!("Pod, right");
    own["orientation"] = json!({ "up": "-Z" });
    let after = changed(&state, ChangeSet::default().set_part("pod_right", own));
    assert_eq!(after.part("pod_right").unwrap()["name"], "Pod, right");
    assert_eq!(request(&after, "pod_right")["orientation"]["up"], "-Z");
    assert_eq!(request(&after, "pod_left").get("orientation"), None);

    let mut drilled = right.clone();
    drilled["features"].as_array_mut().unwrap().pop();
    let change = ChangeSet::default().set_part("pod_right", drilled);
    let err = after.clone().apply(&change).unwrap_err();
    assert_eq!(
        err.to_string(),
        "part \"pod_right\" is the mirror image of \"pod_left\" and follows it: change \
         \"pod_left\", or let \"pod_right\" go its own way first"
    );

    // One change of both, made from the model before it, is none of its own.
    let mut named = right;
    named["name"] = json!("R");
    let both = ChangeSet::default()
        .set_part("pod_left", pod(&[]))
        .set_part("pod_right", named);
    let after = changed(&after, both);
    assert_eq!(features(&after, "pod_right").len(), 3);
}

#[test]
fn its_file_holds_the_link_and_reads_back_whole() {
    let state = pair(pod(&[insert(), text("L")]), &[("side", "R")]);
    let whole = state.part("pod_right").unwrap();
    let written = mirrored::as_written(whole).into_owned();
    assert_eq!(
        written,
        json!({
            "schema_version": 1, "part": "pod_right", "name": "Right pod",
            "mirrored": { "of": "pod_left", "plane": "XZ", "intent": "other_side",
                          "texts": { "side": "R" } },
            "bodies": [], "features": [],
        })
    );
    let left = state.part("pod_left").unwrap();
    assert_eq!(&*mirrored::as_written(left), left);

    // Read in any order, the files give the same model.
    let mut read = pair(pod(&[]), &[]);
    let change = ChangeSet::default()
        .set_part("pod_left", left.clone())
        .set_part("pod_right", written);
    read.apply(&change).unwrap();
    assert_eq!(read, state);
}

#[test]
fn set_free_it_is_the_same_part_and_follows_no_more() {
    let state = pair(pod(&[insert(), text("L")]), &[("side", "R")]);
    let free = mirrored::set_free(state.part("pod_right").unwrap());
    let free = changed(&state, ChangeSet::default().set_part("pod_right", free));
    assert_eq!(mirrored::original(&free, "pod_right"), None);
    assert_eq!(version(&free, "pod_right"), version(&state, "pod_right"));

    let after = changed(&free, ChangeSet::default().set_part("pod_left", pod(&[])));
    assert_eq!(features(&after, "pod_right").len(), 5);
    let mut own = after.part("pod_right").unwrap().clone();
    own["features"].as_array_mut().unwrap().push(json!({
        "type": "hole", "id": "own", "intent": "why", "on": { "face": "top" },
        "kind": "plain", "diameter": "3 mm", "depth": "through",
        "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }],
    }));
    let after = changed(&after, ChangeSet::default().set_part("pod_right", own));
    assert_eq!(features(&after, "pod_right").len(), 6);
}

#[test]
fn after_the_image_no_sketch_from_before_is_taken() {
    let state = pair(pod(&[]), &[]);
    let mut own = mirrored::set_free(state.part("pod_right").unwrap());
    own["features"].as_array_mut().unwrap().push(json!({
        "type": "extrude", "id": "late", "intent": "why", "profile": "s", "distance": "1 mm",
        "operation": "add",
    }));
    let after = changed(&state, ChangeSet::default().set_part("pod_right", own));
    let (field, message) = refused(&after, "pod_right");
    assert_eq!(field, "profile");
    assert!(
        message.contains("from before the part was mirrored"),
        "{message}"
    );
}

#[test]
fn without_its_original_an_image_says_so_and_comes_back_with_it() {
    let state = pair(pod(&[]), &[]);
    let mut after = state.clone();
    let inverse = after
        .apply(&ChangeSet::default().remove_part("pod_left"))
        .unwrap();
    let (field, message) = refused(&after, "pod_right");
    assert_eq!(field, "mirrored.of");
    assert!(message.contains("does not have"), "{message}");
    assert_eq!(changed(&after, inverse), state);

    // An image of an image, as somebody may write it by hand.
    let chain = Mirrored {
        of: "pod_right".into(),
        ..link(&[])
    };
    let third = mirrored::graph("third", None, &chain);
    let after = changed(&state, ChangeSet::default().set_part("third", third));
    assert!(refused(&after, "third").1.contains("one itself"));
    // And one of itself.
    let itself = mirrored::graph("pod_left", None, &link(&[]));
    let after = changed(&state, ChangeSet::default().set_part("pod_left", itself));
    assert!(refused(&after, "pod_left").1.contains("one itself"));
}

#[test]
fn an_image_keeps_its_name_beside_a_feature_called_so() {
    let mut named = insert();
    named["id"] = json!("mirror_image");
    let state = pair(pod(&[named]), &[]);
    assert_eq!(features(&state, "pod_right")[3]["id"], "mirror_image_2");
}

// ---- What was bought -------------------------------------------------------

fn motor(id: &str, holes: &str) -> Spec {
    let toml = acw_rules::component::builtin_component("hobbywing-quicrun-3652sl-g2")
        .unwrap()
        .unwrap();
    let mut spec = serde_json::to_value(toml).unwrap();
    spec["id"] = json!(id);
    spec["mount"]["holes"] = serde_json::from_str(holes).unwrap();
    serde_json::from_value(spec).unwrap()
}

#[test]
fn a_bought_part_is_turned_only_when_its_holes_ask_for_it() {
    let three = |first: f64| {
        format!(
            r#"[{{ "thread": "M3", "pitch_circle_mm": 25.0, "count": 3, "first_deg": {first},
                   "depth_mm": 5.0 }}]"#
        )
    };
    // Three holes, one of them on X or on Y, and three that are alike to no
    // side and meet the image's neither way.
    for (first, stands) in [
        (0.0, InImage::AsItIs),
        (90.0, InImage::HalfTurned),
        (10.0, InImage::OffItsHoles),
    ] {
        let turned = stands == InImage::HalfTurned;
        let spec = motor("a-motor", &three(first));
        assert_eq!(spec.in_image(), stands, "{first}");
        let placed = json!({ "type": "component", "id": "motor", "intent": "why",
                             "component": "a-motor", "on": { "face": "top" } });
        let screws = json!({ "type": "hole", "id": "screws", "intent": "why",
                             "on": { "face": "top" }, "kind": "clearance", "size": "M3",
                             "at": { "component": "motor", "item": "mount.holes" } });
        let pinned = ChangeSet::default().set_component("a-motor", json!(spec));
        let state = changed(&pair(pod(std::slice::from_ref(&placed)), &[]), pinned);
        let alone = version(&state, "pod_right");
        let image = &features(&state, "pod_right")[3];
        let want = if turned {
            json!(["motor"])
        } else {
            Value::Null
        };
        assert_eq!(image["half_turned"], want, "{first}");
        // A motor that is only shown there is no reason to print again.
        let bare = pair(pod(&[]), &[]);
        assert_eq!(alone, version(&bare, "pod_right"));
        let state = changed(
            &state,
            ChangeSet::default().set_part("pod_left", pod(&[placed, screws])),
        );
        assert_ne!(alone, version(&state, "pod_right"));
    }
}

/// Holes that are alike front to back do not help where the shaft is beside
/// the middle: turned half round, it would be on the other side.
#[test]
fn a_shaft_beside_the_middle_is_not_turned_away() {
    let on_y = r#"[{ "thread": "M3", "pitch_circle_mm": 25.0, "count": 3, "first_deg": 90.0,
                     "depth_mm": 5.0 }]"#;
    let mut spec = json!(motor("a-motor", on_y));
    spec["shaft"]["offset_mm"] = json!(4.0);
    let spec: Spec = serde_json::from_value(spec).unwrap();
    assert_eq!(spec.in_image(), InImage::OffItsHoles);
    // Without a hole there is nothing to miss.
    assert_eq!(motor("a-motor", "[]").in_image(), InImage::AsItIs);
}

// ---- Where it stands -------------------------------------------------------

fn element(value: Value) -> Element {
    serde_json::from_value(value).unwrap()
}

fn placement(value: Value) -> Placement {
    serde_json::from_value(value).unwrap()
}

fn stands(state: &ProjectState, place: &str, rebuilt: Option<&Value>) -> Result<Pose, Error> {
    let values = state.params().evaluate();
    let held = state.placement(place).unwrap();
    let anchor = held.anchored(place, state, rebuilt)?;
    Ok(held.mount(place, state, &values)?.pose(&anchor))
}

fn standing(left: Value, across: &str, plane: &str) -> ProjectState {
    let change = ChangeSet::default()
        .set_element(
            "centre",
            element(json!({ "kind": "plane", "plane": "XZ", "offset": "5 mm" })),
        )
        .set_element(
            "rail",
            element(json!({ "kind": "axis", "axis": "X", "through": ["0 mm", "90 mm", "20 mm"] })),
        )
        .set_placement("pod_left", placement(left))
        .set_placement(
            "pod_right",
            placement(json!({ "part": "pod_right",
                "on": { "mirrored": "pod_left", "across": across, "plane": plane } })),
        );
    changed(&pair(pod(&[]), &[]), change)
}

/// The image of `p` of a part in a base plane, and of a point of the project
/// in the plane of `centre`, y = -5 mm.
fn in_part([x, y, z]: [f64; 3], plane: &str) -> [f64; 3] {
    match plane {
        "XY" => [x, y, -z],
        "XZ" => [x, -y, z],
        _ => [-x, y, z],
    }
}

#[test]
fn an_image_stands_where_the_image_of_the_part_is() {
    let places = [
        json!({ "part": "pod_left", "on": { "skeleton": "rail" } }),
        json!({ "part": "pod_left", "on": { "skeleton": "rail" }, "anchor": { "axis": "Y" },
                "offset": ["7 mm", "3 mm", "-2 mm"], "turn": ["10 deg", "20 deg", "35 deg"] }),
        json!({ "part": "pod_left", "on": { "skeleton": "rail" },
                "anchor": { "face": "hub" }, "flip": true }),
    ];
    let rebuilt = json!({ "bodies": { "main": { "names": { "bore.wall": 1 }, "frames": {
        "bore.wall": { "kind": "axis", "point": [4.0, 0.0, 6.0], "direction": [0.0, 1.0, 0.0] }
    } } } });
    for (at, plane) in places
        .iter()
        .flat_map(|at| ["XY", "XZ", "YZ"].map(|p| (at, p)))
    {
        let mut left = pod(&[]);
        // The alias is the original's: a mirrored place asks that part.
        left["aliases"]["hub"] = json!("bore.wall");
        let state = standing(at.clone(), "centre", plane);
        let state = changed(&state, ChangeSet::default().set_part("pod_left", left));
        let here = stands(&state, "pod_left", Some(&rebuilt)).unwrap();
        let there = stands(&state, "pod_right", Some(&rebuilt)).unwrap();
        // It is turned and moved, never mirrored itself.
        let [a, b, c] = there.rotation;
        let volume = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        assert!((volume - 1.0).abs() < 1e-12, "{volume}");
        for point in [[0.0, 0.0, 0.0], [30.0, 20.0, 10.0], [-3.0, 8.0, 1.0]] {
            let [x, y, z] = here.apply(point);
            let image = there.apply(in_part(point, plane));
            for (got, want) in image.iter().zip([x, -10.0 - y, z]) {
                assert!((got - want).abs() < 1e-9, "{plane}: {image:?}");
            }
        }
    }
}

#[test]
fn a_mirrored_place_follows_the_other_one() {
    let at = json!({ "part": "pod_left", "on": { "skeleton": "rail" } });
    let state = standing(at, "XZ", "XZ");
    let pose = stands(&state, "pod_right", None).unwrap();
    assert_eq!(pose.move_mm, [0.0, -90.0, 20.0]);
    assert_eq!(pose.rotation, Pose::AS_MODELED.rotation);
    let moved = ChangeSet::default().set_element(
        "rail",
        element(json!({ "kind": "axis", "axis": "X", "through": ["0 mm", "80 mm", "20 mm"] })),
    );
    let state = changed(&state, moved);
    let pose = stands(&state, "pod_right", None).unwrap();
    assert_eq!(pose.move_mm, [0.0, -80.0, 20.0]);
}

#[test]
fn a_mirrored_place_that_cannot_be_worked_out_says_why() {
    let left = || json!({ "part": "pod_left", "on": { "skeleton": "rail" } });
    let said = |state: &ProjectState| stands(state, "pod_right", None).unwrap_err().to_string();
    let place = |on: Value, more: Value| {
        let mut place = json!({ "part": "pod_right", "on": on });
        for (key, value) in more.as_object().unwrap() {
            place[key] = value.clone();
        }
        ChangeSet::default().set_placement("pod_right", placement(place))
    };
    let state = standing(left(), "rail", "XZ");
    assert!(said(&state).contains("is no plane"), "{}", said(&state));
    let state = standing(left(), "middle", "XZ");
    assert!(said(&state).contains("no such element"), "{}", said(&state));
    let gone = changed(&state, ChangeSet::default().remove_placement("pod_left"));
    assert!(
        said(&gone).contains("no part stands there"),
        "{}",
        said(&gone)
    );
    let itself = place(
        json!({ "mirrored": "pod_right", "across": "XZ", "plane": "XZ" }),
        json!({}),
    );
    let state = changed(&state, itself);
    assert!(
        said(&state).contains("a mirrored place itself"),
        "{}",
        said(&state)
    );
    let shifted = place(
        json!({ "mirrored": "pod_left", "across": "XZ", "plane": "XZ" }),
        json!({ "offset": ["1 mm", "0 mm", "0 mm"] }),
    );
    let state = changed(&state, shifted);
    assert!(said(&state).contains("takes no anchor"), "{}", said(&state));
}

#[test]
fn holes_at_an_interface_are_those_of_the_original() {
    let hole = json!({ "type": "hole", "id": "h", "intent": "why", "on": { "face": "plate.start" },
                       "at": { "interface": "mount", "item": "hole_points", "side": "attached" },
                       "kind": "heat_insert", "size": "M3x5.7" });
    let mount: acw_core::Interface = serde_json::from_value(json!({
        "on": { "skeleton": "centre" }, "at": ["0 mm", "0 mm"],
        "holes": [{ "id": "a", "at": ["-15 mm", "-10 mm"] }, { "id": "b", "at": ["15 mm", "4 mm"] }],
        "joint": { "kind": "screws", "size": "M3x5.7", "into": "heat_insert" },
    }))
    .unwrap();
    let state = standing(
        json!({ "part": "pod_left", "on": { "interface": "mount" } }),
        "XZ",
        "XZ",
    );
    let change = ChangeSet::default()
        .set_interface("mount", mount)
        .set_part("pod_left", pod(&[hole]));
    let state = changed(&state, change);
    let (left, right) = (features(&state, "pod_left"), features(&state, "pod_right"));
    assert_eq!(left[2]["points"].as_array().unwrap().len(), 2);
    assert_eq!(left[2], right[2]);
    // It takes no side of the interface itself.
    let taken = acw_core::interface::taken_by(&state, "mount");
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].part, "pod_left");
    // And it is built anew when its original's place changes what lies in it.
    let values = state.params().evaluate();
    let kept = part_build(&state, "pod_right", &values).unwrap().unwrap();
    let turned = ChangeSet::default().set_placement(
        "pod_left",
        placement(json!({ "part": "pod_left", "on": { "interface": "mount" },
                          "offset": ["2 mm", "0 mm", "0 mm"] })),
    );
    let after = changed(&state, turned);
    let values = after.params().evaluate();
    let now = part_build(&after, "pod_right", &values).unwrap().unwrap();
    assert_ne!(kept.request["features"][2], now.request["features"][2]);
    assert_eq!(now.request["features"][2], features(&after, "pod_left")[2]);
}
