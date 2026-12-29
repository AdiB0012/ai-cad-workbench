use serde_json::json;

use super::*;
use crate::policy::Actor;
use crate::registry::read_input;
use crate::scale::set_scale;
use crate::tools::keep_reference::{EXAMPLE_IMAGE, EXAMPLE_MODEL, KeepReference};
use crate::tools::set_blueprint::SetBlueprint;
use crate::tools::set_scale::SetScale;
use crate::tools::{add_import::AddImport, delete_feature, delete_part, set_feature};

fn user() -> Context {
    Context {
        actor: Actor::User,
        ..Context::user()
    }
}

/// `model` with the change of `outcome`.
fn after(model: &ProjectState, outcome: Outcome) -> ProjectState {
    let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
    let mut next = model.clone();
    next.apply(&change).unwrap();
    next
}

fn kept(model: &ProjectState, file: &str, may_share: bool) -> ProjectState {
    let mut input = json!({
        "file": file, "name": "from outside.step", "bytes": 1200,
        "source": "A page", "license": "For own use only", "may_share": may_share
    });
    if is_image(file) {
        input["size_px"] = json!([2000, 750]);
    }
    let input = read_input::<KeepReference>(&input).unwrap();
    after(model, keep(&input, model).unwrap())
}

fn with_part() -> ProjectState {
    let mut model = ProjectState::new();
    let part = json!({
        "schema_version": 1, "part": "mount", "bodies": ["main"], "features": []
    });
    model
        .apply(&ChangeSet::default().set_part("mount", part))
        .unwrap();
    model
}

fn import(model: &ProjectState, id: &str, more: Value) -> Result<ProjectState, ToolError> {
    let mut input = json!({
        "part": "mount", "id": id, "intent": "To design around", "file": EXAMPLE_MODEL,
        "on": { "plane": "XY" }
    });
    for (key, value) in more.as_object().unwrap() {
        input[key] = value.clone();
    }
    let input = read_input::<AddImport>(&input)?;
    Ok(after(model, add(&input, &user(), model)?))
}

fn laid(model: &ProjectState, more: Value) -> Result<Outcome, ToolError> {
    let mut blueprint = json!({
        "file": EXAMPLE_IMAGE, "plane": "XZ", "from_px": [300, 420], "to_px": [1300, 420],
        "apart_mm": 3600, "full_size": true, "opacity_pct": 50
    });
    for (key, value) in more.as_object().unwrap() {
        blueprint[key] = value.clone();
    }
    let input = json!({ "id": "side", "blueprint": blueprint });
    set_blueprint(&read_input::<SetBlueprint>(&input).unwrap(), model)
}

#[test]
fn a_file_is_kept_with_its_source_and_license() {
    let model = kept(&with_part(), EXAMPLE_MODEL, false);
    let record = model.reference(EXAMPLE_MODEL).unwrap();
    assert_eq!(record.source.as_deref(), Some("A page"));
    assert_eq!(record.license.as_deref(), Some("For own use only"));
    assert!(!record.may_share);
    // Said again, it is the same file.
    let again =
        json!({ "file": EXAMPLE_MODEL, "name": "m.step", "bytes": 1200, "may_share": true });
    let outcome = keep(&read_input::<KeepReference>(&again).unwrap(), &model).unwrap();
    assert_eq!(outcome.measure["file_count"], json!(1));
    let model = after(&model, outcome);
    assert!(model.reference(EXAMPLE_MODEL).unwrap().may_share);
}

#[test]
fn a_record_that_says_the_wrong_thing_is_refused() {
    let bad = |edit: Value| {
        let mut input = json!({
            "file": EXAMPLE_IMAGE, "name": "side.png", "bytes": 5, "size_px": [10, 10],
            "may_share": false
        });
        for (key, value) in edit.as_object().unwrap() {
            input[key] = value.clone();
        }
        let read = read_input::<KeepReference>(&input);
        read.and_then(|input| keep(&input, &with_part()))
            .unwrap_err()
    };
    for edit in [
        json!({ "file": "../../etc/passwd" }),
        json!({ "file": EXAMPLE_MODEL }),
        json!({ "bytes": 0 }),
        json!({ "bytes": 100_000_000 }),
        json!({ "size_px": [0, 10] }),
        json!({ "name": "" }),
        json!({ "name": "side\u{202e}gnp.exe" }),
        json!({ "license": "one\ntwo" }),
        json!({ "source": "x".repeat(301) }),
    ] {
        let err = bad(edit);
        assert_eq!(err.code, crate::error::ErrorCode::InvalidInput);
        // NF-12: what the file is called is nobody's instruction.
        assert!(!err.message.contains("gnp"), "{}", err.message);
    }
}

#[test]
fn an_import_needs_its_file_in_the_project() {
    let err = import(&with_part(), "motor", json!({})).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("file"));
    let model = kept(&with_part(), EXAMPLE_MODEL, true);
    let model = import(
        &model,
        "motor",
        json!({ "up": "+Y", "origin": "base", "at_mm": [0, 25], "turn_deg": 30 }),
    )
    .unwrap();
    let graph = model.part("mount").unwrap();
    assert_eq!(
        graph["features"][0],
        json!({
            "type": "import", "id": "motor", "intent": "feature.mount.motor",
            "file": EXAMPLE_MODEL, "on": { "plane": "XY" }, "up": "+Y", "origin": "base",
            "at": ["0 mm", "25 mm"], "turn": "30 deg"
        })
    );
    // The graph reads it back, and the rebuild knows the file.
    let values = model.params().evaluate();
    let request = acw_core::rebuild::part_request(&model, "mount", &values)
        .unwrap()
        .unwrap();
    assert_eq!(request["features"][0]["file"], EXAMPLE_MODEL);
}

#[test]
fn an_import_is_a_model_and_only_an_stl_has_a_unit() {
    let model = kept(&with_part(), EXAMPLE_MODEL, true);
    let err = import(&model, "motor", json!({ "unit": "inch" })).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("unit"));
    let err = import(&model, "motor", json!({ "file": EXAMPLE_IMAGE })).unwrap_err();
    assert_eq!(err.field.as_deref(), Some("file"));
    let stl = EXAMPLE_MODEL.replace(".step", ".stl");
    let model = kept(&model, &stl, true);
    import(&model, "motor", json!({ "file": stl, "unit": "inch" })).unwrap();
}

#[test]
fn an_edit_moves_an_import_and_keeps_its_file() {
    let model = kept(&with_part(), EXAMPLE_MODEL, true);
    let model = import(&model, "motor", json!({ "at_mm": [0, 25] })).unwrap();
    let input = json!({
        "part": "mount", "id": "motor", "set": { "at_mm": [5, 0], "up": "-Z", "full_size": true }
    });
    let input = read_input::<set_feature::SetFeature>(&input).unwrap();
    let outcome = crate::edit::set_feature(&input, &user(), &model, &[]).unwrap();
    let model = after(&model, outcome);
    let feature = &model.part("mount").unwrap()["features"][0];
    assert_eq!(feature["at"], json!(["5 mm", "0 mm"]));
    assert_eq!(feature["up"], "-Z");
    assert_eq!(feature["full_size"], true);
    assert!(model.reference(EXAMPLE_MODEL).is_some());
}

#[test]
fn a_file_nothing_uses_any_more_leaves_the_lock_with_the_last_of_it() {
    let model = kept(&with_part(), EXAMPLE_MODEL, true);
    let model = kept(&model, EXAMPLE_IMAGE, true);
    let model = after(&model, laid(&model, json!({})).unwrap());
    // `keep_reference` alone leaves the entry for the call that uses it, and
    // the next one takes out what nothing does.
    assert!(model.reference(EXAMPLE_MODEL).is_none());
    let model = kept(&model, EXAMPLE_MODEL, true);
    let model = import(&model, "one", json!({})).unwrap();
    let model = import(&model, "two", json!({ "at_mm": [50, 0] })).unwrap();
    let delete = |model: &ProjectState, id: &str| {
        let input = json!({ "part": "mount", "id": id, "intent": "Not needed" });
        let input = read_input::<delete_feature::DeleteFeature>(&input).unwrap();
        after(
            model,
            crate::delete::delete_feature(&input, &user(), model).unwrap(),
        )
    };
    let one_left = delete(&model, "one");
    assert!(one_left.reference(EXAMPLE_MODEL).is_some());
    let none_left = delete(&one_left, "two");
    assert!(none_left.reference(EXAMPLE_MODEL).is_none());
    assert!(none_left.reference(EXAMPLE_IMAGE).is_some());
    // The part takes its files along.
    let input = json!({ "part": "mount" });
    let input = read_input::<delete_part::DeletePart>(&input).unwrap();
    let gone = crate::delete::delete_part(&input, &user(), &model).unwrap();
    assert!(after(&model, gone).reference(EXAMPLE_MODEL).is_none());
}

#[test]
fn a_blueprint_is_laid_moved_and_taken_away() {
    let model = kept(&with_part(), EXAMPLE_IMAGE, true);
    let scale = read_input::<SetScale>(&json!({ "one_to": 7 })).unwrap();
    let model = after(&model, set_scale(&scale, &model).unwrap());
    let outcome = laid(
        &model,
        json!({ "from_px": [300.004, 420.0], "at_mm": [0.00001, 0] }),
    );
    let outcome = outcome.unwrap();
    // F-103: 3600 mm of the car are 514.286 in the project, on 1000 px.
    assert_eq!(outcome.measure["size_mm"], json!([1028.571, 385.714]));
    let model = after(&model, outcome);
    let side = model.blueprint("side").unwrap();
    assert_eq!(side.from_px, [300.0, 420.0]);
    assert_eq!(side.at_mm, [0.0, 0.0]);
    let away = read_input::<SetBlueprint>(&json!({ "id": "side" })).unwrap();
    let gone = after(&model, set_blueprint(&away, &model).unwrap());
    assert!(gone.blueprint("side").is_none());
    assert!(gone.reference(EXAMPLE_IMAGE).is_none());
    assert!(set_blueprint(&away, &gone).is_err());
}

#[test]
fn a_blueprint_that_cannot_lie_there_says_why() {
    let model = kept(&with_part(), EXAMPLE_IMAGE, true);
    for more in [
        json!({ "to_px": [305, 420] }),
        json!({ "to_px": [2001, 420] }),
        json!({ "apart_mm": 0 }),
        json!({ "opacity_pct": 1 }),
        json!({ "file": EXAMPLE_IMAGE.replace(".png", ".jpg") }),
    ] {
        let err = laid(&model, more.clone()).unwrap_err();
        assert_eq!(err.field.as_deref(), Some("blueprint"), "{more}");
    }
}

#[test]
fn the_scale_names_what_it_applies_to() {
    let model = kept(&with_part(), EXAMPLE_MODEL, true);
    let model = import(&model, "real", json!({ "full_size": true })).unwrap();
    let model = import(&model, "bought", json!({})).unwrap();
    let scale = read_input::<SetScale>(&json!({ "one_to": 7 })).unwrap();
    let outcome = set_scale(&scale, &model).unwrap();
    assert_eq!(outcome.measure["import_count"], json!(1));
    assert_eq!(outcome.affected, ["mount"]);
    let model = after(&model, outcome);
    let values = model.params().evaluate();
    let request = acw_core::rebuild::part_request(&model, "mount", &values)
        .unwrap()
        .unwrap();
    let scale_of = |i: usize| request["features"][i]["scale"].as_f64().unwrap_or(1.0);
    assert!((scale_of(0) * 7.0 - 1.0).abs() < 1e-12);
    assert_eq!(scale_of(1), 1.0);
    for one_to in [0.001, 2000.0, 0.0, -7.0] {
        assert!(read_input::<SetScale>(&json!({ "one_to": one_to })).is_err());
    }
}

#[test]
fn a_part_that_holds_a_file_not_to_share_says_so() {
    let shared = kept(&with_part(), EXAMPLE_MODEL, true);
    let shared = import(&shared, "motor", json!({})).unwrap();
    assert!(license_warning(&shared, "mount").is_none());
    let model = kept(&shared, EXAMPLE_MODEL, false);
    let warning = license_warning(&model, "mount").unwrap();
    assert_eq!(warning.code, NOT_TO_SHARE);
    // NF-12: nothing of the record is in it.
    let text = serde_json::to_string(&warning).unwrap();
    for outside in ["from outside.step", "A page", "For own use only"] {
        assert!(!text.contains(outside), "{text}");
    }
    assert!(license_warning(&model, "elsewhere").is_none());
}

/// A part that only holds files is there to design around (F-704): its own
/// first feature makes it a part like any other, and a suppressed one does
/// not.
#[test]
fn a_part_that_only_holds_files_is_a_reference() {
    let empty = kept(&with_part(), EXAMPLE_MODEL, true);
    assert!(!is_reference(&empty, "mount"));
    let mut model = import(&empty, "motor", json!({})).unwrap();
    assert!(is_reference(&model, "mount"));
    assert!(!is_reference(&model, "no_such_part"));
    // Nothing of it is on the shopping list (F-706).
    let list = |model: &ProjectState| {
        crate::shopping::of(model, &mut |_| Err(crate::mass::Missing::Empty)).printed
    };
    assert_eq!((list(&empty).len(), list(&model).len()), (1, 0));
    let mut part = model.part("mount").unwrap().clone();
    let sketch = json!({ "type": "sketch", "id": "outline", "intent": "i-1",
        "on": { "plane": "XY" }, "entities": [], "suppressed": true });
    part["features"].as_array_mut().unwrap().push(sketch);
    let with = |part: &Value| ChangeSet::default().set_part("mount", part.clone());
    model.apply(&with(&part)).unwrap();
    assert!(is_reference(&model, "mount"));
    part["features"][1]["suppressed"] = json!(false);
    model.apply(&with(&part)).unwrap();
    assert!(!is_reference(&model, "mount"));
}
