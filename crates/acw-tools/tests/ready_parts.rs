//! `find_ready_parts@1` and `add_ready_part@1` on the command path
//! (ACW-150, F-100, F-102, F-404): what each form asks, what it refuses, and
//! that a ready-made part is an ordinary one. That every part builds and
//! prints over the whole range of its form is tested on the real worker
//! (`crates/acw-app/tests/ready_parts.rs`).

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, RwLock};

use acw_core::transaction::NoJournal;
use acw_core::{ProjectState, Transactions};
use acw_print::Catalog;
use acw_tools::ready::fill::{Making, fill};
use acw_tools::ready::recipe::{Ask, Bound};
use acw_tools::ready::{calls, recipe, recipes};
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, ErrorCode, LibraryExecutor, MemoryLog,
    Registry, Request, Sinks, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-26T10:00:00Z";

/// A project of a user with the built-in library.
struct Bench {
    path: CommandPath,
}

impl Bench {
    /// Made for PLA on the P1S.
    fn new() -> Self {
        let mut bench = Self::without_target();
        bench.does(
            "set_target",
            json!({ "printer": "bambu-lab-p1s", "material": "pla" }),
        );
        bench
    }

    fn without_target() -> Self {
        let catalog = Arc::new(RwLock::new(Catalog::builtin().unwrap()));
        Self {
            path: CommandPath::new(
                Registry::new(),
                Box::new(LibraryExecutor::new(catalog)),
                Box::new(Unchecked),
                Transactions::new(ProjectState::new(), 1),
            ),
        }
    }

    /// One hand edit, with the click a call may need.
    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let confirmation = Registry::new()
            .check(&Context::user(), tool, &input)
            .ok()
            .map(|checked| Confirmation::user_clicked(&checked));
        self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: confirmation.as_ref(),
                at: AT,
            },
            tool,
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        )
    }

    /// A call that has to work.
    fn does(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input);
        assert!(envelope.ok, "{tool}: {:?}", envelope.error);
        envelope
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        self.path
            .undo(
                Actor::User,
                based_on,
                AT,
                &mut Sinks {
                    journal: &mut NoJournal,
                    log: &mut MemoryLog::default(),
                },
            )
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    /// The form of `id` with `values` in it.
    fn form(&mut self, id: &str, values: Value) -> Value {
        let envelope = self.does(
            "find_ready_parts",
            json!({ "ready_part": id, "values": values }),
        );
        envelope.measure["ready_parts"][0].clone()
    }

    /// The value a parameter has, in mm.
    fn mm(&self, name: &str) -> f64 {
        let values = self.state().params().evaluate();
        values.values[name].value
    }
}

/// The field `id` of a form.
fn field<'a>(form: &'a Value, id: &str) -> &'a Value {
    let fields = form["fields"].as_array().unwrap();
    fields
        .iter()
        .find(|field| field["id"] == id)
        .unwrap_or_else(|| panic!("no field {id} in {fields:?}"))
}

/// What `envelope` refused: the place and the words.
fn refused(envelope: &Envelope) -> (String, String) {
    let error = envelope.error.as_ref().unwrap();
    assert_eq!(error.code, ErrorCode::InvalidInput, "{error:?}");
    (error.field.clone().unwrap(), error.message.clone())
}

#[test]
fn every_file_reads_and_says_what_it_asks_in_both_languages() {
    let ids: Vec<&str> = recipes().iter().map(|recipe| recipe.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "motor_mount",
            "servo_mount",
            "bearing_block",
            "wheel",
            "tyre",
            "battery_tray",
            "electronics_box",
            "body_post"
        ]
    );
    for recipe in recipes() {
        let id = &recipe.id;
        // Every design is the app's own, and its file says so.
        assert!(recipe.design.starts_with("Drawn for AI CAD Workbench."));
        // A form is short.
        assert!(recipe.fields.len() <= 10, "{id}");
        assert!(recipe.about.len() <= 200, "{id}: {}", recipe.about.len());
        let mut said = BTreeSet::new();
        for (name, why) in recipe
            .fields
            .iter()
            .map(|field| (&field.id, &field.why))
            .chain(recipe.sizes.iter().map(|size| (&size.id, &size.why)))
        {
            assert!(why.en != why.de, "{id}.{name}: {}", why.en);
            assert!(
                !why.en.ends_with('.') && !why.de.ends_with('.'),
                "{id}.{name}"
            );
            said.insert(name);
        }
        for field in &recipe.fields {
            match &field.ask {
                Ask::Length {
                    min: Bound::Mm(min),
                    max: Bound::Mm(max),
                    default: Bound::Mm(default),
                    step,
                } => {
                    assert!(
                        min < max && (*min..=*max).contains(default),
                        "{id}.{}",
                        field.id
                    );
                    assert!(*step <= (max - min) / 5.0, "{id}.{}", field.id);
                }
                Ask::Choice { any, default } => assert!(any.contains(default), "{id}.{}", field.id),
                _ => {}
            }
        }
    }
}

#[test]
fn a_part_is_one_preview_and_one_undo_step() {
    let mut bench = Bench::new();
    let before = bench.state().clone();
    for recipe in recipes() {
        let made = bench.does(
            "add_ready_part",
            json!({ "ready_part": recipe.id, "part": recipe.id }),
        );
        let parts = made.measure["parts"].as_array().unwrap();
        assert_eq!(parts[0]["part"], *recipe.id);
        assert!(!parts[0]["features"].as_array().unwrap().is_empty());
        for part in parts {
            assert!(made.affected.iter().any(|id| part["part"] == **id));
        }
        bench.undo();
        assert_eq!(*bench.state(), before, "{}", recipe.id);
    }
}

/// What the form says it would make is what the call makes.
#[test]
fn the_form_names_the_parts_and_features_it_makes() {
    let mut bench = Bench::new();
    for recipe in recipes() {
        let form = bench.form(&recipe.id, json!({}));
        let made = bench.does(
            "add_ready_part",
            json!({ "ready_part": recipe.id, "part": recipe.id }),
        );
        assert_eq!(form["makes"], made.measure["parts"], "{}", recipe.id);
        let values = made.measure["values"].as_object().unwrap();
        for field in form["fields"].as_array().unwrap() {
            let id = field["id"].as_str().unwrap();
            assert_eq!(field["value"], values[id], "{}.{id}", recipe.id);
        }
        bench.undo();
    }
}

#[test]
fn every_length_is_a_parameter_with_its_reason() {
    let mut bench = Bench::new();
    bench.does(
        "add_ready_part",
        json!({
            "ready_part": "bearing_block", "part": "front_block", "name": "Vorderer Block",
            "values": { "wall": 6, "bearing": 608 }, "language": "de"
        }),
    );
    let state = bench.state();
    assert_eq!(state.params().source("front_block_wall"), Some("6 mm"));
    assert_eq!(state.part("front_block").unwrap()["name"], "Vorderer Block");
    // Each reason is in the language of the call.
    let mut reasons: Vec<&str> = state
        .intents()
        .map(|(_, intent)| intent.text.as_str())
        .collect();
    reasons.sort_unstable();
    reasons.dedup();
    let german = |text: &&str| {
        recipe("bearing_block")
            .is_some_and(|of| of.fields.iter().any(|field| field.why.de == **text))
    };
    assert!(reasons.iter().any(german), "{reasons:?}");
    let english = |text: &&str| {
        recipe("bearing_block")
            .is_some_and(|of| of.fields.iter().any(|field| field.why.en == **text))
    };
    assert!(!reasons.iter().any(english), "{reasons:?}");
    // It is an ordinary part: one slider changes it, and so does any tool.
    bench.does(
        "set_parameter",
        json!({ "name": "front_block_wall", "value": "7 mm" }),
    );
    assert!((bench.mm("front_block_wall") - 7.0).abs() < 1e-9);
}

/// F-404: what the library knows of a component is taken, and what it does
/// not know says so (F-414).
#[test]
fn a_component_gives_the_sizes_the_library_knows() {
    let mut bench = Bench::new();
    let form = bench.form("servo_mount", json!({}));
    assert_eq!(field(&form, "servo")["value"], "hitec-hs-422");
    assert_eq!(field(&form, "ears")["measure_first"], true);
    assert_eq!(field(&form, "ears")["range_mm"][0], 49.6);
    let made = bench.does(
        "add_ready_part",
        json!({ "ready_part": "servo_mount", "part": "servo_mount", "values": { "ears": 54 } }),
    );
    // The size the user gave is measured; the others are not.
    assert_eq!(made.measure["measure_first"], json!(["holes_x", "holes_y"]));
    assert_eq!(made.measure["values"]["ears"], "54 mm");
    // The servo itself is in the part, from the library.
    assert!(bench.state().component("hitec-hs-422").is_some());
}

#[test]
fn a_tyre_takes_its_sizes_from_the_wheel_and_follows_it() {
    let mut bench = Bench::new();
    // Without a wheel it stands by itself.
    let form = bench.form("tyre", json!({}));
    assert_eq!(field(&form, "wheel")["value"], "none");
    assert_eq!(field(&form, "wheel")["options"], json!(["none"]));
    assert!(field(&form, "rim_d").get("known").is_none());

    bench.does(
        "add_ready_part",
        json!({ "ready_part": "wheel", "part": "rear", "values": { "rim_d": 64 } }),
    );
    let form = bench.form("tyre", json!({}));
    assert_eq!(field(&form, "wheel")["value"], "rear");
    assert_eq!(field(&form, "rim_d")["known"], true);
    assert_eq!(field(&form, "rim_d")["value_mm"], 64.0);
    bench.does(
        "add_ready_part",
        json!({ "ready_part": "tyre", "part": "slick" }),
    );
    assert!((bench.mm("slick_rim_d") - 64.0).abs() < 1e-9);
    bench.does(
        "set_parameter",
        json!({ "name": "rear_rim_d", "value": "70 mm" }),
    );
    assert!((bench.mm("slick_rim_d") - 70.0).abs() < 1e-9);
    // It is printed in TPU, whatever the project is made for.
    let target = &bench.state().part("slick").unwrap()["target"];
    assert!(target.as_str().unwrap().contains("tpu"), "{target}");
}

#[test]
fn an_answer_the_form_does_not_take_names_what_it_takes() {
    let mut bench = Bench::new();
    let mut add = |id: &str, values: Value| {
        let input = json!({ "ready_part": id, "part": "made", "values": values });
        refused(&bench.hand("add_ready_part", input))
    };
    let (at, why) = add("wheel", json!({ "rim_d": 200 }));
    assert_eq!(at, "values.rim_d");
    assert_eq!(why, "it takes 46 mm to 110 mm, not 200 mm");
    let (at, why) = add("wheel", json!({ "bearing": "6200" }));
    assert_eq!(at, "values.bearing");
    assert!(why.contains("608"), "{why}");
    let (at, why) = add("wheel", json!({ "windows": 9 }));
    assert_eq!(at, "values.windows");
    assert!(why.contains("3, 4, 5, 6, 7, 8"), "{why}");
    let (at, why) = add("wheel", json!({ "spokes": 9 }));
    assert_eq!(at, "values.spokes");
    assert!(why.contains("rim_d"), "{why}");
    // A length in words, and one in another unit.
    let (at, _) = add("wheel", json!({ "rim_d": "wide" }));
    assert_eq!(at, "values.rim_d");
    let (at, _) = add("wheel", json!({ "rim_d": { "expr": "30 deg" } }));
    assert_eq!(at, "values.rim_d");
    // A component of another kind, and one the library does not have.
    let (at, why) = add("motor_mount", json!({ "motor": "hitec-hs-422" }));
    assert_eq!(at, "values.motor");
    assert!(why.contains("of another kind"), "{why}");
    let (at, why) = add("motor_mount", json!({ "motor": "no-such-motor" }));
    assert_eq!(at, "values.motor");
    assert!(why.contains("hobbywing-quicrun-3652sl-g2"), "{why}");
    let (at, why) = add("tyre", json!({ "wheel": "front" }));
    assert_eq!(at, "values.wheel");
    assert!(why.contains("none"), "{why}");
    let input = json!({ "ready_part": "wing", "part": "made" });
    let (at, why) = refused(&bench.hand("add_ready_part", input));
    assert_eq!(at, "ready_part");
    assert!(why.contains("body_post"), "{why}");
}

/// The bounds of a field follow the fields before it.
#[test]
fn a_range_follows_the_answers() {
    let mut bench = Bench::new();
    let least = |form: &Value| field(form, "rim_d")["range_mm"][0].as_f64().unwrap();
    let small = least(&bench.form("wheel", json!({ "bearing": "MR115ZZ" })));
    let large = least(&bench.form("wheel", json!({ "bearing": "608" })));
    assert!((small - 41.0).abs() < 1e-9 && (large - 52.0).abs() < 1e-9);
}

#[test]
fn an_id_whose_parameters_are_in_use_is_refused() {
    let mut bench = Bench::new();
    let wheel = json!({ "ready_part": "wheel", "part": "rear" });
    bench.does("add_ready_part", wheel.clone());
    // The part is there already.
    assert_eq!(
        bench
            .hand("add_ready_part", wheel.clone())
            .error
            .unwrap()
            .code,
        ErrorCode::InvalidInput
    );
    // Its parameters outlive it and are taken over, but not once another
    // part uses one.
    bench.does(
        "add_ready_part",
        json!({ "ready_part": "tyre", "part": "slick" }),
    );
    bench.does("delete_part", json!({ "part": "rear" }));
    let (at, why) = refused(&bench.hand("add_ready_part", wheel));
    assert_eq!(at, "part");
    assert!(why.contains("rear_"), "{why}");
}

/// A fit comes from the target's table, so a part with a fit needs one.
#[test]
fn a_part_with_fits_needs_a_target() {
    let mut bench = Bench::without_target();
    let input = json!({ "ready_part": "servo_mount", "part": "servo_mount" });
    let (at, why) = refused(&bench.hand("add_ready_part", input));
    assert_eq!(at, "part");
    assert!(why.contains("target"), "{why}");
    assert_eq!(bench.state().part_ids().count(), 0);
}

/// The window's tests have no core. They read each form as the core answers
/// it, and the calls that make the part, from a file this test keeps. The
/// part has the ready-made one's id, and `{name}` for its name.
#[test]
fn the_window_tests_use_the_forms_of_the_core() {
    let library = Catalog::builtin().unwrap().components().to_vec();
    let mut empty = Bench::new();
    let mut wheel = Bench::new();
    let ready = json!({ "ready_part": "wheel", "part": "wheel" });
    wheel.does("add_ready_part", ready);
    // A tyre goes on the project's wheel, and asks for more where there is none.
    let mut lines = Vec::new();
    let mut record = |id: &str, bench: &mut Bench| {
        let recipe = recipe(id).unwrap();
        let making = Making {
            part: id,
            name: "{name}",
            language: Default::default(),
        };
        let form = fill(recipe, making, &BTreeMap::new(), bench.state(), &library).unwrap();
        let calls = calls(recipe, &form, Some("{name}")).unwrap();
        lines.push(format!(
            "  {}",
            json!({ "form": bench.form(id, json!({})), "calls": calls })
        ));
    };
    for recipe in recipes() {
        record(&recipe.id, &mut empty);
    }
    record("tyre", &mut wheel);
    let text = format!("[\n{}\n]\n", lines.join(",\n"));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/core/mock-ready.json");
    if std::env::var_os("ACW_UPDATE_SCHEMAS").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == text,
        "{} is out of date: run ACW_UPDATE_SCHEMAS=1 cargo test -p acw-tools",
        path.display()
    );
}
