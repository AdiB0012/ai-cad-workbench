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
use acw_core::{ProjectState, Transactions, Why};
use acw_print::Catalog;
use acw_rules::component::Component;
use acw_tools::ready::fill::{Making, Misfits, fill};
use acw_tools::ready::recipe::{Ask, Bound};
use acw_tools::ready::{calls, make, recipe, recipes};
use acw_tools::tools::add_ready_part::ReadyValue;
use acw_tools::{
    Actor, CommandPath, Confirmation, Context, Envelope, ErrorCode, LibraryExecutor, MemoryLog,
    Registry, Request, Sinks, Unchecked,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-26T10:00:00Z";

/// A project of a user with the built-in library.
struct Bench {
    path: CommandPath,
    catalog: Arc<RwLock<Catalog>>,
    /// The time each edit is made at.
    at: &'static str,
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
                Box::new(LibraryExecutor::new(catalog.clone())),
                Box::new(Unchecked),
                Transactions::new(ProjectState::new(), 1),
            ),
            catalog,
            at: AT,
        }
    }

    /// The user measured the component `id` of the library: `with` goes into
    /// its spec, and nothing is unknown any more.
    fn library(&mut self, id: &str, with: Value) {
        let mut catalog = self.catalog.write().unwrap();
        let mut components = catalog.components().to_vec();
        let of = components.iter_mut().find(|spec| spec.id == id).unwrap();
        let mut spec = serde_json::to_value(&*of).unwrap();
        for (key, value) in with.as_object().unwrap() {
            spec[key] = value.clone();
        }
        spec.as_object_mut().unwrap().remove("unknown");
        *of = Component::pinned(id, &spec).unwrap();
        *catalog = catalog.clone().with_components(components);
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
                at: self.at,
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

    /// The value a parameter has, in mm or degrees.
    fn mm(&self, name: &str) -> f64 {
        let values = self.state().params().evaluate();
        values.values[name].value
    }

    /// The neutral car with suspension.
    fn car() -> Self {
        let mut bench = Self::new();
        bench.does("start_layout", json!({ "layout": "suspension_car" }));
        let ahead = json!({ "axis": "Y", "through_mm": [
            { "expr": "wheelbase / 2 + 25 mm" }, 0, { "expr": "axle_h - 5 mm" }
        ] });
        bench.does(
            "set_skeleton",
            json!({ "name": "rack_ahead", "axis": ahead }),
        );
        bench
    }

    /// Gives the car a steering for a lock of 30 degrees, with `more` in its call.
    fn steers(&mut self, more: &Value) {
        let mut call = json!({
            "name": "steering", "kingpins": ["kingpin_front_left", "kingpin_front_right"],
            "rear": "rear_axle", "at": "steering_line", "lock_deg": 30, "turn_deg": 45,
            "rod_mm": { "expr": "arm_l" }
        });
        for (key, value) in more.as_object().unwrap() {
            call[key] = value.clone();
        }
        self.does("set_steering", call);
    }

    /// Where the point `at` of a left upright is in the car, once the upright
    /// stands at its king pin, turned as its wheel is.
    fn in_the_car(&self, upright: &str, at: [f64; 3]) -> [f64; 3] {
        let of = |size: &str| self.mm(&format!("{upright}_{size}")).to_radians();
        let (camber, toe) = (of("camber").sin_cos(), of("toe").sin_cos());
        let [x, y, z] = at;
        let [y, z] = [y * camber.1 + z * camber.0, z * camber.1 - y * camber.0];
        let turned = [x * toe.1 + y * toe.0, y * toe.1 - x * toe.0, z];
        let pin = self.point("kingpin_front_left");
        [0, 1, 2].map(|i| pin[i] + turned[i])
    }

    /// Where an element of the skeleton is.
    fn point(&self, name: &str) -> [f64; 3] {
        let values = self.state().params().evaluate();
        let element = self.state().skeleton_element(name).unwrap();
        element.resolve(name, &values).unwrap().point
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
            "wishbone",
            "front_upright",
            "rear_upright",
            "rocker",
            "differential_housing",
            "battery_tray",
            "electronics_box",
            "body_post"
        ]
    );
    for recipe in recipes() {
        let id = &recipe.id;
        // Every design is the app's own, and its file says so.
        assert!(recipe.design.starts_with("Drawn for AI CAD Workbench."));
        // A form is short. Two meet more parts than the others and ask more:
        // the housing the wishbones on both sides, the wishbone a push rod.
        let asked: BTreeSet<&String> = recipe.fields.iter().map(|field| &field.id).collect();
        let most = match id.as_str() {
            "differential_housing" => 12,
            "wishbone" => 11,
            _ => 10,
        };
        assert!(asked.len() <= most, "{id}: {asked:?}");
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
                    min: Bound::Number(min),
                    max: Bound::Number(max),
                    default: Bound::Number(default),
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

/// ACW-243: the parts of a suspension take a choice from a component too,
/// and ask to measure what no maker publishes.
#[test]
fn a_component_answers_a_choice_and_the_rest_is_measured() {
    let mut bench = Bench::new();
    let form = bench.form("wishbone", json!({}));
    assert_eq!(field(&form, "stud")["value"], "M3");
    assert_eq!(field(&form, "stud")["known"], true);
    // The user has the part in hand, and may know better.
    let form = bench.form("wishbone", json!({ "stud": "M4" }));
    assert_eq!(field(&form, "stud")["value"], "M4");
    assert!(field(&form, "stud").get("known").is_none());

    // Nobody publishes the outputs of this differential, nor the pinion.
    let housing = |bench: &mut Bench| bench.form("differential_housing", json!({}));
    let asked = |form: &Value| {
        let fields = form["fields"].as_array().unwrap();
        let asked = fields.iter().filter(|field| field["measure_first"] == true);
        asked.map(|field| field["id"].clone()).collect::<Vec<_>>()
    };
    let form = housing(&mut bench);
    assert_eq!(asked(&form), ["bearing", "case_l", "pinion_d", "in_x"]);
    let made = bench.does(
        "add_ready_part",
        json!({
            "ready_part": "differential_housing", "part": "gearbox",
            "values": { "bearing": "6800", "case_l": 30, "pinion_d": 13.5 }
        }),
    );
    assert_eq!(made.measure["measure_first"], json!(["in_x"]));
    assert_eq!(made.measure["parts"][1]["part"], "gearbox_lid");
    bench.undo();
    // Once it is measured, the library answers. A bearing with shields has
    // the size of the plain one.
    bench.library(
        "hsp-02024-differential",
        json!({
            "envelope": {
                "shape": "cylinder", "diameter_mm": 38.0, "length_mm": 30.0, "cite": ["seller-page"]
            },
            "shaft": { "diameter_mm": 10.0, "length_mm": 8.5, "side": "both" },
            "bearings": { "size": "6800ZZ" }
        }),
    );
    let form = housing(&mut bench);
    assert_eq!(asked(&form), ["pinion_d", "in_x"]);
    assert_eq!(field(&form, "bearing")["value"], "6800");
    assert_eq!(field(&form, "bearing")["known"], true);
    assert_eq!(field(&form, "case_l")["value_mm"], 30.0);
    // Half the case, 0.4 mm of air, the head of an M3 screw (5.5 mm) with
    // its walls, and room for the lug.
    assert_eq!(field(&form, "hinge_y")["range_mm"][0], 29.3);

    // A size the part is not made for is refused by its name.
    bench.library(
        "hsp-02024-differential",
        json!({ "bearings": { "size": "608" } }),
    );
    let input = json!({ "ready_part": "differential_housing" });
    let (at, why) = refused(&bench.hand("find_ready_parts", input));
    assert_eq!(at, "values.bearing");
    assert!(why.contains("608"), "{why}");
}

/// F-501, F-503: a hole for a steel pin or a bearing is drawn larger by what
/// the P1S's PLA shrinks a hole of its size (0.21 mm per side at 3 mm, 0.114
/// at 15 mm and 0.121 at 14.12 mm), as the rules engine draws a bearing's
/// seat. Without it a pin would neither turn nor go in.
#[test]
fn a_hole_for_metal_makes_up_for_what_a_print_shrinks() {
    let mut bench = Bench::new();
    let lower = json!({ "tip": "pin" });
    // The parts turn on the pins with 0.15 mm of play, and what holds a pin
    // is 0.1 mm narrower than it. The housing turns its seats, so they are no
    // holes by kind: the seat of a 6700ZZ is 0.1 mm narrower than the bearing.
    for (ready, values, size, drawn) in [
        ("wishbone", lower.clone(), "hinge_d", 3.57),
        ("wishbone", lower, "ears_d", 3.32),
        ("rear_upright", json!({}), "pin_d", 3.57),
        ("differential_housing", json!({}), "hinge_d", 3.32),
        ("differential_housing", json!({}), "seat_r", 15.128 / 2.0),
        ("differential_housing", json!({}), "lip_r", 14.362 / 2.0),
    ] {
        let input = json!({ "ready_part": ready, "part": "made", "values": values });
        bench.does("add_ready_part", input);
        let mm = bench.mm(&format!("made_{size}"));
        assert!((mm - drawn).abs() < 1e-9, "{ready}.{size}: {mm}");
        bench.undo();
    }
}

/// An input shaft of 8 mm passes between the lugs, whatever stands in the
/// form.
#[test]
fn the_lugs_of_a_housing_leave_the_input_shaft_its_way() {
    let mut bench = Bench::new();
    let values = json!({ "in_bearing": "688ZZ", "pin": "4", "case_l": 34 });
    let form = bench.form("differential_housing", values);
    let least = field(&form, "hinge_z")["range_mm"][0].as_f64().unwrap();
    // Half the pressed pin's hole, a wall of 2.4 mm round it, half the shaft
    // and 1 mm of air: 2.152 + 2.4 + 4 + 1, and up to the next tenth.
    assert_eq!(least, 9.6);
}

/// A push rod is asked about only where there is one.
#[test]
fn a_field_shows_only_for_the_answers_it_belongs_to() {
    let mut bench = Bench::new();
    let mut ids = |values: Value| {
        let form = bench.form("wishbone", values);
        let fields = form["fields"].as_array().unwrap();
        let ids = fields.iter().map(|field| field["id"].as_str().unwrap());
        ids.map(String::from).collect::<Vec<_>>()
    };
    let plain = ids(json!({}));
    assert_eq!(
        plain,
        [
            "tip", "push_rod", "joint", "stud", "pin", "thick", "length", "base"
        ]
    );
    let lower = ids(json!({ "tip": "pin", "push_rod": "rear" }));
    assert_eq!(
        lower,
        [
            "tip", "push_rod", "joint", "pin", "thick", "length", "base", "hub", "rod_y", "rod_x"
        ]
    );
    // With a pin and no push rod there is no ball joint to pick.
    let rear = ids(json!({ "tip": "pin" }));
    assert_eq!(
        rear,
        ["tip", "push_rod", "pin", "thick", "length", "base", "hub"]
    );
}

/// F-402: a component the project places keeps the sizes the project has, so
/// the form goes by those too, whatever the library says meanwhile.
#[test]
fn a_component_in_the_project_keeps_the_project_s_sizes() {
    let mut bench = Bench::new();
    let mount = |ready: &str, part: &str| json!({ "ready_part": ready, "part": part });
    bench.does("add_ready_part", mount("motor_mount", "first"));
    bench.does("add_ready_part", mount("servo_mount", "left"));
    let motor = "hobbywing-quicrun-3652sl-g2";
    bench.library(
        motor,
        json!({ "envelope": { "shape": "cylinder", "diameter_mm": 42.0, "length_mm": 60.0 } }),
    );
    bench.library(
        "hitec-hs-422",
        json!({
            "flange": { "length_mm": 55.0, "width_mm": 20.0, "thickness_mm": 2.5 },
            "mount": { "holes": [{
                "thread": "M3", "spacing_x_mm": 49.0, "spacing_y_mm": 10.0, "diameter_mm": 4.4
            }] }
        }),
    );
    let made = bench.does("add_ready_part", mount("motor_mount", "second"));
    for size in ["motor_d", "wall"] {
        let [first, second] = ["first", "second"].map(|part| bench.mm(&format!("{part}_{size}")));
        assert!((first - second).abs() < 1e-9, "{size}: {first}, {second}");
    }
    // The answer says that the library has others now.
    assert!(
        made.warnings
            .iter()
            .any(|warning| warning.code == "COMPONENT_OUTDATED")
    );
    // The servo's holes are still asked for, and the mount is made.
    let form = bench.form("servo_mount", json!({}));
    assert_eq!(field(&form, "holes_x")["measure_first"], true);
    bench.does("add_ready_part", mount("servo_mount", "right"));

    // A project that does not place the servo yet goes by the library.
    bench.does("delete_part", json!({ "part": "left" }));
    bench.does("delete_part", json!({ "part": "right" }));
    let form = bench.form("servo_mount", json!({}));
    let fields = form["fields"].as_array().unwrap();
    assert!(fields.iter().all(|field| field["id"] != "holes_x"));
}

/// What a part holds goes in, also when the user types the size.
#[test]
fn a_part_is_never_smaller_than_what_it_holds() {
    let mut bench = Bench::new();
    let holds = json!({ "holds": "flysky-fs-ia6b" });
    let form = bench.form("electronics_box", holds.clone());
    let least = |id: &str| field(&form, id)["range_mm"][0].as_f64().unwrap();
    // The receiver is 47 x 26.2 x 15 mm, and the loose fit 0.4 mm.
    assert_eq!(
        ["inside_l", "inside_w", "inside_h"].map(least),
        [47.8, 27.0, 17.0]
    );
    let mut values = holds;
    values["inside_l"] = json!(25);
    let input = json!({ "ready_part": "electronics_box", "part": "small", "values": values });
    let (at, why) = refused(&bench.hand("add_ready_part", input));
    assert_eq!(at, "values.inside_l");
    assert_eq!(why, "it takes 47.8 mm to 160 mm, not 25 mm");
    // Without one it takes any size of the form.
    let form = bench.form("electronics_box", json!({}));
    assert_eq!(field(&form, "inside_l")["range_mm"][0], 25.0);
    // The opening for a motor's boss, and a servo's ears.
    bench.library(
        "hobbywing-quicrun-3652sl-g2",
        json!({ "boss": { "diameter_mm": 13.0, "height_mm": 2.0 } }),
    );
    let form = bench.form("motor_mount", json!({}));
    assert_eq!(field(&form, "bore")["known"], true);
    assert_eq!(field(&form, "bore")["value_mm"], 14.0);
    assert_eq!(field(&form, "bore")["range_mm"][0], 13.8);
    bench.library(
        "hitec-hs-422",
        json!({ "flange": {
        "length_mm": 54.85, "width_mm": 20.0, "thickness_mm": 2.5
    } }),
    );
    let form = bench.form("servo_mount", json!({}));
    assert_eq!(field(&form, "ears")["value_mm"], 54.85);
    assert_eq!(field(&form, "ears")["range_mm"][0], 54.85);
}

/// The window's form starts with the tyre's wheel, so a wheel no tyre can go
/// on must not be it.
#[test]
fn a_tyre_starts_with_the_newest_wheel_it_can_go_on() {
    let mut bench = Bench::new();
    let wheel = |part: &str| json!({ "ready_part": "wheel", "part": part });
    bench.at = "2026-12-26T10:00:00Z";
    bench.does("add_ready_part", wheel("zz_old"));
    bench.at = "2026-12-26T11:00:00Z";
    bench.does("add_ready_part", wheel("front"));
    let form = bench.form("tyre", json!({}));
    assert_eq!(field(&form, "wheel")["value"], "front");
    assert_eq!(
        field(&form, "wheel")["options"],
        json!(["front", "zz_old", "none"])
    );
    // A wheel that got too wide in the parameter list.
    bench.does(
        "set_parameter",
        json!({ "name": "front_width", "value": "62 mm" }),
    );
    let form = bench.form("tyre", json!({}));
    assert_eq!(field(&form, "wheel")["value"], "zz_old");
    assert_eq!(field(&form, "wheel")["options"], json!(["zz_old", "none"]));
    let input = json!({ "ready_part": "tyre", "part": "slick", "values": { "wheel": "front" } });
    let (at, why) = refused(&bench.hand("add_ready_part", input));
    assert_eq!(at, "values.wheel");
    assert!(why.contains("front_width is 62 mm"), "{why}");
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

/// The balls of the three joints that are screwed to the front upright: of
/// the upper wishbone, the lower one and the tie rod.
fn balls(bench: &Bench, upright: &str) -> [[f64; 3]; 3] {
    let mm = |size: &str| bench.mm(&format!("{upright}_{size}"));
    let (x, y, eye) = (mm("post_x"), mm("post_y"), ROD_END_EYE_MM / 2.0);
    let z = mm("post_h") + eye;
    let rod = [-mm("steer_x"), -mm("steer_y"), mm("arm_top") + eye];
    [[-x, -y, z], [x, y, -z], rod]
}

/// The eye of the ball joint the form starts with, from the library.
const ROD_END_EYE_MM: f64 = 4.7;

fn meet(what: &str, one: [f64; 3], other: [f64; 3]) {
    let off = [0, 1, 2].map(|i| (one[i] - other[i]).abs());
    assert!(
        off.iter().all(|off| *off < 1e-6),
        "{what}: {one:?} and {other:?}"
    );
}

/// ACW-249: the form of a front upright starts with the arm of the project's
/// steering. The hinges of the part then lie where the steering has them, in
/// front of the axle or behind it, however the wheel and its king pin lean,
/// and stay there when the steering changes.
#[test]
fn a_front_upright_takes_its_arm_from_the_steering_and_follows_it() {
    let balls_at = json!(["lower_hinge_left", "upper_hinge_left"]);
    let straight = json!({});
    let leaning = json!({ "balls": balls_at, "camber_deg": -1.5, "toe_deg": 0.5,
                          "caster_deg": 8, "kingpin_deg": 6 });
    let ahead = json!({ "at": "rack_ahead", "balls": balls_at, "camber_deg": 1,
                        "toe_deg": -2, "caster_deg": -4, "kingpin_deg": 9 });
    let wheel_only = json!({ "at": "rack_ahead", "camber_deg": -3, "toe_deg": 1 });
    for (more, side) in [
        (straight, "rear"),
        (leaning, "rear"),
        (ahead, "front"),
        (wheel_only, "front"),
    ] {
        let mut bench = Bench::car();
        bench.steers(&more);
        let form = bench.form("front_upright", json!({}));
        assert_eq!(field(&form, "steering")["value"], "steering");
        assert_eq!(
            field(&form, "steering")["options"],
            json!(["steering", "none"])
        );
        assert_eq!(field(&form, "side")["value"], side, "{more}");
        for id in ["side", "angle", "arm", "steer_z"] {
            assert_eq!(field(&form, id)["known"], true, "{id}, {more}");
        }
        assert_eq!(field(&form, "arm")["value"], "steering_arm");
        // How far apart the wishbones are is the steering's when it has their hinges.
        let joints = field(&form, "joint_h").get("known").is_some();
        assert_eq!(joints, more.get("balls").is_some(), "{more}");

        bench.does(
            "add_ready_part",
            json!({ "ready_part": "front_upright", "part": "upright",
                    "values": if joints { json!({}) } else { json!({ "joint_h": { "expr": "hinge_drop" } }) } }),
        );
        let holds = |bench: &Bench| {
            let [upper, lower, rod] =
                balls(bench, "upright").map(|at| bench.in_the_car("upright", at));
            meet("the tie rod", rod, bench.point("steering_arm_left"));
            if joints {
                meet(
                    "the upper wishbone",
                    upper,
                    bench.point("steering_upper_left"),
                );
                meet(
                    "the lower wishbone",
                    lower,
                    bench.point("steering_lower_left"),
                );
            }
        };
        holds(&bench);
        let before = bench.mm("upright_arm");
        let set = |name: &str, value: &str| json!({ "name": name, "value": value });
        bench.does("set_parameter", set("steering_lock", "24 deg"));
        assert!((bench.mm("upright_arm") - before).abs() > 0.1, "{more}");
        holds(&bench);
        // A longer car points its arms straighter back.
        let before = bench.mm("upright_angle");
        bench.does("set_parameter", set("wheelbase", "420 mm"));
        assert!((bench.mm("upright_angle") - before).abs() > 0.1, "{more}");
        holds(&bench);
        if joints {
            bench.does("set_parameter", set("steering_caster", "5 deg"));
            holds(&bench);
        }
    }
}

/// The arm follows its rod up and down too, whoever moves it: the rack by
/// itself, or another call for the steering.
#[test]
fn a_front_upright_follows_the_height_of_its_rod() {
    let balls_at = json!(["lower_hinge_left", "upper_hinge_left"]);
    let leaning = json!({ "balls": balls_at, "camber_deg": -1.5, "toe_deg": 0.5,
                          "caster_deg": 8, "kingpin_deg": 6 });
    for more in [json!({}), leaning] {
        let mut bench = Bench::car();
        bench.steers(&more);
        bench.does(
            "add_ready_part",
            json!({ "ready_part": "front_upright", "part": "upright" }),
        );
        let holds = |bench: &Bench, height: f64| {
            let [_, _, rod] = balls(bench, "upright").map(|at| bench.in_the_car("upright", at));
            meet("the tie rod", rod, bench.point("steering_arm_left"));
            assert!((rod[2] - height).abs() < 1e-9, "{rod:?}, {height}, {more}");
        };
        let was = bench.point("steering_line");
        holds(&bench, was[2]);
        let up = json!([was[0], 0, was[2] + 4.0]);
        let line = json!({ "name": "steering_line", "axis": { "axis": "Y", "through_mm": up } });
        bench.does("set_skeleton", line);
        holds(&bench, was[2] + 4.0);
        let up = json!([was[0], 0, was[2] - 3.0]);
        let line = json!({ "name": "lower_line", "axis": { "axis": "Y", "through_mm": up } });
        bench.does("set_skeleton", line);
        let mut lower = more.clone();
        lower["at"] = json!("lower_line");
        bench.steers(&lower);
        holds(&bench, was[2] - 3.0);
    }
}

/// Where nothing says how high the front axle is, the form asks for the height
/// of the rod.
#[test]
fn a_front_upright_asks_for_a_height_that_no_steering_knows() {
    let mut bench = Bench::car();
    bench.does("set_skeleton", json!({ "name": "front_axle" }));
    bench.steers(&json!({}));
    let form = bench.form("front_upright", json!({}));
    let height = field(&form, "steer_z");
    assert!(height.get("known").is_none(), "{height}");
    assert_eq!(field(&form, "arm")["known"], true);
    // The same start as without any steering.
    let without = bench.form("front_upright", json!({ "steering": "none" }));
    assert_eq!(height, field(&without, "steer_z"));
}

/// The part stands as its wheel does: the axle in its bearings has the camber
/// and the toe of the steering.
#[test]
fn a_front_upright_is_turned_as_its_wheel_is() {
    let mut bench = Bench::car();
    bench.steers(&json!({ "camber_deg": -2, "toe_deg": 1 }));
    bench.does(
        "add_ready_part",
        json!({ "ready_part": "front_upright", "part": "upright" }),
    );
    let pin = bench.point("kingpin_front_left");
    let to = |at| {
        let there = bench.in_the_car("upright", at);
        [0, 1, 2].map(|i| there[i] - pin[i])
    };
    let sin = |deg: f64| deg.to_radians().sin();
    // A wheel that leans in at its top has an axle that points up on its way out.
    let out = to([0.0, 1.0, 0.0]);
    assert!((out[2] - sin(2.0)).abs() < 1e-9, "{out:?}");
    // One that points in at its front rolls inward, which is to the right here.
    let ahead = to([1.0, 0.0, 0.0]);
    assert!((ahead[1] + sin(1.0)).abs() < 1e-9, "{ahead:?}");
}

/// The form shows a steering the upright is not made for, beside what it takes,
/// and nothing is made of it.
#[test]
fn a_steering_no_upright_is_made_for_says_so_at_its_field() {
    let mut bench = Bench::car();
    let add = json!({ "ready_part": "front_upright", "part": "upright" });
    bench.steers(&json!({ "balls": ["lower_hinge_left", "upper_hinge_left"], "caster_deg": 18 }));
    let form = bench.form("front_upright", json!({}));
    assert_eq!(field(&form, "steering")["value"], "steering");
    let refusal = bench.hand("add_ready_part", add.clone()).error.unwrap();
    assert_eq!(refusal.field.as_deref(), Some("values.steering"));
    let why = Why::LeansTooFar {
        angle: "caster".into(),
        least: "-15".into(),
        most: "15".into(),
    };
    assert_eq!(refusal.why, Some(why));
    // The part itself may be made without it.
    let mut free = add.clone();
    free["values"] = json!({ "steering": "none" });
    bench.does("add_ready_part", free);
    assert_eq!(bench.mm("upright_caster"), 0.0);
    bench.undo();

    // An arm in front of its king pin leans away from the car, and a long one
    // ends in the wheel.
    let far = json!({ "axis": "Y", "through_mm": [{ "expr": "wheelbase / 2 + 45 mm" }, 0, 45] });
    bench.does("set_skeleton", json!({ "name": "rack_ahead", "axis": far }));
    bench.steers(&json!({ "at": "rack_ahead" }));
    let form = bench.form("front_upright", json!({}));
    let arm = field(&form, "arm");
    let number = |value: &Value| value.as_f64().unwrap();
    assert!(
        number(&arm["value_mm"]) > number(&arm["range_mm"][1]),
        "{arm}"
    );
    let (at, why) = refused(&bench.hand("add_ready_part", add.clone()));
    assert_eq!(at, "values.arm");
    assert!(why.contains("mm to"), "{why}");

    // One that fits comes first.
    let mut fits = json!({ "name": "with_room" });
    fits["balls"] = json!(["lower_hinge_left", "upper_hinge_left"]);
    bench.steers(&json!({ "balls": fits["balls"], "caster_deg": 18 }));
    bench.steers(&fits);
    let form = bench.form("front_upright", json!({}));
    assert_eq!(field(&form, "steering")["value"], "with_room");
    assert_eq!(
        field(&form, "steering")["options"],
        json!(["steering", "with_room", "none"])
    );
    // An arm that is too long counts as well as an angle.
    bench.steers(&json!({ "name": "a_long", "at": "rack_ahead" }));
    let form = bench.form("front_upright", json!({}));
    assert_eq!(field(&form, "steering")["value"], "with_room");
    bench.does("add_ready_part", add);
    let arm = bench.state().params().source("upright_arm");
    assert_eq!(arm, Some("with_room_arm"));
}

/// An angle is typed as a number of degrees or as an expression.
#[test]
fn an_angle_of_a_form_is_in_degrees() {
    let mut bench = Bench::new();
    let form = bench.form("front_upright", json!({ "angle": 12.5 }));
    let angle = field(&form, "angle");
    assert_eq!(angle["value"], "12.5 deg");
    assert_eq!(angle["value_deg"], 12.5);
    assert_eq!(angle["step_deg"], 0.5);
    assert_eq!(angle["range_deg"][1], 35.0);
    assert!(angle.get("range_mm").is_none() && angle.get("value_mm").is_none());
    // Without a steering nothing leans, and the form starts with a straight arm.
    let form = bench.form("front_upright", json!({}));
    assert_eq!(field(&form, "steering")["options"], json!(["none"]));
    assert_eq!(field(&form, "angle")["value_deg"], 0.0);
    assert!(field(&form, "arm").get("known").is_none());

    let mut add = |angle: Value| {
        let input = json!({ "ready_part": "front_upright", "part": "upright", "values": { "angle": angle } });
        bench.hand("add_ready_part", input).error.unwrap()
    };
    let refusal = add(json!(40));
    let why = Why::AngleOutOfRange {
        least: "-25".into(),
        most: "35".into(),
    };
    assert_eq!(
        (refusal.field.as_deref(), refusal.why.clone()),
        (Some("values.angle"), Some(why))
    );
    let refusal = add(json!({ "expr": "5 mm" }));
    assert_eq!(refusal.field.as_deref(), Some("values.angle"));
    assert_eq!(
        serde_json::to_value(&refusal.why).unwrap()["needs"],
        "angle"
    );
}

/// ACW-274: a model that writes a length as a word, as the schema lets it,
/// means the number or the expression in it. What is neither is refused at
/// the field.
#[test]
fn a_length_written_as_a_word_is_its_number_or_its_expression() {
    let mut bench = Bench::new();
    for (word, held) in [("24", "24 mm"), (" 24 mm ", "24 mm"), ("2.5 cm", "2.5 cm")] {
        let form = bench.form("bearing_block", json!({ "axis_h": word }));
        assert_eq!(field(&form, "axis_h")["value"], held, "{word}");
    }
    for word in ["high", "", "5 deg", "NaN"] {
        let input =
            json!({ "ready_part": "bearing_block", "part": "block", "values": { "axis_h": word } });
        let refusal = bench.hand("add_ready_part", input).error.unwrap();
        assert_eq!(refusal.field.as_deref(), Some("values.axis_h"), "{word}");
    }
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

/// Nothing the user made is written over, also when nothing uses it yet.
#[test]
fn a_parameter_of_the_user_s_own_is_kept() {
    let mut bench = Bench::new();
    let own = json!({ "name": "w_width", "value": "20 mm", "intent": "For the test stand" });
    bench.does("set_parameter", own);
    let refusal = bench.hand(
        "add_ready_part",
        json!({ "ready_part": "wheel", "part": "w" }),
    );
    assert_eq!(refused(&refusal).0, "part");
    let why = refusal.error.unwrap().why.clone();
    let name = "w_width".to_string();
    assert_eq!(why, Some(acw_core::Why::Taken { name }));
    assert!((bench.mm("w_width") - 20.0).abs() < 1e-9);
    // What a deleted part of the same kind left is taken over, also when it
    // was made in the other language.
    let wheel =
        |language: &str| json!({ "ready_part": "wheel", "part": "rear", "language": language });
    bench.does("add_ready_part", wheel("de"));
    bench.does("delete_part", json!({ "part": "rear" }));
    bench.does("add_ready_part", wheel("en"));
}

/// The lid's name follows the box's, whatever that is.
#[test]
fn the_lid_of_a_box_gets_a_name_of_its_own() {
    let mut bench = Bench::new();
    let mut lid = |part: &str, name: &str, language: &str| {
        bench.does(
            "add_ready_part",
            json!({ "ready_part": "electronics_box", "part": part, "name": name, "language": language }),
        );
        let graph = bench.state().part(&format!("{part}_lid")).unwrap();
        graph["name"].as_str().unwrap().to_string()
    };
    assert_eq!(lid("a", "Box", "en"), "Box lid");
    assert_eq!(lid("b", "Elektronikbox", "de"), "Deckel Elektronikbox");
    // As long as a name can be.
    let long = "Box for the receiver of the car that drives in the rain, 2nd";
    assert_eq!(long.chars().count(), 60);
    assert_eq!(
        lid("c", long, "en"),
        "Box for the receiver of the car that drives in the rain, lid"
    );
    // One that is taken gets a number.
    bench.does(
        "create_part",
        json!({ "part": "other", "name": "Case lid" }),
    );
    let mut lid = |part: &str, name: &str| {
        bench.does(
            "add_ready_part",
            json!({ "ready_part": "electronics_box", "part": part, "name": name }),
        );
        let graph = bench.state().part(&format!("{part}_lid")).unwrap();
        graph["name"].as_str().unwrap().to_string()
    };
    assert_eq!(lid("d", "Case"), "Case lid 2");
}

/// The window cuts the id it makes from a name at 40 characters
/// (`READY_ID` in `ui/src/lib/ready.ts`): every part and parameter named
/// after such an id has a name the project takes.
#[test]
fn the_longest_id_of_the_window_makes_every_part() {
    let mut bench = Bench::new();
    let part = "w".repeat(43);
    for recipe in recipes() {
        bench.does(
            "add_ready_part",
            json!({ "ready_part": recipe.id, "part": part }),
        );
        bench.undo();
    }
}

/// F-209: a call that waits for the user's click runs unasked only on what
/// the ready-made part itself makes.
#[test]
fn a_recipe_changes_nothing_that_was_there() {
    let mut bench = Bench::new();
    bench.does("create_part", json!({ "part": "old" }));
    let tyre = recipe("tyre").unwrap();
    let mut wrong = tyre.clone();
    for step in &mut wrong.steps {
        if step.tool == "set_target" {
            step.input["part"] = json!("old");
        }
    }
    let input = serde_json::from_value(json!({ "ready_part": "tyre", "part": "slick" })).unwrap();
    let library = LibraryExecutor::new(bench.catalog.clone());
    let made = |recipe| make(recipe, &input, &Context::user(), bench.state(), &library);
    assert!(made(tyre).is_ok());
    let refusal = made(&wrong).unwrap_err();
    assert_eq!(refusal.code, ErrorCode::Denied);
    assert!(
        refusal.message.contains("set_target"),
        "{}",
        refusal.message
    );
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
    let mut record = |id: &str, values: Value, bench: &mut Bench| {
        let recipe = recipe(id).unwrap();
        let making = Making {
            part: id,
            name: "{name}",
            language: Default::default(),
        };
        let typed: BTreeMap<String, ReadyValue> = serde_json::from_value(values.clone()).unwrap();
        let form = fill(
            recipe,
            making,
            &typed,
            Misfits::Refused,
            bench.state(),
            &library,
        )
        .unwrap();
        let calls = calls(recipe, &form, Some("{name}")).unwrap();
        lines.push(format!(
            "  {}",
            json!({ "form": bench.form(id, values), "calls": calls })
        ));
    };
    for recipe in recipes() {
        record(&recipe.id, json!({}), &mut empty);
    }
    record("tyre", json!({}), &mut wheel);
    // Every field has its words, also one that the first form does not show.
    let lower = json!({ "tip": "pin", "push_rod": "rear" });
    record("wishbone", lower, &mut empty);
    // An upright takes its arm from the project's steering.
    let mut car = Bench::car();
    car.steers(&json!({}));
    record("front_upright", json!({}), &mut car);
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
