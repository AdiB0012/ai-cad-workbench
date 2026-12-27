//! ACW-155 (F-502): `suggest_material` ranks the library's filaments for
//! what a part has to stand, says why, and leaves out what the part's
//! printer cannot print. The rules behind the order have their own tests in
//! `acw-rules`.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, RwLock};

use acw_core::{ChangeSet, ProjectState};
use acw_print::Catalog;
use acw_tools::tools::suggest_material::{
    Care, Grade, Need, Obstacle, SuggestedMaterials, SuitedMaterial,
};
use acw_tools::{
    Context, CoreExecutor, ErrorCode, Executor, LibraryExecutor, Phase, Registry, ToolError,
};
use serde_json::{Value, json};

/// A project with two parts, made for PLA on a P1S as it ships: a closed
/// chamber and a 0.4 mm nozzle of stainless steel.
fn car() -> ProjectState {
    let mut state = parts();
    set(
        &mut state,
        json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
    );
    state
}

fn parts() -> ProjectState {
    let mut state = ProjectState::new();
    let parts = ["motor_mount", "tyre"]
        .into_iter()
        .fold(ChangeSet::default(), |change, id| {
            let graph = json!({ "schema_version": 1, "part": id, "bodies": [], "features": [] });
            change.set_part(id, graph)
        });
    state.apply(&parts).unwrap();
    state
}

/// Set a target, as the user does.
fn set(state: &mut ProjectState, input: Value) {
    let user = Context::user();
    let checked = Registry::new().check(&user, "set_target", &input).unwrap();
    let outcome = CoreExecutor.run(checked.call(), &user, state).unwrap();
    let change: ChangeSet = serde_json::from_value(outcome.change.unwrap()).unwrap();
    state.apply(&change).unwrap();
}

/// The answer to a question of the assistant's while it plans.
fn answer(
    executor: &dyn Executor,
    state: &ProjectState,
    input: &Value,
) -> Result<SuggestedMaterials, ToolError> {
    let agent = Context::agent(Phase::Plan);
    let checked = Registry::new().check(&agent, "suggest_material", input)?;
    let outcome = executor.run(checked.call(), &agent, state)?;
    assert!(outcome.change.is_none());
    Ok(serde_json::from_value(Value::Object(outcome.measure)).unwrap())
}

fn ask(state: &ProjectState, input: Value) -> SuggestedMaterials {
    answer(&CoreExecutor, state, &input).unwrap()
}

fn refusal(state: &ProjectState, input: Value) -> ToolError {
    let err = answer(&CoreExecutor, state, &input).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput, "{input}: {err:?}");
    err
}

fn order(answer: &SuggestedMaterials) -> Vec<&str> {
    let ids = answer.materials.iter().map(|m| m.material.as_str());
    ids.collect()
}

fn recommended(answer: &SuggestedMaterials) -> Vec<&str> {
    let taken = answer.materials.iter().filter(|m| m.recommended);
    taken.map(|m| m.material.as_str()).collect()
}

fn of<'a>(answer: &'a SuggestedMaterials, id: &str) -> &'a SuitedMaterial {
    let found = answer.materials.iter().find(|m| m.material == id);
    found.unwrap_or_else(|| panic!("no {id} in {:?}", order(answer)))
}

/// What the ticket asks: beside a motor, ASA and PETG come before PLA, and
/// each says where it softens.
#[test]
fn a_motor_mount_gets_asa_or_petg_before_pla() {
    let answer = ask(
        &car(),
        json!({ "needs": ["heat", "stiff"], "part": "motor_mount" }),
    );
    let order = order(&answer);
    let place = |id: &str| order.iter().position(|m| *m == id).unwrap();
    assert_eq!(recommended(&answer), ["asa"]);
    assert!(
        place("asa") < place("petg") && place("petg") < place("pla"),
        "{order:?}"
    );

    let builtin = Catalog::builtin().unwrap();
    for (id, grade) in [
        ("asa", Grade::Good),
        ("petg", Grade::Fair),
        ("pla", Grade::Poor),
    ] {
        let heat = &of(&answer, id).reasons[0];
        assert_eq!((heat.need, heat.grade), (Need::Heat, grade), "{id}");
        let limit = builtin.material(id).unwrap().heat_limit.clone();
        assert_eq!(heat.softens_at_c, Some(limit.unwrap().hdt_c), "{id}");
    }
    assert_eq!(of(&answer, "asa").care, [Care::ClosedChamber, Care::Dry]);
    // The nozzle a P1S ships with is too soft for carbon fibre.
    assert_eq!(answer.left_out.len(), 1);
    assert_eq!(answer.left_out[0].material, "pa-cf");
    assert_eq!(answer.left_out[0].why, [Obstacle::HardNozzle]);
}

#[test]
fn a_tyre_gets_tpu() {
    let input = json!({ "needs": ["flexible", "rubbing"], "part": "tyre" });
    let answer = ask(&car(), input);
    assert_eq!(order(&answer)[0], "tpu");
    assert_eq!(recommended(&answer), ["tpu"]);
    let [flexible, rubbing] = of(&answer, "tpu").reasons.as_slice() else {
        panic!("one reason for each need");
    };
    assert_eq!(flexible.grade, Grade::Good);
    assert!(flexible.stiffness_mpa.is_some_and(|mpa| mpa < 100.0));
    assert_eq!(rubbing.grade, Grade::Good);
}

/// NF-09, and the ticket: the same answers give the same order every time,
/// in whatever order they come.
#[test]
fn the_same_question_gives_the_same_answer() {
    let state = car();
    let first = ask(&state, json!({ "needs": ["sun", "knocks", "heat"] }));
    for needs in [["sun", "knocks", "heat"], ["heat", "sun", "knocks"]] {
        assert_eq!(ask(&state, json!({ "needs": needs })), first);
    }
    let asked = first.materials[0].reasons.iter().map(|r| r.need);
    assert!(asked.eq([Need::Heat, Need::Knocks, Need::Sun]));
}

/// A temperature moves the limit: PLA stands 40 °C and not 60 °C.
#[test]
fn a_temperature_is_what_the_filament_has_to_stand() {
    let state = car();
    let pla = |t: f64| {
        let answer = ask(&state, json!({ "temperature_c": t }));
        of(&answer, "pla").reasons[0].grade
    };
    assert_eq!(pla(40.0), Grade::Good);
    assert_eq!(pla(60.0), Grade::Poor);
    // Hotter than any of them stands: the list stays, and none is the one
    // to take.
    let answer = ask(&state, json!({ "temperature_c": 300 }));
    assert_eq!(recommended(&answer), Vec::<&str>::new());
    assert_eq!(answer.materials.len(), 6);
}

/// The printer and the nozzle are those of the part, of the project where
/// the part has none, or those the call names.
#[test]
fn what_prints_goes_by_the_target() {
    let mut state = car();
    let left_out = |state: &ProjectState, with: Value| {
        let mut input = json!({ "needs": ["heat"] });
        input
            .as_object_mut()
            .unwrap()
            .extend(with.as_object().unwrap().clone());
        let answer = ask(state, input);
        assert_eq!(answer.materials.len() + answer.left_out.len(), 7);
        let out = answer.left_out.into_iter();
        out.map(|m| (m.material, m.why)).collect::<Vec<_>>()
    };
    let soft = vec![("pa-cf".to_string(), vec![Obstacle::HardNozzle])];
    assert_eq!(left_out(&state, json!({})), soft);

    // One part gets a hardened nozzle.
    let hard = json!({ "nozzle_material": "hardened_steel" });
    assert_eq!(left_out(&state, hard.clone()), []);
    let mut own = hard;
    own["part"] = json!("motor_mount");
    set(&mut state, own);
    assert_eq!(left_out(&state, json!({ "part": "motor_mount" })), []);
    assert_eq!(left_out(&state, json!({ "part": "tyre" })), soft);
    assert_eq!(left_out(&state, json!({})), soft);

    // A P1P is open, whatever plate the project's target names.
    let open = left_out(&state, json!({ "printer": "bambu-lab-p1p" }));
    let closed: Vec<_> = open
        .iter()
        .filter(|(_, why)| why.contains(&Obstacle::ClosedChamber))
        .map(|(id, _)| id.as_str())
        .collect();
    assert_eq!(closed, ["asa", "abs", "pa", "pa-cf"]);

    // A narrow nozzle says how wide it has to be.
    let answer = ask(&state, json!({ "needs": ["flexible"], "nozzle_mm": 0.2 }));
    let tpu = answer
        .left_out
        .iter()
        .find(|m| m.material == "tpu")
        .unwrap();
    assert_eq!(tpu.why, [Obstacle::WiderNozzle]);
    assert_eq!(tpu.least_nozzle_mm, Some(0.4));
}

/// Nothing says what prints, so nothing is left out, and each filament
/// names what it asks for.
#[test]
fn a_project_without_a_target_leaves_nothing_out() {
    let answer = ask(&parts(), json!({ "needs": ["heat"] }));
    assert_eq!(answer.left_out, []);
    let care = &of(&answer, "pa-cf").care;
    assert_eq!(*care, [Care::ClosedChamber, Care::Dry, Care::HardNozzle]);
}

/// The user's own materials count, with their own values (F-502).
#[test]
fn the_users_own_material_is_ranked_by_its_own_values() {
    let builtin = Catalog::builtin().unwrap();
    let mut materials = builtin.materials().to_vec();
    let mut own = builtin.material("pla").unwrap().clone();
    own.id = "user-heat-pla".into();
    own.name = "PLA for heat".into();
    own.fit_material = Some("pla".into());
    own.heat_limit.as_mut().unwrap().hdt_c = 130.0;
    materials.push(own);
    let printers = builtin.printers().to_vec();
    let shared = Arc::new(RwLock::new(Catalog::new(printers, materials, Vec::new())));

    let library = LibraryExecutor::new(shared);
    let input = json!({ "needs": ["heat", "stiff"] });
    let answer = answer(&library, &car(), &input).unwrap();
    assert_eq!(recommended(&answer), ["user-heat-pla"]);
    let own = of(&answer, "user-heat-pla");
    assert_eq!(own.name, "PLA for heat");
    assert_eq!(own.reasons[0].softens_at_c, Some(130.0));
    // Its maker's stiffness is not in the form, so PLA's counts.
    let pla = of(&answer, "pla");
    assert_eq!(own.reasons[1], pla.reasons[1]);
}

/// A target that breaks a rule still says which printer it names, and the
/// question is about the filament.
#[test]
fn a_damaged_target_still_names_its_printer() {
    let mut state = car();
    let name = state.default_target().unwrap().to_string();
    let mut target = state.target(&name).unwrap().clone();
    target["material"]["density"]["g_per_cm3"] = json!(-1);
    let damaged = ChangeSet::default().set_target(&name, target);
    state.apply(&damaged).unwrap();
    let answer = ask(&state, json!({ "needs": ["heat"] }));
    assert_eq!(answer.left_out[0].material, "pa-cf");
}

#[test]
fn a_question_that_makes_no_sense_names_the_field() {
    let state = car();
    for (input, field, says) in [
        (json!({}), "needs", "what the part has to stand"),
        (
            json!({ "needs": ["stiff", "flexible"] }),
            "needs",
            "one of the two",
        ),
        (json!({ "needs": ["cheap"] }), "needs[0]", "cheap"),
        (json!({ "temperature_c": 0 }), "temperature_c", "above 0"),
        (
            json!({ "temperature_c": 900 }),
            "temperature_c",
            "at most 400",
        ),
        (json!({ "needs": ["heat"], "part": "wing" }), "part", "wing"),
        (
            json!({ "needs": ["heat"], "printer": "prusa" }),
            "printer",
            "bambu-lab-p1p",
        ),
        (
            json!({ "needs": ["heat"], "nozzle_mm": 0 }),
            "nozzle_mm",
            "above 0",
        ),
        (
            json!({ "needs": ["heat"], "nozzle_mm": 0.5 }),
            "nozzle_mm",
            "0.6 mm",
        ),
        (
            json!({ "needs": ["heat"], "nozzle_material": "brass" }),
            "nozzle_material",
            "hardened steel",
        ),
    ] {
        let err = refusal(&state, input.clone());
        assert_eq!(err.field.as_deref(), Some(field), "{input}: {err:?}");
        assert!(err.message.contains(says), "{input}: {}", err.message);
        assert!(!err.quotes_outside_text, "{input}");
    }
}
