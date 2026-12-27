//! Spur gears on a part (F-410): the graph keeps the pitch, the teeth and
//! the shaft, and the worker gets the tooth form and the bore finished by
//! the rules engine (AD-04, NF-09).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use acw_core::explain::{Rule, drawn};
use acw_core::rebuild::{Build, part_build, version};
use acw_core::resized::sizes;
use acw_core::shopping::needed;
use acw_core::{ChangeSet, Error, Intent, ProjectState};
use acw_rules::fit::{FitTable, default_table};
use serde_json::{Value, json};

const TARGET: &str = "bambu_lab_p1s_pla";

/// The spur gear of the ticket, printed on XY: 48 pitch, 80 teeth, on a
/// shaft of 5 mm. A null in `patch` takes a field away.
fn spur(patch: Value) -> Value {
    patched(
        json!({
            "type": "gear", "id": "g", "intent": "i", "on": { "plane": "XY" },
            "teeth": 80, "diametral_pitch": 48, "width": "6 mm",
            "bore": { "diameter": "5 mm" }, "operation": "new"
        }),
        patch,
    )
}

/// A bought pinion, 48 pitch with 20 teeth.
fn pinion(patch: Value) -> Value {
    let bought = json!({ "id": "p", "teeth": 20, "bought": true, "operation": null,
                         "bore": { "diameter": "3.17 mm" } });
    patched(patched(spur(json!({})), bought), patch)
}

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

fn table() -> FitTable {
    default_table("bambu-lab-p1s", "pla").unwrap().unwrap()
}

fn state(features: &[Value], target: bool) -> ProjectState {
    let why = Intent {
        part: Some("wheel".into()),
        feature: None,
        text: "why".into(),
        author: acw_core::Author::User,
        at: "2026-12-27T00:00:00Z".into(),
    };
    let graph = json!({ "schema_version": 1, "part": "wheel", "bodies": ["main"],
                        "features": features });
    let mut change = ChangeSet::default()
        .set_part("wheel", graph)
        .set_parameter("spur_t", "80")
        .add_intent("i", why);
    if target {
        let target = json!({
            "printer": { "id": "bambu-lab-p1s" },
            "material": acw_rules::builtin_material("pla").unwrap().unwrap(),
            "fit_table": table(),
        });
        change = change
            .set_target(TARGET, target)
            .set_default_target(Some(TARGET));
    }
    let mut state = ProjectState::new();
    state.apply(&change).unwrap();
    state
}

fn build(state: &ProjectState) -> Result<Arc<Build>, Error> {
    part_build(state, "wheel", &state.params().evaluate()).map(Option::unwrap)
}

fn resolved(gear: Value) -> Value {
    build(&state(&[gear], true)).unwrap().request["features"][0].clone()
}

/// The field and the message a part is refused with.
fn refused(features: &[Value]) -> (String, String) {
    match build(&state(features, true)).unwrap_err() {
        Error::Feature { field, message, .. } => (field, message),
        other => panic!("not a feature error: {other:?}"),
    }
}

#[test]
fn a_gear_goes_out_as_the_outline_of_its_teeth() {
    let g = resolved(spur(json!({ "teeth": "spur_t" })));
    assert_eq!(
        (&g["type"], &g["body"], &g["operation"]),
        (&json!("gear"), &json!("main"), &json!("new"))
    );
    assert_eq!(g["teeth"], json!(80));
    assert_eq!(g["module_mm"], json!(25.4 / 48.0));
    // 82 / 48 inch over the tips.
    assert_eq!(g["tip_d_mm"], json!(43.392));
    // Every tooth and its gap are the same number of arcs.
    let curves = g["outline"]["curves"].as_array().unwrap();
    assert_eq!(curves.len() % 80, 0);
    let end = curves.last().unwrap().as_array().unwrap();
    assert_eq!(json!(end[2..]), g["outline"]["from_mm"]);
    // A module says the same as the pitch it belongs to.
    let by_module = resolved(spur(
        json!({ "diametral_pitch": null, "module": "25.4 mm / 48" }),
    ));
    assert_eq!(by_module["outline"], g["outline"]);
}

#[test]
fn the_bore_grows_by_the_fit_and_needs_a_target() {
    let shrink = table().hole_shrink_at_mm(5.0);
    let g = resolved(spur(
        json!({ "bore": { "diameter": "5 mm", "across_flat": "4.5 mm" } }),
    ));
    let grown = |mm: f64| {
        (g["bore"][if mm > 4.9 {
            "diameter_mm"
        } else {
            "across_flat_mm"
        }]
        .as_f64()
        .unwrap()
            - mm)
            / 2.0
    };
    assert!((grown(5.0) - shrink).abs() < 1e-3);
    assert!((grown(4.5) - shrink).abs() < 1e-3);
    let press = resolved(spur(
        json!({ "bore": { "diameter": "5 mm", "fit": "press" } }),
    ));
    let across = press["bore"]["diameter_mm"].as_f64().unwrap();
    assert!((across - (5.0 + 2.0 * (shrink - 0.05))).abs() < 1e-3);

    let without = |gear: Value| build(&state(&[gear], false));
    assert!(
        matches!(without(spur(json!({}))), Err(Error::Feature { field, .. }) if field == "bore")
    );
    without(spur(json!({ "bore": null }))).unwrap();
}

#[test]
fn a_print_that_was_too_tight_corrects_the_bore_of_this_gear() {
    let correction = json!({ "printer": "bambu-lab-p1s", "material": "pla",
                             "value": "hole_shrink", "per_side": "0.2 mm" });
    let corrected = state(&[spur(json!({ "fit_correction": correction }))], true);
    let built = build(&corrected).unwrap();
    assert_eq!(
        built.request["features"][0]["bore"]["diameter_mm"],
        json!(5.4)
    );
    let why = drawn(&corrected, "wheel", &corrected.params().evaluate()).unwrap();
    let [bore] = why.as_slice() else {
        panic!("one number: {why:?}")
    };
    assert_eq!((bore.rule, bore.rule.name()), (Rule::GearBore, "gear_bore"));

    // Nothing to correct without a bore, or on a gear nobody prints.
    for (gear, says) in [
        (spur(json!({ "bore": null })), "without a bore"),
        (pinion(json!({})), "bought gear"),
    ] {
        let (field, message) = refused(&[patched(gear, json!({ "fit_correction": correction }))]);
        assert_eq!(field, "fit_correction");
        assert!(message.contains(says), "{message}");
    }
}

/// A motor's metal pinion stands beside the part as a screw does: nothing of
/// the part changes with it, and it goes on the shopping list.
#[test]
fn a_bought_gear_is_a_reference() {
    let printed = spur(json!({}));
    let on = json!({ "on": { "face": "g.end" }, "offset": "1 mm" });
    let both = state(&[printed.clone(), pinion(on.clone())], true);
    let request = build(&both).unwrap().request.clone();
    let p = &request["features"][1];
    assert_eq!(p["bought"], json!(true));
    assert!(p.get("body").is_none() && p.get("operation").is_none());
    // Its bore is the shaft, whatever the printer does.
    assert_eq!(p["bore"], json!({ "diameter_mm": 3.17 }));

    let alone = build(&state(std::slice::from_ref(&printed), true))
        .unwrap()
        .request
        .clone();
    assert_eq!(version(&request), version(&alone));
    // A feature that works on one of its faces makes it count.
    let sketch = json!({ "type": "sketch", "id": "s", "intent": "i",
        "on": { "face": "p.end" }, "entities": [{ "id": "c", "circle": {
            "centre": ["0 mm", "0 mm"], "d": "8 mm" } }] });
    let used = state(&[printed, pinion(on), sketch], true);
    assert_ne!(version(&build(&used).unwrap().request), version(&alone));

    let list = needed(&both, &both.params().evaluate());
    let bought: Vec<_> = list
        .items
        .iter()
        .map(|b| (b.item.size.clone().unwrap(), b.count))
        .collect();
    assert_eq!(bought, [("48P 20T 3.17 mm".to_string(), 1)]);
}

#[test]
fn what_makes_no_gear_is_refused_at_its_field() {
    for (gear, field, says) in [
        (spur(json!({ "module": "0.5 mm" })), "module", "not both"),
        (
            spur(json!({ "diametral_pitch": null })),
            "module",
            "needs its pitch",
        ),
        (
            spur(json!({ "diametral_pitch": 200 })),
            "diametral_pitch",
            "module lies from",
        ),
        (spur(json!({ "teeth": 5 })), "teeth", "8 to 200 teeth"),
        (
            spur(json!({ "teeth": "spur_t / 32" })),
            "teeth",
            "not a whole number",
        ),
        (
            spur(json!({ "pressure_angle": "30 deg" })),
            "pressure_angle",
            "14.5 to 25",
        ),
        (spur(json!({ "backlash": "1 mm" })), "backlash", "thinner"),
        (
            spur(json!({ "operation": null })),
            "operation",
            "`new` or `add`",
        ),
        (
            spur(json!({ "operation": "cut" })),
            "operation",
            "`new` or `add`",
        ),
        (
            spur(json!({ "bore": { "diameter": "50 mm" } })),
            "bore.diameter",
            "teeth of this gear start",
        ),
        (
            spur(json!({ "bore": { "diameter": "5 mm", "across_flat": "5 mm" } })),
            "bore.across_flat",
            "between 2.5 and 5 mm",
        ),
        (
            pinion(json!({ "operation": "new" })),
            "operation",
            "belongs to no body",
        ),
        (
            pinion(json!({ "body": "main" })),
            "body",
            "belongs to no body",
        ),
        (
            pinion(json!({ "bore": { "diameter": "3 mm", "fit": "press" } })),
            "bore.fit",
            "comes with its bore",
        ),
    ] {
        let (at, message) = refused(std::slice::from_ref(&gear));
        assert_eq!(at, field, "{gear}: {message}");
        assert!(message.contains(says), "{field}: {message}");
    }
}

#[test]
fn a_gears_faces_have_names_and_it_is_not_copied() {
    let hole = |face: &str| {
        json!({ "type": "hole", "id": "h", "intent": "i", "on": { "face": face }, "kind": "plain",
                "diameter": "3 mm", "at": [{ "id": "a", "at": ["12 mm", "0 mm"] }] })
    };
    build(&state(&[spur(json!({})), hole("g.end")], true)).unwrap();
    let (_, message) = refused(&[spur(json!({})), hole("g.flat")]);
    assert!(message.contains("start, end, teeth and bore"), "{message}");

    let row = json!({ "type": "pattern", "id": "row", "intent": "i", "features": ["g"],
        "linear": { "direction": { "axis": "X" }, "count": 2, "spacing": "50 mm" } });
    let (field, message) = refused(&[spur(json!({})), row]);
    assert_eq!(field, "features[0]");
    assert!(message.contains("is a gear"), "{message}");
}

#[test]
fn a_changed_gear_says_which_of_its_sizes_moved() {
    let sized =
        |teeth: u32, width: &str| state(&[spur(json!({ "teeth": teeth, "width": width }))], true);
    let (before, after) = (sized(80, "6 mm"), sized(78, "8 mm"));
    let (was, now) = (before.params().evaluate(), after.params().evaluate());
    let mut names: Vec<_> = sizes("wheel", (&before, &was), (&after, &now))
        .into_iter()
        .map(|s| (s.size.to_string(), s.was, s.now))
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        names,
        [
            ("tip_d_mm".to_string(), 43.392, 42.333),
            ("width_mm".to_string(), 6.0, 8.0)
        ]
    );
}
