//! The ready-made parts (ACW-150) on the real geometry worker: every one
//! builds and passes its print checks for PLA and PETG on the P1S, over the
//! whole range its form allows. And what a part of a suspension brings along
//! is in nobody's way in it (ACW-243): a differential, bearings, ball joints
//! and steel pins.
//!
//! The whole range is every bound of every field with every bound of the
//! others, which is too much for each commit. So 16 forms set each field to
//! its least or its most, picked so that any two fields meet in every
//! combination, and any three of the first eight ([`COLUMNS`]). A few more
//! lie between. They run twice:
//! once with every bearing, thread and component in turn and the sizes that
//! the library gives, once with the smallest and the largest word of each
//! choice and those sizes typed over. The library holds made-up components
//! at the limits of what each part takes. `ACW_READY=all` runs every
//! combination, and 1,024 of them where a part has more: do that after a
//! change to its file in `crates/acw-tools/data/ready/`. It takes minutes
//! for a simple part and two hours for the housing of a differential.
//!
//! The gallery's pictures are drawn from the same parts. After such a change,
//! `ACW_UPDATE_PICTURES=1` with the test
//! `the_gallery_shows_the_parts_as_the_form_starts` draws them again.

// Test helpers sit outside #[test] functions, where clippy.toml allows unwrap.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[allow(
    dead_code,
    reason = "it opens the golden projects, and these start empty"
)]
mod common;
#[path = "common/printing.rs"]
mod printing;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use acw_core::transaction::NoJournal;
use acw_print::Catalog;
use acw_rules::component::Component;
use acw_store::Project;
use acw_store::session::load_state;
use acw_tools::ready::fill::Origin;
use acw_tools::ready::recipe::Ask;
use acw_tools::ready::{self, recipe::Recipe};
use acw_tools::tools::add_ready_part::ReadyValue;
use acw_tools::{Actor, CommandPath, LibraryExecutor, MemoryLog, Request, Shown, Sinks};
use serde_json::{Value, json};

use printing::{AT, checked, found, hand};

/// The part under test.
const PART: &str = "made";

/// The columns of an orthogonal array of 16 runs: a run gives field `i` its
/// most where it shares an odd number of bits with `COLUMNS[i]`. Any three
/// of the first eight meet in all eight combinations, and any two of all
/// fifteen in all four.
const COLUMNS: [usize; 15] = [1, 2, 4, 8, 7, 11, 13, 14, 3, 5, 6, 9, 10, 12, 15];

/// How many fields can go through every combination: 1,024 runs.
const BITS: usize = 10;

/// The columns of the fields after the first [`BITS`], as [`COLUMNS`] has
/// them. Any five fields of twelve still meet in every combination.
const MORE: [usize; 2] = [0x3ff, 0x01f];

/// How a run picks the value of the field with this place in the form.
#[derive(Debug, Clone, Copy)]
enum Run {
    /// What the form starts with.
    Defaults,
    /// Each field at its least or its most, by the bits of a run.
    Ends(usize),
    /// Each field at its least or its most, by the bits of a number: every
    /// combination of ten fields, and see [`MORE`] for the next.
    Every(usize),
    /// Somewhere between.
    Between(usize),
}

impl Run {
    /// `None` keeps what the form starts with, else a share from 0 for the
    /// least to 1 for the most.
    fn share(self, field: usize) -> Option<f64> {
        let end = |most: bool| Some(f64::from(u8::from(most)));
        match self {
            Self::Defaults => None,
            Self::Ends(run) => end((run & COLUMNS[field]).count_ones() % 2 == 1),
            Self::Every(bits) => {
                let column = field
                    .checked_sub(BITS)
                    .map_or(1 << field, |more| MORE[more]);
                end((bits & column).count_ones() % 2 == 1)
            }
            // The golden ratio spreads the runs evenly over each field.
            Self::Between(run) => Some((((run * 15 + field + 1) as f64) * 0.618_034).fract()),
        }
    }

    /// Which of `count` words: the first half of them stands for the least,
    /// the second for the most, and the runs go through each half in turn.
    fn word(self, share: f64, count: usize) -> usize {
        let turn = match self {
            Self::Defaults => 0,
            Self::Ends(run) | Self::Every(run) | Self::Between(run) => run / 2,
        };
        let half = count.div_ceil(2);
        if share < 0.5 || count == half {
            turn % half
        } else {
            half + turn % (count - half)
        }
    }
}

/// `recipe`'s form as `run` fills it in, one field after the other: what a
/// field allows may depend on those before it.
fn filled(
    recipe: &Recipe,
    run: Run,
    typed: bool,
    path: &CommandPath,
    library: &[Component],
) -> BTreeMap<String, ReadyValue> {
    let mut values = BTreeMap::new();
    for (place, field) in recipe.fields.iter().enumerate() {
        let form = ready::form(recipe, &values, path.transactions().state(), library)
            .unwrap_or_else(|e| panic!("{} with {values:?}: {e:?}", recipe.id));
        let (Some(share), Some(now)) = (
            run.share(place),
            form.fields
                .iter()
                .find(|filled| filled.field.id == field.id),
        ) else {
            continue;
        };
        if now.origin == Origin::Given && !typed {
            continue;
        }
        let value = match (&field.ask, now.range) {
            (Ask::Length { .. } | Ask::Angle { .. }, Some([least, most])) => {
                json!(least + share * (most - least))
            }
            // From the smallest screw to the largest, for example.
            (Ask::Choice { .. }, _) if typed && share < 0.5 => json!(now.options.first()),
            (Ask::Choice { .. }, _) if typed => json!(now.options.last()),
            _ => json!(now.options[run.word(share, now.options.len())]),
        };
        values.insert(field.id.clone(), serde_json::from_value(value).unwrap());
    }
    values
}

/// The recipe whose parts keep one origin, so that they stand together where
/// it is placed.
const TOGETHER: &str = "differential_housing";

/// What runs into something in `parts`, once each of them stands somewhere:
/// a bought part in the part that holds it, and one part in another.
fn collisions(recipe: &Recipe, path: &mut CommandPath, parts: &[Value]) -> Vec<Value> {
    for (i, part) in (0_u32..).zip(parts) {
        let aside = if recipe.id == TOGETHER { 0 } else { i * 500 };
        let place = json!({
            "part": part, "on": { "skeleton": "stand" }, "offset_mm": [aside, 0, 0], "intent": "To look at it"
        });
        let stands = hand(path, "place_part", &place);
        assert!(stands.ok, "{stands:?}");
    }
    let request = Request {
        tool: "check_collisions",
        input: &json!({}),
        confirmation: None,
        at: AT,
    };
    let seen = path.read(request, &mut MemoryLog::default());
    assert!(seen.ok, "{seen:?}");
    for _ in parts {
        undo(path);
    }
    ["findings", "not_compared"]
        .iter()
        .filter_map(|list| seen.measure.get(*list)?.as_array())
        .flatten()
        .cloned()
        .collect()
}

/// Builds every part of `recipe` in `material` and prints it, on paper: what
/// does not build, each finding of a print check, and what runs into
/// something. A tyre is TPU, whatever the project is made for.
fn faults(
    recipe: &Recipe,
    material: &str,
    path: &mut CommandPath,
    library: &[Component],
) -> Vec<String> {
    let mut runs = vec![Run::Defaults];
    if std::env::var("ACW_READY").as_deref() == Ok("all") {
        runs.extend((0..1 << recipe.fields.len().min(BITS)).map(Run::Every));
    } else {
        runs.extend((0..16).map(Run::Ends));
        runs.extend((0..4).map(Run::Between));
    }
    let mut faults = Vec::new();
    let target = json!({ "printer": "bambu-lab-p1s", "material": material });
    assert!(hand(path, "set_target", &target).ok);
    let mut seen = Vec::new();
    // What the library or another part gives stays as it is, and a choice
    // goes through all its words. Then every field is at its ends: what
    // is given is typed over, and a choice is its first or its last word.
    for (typed, run) in [false, true]
        .into_iter()
        .flat_map(|typed| runs.iter().map(move |run| (typed, run)))
    {
        let values = filled(recipe, *run, typed, path, library);
        if seen.contains(&values) {
            continue;
        }
        let input = json!({ "ready_part": recipe.id, "part": PART, "values": values });
        seen.push(values);
        let made = hand(path, "add_ready_part", &input);
        if !made.ok {
            faults.push(format!("{input}, {material}: {:?}", made.error));
            continue;
        }
        let parts = made.measure["parts"].as_array().unwrap();
        let parts: Vec<Value> = parts.iter().map(|made| made["part"].clone()).collect();
        for part in &parts {
            let findings = found(&checked(path, &json!({ "part": part })));
            faults.extend(
                findings
                    .iter()
                    .map(|f| format!("{input}, {part}, {material}: {f:?}")),
            );
        }
        // A size typed over one that was measured does not fit, and is
        // not meant to.
        if !typed {
            let met = collisions(recipe, path, &parts);
            faults.extend((met.iter()).map(|met| format!("{input}, {material}: {met}")));
        }
        undo(path);
    }
    faults
}

fn undo(path: &mut CommandPath) {
    let based_on = path.transactions().revision();
    let (mut journal, mut log) = (NoJournal, MemoryLog::default());
    let mut sinks = Sinks {
        journal: &mut journal,
        log: &mut log,
    };
    path.undo(Actor::User, based_on, AT, &mut sinks).unwrap();
}

/// The built-in components, and made-up ones at the limits of what a
/// ready-made part takes.
fn library() -> Vec<Component> {
    let mut all = acw_rules::component::builtin().unwrap();
    let made_up = |id: &str, category: &str, body: Value, rest: Value| {
        let mut spec = json!({
            "schema_version": 1, "id": id, "model": id, "category": category, "envelope": body
        });
        for (key, value) in rest.as_object().unwrap() {
            spec[key] = value.clone();
        }
        // Read as the library reads a component the user typed in.
        Component::parse_edited(id, &toml::to_string(&spec).unwrap()).unwrap()
    };
    let round = |d: f64, l: f64| json!({ "shape": "cylinder", "diameter_mm": d, "length_mm": l });
    let square = |l: f64, w: f64, h: f64| json!({ "shape": "box", "length_mm": l, "width_mm": w, "height_mm": h });
    let circle = |thread: &str, d: f64, count: u32| {
        json!({
            "thread": thread, "pitch_circle_mm": d, "count": count, "depth_mm": 5.0
        })
    };
    let grid = |thread: &str, d: f64, x: f64, y: f64| {
        let mut holes = json!({ "thread": thread, "spacing_x_mm": x, "diameter_mm": d });
        if y > 0.0 {
            holes["spacing_y_mm"] = json!(y);
        }
        holes
    };
    all.extend([
        made_up("small-motor", "motor_brushed", round(20.0, 25.0),
            json!({ "mount": { "holes": [circle("M2", 12.0, 2)] } })),
        made_up("outrunner", "motor_brushless", round(28.0, 26.0),
            json!({ "mount": { "holes": [
                circle("M3", 16.0, 2),
                { "thread": "M3", "pitch_circle_mm": 19.0, "count": 2, "first_deg": 90.0, "depth_mm": 5.0 }
            ] } })),
        made_up("large-motor", "motor_brushless", round(60.0, 74.0),
            json!({
                "mount": { "holes": [circle("M4", 44.0, 4)] },
                "boss": { "diameter_mm": 22.0, "height_mm": 3.0 }
            })),
        made_up("small-servo", "servo", square(22.8, 12.2, 22.5),
            json!({
                "flange": { "length_mm": 32.2, "width_mm": 12.2, "thickness_mm": 2.5 },
                "mount": { "holes": [grid("M2", 2.2, 28.0, 0.0)] }
            })),
        made_up("tiny-servo", "servo", square(16.0, 10.0, 15.0), json!({ "unknown": ["mount"] })),
        made_up("large-servo", "servo", square(80.0, 40.0, 80.0), json!({ "unknown": ["mount"] })),
        made_up("known-servo", "servo", square(40.0, 20.0, 38.0),
            json!({
                "flange": { "length_mm": 54.0, "width_mm": 20.0, "thickness_mm": 2.5 },
                "mount": { "holes": [grid("M4", 4.4, 49.5, 10.0)] }
            })),
        made_up("small-battery", "battery", square(46.0, 28.0, 5.0), json!({})),
        made_up("large-battery", "battery", square(200.0, 90.0, 80.0), json!({})),
        made_up("small-joint", "ball_joint", square(14.0, 6.0, 3.1),
            json!({
                "span": { "longest_mm": 11.0 },
                "eyes": { "hole_mm": 2.55, "width_mm": 3.0, "thread": "M2.5", "tilt_deg": 20.0 },
                "rod": { "diameter_mm": 4.0, "thread": "M2.5" }
            })),
        // Nobody knows the thread in its shank.
        made_up("plain-joint", "ball_joint", square(20.8, 9.5, 5.1),
            json!({
                "span": { "longest_mm": 16.0 },
                "eyes": { "hole_mm": 3.05, "width_mm": 5.0, "thread": "M3" },
                "rod": { "diameter_mm": 5.0 }
            })),
        made_up("large-joint", "ball_joint", square(26.5, 13.0, 7.1),
            json!({
                "span": { "longest_mm": 20.0 },
                "eyes": { "hole_mm": 4.05, "width_mm": 7.0, "thread": "M4", "tilt_deg": 20.0 },
                "rod": { "diameter_mm": 6.5, "thread": "M4" }
            })),
        made_up("small-shock", "shock", round(9.0, 63.0),
            json!({
                "span": { "longest_mm": 55.0, "shortest_mm": 40.0 },
                "eyes": { "hole_mm": 2.55, "width_mm": 3.0, "thread": "M2.5" },
                "rod": { "diameter_mm": 3.0 }
            })),
        made_up("large-shock", "shock", round(28.0, 132.0),
            json!({
                "span": { "longest_mm": 120.0, "shortest_mm": 80.0 },
                "eyes": { "hole_mm": 4.05, "width_mm": 9.0, "thread": "M4" },
                "rod": { "diameter_mm": 4.0 }
            })),
        made_up("small-differential", "differential", round(26.0, 18.0),
            json!({
                "shaft": { "diameter_mm": 5.0, "length_mm": 14.0, "side": "both" },
                "bearings": { "size": "MR105ZZ" }
            })),
        made_up("differential", "differential", round(38.0, 30.0),
            json!({
                "shaft": { "diameter_mm": 10.0, "length_mm": 8.5, "side": "both" },
                "bearings": { "size": "6700ZZ" }
            })),
        made_up("large-differential", "differential", round(52.0, 34.0),
            json!({
                "shaft": { "diameter_mm": 10.0, "length_mm": 17.0, "side": "both" },
                "bearings": { "size": "6800" }
            })),
        made_up("small-board", "other", square(5.0, 5.0, 3.0), json!({})),
        made_up("large-board", "other", square(156.0, 116.0, 76.0), json!({})),
    ]);
    all
}

/// An empty project made for PLA on a P1S, with `library` behind it.
fn project(root: &Path, library: &[Component]) -> CommandPath {
    let catalog = Catalog::builtin()
        .unwrap()
        .with_components(library.to_vec());
    let state = load_state(&Project::create(root, "Ready").unwrap()).unwrap();
    let executor = LibraryExecutor::new(Arc::new(RwLock::new(catalog)));
    let mut path = common::worked_on(root, state, Box::new(executor));
    let pla = json!({ "printer": "bambu-lab-p1s", "material": "pla" });
    assert!(hand(&mut path, "set_target", &pla).ok);
    let stand =
        json!({ "name": "stand", "point_mm": [0, 0, 0], "intent": "Where a part is looked at" });
    assert!(hand(&mut path, "set_skeleton", &stand).ok);
    path
}

/// A car with a rack behind its king pins and one ahead of them, and four
/// steerings whose wheels and king pins lean as far as an upright is made for,
/// in each direction with each other one (ACW-249).
fn steerings(path: &mut CommandPath) {
    let mut does = |tool: &str, input: Value| {
        let made = hand(path, tool, &input);
        assert!(made.ok, "{tool} {input}: {made:?}");
    };
    for (name, axis, through) in [
        ("rear_axle", "Y", [0, 0, 50]),
        ("front_axle", "Y", [380, 0, 50]),
        ("kingpin_left", "Z", [380, 104, 50]),
        ("kingpin_right", "Z", [380, -104, 50]),
        ("rack_behind", "Y", [340, 0, 53]),
        ("rack_ahead", "Y", [403, 0, 44]),
        ("lower_hinge", "X", [0, 48, 24]),
        ("upper_hinge", "X", [0, 48, 76]),
    ] {
        let axis = json!({ "axis": axis, "through_mm": through });
        does("set_skeleton", json!({ "name": name, "axis": axis }));
    }
    for (name, at, [camber, toe, caster, kingpin]) in [
        ("first", "rack_behind", [5, 5, 15, 15]),
        ("second", "rack_ahead", [-5, 5, 15, -15]),
        ("third", "rack_behind", [5, -5, -15, -15]),
        ("fourth", "rack_ahead", [-5, -5, -15, 15]),
    ] {
        does(
            "set_steering",
            json!({
                "name": name, "kingpins": ["kingpin_left", "kingpin_right"], "rear": "rear_axle",
                "at": at, "lock_deg": 30, "turn_deg": 45, "rod_mm": 56,
                "balls": ["lower_hinge", "upper_hinge"], "camber_deg": camber, "toe_deg": toe,
                "caster_deg": caster, "kingpin_deg": kingpin
            }),
        );
    }
}

/// Holds the ready-made part `id` to its whole form in `material`. A bound
/// can follow the fit table, so each material has its own.
fn whole_form(id: &str, material: &str) {
    let dir = tempfile::TempDir::new().unwrap();
    let library = library();
    let mut path = project(&dir.path().join("ready"), &library);
    // The wheels a tyre can go on: the smallest and the largest, with the
    // lowest and the highest lips.
    if id == "tyre" {
        let ends = [
            ("small_wheel", "MR115ZZ", 41, 16, "1 mm"),
            ("large_wheel", "608", 110, 60, "2 mm"),
        ];
        for (part, bearing, rim_d, width, lip) in ends {
            let input = json!({
                "ready_part": "wheel", "part": part,
                "values": { "bearing": bearing, "rim_d": rim_d, "width": width }
            });
            let made = hand(&mut path, "add_ready_part", &input);
            assert!(made.ok, "{made:?}");
            let lip = json!({ "name": format!("{part}_lip"), "value": lip });
            let made = hand(&mut path, "set_parameter", &lip);
            assert!(made.ok, "{made:?}");
        }
    }
    if id == "front_upright" {
        steerings(&mut path);
    }
    let faults = faults(ready::recipe(id).unwrap(), material, &mut path, &library);
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n")
    );
}

macro_rules! whole_forms {
    ($($id:ident),*) => {
        whole_forms!(@ pla $($id)*);
        whole_forms!(@ petg $($id)*);
    };
    (@ $material:ident $($id:ident)*) => {
        mod $material {$(
            #[test]
            #[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
            fn $id() {
                super::whole_form(stringify!($id), stringify!($material));
            }
        )*}
    };
}

// One test for each part and material, so that they run beside each other.
whole_forms!(
    motor_mount,
    servo_mount,
    bearing_block,
    wheel,
    tyre,
    wishbone,
    front_upright,
    rear_upright,
    rocker,
    differential_housing,
    battery_tray,
    electronics_box,
    body_post
);

/// The picture of `part`, which `path` has built.
fn picture(path: &mut CommandPath, root: &Path, part: &str) -> Vec<u8> {
    let shown = path.shown(&[part]);
    let of_part = shown.iter().find(|(id, _)| id == part);
    let Some((
        _,
        Shown::Request {
            outcome: Some(Ok(built)),
            ..
        },
    )) = of_part
    else {
        panic!("{part} is not built: {of_part:?}");
    };
    let mut files = Vec::new();
    for (bodies, bought) in [("bodies", false), ("standard_parts", true)] {
        for body in built[bodies]
            .as_object()
            .into_iter()
            .flat_map(|all| all.values())
        {
            let handle = body["mesh"]["handle"].as_str().unwrap();
            files.push((acw_app::mesh::serve(Some(root), handle).1, bought));
        }
    }
    let bodies: Vec<acw_picture::Body<'_>> = files
        .iter()
        .map(|(file, bought)| acw_picture::Body {
            file,
            bought: *bought,
        })
        .collect();
    acw_picture::cut_out(&bodies).unwrap()
}

/// The pixels of a PNG file, four bytes each, and how many there are in a
/// row.
fn pixels(png: &[u8]) -> (usize, Vec<[u8; 4]>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut bytes).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    let (rows, rest) = bytes.as_chunks::<4>();
    assert!(rest.is_empty());
    (frame.width as usize, rows.to_vec())
}

/// The share of pixels that show something else in two pictures. The kernel
/// of another system may round a corner to the pixel beside it.
fn differ(one: &[u8], other: &[u8]) -> f64 {
    let ((wide, one), (also, other)) = (pixels(one), pixels(other));
    let high = [one.len() / wide, other.len() / also];
    if wide.abs_diff(also) > 2 || high[0].abs_diff(high[1]) > 2 {
        return 1.0;
    }
    let [columns, rows] = [wide.min(also), high[0].min(high[1])];
    let far = (0..rows * columns).filter(|at| {
        let (row, column) = (at / columns, at % columns);
        let [a, b] = [one[row * wide + column], other[row * also + column]];
        a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > 40)
    });
    far.count() as f64 / (rows * columns) as f64
}

#[test]
#[ignore = "needs the geometry worker's Python in ACW_PYTHON"]
fn the_gallery_shows_the_parts_as_the_form_starts() {
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path().join("ready");
    let library = acw_rules::component::builtin().unwrap();
    let mut path = project(&root, &library);
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/lib/ready");
    for recipe in ready::recipes() {
        let input = json!({ "ready_part": recipe.id, "part": recipe.id });
        let made = hand(&mut path, "add_ready_part", &input);
        assert!(made.ok, "{made:?}");
        let now = picture(&mut path, &root, &recipe.id);
        let file = folder.join(format!("{}.png", recipe.id));
        if std::env::var_os("ACW_UPDATE_PICTURES").is_some() {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&file, &now).unwrap();
        }
        let shipped = std::fs::read(&file).unwrap();
        let share = differ(&now, &shipped);
        assert!(
            share < 0.02,
            "{}: {share:.3} of the picture is another",
            recipe.id
        );
        undo(&mut path);
    }
}
