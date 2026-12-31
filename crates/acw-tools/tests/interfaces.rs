//! ACW-121 (F-118, F-119, AC-19): what two parts share where they meet,
//! through the command path. A motor mount stands on the deck of a chassis;
//! four M3 screws come through the chassis into the mount.

// Test helpers sit outside #[test] functions, where clippy allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use acw_core::rebuild::part_request;
use acw_core::transaction::NoJournal;
use acw_core::{ChangeSet, Pose, ProjectState, Transactions};
use acw_tools::{
    Actor, CommandPath, CoreExecutor, Envelope, ErrorCode, Geometry, MemoryLog, Placed, Registry,
    Request, Sinks, ToolError,
};
use serde_json::{Value, json};

const AT: &str = "2026-12-27T10:00:00Z";
const CORNERS: [(&str, f64, f64); 4] = [
    ("a", -15.0, 10.0),
    ("b", 15.0, 10.0),
    ("c", 15.0, -10.0),
    ("d", -15.0, -10.0),
];

/// A stand-in for the worker: an extrude makes a slab from the plane it is
/// drawn on, and a hole or a pin its walls. A feature on a face nobody made
/// fails as the worker says it. It lists the parts it is asked for.
#[derive(Clone, Default)]
struct Kernel {
    rebuilds: Arc<Mutex<Vec<String>>>,
}

impl Kernel {
    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut *self.rebuilds.lock().unwrap())
    }
}

impl Geometry for Kernel {
    fn rebuild_part(&mut self, request: &Value) -> Result<Value, ToolError> {
        let part = request["part"].as_str().unwrap();
        self.rebuilds.lock().unwrap().push(part.to_string());
        let (mut names, mut frames) = (json!({}), json!({}));
        let mut height = 0.0;
        for feature in request["features"].as_array().unwrap() {
            let id = feature["id"].as_str().unwrap();
            if let Some(face) = feature["on"]["face"].as_str()
                && names.get(face).is_none()
            {
                let mut err = ToolError::new(
                    ErrorCode::RefNotFound,
                    format!("feature {id:?} stands on {face:?}, which is not there"),
                )
                .at_reference(face)
                .in_part(part)
                .at_feature(id);
                err.field = Some("on.face".into());
                return Err(err);
            }
            match feature["type"].as_str().unwrap() {
                "extrude" => {
                    height = feature["distance_mm"].as_f64().unwrap();
                    for (role, z, way) in [("start", 0.0, -1.0), ("end", height, 1.0)] {
                        names[format!("{id}.{role}")] = json!(1);
                        frames[format!("{id}.{role}")] = json!({
                            "kind": "plane", "point": [0.0, 0.0, z], "direction": [0.0, 0.0, way]
                        });
                    }
                }
                "hole" | "pin" => {
                    for point in feature["points"].as_array().unwrap() {
                        names[format!("{id}[{}].wall", point["id"].as_str().unwrap())] = json!(1);
                    }
                }
                _ => {}
            }
        }
        Ok(
            json!({ "part": part, "references": [], "bodies": { "main": {
                "volume_mm3": 1.0, "names": names, "frames": frames,
                "bbox_mm": { "min": [-20.0, -15.0, 0.0], "max": [20.0, 15.0, height],
                             "size": [40.0, 30.0, height] }
            }}}),
        )
    }

    fn query(&mut self, _: &Value) -> Result<Value, ToolError> {
        Err(ToolError::denied("nothing is measured here"))
    }
}

struct Car {
    path: CommandPath,
    kernel: Kernel,
}

impl Car {
    fn hand(&mut self, tool: &str, input: Value) -> Envelope {
        let based_on = self.path.transactions().revision();
        let envelope = self.path.hand(
            Request {
                tool,
                input: &input,
                confirmation: None,
                at: AT,
            },
            "edit",
            based_on,
            &mut Sinks {
                journal: &mut NoJournal,
                log: &mut MemoryLog::default(),
            },
        );
        self.path.registry().conforms(tool, &envelope).unwrap();
        envelope
    }

    fn done(&mut self, tool: &str, input: Value) -> Envelope {
        let envelope = self.hand(tool, input.clone());
        assert!(envelope.ok, "{tool} {input}: {:?}", envelope.error);
        for warning in &envelope.warnings {
            assert_eq!(warning.code, "FIT_UNCALIBRATED", "{tool} {input}");
        }
        envelope
    }

    fn refused(&mut self, tool: &str, input: Value) -> ToolError {
        let before = self.state().clone();
        let envelope = self.hand(tool, input.clone());
        let err = envelope
            .error
            .unwrap_or_else(|| panic!("{tool} {input} went through"));
        assert_eq!(self.state(), &before);
        err
    }

    fn undo(&mut self) {
        let based_on = self.path.transactions().revision();
        let mut sinks = Sinks {
            journal: &mut NoJournal,
            log: &mut MemoryLog::default(),
        };
        self.path
            .undo(Actor::User, based_on, AT, &mut sinks)
            .unwrap();
    }

    fn state(&self) -> &ProjectState {
        self.path.transactions().state()
    }

    fn feature(&self, part: &str, id: &str) -> Value {
        let features = self.state().part(part).unwrap()["features"].clone();
        let mut features = features.as_array().unwrap().iter();
        features.find(|f| f["id"] == id).unwrap().clone()
    }

    fn pose(&mut self, place: &str) -> Pose {
        let mut places = self.path.places().into_iter();
        match places.find(|(id, _)| id == place).unwrap().1 {
            Placed::At(pose) => pose,
            other => panic!("{place}: {other:?}"),
        }
    }

    /// Where the holes of `feature` lie in the project, by id: the points
    /// the worker is asked for, moved by its seat and by the part's place.
    fn holes(&mut self, part: &str, feature: &str) -> BTreeMap<String, [f64; 3]> {
        let state = self.state();
        let request = part_request(state, part, &state.params().evaluate())
            .unwrap()
            .unwrap();
        let mut features = request["features"].as_array().unwrap().iter();
        let feature = features.find(|f| f["id"] == feature).unwrap().clone();
        let three = |v: &Value| -> [f64; 3] { serde_json::from_value(v.clone()).unwrap() };
        let seat = &feature["seat"];
        let (origin, x, n) = (
            three(&seat["origin_mm"]),
            three(&seat["x"]),
            three(&seat["normal"]),
        );
        let y = [
            n[1] * x[2] - n[2] * x[1],
            n[2] * x[0] - n[0] * x[2],
            n[0] * x[1] - n[1] * x[0],
        ];
        let pose = self.pose(part);
        let points = feature["points"].as_array().unwrap().iter();
        points
            .map(|p| {
                let (u, v) = (
                    p["at_mm"][0].as_f64().unwrap(),
                    p["at_mm"][1].as_f64().unwrap(),
                );
                let local: [f64; 3] = std::array::from_fn(|i| origin[i] + u * x[i] + v * y[i]);
                let placed = std::array::from_fn(|i| {
                    let turned: f64 = (0..3).map(|j| pose.rotation[i][j] * local[j]).sum();
                    ((turned + pose.move_mm[i]) * 1e6).round() / 1e6
                });
                (p["id"].as_str().unwrap().to_string(), placed)
            })
            .collect()
    }

    /// Both sides' holes, which have to lie at the same points of the plane
    /// where the parts meet.
    fn lined_up(&mut self) -> BTreeMap<String, [f64; 3]> {
        let base = self.holes("chassis", "mount_holes");
        assert_eq!(base, self.holes("mount", "inserts"));
        base
    }
}

/// A plate of 40 x 30 mm, `height` high.
fn plate(part: &str, id: &str, height: &str) -> Value {
    json!({
        "schema_version": 1, "part": part, "bodies": ["main"], "aliases": {}, "features": [
            { "type": "sketch", "id": "outline", "intent": "why", "on": { "plane": "XY" },
              "entities": [{ "id": "r", "rect": {
                  "centre": ["0 mm", "0 mm"], "length": "40 mm", "width": "30 mm" } }] },
            { "type": "extrude", "id": id, "intent": "why", "profile": "outline",
              "distance": height, "operation": "new" }
        ]
    })
}

/// The two parts and the skeleton: the chassis' floor and, above it, the
/// deck that the mount is to stand on. Nothing joins them yet.
fn apart() -> Car {
    let kernel = Kernel::default();
    let mut state = ProjectState::new();
    let change = ChangeSet::default()
        .set_parameter("wheelbase", "430 mm")
        .set_parameter("floor_t", "4 mm")
        .set_parameter("spacing", "30 mm")
        .set_part("chassis", plate("chassis", "floor", "floor_t"))
        .set_part("mount", plate("mount", "base", "10 mm"))
        .set_part("nose", plate("nose", "shell", "80 mm"))
        .add_intent(
            "why",
            serde_json::from_value(json!({ "text": "Why", "author": "user", "at": AT })).unwrap(),
        );
    let pla = acw_rules::builtin_material("pla").unwrap().unwrap();
    let table = acw_rules::fit::default_table("bambu-lab-p1s", "pla").unwrap();
    let target = json!({ "printer": { "id": "bambu-lab-p1s" }, "material": pla,
                         "fit_table": table });
    let change = change
        .set_target("p1s_pla", target)
        .set_default_target(Some("p1s_pla"));
    state.apply(&change).unwrap();
    let path = CommandPath::new(
        Registry::new(),
        Box::new(CoreExecutor),
        Box::new(kernel.clone()),
        Transactions::new(state, 1),
    );
    let mut car = Car { path, kernel };
    for (name, offset) in [
        ("floor_plane", json!(36)),
        ("deck", json!({ "expr": "36 mm + floor_t" })),
    ] {
        car.done(
            "set_skeleton",
            json!({ "name": name, "plane": { "plane": "XY", "offset_mm": offset } }),
        );
    }
    car.done(
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "floor_plane" } }),
    );
    car
}

fn holes(at: [(&str, f64, f64); 4]) -> Value {
    json!(at.map(|(id, x, y)| json!({ "id": id, "at_mm": [x, y] })))
}

/// The interface of the acceptance test: four screws, in front of the middle.
fn interface() -> Value {
    json!({
        "name": "motor_mount", "on": { "skeleton": "deck" },
        "at_mm": [{ "expr": "wheelbase / 2 - 60 mm" }, 0], "holes": holes(CORNERS),
        "joint": { "kind": "screws", "size": "M3" },
        "outline": { "length_mm": 40, "width_mm": 30, "corner_radius_mm": 3 },
        "intent": "Four screws hold the motor"
    })
}

fn base() -> Value {
    json!({ "part": "chassis", "interface": "motor_mount", "side": "base", "id": "mount_holes",
            "intent": "The screws come from below", "on": { "face": "floor.end" } })
}

fn attached() -> Value {
    json!({ "part": "mount", "interface": "motor_mount", "side": "attached", "id": "inserts",
            "intent": "Brass threads for them", "on": { "face": "base.start" } })
}

/// The chassis and the mount, each with its side of the interface.
fn car() -> Car {
    let mut car = apart();
    car.done("set_interface", interface());
    car.done("apply_interface", base());
    car.done("apply_interface", attached());
    car.kernel.taken();
    car
}

fn with(mut base: Value, patch: Value) -> Value {
    for (key, value) in patch.as_object().unwrap() {
        if value.is_null() {
            base.as_object_mut().unwrap().remove(key);
        } else {
            base[key] = value.clone();
        }
    }
    base
}

#[test]
fn two_parts_take_a_side_each_and_their_holes_line_up() {
    let mut car = apart();
    let made = car.done("set_interface", interface());
    assert_eq!(
        Value::Object(made.measure),
        json!({ "name": "motor_mount", "origin_mm": [155.0, 0.0, 40.0],
                "direction_unit": [0.0, 0.0, 1.0], "used_by": [], "places": [] })
    );
    assert!(made.affected.is_empty());
    assert_eq!(
        json!(car.state().interface("motor_mount").unwrap()),
        json!({ "on": { "skeleton": "deck" }, "at": ["wheelbase / 2 - 60 mm", "0 mm"],
                "holes": CORNERS.map(|(id, x, y)| json!({
                    "id": id, "at": [format!("{x} mm"), format!("{y} mm")] })),
                "joint": { "kind": "screws", "size": "M3", "into": "heat_insert" },
                "outline": { "rect": {
                    "length": "40 mm", "width": "30 mm", "corner_radius": "3 mm" } } })
    );
    assert_eq!(
        car.state().intent("interface.motor_mount").unwrap().text,
        "Four screws hold the motor"
    );

    let through = car.done("apply_interface", base());
    assert_eq!(through.measure["made"], "hole");
    assert_eq!(through.measure["holes"], json!(["a", "b", "c", "d"]));
    assert_eq!(through.measure["kind"], "clearance");
    // M3 clearance on the default table, through the plate.
    assert!(through.measure["d_mm"].as_f64().unwrap() > 3.0);
    assert!(through.measure.get("depth_mm").is_none());
    assert!(through.measure.get("place").is_none());
    assert_eq!(through.affected, ["chassis"]);
    assert_eq!(
        car.feature("chassis", "mount_holes")["at"],
        json!({ "interface": "motor_mount", "item": "hole_points", "side": "base" })
    );

    // The mount stood nowhere: it comes onto the interface.
    let inserts = car.done("apply_interface", attached());
    assert_eq!(inserts.measure["kind"], "heat_insert");
    assert_eq!(inserts.measure["place"], "mount");
    assert!(inserts.measure["depth_mm"].as_f64().unwrap() > 0.0);
    assert_eq!(inserts.warnings[0].code, "FIT_UNCALIBRATED");
    assert_eq!(
        json!(car.state().placement("mount").unwrap()),
        json!({ "part": "mount", "on": { "interface": "motor_mount" } })
    );
    assert_eq!(car.pose("mount").move_mm, [155.0, 0.0, 40.0]);
    let at = car.lined_up();
    assert_eq!(at["a"], [140.0, 10.0, 40.0]);
    assert_eq!(at["c"], [170.0, -10.0, 40.0]);

    // One step takes the holes and the place away together.
    car.undo();
    assert!(car.state().placement("mount").is_none());
    let features = car.state().part("mount").unwrap()["features"].clone();
    assert_eq!(features.as_array().unwrap().len(), 2);
}

#[test]
fn a_moved_hole_moves_in_both_parts_and_goes_back_in_one_step() {
    let mut car = car();
    let before = car.state().clone();
    let mut at = CORNERS;
    at[1].1 = 18.0;
    let moved = car.done(
        "set_interface",
        json!({ "name": "motor_mount", "holes": holes(at) }),
    );
    // No size changed, so none is flagged.
    assert!(moved.warnings.is_empty(), "{:?}", moved.warnings);
    // The answer names both parts, and each was rebuilt.
    assert_eq!(moved.affected, ["chassis", "mount"]);
    assert_eq!(
        moved.measure["used_by"],
        json!(["chassis/mount_holes", "mount/inserts"])
    );
    assert_eq!(moved.measure["places"], json!(["mount"]));
    let rebuilt = car.kernel.taken();
    for part in ["chassis", "mount"] {
        assert!(rebuilt.iter().any(|r| r == part), "{part}: {rebuilt:?}");
    }
    let at = car.lined_up();
    assert_eq!(at["b"], [173.0, 10.0, 40.0]);
    assert_eq!(at["a"], [140.0, 10.0, 40.0]);
    // What the call left out stayed.
    let held = car.state().interface("motor_mount").unwrap();
    assert_eq!(held.at, before.interface("motor_mount").unwrap().at);
    assert_eq!(held.joint, before.interface("motor_mount").unwrap().joint);
    // The parts' files say nothing of it: only the interface changed.
    for part in ["chassis", "mount"] {
        assert_eq!(car.state().part(part), before.part(part));
    }
    car.undo();
    assert_eq!(car.state(), &before);
    assert_eq!(car.lined_up()["b"], [170.0, 10.0, 40.0]);
}

#[test]
fn a_new_wheelbase_leaves_the_interface_lined_up_and_names_what_it_reaches() {
    let mut car = car();
    let longer = car.done(
        "set_parameter",
        json!({ "name": "wheelbase", "value": "460 mm" }),
    );
    assert_eq!(longer.measure["used_by"], json!([]));
    assert_eq!(longer.measure["interfaces"], json!(["motor_mount"]));
    // The chassis stands still, so its holes move in it and it is rebuilt.
    // The mount goes along with the interface and stays the part it was.
    assert_eq!(longer.affected, ["chassis"]);
    let moves: Vec<&str> = longer.moves.iter().map(|m| m.place.as_str()).collect();
    assert_eq!(moves, ["mount"]);
    assert!(!car.kernel.taken().iter().any(|part| part == "mount"));
    let at = car.lined_up();
    assert_eq!(at["a"], [155.0, 10.0, 40.0]);
    // A thicker floor lifts the deck, and with it the mount.
    let thicker = car.done(
        "set_parameter",
        json!({ "name": "floor_t", "value": "6 mm" }),
    );
    assert_eq!(thicker.measure["used_by"], json!(["chassis/floor"]));
    assert_eq!(car.lined_up()["a"], [155.0, 10.0, 42.0]);
}

/// A part that takes a side is named, and still its shape can stay: the
/// window tells the two apart before Apply (F-119).
#[test]
fn only_a_part_whose_holes_move_in_it_counts_as_rebuilt() {
    let mut car = car();
    // The mount goes along with the middle, the chassis stands still.
    let middle = car.done(
        "set_interface",
        json!({ "name": "motor_mount", "at_mm": [0, 5] }),
    );
    assert_eq!(middle.affected, ["chassis", "mount"]);
    assert_eq!(middle.rebuilt, ["chassis"]);
    let moves: Vec<&str> = middle.moves.iter().map(|m| m.place.as_str()).collect();
    assert_eq!(moves, ["mount"]);
    // The chassis placed elsewhere: the interface stays, so its holes move
    // in it.
    let placed = car.done(
        "place_part",
        json!({ "part": "chassis", "on": { "skeleton": "floor_plane" }, "offset_mm": [10, 0, 0] }),
    );
    assert_eq!(placed.rebuilt, ["chassis"]);
    let moves: Vec<&str> = placed.moves.iter().map(|m| m.place.as_str()).collect();
    assert_eq!(moves, ["chassis"]);
}

#[test]
fn a_parameter_of_the_holes_names_every_part_it_rebuilds() {
    let mut car = car();
    let by_spacing: Vec<Value> = CORNERS
        .iter()
        .map(|(id, x, y)| {
            let sign = if *x < 0.0 { "-" } else { "" };
            json!({ "id": id, "at_mm": [{ "expr": format!("{sign}spacing / 2") }, y] })
        })
        .collect();
    // The same points said in another way rebuild nothing.
    let same = car.done(
        "set_interface",
        json!({ "name": "motor_mount", "holes": by_spacing }),
    );
    assert_eq!(same.affected, ["chassis", "mount"], "both take a side");
    assert!(same.rebuilt.is_empty(), "{:?}", same.rebuilt);
    let wider = car.done(
        "set_parameter",
        json!({ "name": "spacing", "value": "36 mm" }),
    );
    // No feature uses the parameter, and still both parts change.
    assert_eq!(wider.measure["used_by"], json!([]));
    assert_eq!(wider.affected, ["chassis", "mount"]);
    assert_eq!(car.lined_up()["a"], [137.0, 10.0, 40.0]);

    let renamed = car.done(
        "rename_parameter",
        json!({ "name": "spacing", "to": "hole_spacing" }),
    );
    assert_eq!(renamed.measure["interfaces"], json!(["motor_mount"]));
    assert_eq!(car.lined_up()["a"], [137.0, 10.0, 40.0]);
    let err = car.refused("delete_parameter", json!({ "name": "hole_spacing" }));
    assert!(err.message.contains("motor_mount"), "{}", err.message);
}

#[test]
fn a_new_joint_is_written_into_both_sides_at_once() {
    let mut car = car();
    let before = car.state().clone();
    let bigger = car.done(
        "set_interface",
        json!({ "name": "motor_mount",
                "joint": { "kind": "screws", "size": "M4", "into": "captive_nut" } }),
    );
    assert_eq!(bigger.affected, ["chassis", "mount"]);
    // Both sides' new sizes come from the default fit table.
    let flagged = bigger.warnings.iter().map(|w| w.feature.as_deref());
    let flagged: Vec<&str> = flagged.map(Option::unwrap).collect();
    assert_eq!(flagged, ["mount_holes", "inserts"]);
    let base = car.feature("chassis", "mount_holes");
    assert_eq!(
        (&base["kind"], &base["size"]),
        (&json!("clearance"), &json!("M4"))
    );
    let held = car.feature("mount", "inserts");
    assert_eq!(
        (&held["kind"], &held["size"]),
        (&json!("captive_nut"), &json!("M4"))
    );
    // The rest of the features is as it was.
    assert_eq!(held["at"]["interface"], "motor_mount");
    assert_eq!(held["on"], json!({ "face": "base.start" }));
    // Another size alone leaves what holds the screws.
    car.done(
        "set_interface",
        json!({ "name": "motor_mount", "joint": { "kind": "screws", "size": "M3" } }),
    );
    let held = car.feature("mount", "inserts");
    assert_eq!(
        (&held["kind"], &held["size"]),
        (&json!("captive_nut"), &json!("M3"))
    );
    car.undo();
    car.undo();
    assert_eq!(car.state(), &before);

    // Screws and pins are two types of feature, and no holes are none.
    for (patch, field) in [
        (
            json!({ "joint": { "kind": "pins", "diameter_mm": 4, "length_mm": 6, "fit": "press" } }),
            "joint.kind",
        ),
        (json!({ "holes": [] }), "holes"),
    ] {
        let err = car.refused(
            "set_interface",
            with(json!({ "name": "motor_mount" }), patch),
        );
        assert_eq!(err.field.as_deref(), Some(field), "{}", err.message);
        assert!(
            err.message.contains("mount_holes of chassis"),
            "{}",
            err.message
        );
    }
}

#[test]
fn pins_stand_on_the_attached_part_and_go_into_the_base() {
    let mut car = apart();
    car.done(
        "set_interface",
        with(
            interface(),
            json!({ "joint": { "kind": "pins", "diameter_mm": 4, "length_mm": 3, "fit": "press" } }),
        ),
    );
    let into = car.done("apply_interface", base());
    assert_eq!(into.measure["made"], "pin");
    let pins = car.done("apply_interface", attached());
    assert_eq!(pins.measure["d_mm"], json!(4.0));
    assert_eq!(pins.measure["depth_mm"], json!(3.0));
    assert!(pins.warnings.is_empty(), "{:?}", pins.warnings);
    assert_eq!(car.feature("chassis", "mount_holes")["end"], "hole");
    assert_eq!(car.feature("mount", "inserts")["end"], "pin");
    car.lined_up();
    // Its sizes are the interface's to change, in both parts at once.
    let err = car.refused(
        "set_feature",
        json!({ "part": "mount", "id": "inserts", "set": { "diameter_mm": 5 } }),
    );
    assert!(err.message.contains("set_interface"), "{}", err.message);
    car.done(
        "set_interface",
        json!({ "name": "motor_mount",
                "joint": { "kind": "pins", "diameter_mm": 5, "length_mm": 3, "fit": "press" } }),
    );
    for (part, id) in [("chassis", "mount_holes"), ("mount", "inserts")] {
        assert_eq!(car.feature(part, id)["diameter"], "5 mm", "{part}");
    }
}

/// A size counts by its value however it is written, and a parameter is
/// another size than the number it has now.
#[test]
fn a_pins_size_counts_by_its_value_and_not_by_its_text() {
    let pins = |diameter: Value| json!({ "joint": { "kind": "pins", "diameter_mm": diameter, "length_mm": 3, "fit": "press" } });
    for written in ["3mm", "3.0 mm", "0.3 cm", "pin_d"] {
        let mut car = apart();
        car.done("set_parameter", json!({ "name": "pin_d", "value": "3 mm" }));
        car.done(
            "set_interface",
            with(interface(), pins(json!({ "expr": written }))),
        );
        car.done("apply_interface", base());
        car.done("apply_interface", attached());
        // The same size in other words, and then another one.
        for diameter in [json!(3), json!({ "expr": "4mm" })] {
            car.done(
                "set_interface",
                with(json!({ "name": "motor_mount" }), pins(diameter)),
            );
        }
    }
}

#[test]
fn both_parts_draw_the_same_outline() {
    let mut car = apart();
    car.done("set_interface", interface());
    let pocket = car.done(
        "apply_interface",
        with(
            base(),
            json!({ "item": "outline", "id": "pocket", "on": { "face": "floor.end" } }),
        ),
    );
    assert_eq!(pocket.measure["made"], "sketch");
    let area = 40.0 * 30.0 - (4.0 - std::f64::consts::PI) * 9.0;
    let measured = pocket.measure["area_mm2"].as_f64().unwrap();
    assert!((measured - area).abs() < 0.01, "{measured}");
    // An outline is drawn on a plane too, and the part comes to its place.
    let foot = car.done(
        "apply_interface",
        with(
            attached(),
            json!({ "item": "outline", "id": "foot", "on": { "plane": "XY" } }),
        ),
    );
    assert_eq!(foot.measure["place"], "mount");
    assert_eq!(
        car.feature("mount", "foot")["entities"],
        json!([{ "id": "o", "outline": { "interface": "motor_mount" } }])
    );
    // A sketch that takes it can still be edited beside it.
    car.done(
        "set_feature",
        json!({ "part": "mount", "id": "foot", "set": { "on": { "plane": "XY", "offset_mm": 1 } } }),
    );
    let err = car.refused(
        "set_interface",
        json!({ "name": "motor_mount", "outline": {} }),
    );
    assert!(err.message.contains("outline"), "{}", err.message);
}

#[test]
fn a_feature_at_an_interface_is_edited_like_any_other() {
    let mut car = car();
    car.done(
        "set_feature",
        json!({ "part": "chassis", "id": "mount_holes", "set": { "depth_mm": 3 } }),
    );
    let hole = car.feature("chassis", "mount_holes");
    assert_eq!(hole["depth"], "3 mm");
    assert_eq!(hole["at"]["interface"], "motor_mount");
    // What the joint says, the interface says.
    let err = car.refused(
        "set_feature",
        json!({ "part": "chassis", "id": "mount_holes", "set": { "size": "M4" } }),
    );
    assert!(err.message.contains("set_interface"), "{}", err.message);
    // Points of its own take it off the interface.
    car.done(
        "set_feature",
        json!({ "part": "chassis", "id": "mount_holes",
                "set": { "at": [{ "id": "a", "at_mm": [0, 0] }], "size": "M4" } }),
    );
    assert_eq!(car.feature("chassis", "mount_holes")["size"], "M4");
    let used = car.done(
        "set_interface",
        json!({ "name": "motor_mount", "turn_deg": 90 }),
    );
    assert_eq!(used.measure["used_by"], json!(["mount/inserts"]));
}

#[test]
fn another_parts_faces_are_refused_with_the_interface_offered() {
    let mut car = car();
    for face in ["floor.end", "chassis/floor.end"] {
        let err = car.refused(
            "add_hole",
            json!({ "part": "mount", "id": "drain", "intent": "Water runs out",
                    "on": { "face": face }, "at": [{ "id": "a", "at_mm": [0, 0] }],
                    "kind": "plain", "diameter_mm": 3 }),
        );
        assert!(
            err.message.contains("motor_mount"),
            "{face}: {}",
            err.message
        );
        assert!(err.message.contains("apply_interface"), "{}", err.message);
        assert!(err.message.contains("chassis"), "{}", err.message);
    }
    // The chassis has no feature `base`, but the mount does: this can be a
    // slip in the name of a face of its own, so that is said too.
    let err = car.refused(
        "add_hole",
        json!({ "part": "chassis", "id": "drain", "intent": "Water runs out",
                "on": { "face": "base.end" }, "at": [{ "id": "a", "at_mm": [0, 0] }],
                "kind": "plain", "diameter_mm": 3 }),
    );
    for word in [
        "no feature \"base\" in this part",
        "if you mean the face of mount",
        "motor_mount",
    ] {
        assert!(err.message.contains(word), "{word}: {}", err.message);
    }
    // Two parts that share nothing yet are told how to begin.
    let err = car.refused(
        "add_hole",
        json!({ "part": "nose", "id": "drain", "intent": "Water runs out",
                "on": { "face": "floor.end" }, "at": [{ "id": "a", "at_mm": [0, 0] }],
                "kind": "plain", "diameter_mm": 3 }),
    );
    assert!(err.message.contains("apply_interface"), "{}", err.message);
}

#[test]
fn an_interface_in_use_stays_and_one_nobody_uses_goes() {
    let mut car = car();
    let err = car.refused("set_interface", json!({ "name": "motor_mount" }));
    assert_eq!(err.code, ErrorCode::RefNotFound);
    for user in [
        "mount_holes of chassis",
        "inserts of mount",
        "the place mount",
    ] {
        assert!(err.message.contains(user), "{}", err.message);
    }
    let err = car.refused("set_skeleton", json!({ "name": "deck" }));
    assert!(err.message.contains("motor_mount"), "{}", err.message);
    car.done(
        "set_interface",
        with(interface(), json!({ "name": "spare" })),
    );
    let gone = car.done("set_interface", json!({ "name": "spare" }));
    assert_eq!(
        gone.measure,
        *json!({ "name": "spare", "used_by": [], "places": [] })
            .as_object()
            .unwrap()
    );
    assert!(car.state().interface("spare").is_none());
    assert!(car.state().intent("interface.spare").is_none());
}

#[test]
fn a_call_that_cannot_be_is_told_what_is_missing() {
    let mut car = apart();
    let err = car.refused("apply_interface", base());
    assert_eq!(err.field.as_deref(), Some("interface"));
    let cases = [
        (json!({ "on": null }), "on"),
        (json!({ "on": { "skeleton": "roof" } }), "on.skeleton"),
        (json!({ "joint": null }), "joint"),
        (json!({ "holes": null }), "holes"),
        (
            json!({ "joint": { "kind": "screws", "size": "M99" } }),
            "joint.size",
        ),
        (json!({ "at_mm": [{ "expr": "nobody" }, 0] }), "at_mm[0]"),
        (
            json!({ "outline": { "length_mm": 40, "width_mm": 30, "corner_radius_mm": 20 } }),
            "outline.corner_radius_mm",
        ),
    ];
    for (patch, field) in cases {
        let err = car.refused("set_interface", with(interface(), patch.clone()));
        assert_eq!(
            err.field.as_deref(),
            Some(field),
            "{patch}: {}",
            err.message
        );
    }
    car.done(
        "set_interface",
        with(interface(), json!({ "outline": null })),
    );
    // A base that stands nowhere has nothing that says where its holes go.
    let nose = with(
        base(),
        json!({ "part": "nose", "on": { "face": "shell.end" } }),
    );
    let err = car.refused("apply_interface", nose.clone());
    assert_eq!(err.field.as_deref(), Some("at_mm"), "{}", err.message);
    assert_eq!(err.part.as_deref(), Some("nose"));
    let placed = car.done(
        "apply_interface",
        with(nose, json!({ "at_mm": [5, 0, 80] })),
    );
    assert_eq!(placed.measure["place"], "nose");
    assert_eq!(car.pose("nose").move_mm, [150.0, 0.0, -40.0]);
    // One that stands already is not moved by the way.
    let err = car.refused(
        "apply_interface",
        with(base(), json!({ "at_mm": [0, 0, 0] })),
    );
    assert_eq!(err.field.as_deref(), Some("at_mm"), "{}", err.message);
    let err = car.refused(
        "apply_interface",
        with(attached(), json!({ "item": "outline" })),
    );
    assert_eq!(err.field.as_deref(), Some("item"), "{}", err.message);
}

#[test]
fn a_change_that_would_leave_an_interface_nowhere_is_refused() {
    let mut car = car();
    // The deck turns into an axis, which has no frame to lie in.
    let err = car.refused(
        "set_skeleton",
        json!({ "name": "deck", "axis": { "axis": "Y", "through_mm": [0, 0, 0] } }),
    );
    assert!(err.message.contains("motor_mount"), "{}", err.message);
    // A second chassis would make "where the holes lie in it" two answers.
    let err = car.refused(
        "place_part",
        json!({ "part": "chassis", "place": "second", "on": { "skeleton": "deck" } }),
    );
    assert!(err.message.contains("chassis"), "{}", err.message);
}

#[test]
fn a_part_stands_on_an_interface_and_the_summary_says_what_is_shared() {
    let mut car = car();
    let nose = car.done(
        "place_part",
        json!({ "part": "nose", "on": { "interface": "motor_mount" }, "offset_mm": [0, 0, 5] }),
    );
    assert_eq!(nose.measure["origin_mm"], json!([155.0, 0.0, 45.0]));
    let err = car.refused(
        "place_part",
        json!({ "part": "nose", "on": { "interface": "nobody" } }),
    );
    assert_eq!(err.reference.as_deref(), Some("nobody"), "{}", err.message);

    let summary = car.done("get_model_summary", json!({}));
    let line = summary.measure["interfaces"]["motor_mount"]
        .as_str()
        .unwrap();
    for word in [
        "deck",
        "4 screws M3 into heat_insert at a (-15 mm, 10 mm), ",
        "outline 40 mm x 30 mm, corners 3 mm",
        "base chassis",
        "attached mount",
    ] {
        assert!(line.contains(word), "{word}: {line}");
    }
    let place = summary.measure["places"]["nose"].as_str().unwrap();
    assert!(place.contains("motor_mount"), "{place}");
}

/// A snap fit between the chassis and the mount: two arms, each against a wall
/// of the chassis.
fn snapped(patch: Value) -> Value {
    let joint = json!({ "kind": "snap_fit", "length_mm": 15, "width_mm": 8, "undercut_mm": 1.2,
                        "use": "repeated", "fit": "sliding" });
    json!({
        "name": "motor_mount", "joint": with(joint, patch),
        "holes": [
            { "id": "a", "at_mm": [-15, 0], "toward_deg": 180 },
            { "id": "b", "at_mm": [15, 0] },
        ],
    })
}

/// The chassis and the mount, which meet by `joint`, a call of
/// `set_interface`.
fn joined(joint: &Value) -> Car {
    let mut car = apart();
    car.done("set_interface", with(interface(), joint.clone()));
    car.done("apply_interface", base());
    car.done("apply_interface", attached());
    car
}

/// F-118: a wider hook reaches the hooks and their catches in one undo step.
#[test]
fn a_wider_hook_is_wider_in_both_parts_in_one_step() {
    let mut car = apart();
    car.done("set_interface", with(interface(), snapped(json!({}))));
    let catch = car.done("apply_interface", base());
    assert_eq!(catch.measure["made"], "snap_fit");
    assert_eq!(catch.measure["holes"], json!(["a", "b"]));
    assert_eq!(catch.warnings[0].code, "FIT_UNCALIBRATED");
    let hook = car.done("apply_interface", attached());
    assert!(hook.measure["thickness_mm"].as_f64().unwrap() > 0.5);
    assert_eq!(hook.measure["depth_mm"], json!(15.0));
    for (part, id, end) in [
        ("chassis", "mount_holes", "catch"),
        ("mount", "inserts", "hook"),
    ] {
        let made = car.feature(part, id);
        assert_eq!(
            (&made["type"], &made["end"]),
            (&json!("snap_fit"), &json!(end))
        );
        assert_eq!(
            (&made["width"], &made["use"]),
            (&json!("8 mm"), &json!("repeated"))
        );
        assert!(made.get("toward").is_none());
    }

    let before = car.state().clone();
    let wider = car.done(
        "set_interface",
        with(
            json!({ "name": "motor_mount" }),
            json!({
                "joint": snapped(json!({ "width_mm": 10 }))["joint"],
            }),
        ),
    );
    assert_eq!(wider.affected, ["chassis", "mount"]);
    for (part, id) in [("chassis", "mount_holes"), ("mount", "inserts")] {
        assert_eq!(car.feature(part, id)["width"], "10 mm", "{part}");
    }
    // The places kept the way they point.
    let holes = &car.state().interface("motor_mount").unwrap().holes;
    assert_eq!(holes[0].toward.as_deref(), Some("180 deg"));
    assert_eq!(holes[1].toward, None);
    car.undo();
    assert_eq!(car.state(), &before);

    let summary = car.done("get_model_summary", json!({}));
    let line = summary.measure["interfaces"]["motor_mount"]
        .as_str()
        .unwrap();
    for words in [
        "2 snap_fit length 15 mm width 8 mm undercut 1.2 mm use repeated fit sliding at a (-15 mm, ",
        "toward 180 deg, b (15 mm, 0 mm) toward 0 deg",
    ] {
        assert!(line.contains(words), "{line}");
    }
}

#[test]
fn what_an_interface_says_is_changed_there_alone() {
    let slide = json!({ "kind": "slide_catch", "length_mm": 16, "depth_mm": 3, "fit": "sliding" });
    let rail = json!({ "holes": [{ "id": "a", "at_mm": [0, 0], "toward_deg": 90 }],
                       "joint": slide });
    for (joint, field) in [
        (snapped(json!({})), "undercut_mm"),
        (rail.clone(), "length_mm"),
        (rail, "sloped"),
    ] {
        let mut car = joined(&joint);
        let err = car.refused(
            "set_feature",
            json!({ "part": "mount", "id": "inserts", "set": { field: "start" } }),
        );
        assert_eq!(err.field.as_deref(), Some(&*format!("set.{field}")));
        assert!(err.message.contains("set_interface"), "{}", err.message);
        // The rest is edited as in any other feature.
        car.done(
            "set_feature",
            json!({ "part": "mount", "id": "inserts", "set": { "on": { "face": "base.end" } } }),
        );
        let made = car.feature("mount", "inserts");
        assert_eq!(made["on"], json!({ "face": "base.end" }));
        assert_eq!(made["at"]["interface"], "motor_mount");
    }
}

/// A tail that gets the two ends of its run goes its own way, as a hole that
/// gets points of its own does.
#[test]
fn a_run_of_its_own_takes_a_tail_off_the_interface() {
    let mut car = joined(&json!({
        "holes": [{ "id": "a", "at_mm": [0, 0], "toward_deg": 90 }],
        "joint": { "kind": "dovetail", "length_mm": 16, "depth_mm": 3, "fit": "sliding" },
    }));
    let set = |set: Value| json!({ "part": "mount", "id": "inserts", "set": set });
    let err = car.refused("set_feature", set(json!({ "from_mm": [0, -6] })));
    assert!(err.message.contains("to_mm"), "{}", err.message);
    car.done(
        "set_feature",
        set(json!({ "from_mm": [0, -6], "to_mm": [0, 6], "depth_mm": 4 })),
    );
    let tail = car.feature("mount", "inserts");
    assert_eq!(
        (&tail["from"], &tail["to"], &tail["depth"]),
        (
            &json!(["0 mm", "-6 mm"]),
            &json!(["0 mm", "6 mm"]),
            &json!("4 mm")
        )
    );
    assert!(tail.get("at").is_none() && tail.get("length").is_none());
    let taken = acw_core::interface::taken_by(car.state(), "motor_mount");
    assert_eq!(taken.len(), 1, "{taken:?}");
}

/// F-507: the ridge that clicks in is a feature beside the tail, and both
/// follow the interface.
#[test]
fn a_sliding_joint_with_a_catch_makes_two_features_a_side() {
    let rail = |depth: f64| {
        json!({ "holes": [{ "id": "a", "at_mm": [0, 0], "toward_deg": 90 }],
                "joint": { "kind": "slide_catch", "length_mm": 16, "depth_mm": depth,
                           "fit": "sliding" } })
    };
    let mut car = apart();
    car.done("set_interface", with(interface(), rail(3.0)));
    let slot = car.done("apply_interface", base());
    assert_eq!(
        (&slot.measure["made"], &slot.measure["with"]),
        (&json!("dovetail"), &json!("mount_holes_catch"))
    );
    let flagged: Vec<_> = slot.warnings.iter().map(|w| w.feature.as_deref()).collect();
    assert_eq!(flagged, [Some("mount_holes"), Some("mount_holes_catch")]);
    car.done("apply_interface", attached());
    let state = car.state();
    for part in ["chassis", "mount"] {
        let features = state.part(part).unwrap()["features"].as_array().unwrap();
        for feature in features.iter().rev().take(2) {
            let why = feature["intent"].as_str().unwrap();
            assert!(state.intent(why).is_some(), "{why}");
        }
    }
    let ridge = car.feature("mount", "inserts_catch");
    assert_eq!(
        (&ridge["shape"], &ridge["end"]),
        (&json!("catch"), &json!("plug"))
    );
    assert_eq!(car.feature("mount", "inserts")["sloped"], "end");

    // Another fit is another fit of the tail and of the ridge.
    let mut loose = rail(4.0);
    loose["joint"]["fit"] = json!("loose");
    loose["joint"]["width_mm"] = json!(10);
    car.done(
        "set_interface",
        with(json!({ "name": "motor_mount" }), loose),
    );
    for (part, id) in [("chassis", "mount_holes"), ("mount", "inserts")] {
        let run = car.feature(part, id);
        assert_eq!(
            (&run["depth"], &run["width"]),
            (&json!("4 mm"), &json!("10 mm"))
        );
        assert_eq!(car.feature(part, &format!("{id}_catch"))["fit"], "loose");
    }
    // Without a width of its own the tail is 4 times as wide as it is deep.
    car.done(
        "set_interface",
        with(json!({ "name": "motor_mount" }), rail(4.0)),
    );
    assert!(car.feature("mount", "inserts").get("width").is_none());

    let plain = json!({ "kind": "dovetail", "length_mm": 16, "depth_mm": 3, "fit": "sliding" });
    let err = car.refused(
        "set_interface",
        json!({ "name": "motor_mount", "joint": plain }),
    );
    assert_eq!(err.field.as_deref(), Some("joint.kind"));
    assert!(err.message.contains("slide_catch"), "{}", err.message);
}

#[test]
fn each_kind_of_joint_takes_sizes_of_its_own() {
    let mut car = apart();
    for (joint, field, says) in [
        (
            snapped(json!({ "use": null }))["joint"].clone(),
            "joint.use",
            "is missing",
        ),
        (
            snapped(json!({ "size": "M3" }))["joint"].clone(),
            "joint.size",
            "a snap_fit takes",
        ),
        (
            json!({ "kind": "v_guide", "length_mm": 20, "fit": "sliding" }),
            "joint.width_mm",
            "a v_guide takes",
        ),
        (
            json!({ "kind": "slide_catch", "length_mm": 8, "depth_mm": 3, "fit": "sliding" }),
            "joint.length_mm",
            "runs 10 mm or more",
        ),
        (
            json!({ "kind": "pins", "diameter_mm": 4, "length_mm": 4, "fit": "press", "width_mm": 3 }),
            "joint.width_mm",
            "pins take",
        ),
    ] {
        let err = car.refused(
            "set_interface",
            with(interface(), json!({ "joint": joint })),
        );
        assert_eq!(err.field.as_deref(), Some(field), "{}", err.message);
        assert!(err.message.contains(says), "{}", err.message);
    }
    // A way to point is nothing screws have; ones that were there go.
    let points = json!([{ "id": "a", "at_mm": [0, 0], "toward_deg": 90 }]);
    let err = car.refused(
        "set_interface",
        with(interface(), json!({ "holes": points })),
    );
    assert_eq!(err.field.as_deref(), Some("holes"), "{}", err.message);
    let guide = json!({ "kind": "v_guide", "length_mm": 20, "width_mm": 6, "fit": "sliding" });
    car.done(
        "set_interface",
        with(interface(), json!({ "holes": points, "joint": guide })),
    );
    car.done(
        "set_interface",
        json!({ "name": "motor_mount", "joint": { "kind": "screws", "size": "M3" } }),
    );
    let holes = &car.state().interface("motor_mount").unwrap().holes;
    assert_eq!(holes[0].toward, None);
}
