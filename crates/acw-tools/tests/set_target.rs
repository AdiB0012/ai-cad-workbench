//! ACW-59 (F-800, AD-13): `set_target` through the command path: what it
//! pins, which parts it changes, and what undo and the summary say.

// Tests may unwrap (.claude/rules/rust.md); clippy's test exemption does not
// reach the helpers below, which are not themselves #[test] functions.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, RwLock};

use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, ProjectState, Transactions};
use acw_print::{Catalog, Target};
use acw_tools::target::{made_for, pinned};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, CoreExecutor, Envelope, ErrorCode, LibraryExecutor,
    MemoryLog, Phase, Registry, Request, SharedCatalog, Sinks, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-22T10:00:00Z";
const PLA: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_pla";
const PETG: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_petg";
const TPU: &str = "bambu_lab_p1s_0_4_stainless_steel_textured_pei_tpu";

fn part() -> Value {
    json!({ "schema_version": 1, "bodies": [], "features": [] })
}

/// Three parts and no target.
fn car(catalog: SharedCatalog) -> CommandPath {
    let mut state = ProjectState::new();
    let parts = ["chassis", "lid", "tyre"]
        .into_iter()
        .fold(ChangeSet::default(), |change, id| {
            let mut graph = part();
            graph["part"] = json!(id);
            change.set_part(id, graph)
        });
    state.apply(&parts).unwrap();
    CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(catalog)),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    )
}

fn builtin() -> SharedCatalog {
    Arc::new(RwLock::new(Catalog::builtin().unwrap()))
}

/// The user's own change, with their click on the confirmation.
fn set(path: &mut CommandPath, input: Value) -> Envelope {
    confirmed(path, "set_target", input)
}

fn confirmed(path: &mut CommandPath, tool: &str, input: Value) -> Envelope {
    let confirmation = path
        .registry()
        .check(&Context::user(), tool, &input)
        .ok()
        .map(|checked| Confirmation::user_clicked(&checked));
    let revision = path.transactions().revision();
    path.hand(
        Request {
            tool,
            input: &input,
            confirmation: confirmation.as_ref(),
            at: AT,
        },
        "Target",
        revision,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
}

fn ok(path: &mut CommandPath, input: Value) -> Envelope {
    let envelope = set(path, input);
    assert!(envelope.ok, "{envelope:?}");
    envelope
}

fn state(path: &CommandPath) -> &ProjectState {
    path.transactions().state()
}

fn names(path: &CommandPath) -> Vec<&str> {
    state(path).targets().map(|(name, _)| name).collect()
}

fn made(path: &CommandPath, part: &str) -> Target {
    made_for(state(path), part).unwrap().1.unwrap()
}

/// A project made for PLA on a P1S, with the tyre in TPU.
fn car_with_targets(catalog: SharedCatalog) -> CommandPath {
    let mut path = car(catalog);
    ok(
        &mut path,
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    ok(&mut path, json!({ "part": "tyre", "material": "tpu" }));
    path
}

#[test]
fn the_projects_default_is_what_every_part_is_made_for() {
    let mut path = car(builtin());
    let first = ok(
        &mut path,
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    assert_eq!(first.measure["target"], PLA);
    assert_eq!(
        first.measure["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    assert!(!first.measure.contains_key("was"));
    assert_eq!(first.measure["fit_source"], "default:bambu-lab-p1s/pla");
    assert_eq!(first.measure["parts"], json!(["chassis", "lid", "tyre"]));
    assert_eq!(first.affected, ["chassis", "lid", "tyre"]);
    // F-501: a default table is flagged.
    assert_eq!(first.warnings[0].code, "FIT_UNCALIBRATED");
    assert_eq!(state(&path).default_target(), Some(PLA));

    // AD-13: the values are in the model, not only the ids.
    let target = pinned(state(&path), PLA).unwrap();
    assert_eq!(target.printer.usable.height_mm, 250.0);
    assert_eq!(target.fit_table.material, "pla");
}

#[test]
fn a_part_with_its_own_target_leaves_the_default_alone() {
    let mut path = car_with_targets(builtin());
    assert_eq!(state(&path).default_target(), Some(PLA));
    assert_eq!(state(&path).own_target("tyre"), Some(TPU));
    assert_eq!(made(&path, "tyre").material.id, "tpu");
    assert_eq!(made(&path, "lid").material.id, "pla");
    // The nozzle and the plate stay those of the default.
    assert_eq!(made(&path, "tyre").plate, "textured_pei");

    // A new default changes only the parts that follow it, and the PLA
    // target nobody is made for any more is gone.
    let petg = ok(&mut path, json!({ "material": "petg" }));
    assert_eq!(petg.measure["parts"], json!(["chassis", "lid"]));
    assert_eq!(
        petg.measure["was"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    assert_eq!(names(&path), [PETG, TPU]);
}

#[test]
fn a_part_can_follow_the_default_again() {
    let mut path = car_with_targets(builtin());
    let back = ok(&mut path, json!({ "part": "tyre", "follow_default": true }));
    assert_eq!(back.measure["target"], PLA);
    assert_eq!(back.measure["parts"], json!(["tyre"]));
    assert_eq!(state(&path).own_target("tyre"), None);
    assert!(state(&path).part("tyre").unwrap().get("target").is_none());
    assert_eq!(names(&path), [PLA]);

    let again = set(&mut path, json!({ "part": "tyre", "follow_default": true }));
    let err = again.error.unwrap();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    assert!(
        err.message
            .contains("follows the project's default already")
    );
}

#[test]
fn a_part_may_name_the_default_as_its_own_and_keep_it() {
    let mut path = car_with_targets(builtin());
    let own = ok(&mut path, json!({ "part": "lid", "material": "pla" }));
    // Nothing the lid builds with changed, but its file did.
    assert_eq!(own.measure["parts"], json!([]));
    assert_eq!(own.affected, ["lid"]);
    ok(&mut path, json!({ "material": "petg" }));
    assert_eq!(made(&path, "lid").material.id, "pla");
    assert_eq!(made(&path, "chassis").material.id, "petg");
}

/// A deleted part takes its own target with it, and undo brings both back.
#[test]
fn a_deleted_parts_own_target_goes_unless_another_part_uses_it() {
    let mut path = car_with_targets(builtin());
    ok(&mut path, json!({ "part": "lid", "material": "tpu" }));
    assert!(confirmed(&mut path, "delete_part", json!({ "part": "tyre" })).ok);
    assert_eq!(names(&path), [PLA, TPU]);
    let before = state(&path).clone();
    assert!(confirmed(&mut path, "delete_part", json!({ "part": "lid" })).ok);
    assert_eq!(names(&path), [PLA]);
    let revision = path.transactions().revision();
    let mut sinks = Sinks {
        journal: &mut NoJournal,
        log: &mut MemoryLog::default(),
    };
    path.undo(Actor::User, revision, AT, &mut sinks).unwrap();
    assert_eq!(state(&path), &before);
}

#[test]
fn undo_takes_the_whole_change_back() {
    let mut path = car_with_targets(builtin());
    let before = state(&path).clone();
    ok(&mut path, json!({ "material": "petg" }));
    let revision = path.transactions().revision();
    path.undo(
        Actor::User,
        revision,
        AT,
        &mut Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        },
    )
    .unwrap();
    assert_eq!(state(&path), &before);
}

/// F-805: the envelope lists each hole and joint the new target resizes,
/// so the user and the model see it before the parts rebuild. A part that
/// keeps its own target is not in it.
#[test]
fn a_new_target_lists_the_sizes_it_moves() {
    let mut path = car_with_targets(builtin());
    let clip = |part: &str| {
        json!({
            "schema_version": 1, "part": part, "bodies": ["main"],
            "features": [
                { "type": "sketch", "id": "s", "intent": "i-1", "on": { "plane": "XY" },
                  "entities": [{ "id": "c", "circle": { "centre": ["0 mm", "0 mm"], "d": "60 mm" } }] },
                { "type": "extrude", "id": "base", "intent": "i-1", "profile": "s",
                  "distance": "10 mm", "operation": "new" },
                { "type": "snap_fit", "id": "clip", "intent": "i-1", "on": { "face": "base.end" },
                  "at": [{ "id": "a", "at": ["0 mm", "0 mm"] }], "end": "hook", "toward": "90 deg",
                  "length": "15 mm", "width": "6 mm", "undercut": "1.2 mm", "use": "once",
                  "fit": "loose" }
            ]
        })
    };
    let mut state = state(&path).clone();
    // The lid keeps PLA as its own target.
    let mut lid = clip("lid");
    lid["target"] = json!(state.default_target().unwrap());
    let intent = acw_core::Intent {
        part: None,
        feature: None,
        text: "A clip".into(),
        author: acw_core::Author::User,
        at: AT.into(),
    };
    state
        .apply(
            &ChangeSet::default()
                .add_intent("i-1", intent)
                .set_part("chassis", clip("chassis"))
                .set_part("lid", lid),
        )
        .unwrap();
    path = CommandPath::new(
        Registry::new(),
        Box::new(LibraryExecutor::new(builtin())),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    );
    let petg = ok(&mut path, json!({ "material": "petg" }));
    assert_eq!(petg.measure["parts"], json!(["chassis"]));
    assert_eq!(
        petg.measure["sizes"],
        json!([{ "part": "chassis", "feature": "clip", "size": "thickness_mm",
                 "was_mm": 1.704, "now_mm": 1.724 }])
    );
    // Another plate moves no size.
    let plate = ok(&mut path, json!({ "nozzle_mm": 0.6 }));
    assert_eq!(plate.measure["sizes"], json!([]));
}

/// AD-13: the library moves on, the project does not until the user says.
#[test]
fn a_target_keeps_its_values_until_it_is_refreshed() {
    let shared = builtin();
    let mut path = car_with_targets(shared.clone());
    let density = |path: &CommandPath| made(path, "lid").material.density.g_per_cm3;
    let pinned_density = density(&path);

    let mut materials = acw_print::Catalog::builtin().unwrap().materials().to_vec();
    let pla = materials.iter_mut().find(|m| m.id == "pla").unwrap();
    pla.density.g_per_cm3 = 1.31;
    let printers = Catalog::builtin().unwrap().printers().to_vec();
    *shared.write().unwrap() = Catalog::new(printers, materials, Vec::new());

    ok(&mut path, json!({ "part": "chassis", "material": "pla" }));
    assert_eq!(density(&path), pinned_density);

    let fresh = ok(&mut path, json!({ "refresh": true }));
    assert_eq!(density(&path), 1.31);
    // Every part on the target moves, the chassis's own naming of it too.
    assert_eq!(fresh.measure["parts"], json!(["chassis", "lid"]));
    assert_eq!(names(&path), [PLA, TPU]);
}

/// `refresh` is about values: it gives a part no target of its own.
#[test]
fn refreshing_a_part_that_follows_the_default_leaves_it_following() {
    let shared = builtin();
    let mut path = car_with_targets(shared.clone());
    let mut materials = Catalog::builtin().unwrap().materials().to_vec();
    let pla = materials.iter_mut().find(|m| m.id == "pla").unwrap();
    pla.density.g_per_cm3 = 1.31;
    let printers = Catalog::builtin().unwrap().printers().to_vec();
    *shared.write().unwrap() = Catalog::new(printers, materials, Vec::new());

    let fresh = ok(&mut path, json!({ "part": "lid", "refresh": true }));
    assert_eq!(fresh.measure["parts"], json!(["chassis", "lid"]));
    assert_eq!(state(&path).own_target("lid"), None);
    ok(&mut path, json!({ "material": "petg" }));
    assert_eq!(made(&path, "lid").material.id, "petg");
}

/// A project that moved to another machine: the library there lacks a
/// material, but the project holds its values (AD-13).
#[test]
fn a_pinned_material_the_library_lacks_can_still_be_used() {
    let shared = builtin();
    let mut path = car_with_targets(shared.clone());
    let builtin = Catalog::builtin().unwrap();
    let mut others = builtin.materials().to_vec();
    others.retain(|m| m.id != "pla");
    *shared.write().unwrap() = Catalog::new(builtin.printers().to_vec(), others, Vec::new());

    let same = ok(&mut path, json!({ "part": "tyre", "material": "pla" }));
    assert_eq!(same.measure["target"], PLA);
    // Another nozzle takes the project's own values of the material.
    ok(&mut path, json!({ "nozzle_mm": 0.6 }));
    let pla = builtin.material("pla").unwrap();
    assert_eq!(&made(&path, "lid").material, pla);
    // Newer values can only come from the library.
    let err = set(&mut path, json!({ "refresh": true })).error.unwrap();
    assert_eq!(err.field.as_deref(), Some("material"));
}

#[test]
fn a_choice_that_does_not_fit_changes_nothing() {
    let mut path = car_with_targets(builtin());
    let before = state(&path).clone();
    for (input, field, says) in [
        (json!({ "material": "wood" }), "material", "pla, petg"),
        (json!({ "nozzle_mm": 0.5 }), "nozzle_mm", "0.6 mm"),
        (json!({ "plate": "glass" }), "plate", "textured_pei"),
        (json!({ "printer": "prusa" }), "printer", "bambu-lab-p1p"),
        (json!({ "part": "wing", "material": "pla" }), "part", "wing"),
        (json!({}), "printer", "name what changes"),
        (json!({ "part": "lid" }), "printer", "name what changes"),
        (json!({ "nozzle_mm": 0 }), "nozzle_mm", "above 0"),
        (json!({ "follow_default": true }), "part", "name the part"),
        (
            json!({ "part": "tyre", "follow_default": true, "plate": "cool" }),
            "follow_default",
            "no choice of its own",
        ),
    ] {
        let err = set(&mut path, input.clone()).error.unwrap();
        assert_eq!(err.code, ErrorCode::InvalidInput, "{input}");
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err:?}");
        assert!(err.message.contains(says), "{input}: {}", err.message);
    }
    assert_eq!(state(&path), &before);
}

/// F-404: a part the user buys, such as a steel rod, says so and is made for
/// nothing. What it was made for stays, for when it is printed after all.
#[test]
fn a_bought_part_is_made_for_nothing_and_prints_again_as_before() {
    let mut path = car_with_targets(builtin());
    let before = state(&path).clone();
    let bought = ok(&mut path, json!({ "part": "tyre", "bought": true }));
    assert_eq!(
        json!(bought.measure),
        json!({ "bought": true, "parts": ["tyre"], "sizes": [] })
    );
    assert!(bought.warnings.is_empty(), "{:?}", bought.warnings);
    assert!(state(&path).is_bought("tyre") && !state(&path).is_bought("lid"));
    assert_eq!(state(&path).part("tyre").unwrap()["bought"], true);
    assert_eq!(state(&path).own_target("tyre"), Some(TPU));
    assert_eq!(names(&path), [PLA, TPU]);

    // No target and no second word goes on it while it is bought.
    let held = state(&path).clone();
    for (input, field, says) in [
        (
            json!({ "part": "tyre", "material": "petg" }),
            "part",
            "set_target with bought false",
        ),
        (
            json!({ "part": "tyre", "follow_default": true }),
            "part",
            "",
        ),
        (
            json!({ "part": "lid", "bought": false }),
            "bought",
            "a part to print already",
        ),
        (json!({ "part": "nose", "bought": true }), "part", "no part"),
        (json!({ "bought": true }), "part", "name the part"),
        (
            json!({ "part": "lid", "bought": true, "material": "petg" }),
            "bought",
            "no printer and no material",
        ),
    ] {
        let err = set(&mut path, input.clone()).error.unwrap();
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err:?}");
        assert!(err.message.contains(says), "{input}: {}", err.message);
    }
    assert_eq!(state(&path), &held);
    // The word of a model alone would hide what the checks find.
    let asked = json!({ "part": "lid", "bought": true });
    let model = Context::agent(Phase::Act);
    let checked = Registry::new().check(&model, "set_target", &asked).unwrap();
    assert!(checked.confirm().is_some(), "{asked}");

    ok(&mut path, json!({ "part": "tyre", "bought": false }));
    assert_eq!(state(&path), &before);

    // Printed again, and in another material at once.
    ok(&mut path, json!({ "part": "tyre", "bought": true }));
    let petg = json!({ "part": "tyre", "bought": false, "material": "petg" });
    let again = ok(&mut path, petg);
    assert_eq!(again.measure["target"], PETG);
    assert_eq!(again.measure["bought"], false);
    assert!(!state(&path).is_bought("tyre"));
    assert_eq!(made(&path, "tyre").material.id, "petg");
    ok(&mut path, json!({ "part": "tyre", "bought": true }));
    let follows = json!({ "part": "tyre", "bought": false, "follow_default": true });
    ok(&mut path, follows);
    assert_eq!(state(&path).own_target("tyre"), None);
    assert!(!state(&path).is_bought("tyre"));
}

/// F-209: a model's call waits for the user's click.
#[test]
fn a_model_cannot_change_a_target_without_the_users_click() {
    let mut path = car_with_targets(builtin());
    let agent = Context::agent(Phase::Act);
    let mut log = MemoryLog::default();
    let revision = path.transactions().revision();
    path.begin(&agent, revision, AT, &mut log).unwrap();
    let input = json!({ "material": "petg" });
    let refused = path.call(
        &agent,
        Request {
            tool: "set_target",
            input: &input,
            confirmation: None,
            at: AT,
        },
        &mut log,
    );
    assert_eq!(refused.error.unwrap().code, ErrorCode::Denied);
    assert_eq!(path.transactions().view().default_target(), Some(PLA));
}

/// A hand-edited file cannot make a part build with values that break a
/// rule, and setting the target mends it.
#[test]
fn a_damaged_target_is_named_and_can_be_set_again() {
    let mut state = ProjectState::new();
    let mut lid = part();
    lid["target"] = json!("gone");
    state
        .apply(
            &ChangeSet::default()
                .set_part("lid", lid)
                .set_part("chassis", part())
                .set_target(PLA, json!({ "plate": "textured_pei" }))
                .set_default_target(Some(PLA)),
        )
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    );
    let warnings = |path: &mut CommandPath| {
        let input = json!({});
        let request = Request {
            tool: "get_model_summary",
            input: &input,
            confirmation: None,
            at: AT,
        };
        path.read(request, &mut MemoryLog::default()).measure["warnings"].clone()
    };
    let before = warnings(&mut path);
    let named: Vec<&str> = before
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["code"] == "TARGET_UNREADABLE")
        .map(|w| w["target"].as_str().unwrap())
        .collect();
    assert_eq!(named, [PLA, "gone"]);

    ok(
        &mut path,
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    ok(&mut path, json!({ "part": "lid", "follow_default": true }));
    assert_eq!(warnings(&mut path), json!([]));
    // The damaged entry gave up its name instead of a second one beside it.
    assert_eq!(names(&path), [PLA]);
}

/// A damaged entry still says which choices the user made.
#[test]
fn mending_a_damaged_target_keeps_the_choices_it_still_shows() {
    let mut path = car_with_targets(builtin());
    ok(&mut path, json!({ "nozzle_mm": 0.6, "plate": "cool" }));
    let good = made(&path, "lid");
    let damaged = |path: &CommandPath, name: &str| {
        let mut value = state(path)
            .target(state(path).default_target().unwrap())
            .unwrap()
            .clone();
        value["fit_table"]["press_mm"] = json!(-1);
        let mut state = state(path).clone();
        state
            .apply(
                &ChangeSet::default()
                    .set_target(name, value)
                    .set_default_target(Some(name)),
            )
            .unwrap();
        CommandPath::new(
            Registry::new(),
            Box::new(CoreExecutor),
            Box::new(Unchecked),
            Transactions::new(state, 0),
        )
    };

    // The library's values again, under the name it had.
    let mut path = damaged(&path, "mine");
    assert!(made_for(state(&path), "lid").unwrap().1.is_err());
    let mended = ok(&mut path, json!({ "refresh": true }));
    assert_eq!(mended.measure["target"], "mine");
    assert_eq!(made(&path, "lid"), good);

    // Another material, with the nozzle and the plate as they were.
    let mut path = damaged(&path, "mine");
    ok(&mut path, json!({ "material": "petg" }));
    assert_eq!(made(&path, "lid").nozzle, good.nozzle);
    assert_eq!(made(&path, "lid").plate, good.plate);

    // Without readable choices, the call says why and what to name.
    let mut state = state(&path).clone();
    state
        .apply(&ChangeSet::default().set_default_target(Some("gone")))
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    );
    let err = set(&mut path, json!({ "material": "petg" })).error.unwrap();
    assert!(err.message.contains("target gone"), "{}", err.message);
    assert!(err.message.contains("name the printer"), "{}", err.message);
}

/// Two entries with the same choices and other values, as after a merge:
/// a call stays with the one in use.
#[test]
fn a_target_in_use_is_not_swapped_for_its_twin() {
    let mut path = car_with_targets(builtin());
    let mut twin = state(&path).target(PLA).unwrap().clone();
    twin["material"]["name"] = json!("PLA twin");
    let mut both = state(&path).clone();
    both.apply(&ChangeSet::default().set_target("a_twin", twin))
        .unwrap();
    path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(both, 0),
    );
    let same = ok(&mut path, json!({ "material": "pla" }));
    assert_eq!(same.measure["target"], PLA);
    assert_eq!(same.measure["parts"], json!([]));
}

/// Two targets under one name's choices: a hand-named one is used as it
/// is, and a name that holds other choices is not overwritten.
#[test]
fn a_target_the_file_names_differently_is_found_by_its_choices() {
    let catalog = Catalog::builtin().unwrap();
    let petg = catalog
        .default_selection("bambu-lab-p1s")
        .map(|s| acw_print::Selection {
            material: "petg".into(),
            ..s
        })
        .and_then(|s| catalog.resolve(&s))
        .unwrap();
    let petg = serde_json::to_value(&petg).unwrap();
    let mut state = ProjectState::new();
    state
        .apply(
            &ChangeSet::default()
                .set_part("lid", part())
                .set_part("tyre", part())
                // PETG under the name PLA would get.
                .set_target(PLA, petg)
                .set_default_target(Some(PLA)),
        )
        .unwrap();
    let mut path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(Unchecked),
        Transactions::new(state, 0),
    );
    let same = ok(&mut path, json!({ "part": "lid", "material": "petg" }));
    assert_eq!(same.measure["target"], PLA);
    let other = ok(&mut path, json!({ "part": "tyre", "material": "pla" }));
    assert_eq!(other.measure["target"], format!("{PLA}_2"));
    assert_eq!(made(&path, "tyre").material.id, "pla");
    assert_eq!(made(&path, "lid").material.id, "petg");
}

#[test]
fn the_summary_says_what_each_part_is_made_for() {
    let mut path = car(builtin());
    let input = json!({ "detail": "outline" });
    let summary = |path: &mut CommandPath| {
        let request = Request {
            tool: "get_model_summary",
            input: &input,
            confirmation: None,
            at: AT,
        };
        path.read(request, &mut MemoryLog::default()).measure
    };
    let none = summary(&mut path);
    assert!(!none.contains_key("made_for"));
    assert_eq!(none["warnings"][0]["code"], "NO_TARGET");

    ok(
        &mut path,
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    ok(&mut path, json!({ "part": "tyre", "material": "tpu" }));
    let now = summary(&mut path);
    assert_eq!(
        now["made_for"],
        "Bambu Lab P1S · 0.4 mm nozzle · PLA · Bambu Textured PEI Plate"
    );
    let tyre = "Bambu Lab P1S · 0.4 mm nozzle · TPU · Bambu Textured PEI Plate";
    assert_eq!(
        now["parts"],
        json!([
            { "part": "chassis" },
            { "part": "lid" },
            { "part": "tyre", "made_for": tyre }
        ])
    );
    assert_eq!(now["warnings"], json!([]));
}
