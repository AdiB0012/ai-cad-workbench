//! Cantilever snap fits (F-503): the hook's arm is as thick as the strain
//! limit of the part's material allows, and the catch takes its clearance
//! from the fit table of the part's manufacturing target, as
//! `targets.lock` pins both (AD-04, AD-13). The worker receives only the
//! numbers.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::fits::{FitSize, moved_sizes};
use acw_core::rebuild::{Build, part_build, part_request};
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{FitTable, default_table};
use acw_rules::hole::FitValue;
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// A 60 x 40 x 10 mm plate, then `snap` on its top.
fn graph(snap: Value) -> Value {
    json!({
        "schema_version": 1, "part": "plate", "bodies": ["main"],
        "features": [
            { "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
              "entities": [
                  { "id": "a", "line": { "from": ["-30 mm", "-20 mm"], "to": ["30 mm", "-20 mm"] } },
                  { "id": "b", "line": { "from": ["30 mm", "-20 mm"], "to": ["30 mm", "20 mm"] } },
                  { "id": "c", "line": { "from": ["30 mm", "20 mm"], "to": ["-30 mm", "20 mm"] } },
                  { "id": "d", "line": { "from": ["-30 mm", "20 mm"], "to": ["-30 mm", "-20 mm"] } }
              ] },
            { "type": "extrude", "id": "plate", "intent": "i-2", "profile": "s",
              "distance": "10 mm", "operation": "new" },
            snap
        ]
    })
}

/// Two hooks on the plate's top, patched by `patch`.
fn snap(patch: Value) -> Value {
    let mut base = json!({
        "type": "snap_fit", "id": "clip", "intent": "i-3", "on": { "face": "plate.end" },
        "at": [{ "id": "a", "at": ["-15 mm", "0 mm"] }, { "id": "b", "at": ["15 mm", "0 mm"] }],
        "end": "hook", "toward": "90 deg", "length": "15 mm", "width": "6 mm",
        "undercut": "1.2 mm", "use": "once", "fit": "loose"
    });
    if let (Value::Object(b), Value::Object(patch)) = (&mut base, patch) {
        for (key, value) in patch {
            if value.is_null() {
                b.remove(&key);
            } else {
                b.insert(key, value);
            }
        }
    }
    base
}

/// A target as `targets.lock` pins it, with `material` and `table`.
fn target(material: &str, table: &FitTable) -> Value {
    let m = acw_rules::builtin_material(material).unwrap().unwrap();
    json!({ "printer": { "id": "bambu-lab-p1s" }, "material": m, "fit_table": table })
}

fn table(material: &str) -> FitTable {
    default_table("bambu-lab-p1s", material).unwrap().unwrap()
}

fn state(graph: Value, target: Option<Value>) -> ProjectState {
    let mut change = ChangeSet::default().set_part("plate", graph);
    for id in ["i-1", "i-2", "i-3"] {
        change = change.add_intent(
            id,
            Intent {
                part: Some("plate".into()),
                feature: None,
                text: format!("why {id}"),
                author: acw_core::Author::User,
                at: "2026-12-22T00:00:00Z".into(),
            },
        );
    }
    if let Some(target) = target {
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn built(snap: Value, material: &str) -> Arc<Build> {
    let state = state(graph(snap), Some(target(material, &table(material))));
    let values = state.params().evaluate();
    part_build(&state, "plate", &values).unwrap().unwrap()
}

fn refused(state: &ProjectState) -> (String, String) {
    let values = state.params().evaluate();
    match part_request(state, "plate", &values).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

#[test]
fn a_hooks_arm_is_as_thick_as_the_materials_strain_limit_allows() {
    let build = built(snap(json!({})), "pla");
    let hook = &build.request["features"][2];
    assert_eq!(hook["type"], "snap_fit");
    assert_eq!(hook["end"], "hook");
    assert_eq!(hook["toward_deg"], json!(90.0));
    // PLA: 0.67 x (35 / 2580) x 15² / 1.2.
    assert_eq!(hook["thickness_mm"], json!(1.704));
    assert_eq!(hook["root_fillet_mm"], json!(0.852));
    assert_eq!(hook["lead_mm"], json!(2.078));
    assert_eq!(hook["length_mm"], json!(15.0));
    assert_eq!(hook["width_mm"], json!(6.0));
    assert_eq!(hook["undercut_mm"], json!(1.2));
    // The use, the strain and the material are no geometry (AD-14).
    for kept_out in ["use", "strain_pct", "material"] {
        assert!(hook.get(kept_out).is_none(), "{kept_out}");
    }
    assert_eq!(hook["points"].as_array().unwrap().len(), 2);
    // The fit table gives the hook nothing.
    assert!(build.fits.is_empty());
    // PETG is stiffer for its strength across the layers: a thinner arm.
    let petg = built(snap(json!({})), "petg");
    assert_eq!(petg.request["features"][2]["thickness_mm"], json!(1.724));
    // Parts that come apart often: 60 % of the limit.
    let often = built(snap(json!({ "use": "repeated" })), "pla");
    assert_eq!(often.request["features"][2]["thickness_mm"], json!(1.022));
}

#[test]
fn a_copy_of_the_material_with_its_values_keeps_the_parts_version() {
    // AD-14: the version is the geometry. A user's copy of PLA with PLA's
    // values builds the same arm, so the part keeps its version and its
    // prints stay current.
    let mut copy = acw_rules::builtin_material("pla").unwrap().unwrap();
    copy.id = "user-my-pla".into();
    copy.name = "My PLA".into();
    copy.fit_material = Some("pla".into());
    let pinned = json!({ "printer": { "id": "bambu-lab-p1s" }, "material": copy,
                         "fit_table": table("pla") });
    let mine = state(graph(snap(json!({}))), Some(pinned));
    let theirs = state(graph(snap(json!({}))), Some(target("pla", &table("pla"))));
    let version = |state: &ProjectState| {
        let values = state.params().evaluate();
        acw_core::rebuild::part_version(state, "plate", &values)
            .unwrap()
            .unwrap()
    };
    assert_eq!(version(&mine), version(&theirs));
}

#[test]
fn a_catch_takes_its_clearance_from_the_fit_table() {
    let build = built(snap(json!({ "end": "catch", "toward": "-90 deg" })), "pla");
    let catch = &build.request["features"][2];
    assert_eq!(catch["end"], "catch");
    assert_eq!(catch["toward_deg"], json!(270.0));
    assert_eq!(catch["width_mm"], json!(6.8));
    assert_eq!(catch["length_mm"], json!(2.878));
    assert_eq!(catch["depth_mm"], json!(1.6));
    assert!(catch.get("thickness_mm").is_none());
    let [fit] = build.fits.as_slice() else {
        panic!("{:?}", build.fits)
    };
    assert_eq!(fit.feature, "clip");
    assert_eq!(fit.target, TARGET);
    assert!(!fit.is_calibrated());
    assert!(matches!(fit.size, FitSize::SnapCatch(_)));
    // F-501: what a move to a calibration compares, under the request's names.
    let names: Vec<&str> = fit.size.numbers().into_iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["width_mm", "length_mm", "depth_mm"]);
    assert_eq!(fit.size.uses(), [FitValue::Loose]);
}

#[test]
fn both_ends_need_a_target() {
    for (end, says) in [
        (
            "hook",
            "a snap fit's hook takes its thickness from the part's material",
        ),
        (
            "catch",
            "a snap fit's catch takes its numbers from the part's fit table",
        ),
    ] {
        let (field, message) = refused(&state(graph(snap(json!({ "end": end }))), None));
        assert_eq!(field, "end", "{message}");
        assert!(message.contains(says), "{message}");
        assert!(message.contains("set_target"), "{message}");
    }
}

#[test]
fn a_tpu_part_has_no_hook_and_a_stubby_arm_is_refused() {
    let tpu = state(graph(snap(json!({}))), Some(target("tpu", &table("tpu"))));
    let (field, message) = refused(&tpu);
    assert_eq!(field, "end");
    assert!(
        message.contains("material tpu has no strain limit"),
        "{message}"
    );
    let pla = |patch| state(graph(snap(patch)), Some(target("pla", &table("pla"))));
    let (field, message) = refused(&pla(json!({ "length": "5 mm", "undercut": "0.01 mm" })));
    assert_eq!(field, "length");
    assert!(message.contains("thicker than it is long"), "{message}");
    for (patch, field, says) in [
        (json!({ "length": "0 mm" }), "length", "above zero"),
        (json!({ "width": "-1 mm" }), "width", "above zero"),
        (json!({ "undercut": "0 mm" }), "undercut", "above zero"),
        (json!({ "toward": "5 mm" }), "toward", "\"5 mm\""),
        (
            json!({ "at": [] }),
            "at",
            "a snap fit needs one or more points",
        ),
    ] {
        let (got, message) = refused(&pla(patch.clone()));
        assert_eq!(got, field, "{patch}: {message}");
        assert!(
            message.contains(says) || got == "toward",
            "{patch}: {message}"
        );
    }
}

#[test]
fn a_snap_fits_names_are_checked_before_the_rebuild() {
    let with = |end: &str, alias: &str| {
        let mut g = graph(snap(json!({ "end": end })));
        g["aliases"] = json!({ "x": alias });
        state(g, Some(target("pla", &table("pla"))))
    };
    for (end, alias) in [
        ("hook", "clip[a].side[front]"),
        ("hook", "clip[b].side[left]"),
        ("hook", "clip[a].top"),
        ("hook", "clip[a].chamfer"),
        ("hook", "clip[a].under"),
        ("hook", "clip[a].face[back]"),
        ("catch", "clip[a].side[back]"),
        ("catch", "clip[b].floor"),
    ] {
        let state = with(end, alias);
        let values = state.params().evaluate();
        assert!(part_request(&state, "plate", &values).is_ok(), "{alias}");
    }
    for (end, alias, says) in [
        ("hook", "clip[a].floor", "a snap fit's hook makes"),
        ("hook", "clip[a].face[left]", "a snap fit's hook makes"),
        ("catch", "clip[a].under", "a snap fit's catch makes"),
        ("catch", "clip[c].floor", "it has no point \"c\""),
        ("hook", "clip.top", "a snap fit's hook makes"),
    ] {
        let (field, message) = refused(&with(end, alias));
        assert_eq!(field, "aliases.x", "{alias}");
        assert!(message.contains(says), "{alias}: {message}");
    }
}

#[test]
fn a_pattern_copies_a_snap_fit() {
    let mut g = graph(snap(json!({})));
    g["features"].as_array_mut().unwrap().push(json!({
        "type": "pattern", "id": "row", "intent": "i-3", "features": ["clip"],
        "linear": { "direction": { "axis": "Y" }, "count": 2, "spacing": "10 mm" }
    }));
    let state = state(g, Some(target("pla", &table("pla"))));
    let values = state.params().evaluate();
    assert!(part_request(&state, "plate", &values).is_ok());
}

/// F-805: a hook takes nothing from the fit table, yet another material
/// moves its arm, so the list of moved sizes names it, in the order of the
/// features. A size that stays and a part that keeps its target are left
/// out.
#[test]
fn another_material_moves_the_arm_and_the_holes_of_a_part() {
    let mut both = graph(snap(json!({})));
    both["features"].as_array_mut().unwrap().push(json!({
        "type": "hole", "id": "insert", "intent": "i-3", "on": { "face": "plate.end" },
        "kind": "heat_insert", "size": "M3",
        "at": [{ "id": "a", "at": ["0 mm", "-10 mm"] }]
    }));
    let mut fixed = both.clone();
    fixed["part"] = json!("fixed");
    fixed["target"] = json!("own");
    let mut before = state(both, Some(target("pla", &table("pla"))));
    let own = ChangeSet::default()
        .set_target("own", target("pla", &table("pla")))
        .set_part("fixed", fixed);
    before.apply(&own).unwrap();

    // A softer shrink on the new table moves the hole as well.
    let mut petg = table("petg");
    petg.hole_shrink_mm = 0.1;
    let mut after = before.clone();
    after
        .apply(&ChangeSet::default().set_target(TARGET, target("petg", &petg)))
        .unwrap();
    let listed = |after: &ProjectState| -> Vec<_> {
        moved_sizes(&before, after)
            .into_iter()
            .map(|m| {
                let sizes = m.sizes.iter().map(|s| (s.size, s.was_mm, s.now_mm));
                (m.part, m.feature, sizes.collect::<Vec<_>>())
            })
            .collect()
    };
    let plate = |feature: &str, sizes| ("plate".to_string(), feature.to_string(), sizes);
    let both = [
        plate("clip", vec![("thickness_mm", 1.704, 1.724)]),
        plate("insert", vec![("diameter_mm", 4.404, 4.217)]),
    ];
    assert_eq!(listed(&after), both);
    assert!(listed(&before).is_empty());

    // An edit that comes with the new target is not the target's doing: the
    // insert is an M4 on both sides, and a new one was no size before.
    let mut edited = after.part("plate").unwrap().clone();
    let features = edited["features"].as_array_mut().unwrap();
    let last = features.last_mut().unwrap();
    last["size"] = json!("M4");
    let mut another = last.clone();
    another["id"] = json!("another");
    another["at"] = json!([{ "id": "a", "at": ["10 mm", "-10 mm"] }]);
    features.push(another);
    after
        .apply(&ChangeSet::default().set_part("plate", edited.clone()))
        .unwrap();
    let with_edit = listed(&after);
    assert_eq!(with_edit.len(), 2, "{with_edit:?}");
    assert_eq!(with_edit[0], both[0]);
    let (_, feature, sizes) = &with_edit[1];
    assert_eq!((feature.as_str(), sizes.len()), ("insert", 1));
    let (name, was, now) = sizes[0];
    assert!(name == "diameter_mm" && was > 5.6 && now > 5.6 && was > now);

    // The edit alone moves nothing.
    let mut only_edited = before.clone();
    only_edited
        .apply(&ChangeSet::default().set_part("plate", edited))
        .unwrap();
    assert!(listed(&only_edited).is_empty());
}
