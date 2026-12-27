//! Joints between the pieces of a split part (F-507): the rules engine draws
//! each end's outline from the layout the graph keeps, and grows a socket
//! by the clearance of the part's fit table, as `targets.lock` pins it
//! (AD-04, AD-13). The worker receives only the outline and where it stands.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::fits::FitSize;
use acw_core::rebuild::{Build, part_build, part_request, part_version};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{FitTable, default_table};
use acw_rules::hole::FitValue;
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate, then `joint` on its top.
fn graph(joint: Value) -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "i", "on": { "plane": "XY" },
              "entities": [
                  { "id": "a", "line": { "from": ["-30 mm", "-20 mm"], "to": ["30 mm", "-20 mm"] } },
                  { "id": "b", "line": { "from": ["30 mm", "-20 mm"], "to": ["30 mm", "20 mm"] } },
                  { "id": "c", "line": { "from": ["30 mm", "20 mm"], "to": ["-30 mm", "20 mm"] } },
                  { "id": "d", "line": { "from": ["-30 mm", "20 mm"], "to": ["-30 mm", "-20 mm"] } }
              ] },
            { "type": "extrude", "id": "plate", "intent": "i", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            joint
        ]
    })
}

/// Two 6 mm wide grooves in the plate's top, patched by `patch`; a null
/// takes a field away.
fn joint(patch: Value) -> Value {
    let mut base = json!({
        "type": "split_joint", "id": "j", "intent": "i", "on": { "face": "plate.end" },
        "shape": "tongue", "end": "socket", "length": "20 mm", "width": "6 mm",
        "depth": "4 mm", "fit": "sliding",
        "at": [{ "id": "a", "at": ["-15 mm", "0 mm"], "toward": "0 deg" },
               { "id": "b", "at": ["15 mm", "0 mm"], "toward": "-90 deg" }]
    });
    if let (Value::Object(base), Value::Object(patch)) = (&mut base, patch) {
        for (key, value) in patch {
            if value.is_null() {
                base.remove(&key);
            } else {
                base.insert(key, value);
            }
        }
    }
    base
}

fn table() -> FitTable {
    default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

fn state(graph: Value, table: Option<&FitTable>) -> ProjectState {
    let intent = Intent {
        part: Some("plate".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-23T00:00:00Z".into(),
    };
    let mut change = ChangeSet::default()
        .set_part("plate", graph)
        .add_intent("i", intent);
    if let Some(table) = table {
        let material = acw_rules::builtin_material("pla").unwrap().unwrap();
        let target = json!({ "printer": { "id": "bambu-lab-p1s" }, "material": material,
                             "fit_table": table });
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn build(state: &ProjectState) -> Arc<Build> {
    let values = state.params().evaluate();
    part_build(state, "plate", &values).unwrap().unwrap()
}

fn built(patch: Value) -> Arc<Build> {
    build(&state(graph(joint(patch)), Some(&table())))
}

fn refused(state: &ProjectState) -> (String, String) {
    let values = state.params().evaluate();
    match part_request(state, "plate", &values).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

/// The corners of a request's outline.
fn corners(feature: &Value) -> Vec<Value> {
    let outline = feature["outline"].as_array().unwrap();
    outline.iter().map(|c| c["at_mm"].clone()).collect()
}

#[test]
fn a_socket_is_the_plug_grown_by_the_tables_clearance() {
    let plug = built(json!({ "end": "plug" }));
    let feature = &plug.request["features"][2];
    assert_eq!(feature["type"], "split_joint");
    assert_eq!(feature["end"], "plug");
    assert_eq!(feature["length_mm"], json!(20.0));
    assert_eq!(feature["extend_mm"], json!(0.0));
    let flat = [[-3.0, 0.0], [3.0, 0.0], [3.0, 4.0], [-3.0, 4.0]];
    assert_eq!(corners(feature), flat.map(|p| json!(p)));
    // The directions go out between 0 and a full turn.
    assert_eq!(
        feature["points"],
        json!([{ "id": "a", "at_mm": [-15.0, 0.0], "toward_deg": 0.0 },
               { "id": "b", "at_mm": [15.0, 0.0], "toward_deg": 270.0 }])
    );
    // The graph's words are no geometry: they stay out of the request,
    // which hashes into the part's version (AD-14).
    for kept_out in ["shape", "fit", "width_mm", "depth_mm", "target"] {
        assert!(feature.get(kept_out).is_none(), "{kept_out}");
    }
    // A plug is built to the layout: the fit table gives it nothing.
    assert!(plug.fits.is_empty());

    // Sliding on P1S PLA is 0.2 mm a side, at the floor and at both ends.
    let socket = built(json!({}));
    let feature = &socket.request["features"][2];
    let grown = [[-3.2, 0.0], [3.2, 0.0], [3.2, 4.2], [-3.2, 4.2]];
    assert_eq!(corners(feature), grown.map(|p| json!(p)));
    assert_eq!(feature["extend_mm"], json!(0.2));
    let [fit] = socket.fits.as_slice() else {
        panic!("{:?}", socket.fits)
    };
    assert_eq!((fit.feature.as_str(), fit.target.as_str()), ("j", TARGET));
    assert!(!fit.is_calibrated());
    assert!(matches!(fit.size, FitSize::Split(_)));
    assert_eq!(fit.size.uses(), [FitValue::Sliding]);
    // F-501: what a move to a calibration compares.
    assert_eq!(fit.size.numbers(), [("width_mm", 6.4), ("depth_mm", 4.2)]);
}

#[test]
fn each_shape_takes_its_own_numbers() {
    // A lug takes none from the fit table, so it needs no target.
    let lug = json!({ "shape": "lug", "end": "plug", "width": "12 mm", "depth": "8 mm",
                      "wall": "3 mm", "fit": null });
    let build_lug = build(&state(graph(joint(lug.clone())), None));
    assert!(build_lug.fits.is_empty());
    assert!(build_lug.request["features"][2].get("trim").is_none());
    // A tab is a plug, yet keeps the fit from the other piece's wall.
    let tab = json!({ "shape": "tab", "end": "plug", "width": "2.4 mm", "depth": "10 mm",
                      "wall": "2 mm" });
    let build_tab = built(tab);
    let [fit] = build_tab.fits.as_slice() else {
        panic!("{:?}", build_tab.fits)
    };
    assert_eq!(
        fit.size.numbers(),
        [("width_mm", 2.4), ("depth_mm", 10.0), ("gap_mm", 0.2)]
    );
    // A shape that runs through the cut is trimmed to the face it stands on.
    let lap = built(json!({ "shape": "lap", "end": "plug" }));
    assert_eq!(lap.request["features"][2]["trim"], json!(true));

    let ask = |patch: Value| refused(&state(graph(joint(patch)), Some(&table())));
    for (patch, field, says) in [
        (json!({ "width": null }), "shape", "a tongue needs a width"),
        (
            json!({ "shape": "v" }),
            "shape",
            "a v takes no depth: the rules engine decides it",
        ),
        (
            json!({ "shape": "tab", "wall": "2 mm" }),
            "shape",
            "a tab has no socket",
        ),
        (json!({ "fit": null }), "fit", "a tongue needs a fit class"),
        (json!({ "at": [] }), "at", "one or more points"),
        (json!({ "length": "0 mm" }), "length", "above zero"),
        (json!({ "width": "-1 mm" }), "width", "above zero"),
    ] {
        let (got, message) = ask(patch.clone());
        assert_eq!(got, field, "{patch}: {message}");
        assert!(message.contains(says), "{patch}: {message}");
    }
    let mut fitted = lug;
    fitted["fit"] = json!("sliding");
    let (field, message) = ask(fitted);
    assert_eq!(field, "fit");
    assert!(message.contains("nothing from the fit table"), "{message}");
    let twice = json!({ "at": [
        { "id": "a", "at": ["0 mm", "0 mm"], "toward": "0 deg" },
        { "id": "a", "at": ["9 mm", "0 mm"], "toward": "0 deg" }] });
    assert_eq!(ask(twice).0, "at[1].id");
}

/// F-504: the lower end of a lug or a tab on a side wall leans into the wall,
/// so that it prints without support. Each point says which end that is.
#[test]
fn a_lugs_and_a_tabs_end_may_lean_into_the_wall() {
    let at = json!([{ "id": "a", "at": ["-15 mm", "0 mm"], "toward": "0 deg" },
                    { "id": "b", "at": ["15 mm", "0 mm"], "toward": "0 deg", "sloped": "end" }]);
    let lug = json!({ "shape": "lug", "end": "plug", "width": "12 mm", "depth": "8 mm",
                      "wall": "3 mm", "fit": null });
    let feature = |mut patch: Value, at: &Value| {
        patch["at"] = at.clone();
        built(patch).request["features"][2].clone()
    };
    let leans = feature(lug.clone(), &at);
    assert!(leans["points"][0].get("sloped").is_none());
    assert_eq!(leans["points"][1]["sloped"], "end");
    // At the wall, 3 mm out, it grows by what the lean takes, 12 mm / sqrt(2).
    // It is drawn past that, so that nothing of its flat end is left.
    assert_eq!(leans["slope"]["extend_mm"], json!(12.486));
    assert_eq!(
        leans["slope"]["planes"],
        json!([{ "past_mm": 11.486, "falls": [1.0, 0.0] }])
    );
    let tab = json!({ "shape": "tab", "end": "plug", "width": "2.4 mm", "depth": "10 mm",
                      "wall": "2 mm" });
    let planes = &feature(tab, &at)["slope"]["planes"];
    assert_eq!(planes.as_array().unwrap().len(), 2);
    // Without an end that leans, nothing of it is in the request, so a part
    // from before keeps its version (AD-14).
    let flat = feature(lug, &joint(json!({}))["at"]);
    assert!(flat.get("slope").is_none(), "{flat}");

    let (field, message) = refused(&state(graph(joint(json!({ "at": at }))), Some(&table())));
    assert_eq!(field, "at[1].sloped");
    assert!(message.contains("only a tab and a lug"), "{message}");
}

/// F-504: from a wide nozzle the tip of a V is wider, or it is thinner than
/// the thinnest wall that prints.
#[test]
fn a_tip_is_as_wide_as_the_graph_says() {
    let v = |tip: Value| json!({ "shape": "v", "end": "plug", "depth": null, "tip": tip });
    let tip = |patch: Value| {
        let feature = built(patch).request["features"][2].clone();
        let corners = corners(&feature);
        corners[2][0].as_f64().unwrap() - corners[3][0].as_f64().unwrap()
    };
    assert!((tip(v(Value::Null)) - 0.9).abs() < 1e-9);
    assert!((tip(v(json!("1.7 mm"))) - 1.7).abs() < 1e-9);
    let ask = |patch: Value| refused(&state(graph(joint(patch)), Some(&table())));
    let (_, message) = ask(json!({ "tip": "1.7 mm" }));
    assert!(message.contains("a tongue takes no tip"), "{message}");
    assert_eq!(ask(v(json!("0 mm"))).0, "tip");
}

/// F-507: a cone is half a section turned about its point, so it runs
/// nowhere. Its hole keeps the fit from the flank, square to it.
#[test]
fn a_cone_is_turned_and_takes_no_length() {
    let cone = |patch: Value| {
        let mut fields = json!({ "shape": "cone", "end": "plug", "length": null, "depth": null });
        for (key, value) in patch.as_object().unwrap() {
            fields[key] = value.clone();
        }
        fields
    };
    let plug = built(cone(json!({})));
    let feature = &plug.request["features"][2];
    assert_eq!(feature["turned"], json!(true));
    for left_out in ["length_mm", "extend_mm", "trim"] {
        assert!(feature.get(left_out).is_none(), "{left_out}");
    }
    let half = [[0.0, 0.0], [3.0, 0.0], [1.0, 2.0], [0.0, 2.0]];
    assert_eq!(corners(feature), half.map(|p| json!(p)));

    let socket = built(cone(json!({ "end": "socket" })));
    let hole = corners(&socket.request["features"][2]);
    let [r, _] = [0, 1].map(|i| hole[1][i].as_f64().unwrap());
    assert!(((r - 3.0) / 2f64.sqrt() - 0.2).abs() < 1e-3, "{hole:?}");
    assert!(socket.request["features"][2].get("turned").is_some());

    let ask = |patch: Value| refused(&state(graph(joint(patch)), Some(&table())));
    let (field, message) = ask(cone(json!({ "length": "20 mm" })));
    assert_eq!(field, "length");
    assert!(message.contains("a cone takes no length"), "{message}");
    let (field, message) = ask(json!({ "length": null }));
    assert_eq!(field, "length");
    assert!(message.contains("a tongue needs a length"), "{message}");
}

#[test]
fn a_socket_needs_a_target_and_a_plug_does_not() {
    let (field, message) = refused(&state(graph(joint(json!({}))), None));
    assert_eq!(field, "fit");
    assert!(message.contains("set_target"), "{message}");
    let plug = state(graph(joint(json!({ "end": "plug" }))), None);
    assert!(part_request(&plug, "plate", &plug.params().evaluate()).is_ok());
}

/// F-904: a print can be reported on a socket, which takes the correction in
/// place of the table's value. A plug takes none.
#[test]
fn a_socket_takes_a_fit_correction_of_its_own() {
    let own = json!({ "fit_correction": {
        "printer": "bambu-lab-p1s", "material": "pla", "value": "sliding", "per_side": "0.3 mm"
    } });
    let corrected = built(own.clone());
    let feature = &corrected.request["features"][2];
    assert_eq!(corners(feature)[1], json!([3.3, 0.0]));
    assert_eq!(feature["extend_mm"], json!(0.3));
    let plain = built(json!({}));
    assert_eq!(plain.points.len(), 1);
    assert_eq!(plain.points[0].kind, "split_joint");
    assert!(built(json!({ "end": "plug" })).points.is_empty());

    let mut on_plug = own;
    on_plug["end"] = json!("plug");
    let (field, message) = refused(&state(graph(joint(on_plug)), Some(&table())));
    assert_eq!(field, "fit_correction");
    assert!(message.contains("the other end takes the fit"), "{message}");
}

/// AD-14: another fit table makes another socket, and leaves the plug's
/// part, whose geometry stays, at its version.
#[test]
fn another_table_moves_the_socket_and_not_the_plug() {
    let mut looser = table();
    looser.sliding_mm = 0.25;
    let version = |patch: Value, table: &FitTable| {
        let state = state(graph(joint(patch)), Some(table));
        part_version(&state, "plate", &state.params().evaluate())
            .unwrap()
            .unwrap()
    };
    let plug = json!({ "end": "plug" });
    assert_eq!(version(plug.clone(), &table()), version(plug, &looser));
    assert_ne!(version(json!({}), &table()), version(json!({}), &looser));
}

#[test]
fn a_joints_names_are_checked_before_the_rebuild() {
    let with = |patch: Value, alias: &str| {
        let mut g = graph(joint(patch));
        g["aliases"] = json!({ "x": alias });
        state(g, Some(&table()))
    };
    let plug = json!({ "end": "plug" });
    let lap = json!({ "end": "plug", "shape": "lap" });
    let cone = json!({ "end": "plug", "shape": "cone", "length": null, "depth": null });
    for (patch, alias) in [
        (json!({}), "j[a].floor"),
        (json!({}), "j[b].side[front]"),
        (json!({}), "j[b].start"),
        (plug.clone(), "j[a].top"),
        (lap.clone(), "j[a].outer"),
        (cone.clone(), "j[a].outer"),
        (cone.clone(), "j[b].top"),
    ] {
        let state = with(patch, alias);
        let values = state.params().evaluate();
        assert!(part_request(&state, "plate", &values).is_ok(), "{alias}");
    }
    for (patch, alias, says) in [
        (json!({}), "j[a].top", "the socket of a tongue makes"),
        (plug, "j[a].floor", "the plug of a tongue makes"),
        (lap, "j[a].side[front]", "the plug of a lap makes"),
        (cone, "j[a].start", "the plug of a cone makes"),
        (json!({}), "j[c].floor", "it has no point \"c\""),
        (json!({}), "j.floor", "the socket of a tongue makes"),
    ] {
        let (field, message) = refused(&with(patch, alias));
        assert_eq!(field, "aliases.x", "{alias}");
        assert!(message.contains(says), "{alias}: {message}");
    }
}

/// A list of holes in a row is one feature; a joint is one too, so a
/// pattern copies it as it copies a dovetail.
#[test]
fn a_pattern_copies_a_split_joint() {
    let mut g = graph(joint(json!({})));
    g["features"].as_array_mut().unwrap().push(json!({
        "type": "pattern", "id": "row", "intent": "i", "features": ["j"],
        "linear": { "direction": { "axis": "Y" }, "count": 2, "spacing": "10 mm" }
    }));
    let state = state(g, Some(&table()));
    let values = state.params().evaluate();
    assert!(part_request(&state, "plate", &values).is_ok());
}
