//! The fit-test coupon as a feature graph (F-501).
//!
//! The calibration wizard prints the coupon of the R0 spike (ACW-16,
//! `spike/fit-coupon/coupon.py`): a plate with a row of round holes and a
//! row of slots, one column per clearance step, each engraved with its
//! step in hundredths of a millimetre per side, and a peg and a key at the
//! nominal size, each on a grip of its own. The steps and the peg come from
//! the rules engine ([`acw_rules::fit::COUPON`]); the layout here only
//! places them (AD-04). The app builds the coupon like any part: the graph
//! goes through the core's request and the geometry worker's replay, so the
//! holes are exactly the sizes the steps name.
//!
//! The peg and the key are two pieces, so that each goes into every hole or
//! slot from the top: on one base, as in the spike, the one stands on the
//! plate while the other is tried (ACW-225). They print standing on their
//! grips, and are turned over to be tried. The peg's grip is round and the
//! key's is oblong along the key, so the shapes say which piece goes where.
//!
//! The labels are text as on any part (ACW-99), not the spike's digits of
//! seven segments, whose gaps are finer than the nozzle prints.

use acw_core::graph::{
    BasePlane, Chamfer, Circle, CircleEntity, Direction, Entity, Expect, Extrude, FaceRef, Feature,
    Hole, HoleAt, HoleKind, HolePoint, Line, LineEntity, NamedEdgeRef, Operation, PartGraph, Point,
    Rect, RectEntity, SCHEMA_VERSION, Sketch, SketchOn, SketchPlane, Text, TextStyle,
};
use acw_core::params::ParameterSet;
use acw_rules::fit::Coupon;
use serde_json::Value;

/// The coupon's part id.
pub const PART: &str = "fit_coupon";
/// The bodies: the plate, the peg on its grip and the key on its grip.
pub const PLATE: &str = "plate";
pub const PEG: &str = "peg";
pub const KEY: &str = "key";
/// The intent the coupon's features name. The coupon lives in no project,
/// so no `intent.jsonl` holds it.
const INTENT: &str = "i-fit-coupon";

/// Distance between columns, in mm.
const PITCH_MM: f64 = 13.0;
const PLATE_T_MM: f64 = 4.0;
const PLATE_W_MM: f64 = 40.0;
const HOLE_ROW_Y_MM: f64 = 13.0;
const LABEL_Y_MM: f64 = 3.5;
const SLOT_ROW_Y_MM: f64 = -10.0;
/// The slot's length; the key is shorter, so only the width is tested.
const SLOT_L_MM: f64 = 10.0;
const KEY_L_MM: f64 = 9.0;
/// The labels: how high their digits are, and how deep in the plate.
const LABEL_H_MM: f64 = 5.0;
const LABEL_DEPTH_MM: f64 = 0.6;
/// How far the peg and the key stand out of their grips: twice the plate's
/// thickness, so the grip stays clear of the plate when the tip is through.
const PEG_H_MM: f64 = 8.0;
/// The grips: high enough for two fingertips, and the thumb's width across.
const GRIP_H_MM: f64 = 12.0;
const PEG_GRIP_D_MM: f64 = 16.0;
/// Across the key and along it. It ends below the labels while the key is in
/// a slot, so the step can be read.
const KEY_GRIP_MM: [f64; 2] = [14.0, 20.0];
const KEY_GRIP_R_MM: f64 = 3.0;
/// Each grip's centre lies this far either side of the plate's middle.
const GRIP_X_MM: f64 = 20.0;
/// Eases insertion; the shank below it is what is tested.
const TIP_CHAMFER_MM: f64 = 0.5;
/// Space between the plate and the grips on the build plate.
const GAP_MM: f64 = 10.0;
/// A slot is cut this much deeper than the plate, so its floor lies below it.
const THROUGH_MARGIN_MM: f64 = 1.0;

/// A length as the graph writes it, to the micrometre.
fn mm(value: f64) -> String {
    format!("{value:.3} mm")
}

fn point(x: f64, y: f64) -> Point {
    [mm(x), mm(y)]
}

/// A rectangle as four lines, `<prefix>_front`, `_right`, `_back` and
/// `_left`.
fn rect(prefix: &str, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Entity> {
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    ["front", "right", "back", "left"]
        .iter()
        .enumerate()
        .map(|(i, side)| {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            Entity::Line(LineEntity {
                id: format!("{prefix}_{side}"),
                line: Line {
                    from: point(a.0, a.1),
                    to: point(b.0, b.1),
                },
            })
        })
        .collect()
}

fn circle(id: &str, x: f64, y: f64, d: f64) -> Entity {
    Entity::Circle(CircleEntity {
        id: id.into(),
        circle: Circle {
            centre: point(x, y),
            d: mm(d),
            roof: None,
        },
    })
}

fn sketch(id: &str, body: &str, on: SketchOn, entities: Vec<Entity>) -> Feature {
    Feature::Sketch(Sketch {
        id: id.into(),
        intent: INTENT.into(),
        name: None,
        suppressed: false,
        body: Some(body.into()),
        on,
        entities,
        constraints: Vec::new(),
        drawn_over: None,
        traced: None,
    })
}

fn extrude(
    id: &str,
    body: &str,
    profile: &str,
    distance: f64,
    direction: Direction,
    operation: Operation,
) -> Feature {
    Feature::Extrude(Extrude {
        id: id.into(),
        intent: INTENT.into(),
        name: None,
        suppressed: false,
        body: Some(body.into()),
        profile: profile.into(),
        distance: mm(distance),
        direction: Some(direction),
        operation,
    })
}

fn xy() -> SketchOn {
    SketchOn::Base(SketchPlane {
        plane: BasePlane::Xy,
        offset: None,
        tilt: None,
    })
}

fn face(name: &str) -> SketchOn {
    SketchOn::Face(face_ref(name))
}

fn face_ref(name: &str) -> FaceRef {
    FaceRef {
        face: name.into(),
        expect: None,
    }
}

/// A step's label: hundredths of a millimetre per side, two digits.
pub fn label(step_mm: f64) -> String {
    format!("{:02}", (step_mm * 100.0).round())
}

/// The centre of column `i` of `count`, along X.
fn column_x(i: usize, count: usize) -> f64 {
    // Exact: both are small whole numbers.
    #[allow(clippy::cast_precision_loss)]
    let (i, count) = (i as f64, count as f64);
    (i - (count - 1.0) / 2.0) * PITCH_MM
}

/// A test piece: the grip on the build plate, and on top of it the shank
/// that is tried, named like its body, with a chamfered tip.
fn piece(body: &str, grip: Entity, shank: Vec<Entity>) -> Vec<Feature> {
    let edges = shank
        .iter()
        .map(|side| NamedEdgeRef {
            id: side.id().into(),
            edge: [format!("{body}.end"), format!("{body}.side[{}]", side.id())],
            expect: None,
        })
        .collect();
    let grip_id = format!("{body}_grip");
    vec![
        sketch(&format!("{grip_id}_outline"), body, xy(), vec![grip]),
        extrude(
            &grip_id,
            body,
            &format!("{grip_id}_outline"),
            GRIP_H_MM,
            Direction::Normal,
            Operation::New,
        ),
        sketch(
            &format!("{body}_sketch"),
            body,
            face(&format!("{grip_id}.end")),
            shank,
        ),
        extrude(
            body,
            body,
            &format!("{body}_sketch"),
            PEG_H_MM,
            Direction::Normal,
            Operation::Add,
        ),
        Feature::Chamfer(Chamfer {
            id: format!("{body}_tip"),
            intent: INTENT.into(),
            name: None,
            suppressed: false,
            body: Some(body.into()),
            edges,
            distance: mm(TIP_CHAMFER_MM),
            distance2: None,
        }),
    ]
}

/// The coupon's feature graph: the plate with its holes, slots and labels,
/// and the peg and the key in front of it, side by side.
pub fn graph(coupon: &Coupon) -> PartGraph {
    let steps = coupon.steps_mm;
    let count = steps.len();
    #[allow(clippy::cast_precision_loss)]
    let length = count as f64 * PITCH_MM;
    let mut features = vec![
        sketch(
            "plate_outline",
            PLATE,
            xy(),
            rect(
                "e",
                -length / 2.0,
                -PLATE_W_MM / 2.0,
                length / 2.0,
                PLATE_W_MM / 2.0,
            ),
        ),
        extrude(
            "plate",
            PLATE,
            "plate_outline",
            PLATE_T_MM,
            Direction::Normal,
            Operation::New,
        ),
    ];

    for (i, &step) in steps.iter().enumerate() {
        features.push(Feature::Hole(Hole {
            id: format!("hole_{}", label(step)),
            intent: INTENT.into(),
            name: None,
            suppressed: false,
            body: Some(PLATE.into()),
            on: face_ref("plate.end"),
            at: HoleAt::Points(vec![HolePoint {
                id: "h".into(),
                at: point(column_x(i, count), HOLE_ROW_Y_MM),
            }]),
            kind: HoleKind::Plain,
            size: None,
            diameter: Some(mm(coupon.peg_mm + 2.0 * step)),
            depth: Some("through".into()),
            roof: None,
            bridge: false,
            fit_correction: None,
        }));
    }

    let slots = steps
        .iter()
        .enumerate()
        .flat_map(|(i, &step)| {
            let (x, half) = (column_x(i, count), coupon.peg_mm / 2.0 + step);
            rect(
                &format!("s{}", label(step)),
                x - half,
                SLOT_ROW_Y_MM - SLOT_L_MM / 2.0,
                x + half,
                SLOT_ROW_Y_MM + SLOT_L_MM / 2.0,
            )
        })
        .collect();
    features.push(sketch("slots", PLATE, face("plate.end"), slots));
    features.push(extrude(
        "slot_cut",
        PLATE,
        "slots",
        PLATE_T_MM + THROUGH_MARGIN_MM,
        Direction::Reverse,
        Operation::Cut,
    ));

    // The labels come last on the plate: every feature after them checks a
    // plate with hundreds of faces.
    for (i, &step) in steps.iter().enumerate() {
        features.push(Feature::Text(Text {
            id: format!("label_{}", label(step)),
            intent: INTENT.into(),
            name: None,
            suppressed: false,
            body: Some(PLATE.into()),
            // The middle of a "0" is a piece of the face of its own.
            on: FaceRef {
                face: "plate.end".into(),
                expect: Some(Expect::All),
            },
            text: label(step),
            style: TextStyle::Engraved,
            at: point(column_x(i, count), LABEL_Y_MM),
            height: mm(LABEL_H_MM),
            depth: mm(LABEL_DEPTH_MM),
            align: None,
            angle: None,
        }));
    }

    let [grip_w, grip_l] = KEY_GRIP_MM;
    let y = -(PLATE_W_MM / 2.0 + GAP_MM + grip_l / 2.0);
    let half_key = coupon.peg_mm / 2.0;
    features.extend(piece(
        PEG,
        circle("g", -GRIP_X_MM, y, PEG_GRIP_D_MM),
        vec![circle("c", -GRIP_X_MM, y, coupon.peg_mm)],
    ));
    features.extend(piece(
        KEY,
        Entity::Rect(RectEntity {
            id: "g".into(),
            rect: Rect {
                centre: point(GRIP_X_MM, y),
                length: mm(grip_w),
                width: mm(grip_l),
                corner_radius: Some(mm(KEY_GRIP_R_MM)),
                angle: None,
            },
        }),
        rect(
            "k",
            GRIP_X_MM - half_key,
            y - KEY_L_MM / 2.0,
            GRIP_X_MM + half_key,
            y + KEY_L_MM / 2.0,
        ),
    ));

    PartGraph {
        schema_version: SCHEMA_VERSION,
        part: PART.into(),
        name: None,
        target: None,
        bodies: vec![PLATE.into(), PEG.into(), KEY.into()],
        orientation: None,
        accepted: Vec::new(),
        bought: None,
        supports: None,
        mirrored: None,
        split: None,
        piece: None,
        aliases: Default::default(),
        features,
    }
}

/// The worker's request for the coupon: its graph with every length
/// resolved, as for any part (architecture, "Worker API").
pub fn request(coupon: &Coupon) -> Result<Value, acw_core::Error> {
    acw_core::rebuild::request(&graph(coupon), &ParameterSet::new().evaluate())
}

#[cfg(test)]
mod tests {
    use acw_rules::fit::COUPON;

    use super::*;

    fn resolved() -> Value {
        request(&COUPON).unwrap()
    }

    fn feature<'a>(request: &'a Value, id: &str) -> &'a Value {
        request["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == id)
            .unwrap()
    }

    #[test]
    fn every_hole_is_the_peg_plus_twice_its_step() {
        let request = resolved();
        for (step, d) in COUPON.steps_mm.iter().zip(COUPON.hole_diameters_mm()) {
            let hole = feature(&request, &format!("hole_{}", label(*step)));
            let got = hole["diameter_mm"].as_f64().unwrap();
            assert!((got - d).abs() < 1e-9, "{step}: {got} against {d}");
            assert_eq!(hole["through"], true);
        }
    }

    #[test]
    fn every_slot_is_the_key_plus_twice_its_step() {
        let request = resolved();
        let slots = feature(&request, "slots");
        for step in COUPON.steps_mm {
            let id = format!("s{}_front", label(*step));
            let line = slots["entities"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["id"] == id.as_str())
                .unwrap();
            let from = line["line"]["from_mm"][0].as_f64().unwrap();
            let to = line["line"]["to_mm"][0].as_f64().unwrap();
            assert!((to - from - (COUPON.peg_mm + 2.0 * step)).abs() < 1e-9);
        }
    }

    #[test]
    fn labels_read_the_step_in_hundredths() {
        let labels: Vec<_> = COUPON.steps_mm.iter().map(|s| label(*s)).collect();
        assert_eq!(labels, ["00", "05", "10", "15", "20", "25", "30", "40"]);
    }

    #[test]
    fn the_peg_and_the_key_are_the_nominal_size() {
        let request = resolved();
        let peg = &feature(&request, "peg_sketch")["entities"][0]["circle"];
        assert_eq!(peg["d_mm"].as_f64(), Some(COUPON.peg_mm));
        let key = feature(&request, "key_sketch");
        let front = &key["entities"][0]["line"];
        let width = front["to_mm"][0].as_f64().unwrap() - front["from_mm"][0].as_f64().unwrap();
        assert!((width - COUPON.peg_mm).abs() < 1e-9);
    }

    #[test]
    fn the_columns_fit_the_plate_and_the_pieces_lie_apart() {
        let request = resolved();
        let outline = feature(&request, "plate_outline");
        let front = &outline["entities"][0]["line"];
        let half = front["to_mm"][0].as_f64().unwrap();
        let last = column_x(COUPON.steps_mm.len() - 1, COUPON.steps_mm.len());
        let widest = COUPON.peg_mm / 2.0 + COUPON.steps_mm.last().unwrap();
        assert!(last + widest < half);
        // The grips lie in front of the plate, side by side.
        let peg = &feature(&request, "peg_grip_outline")["entities"][0]["circle"];
        let key = &feature(&request, "key_sketch")["entities"];
        let side = |i: usize, axis: usize| key[i]["line"]["from_mm"][axis].as_f64().unwrap();
        let key_x = f64::midpoint(side(0, 0), side(1, 0));
        let key_y = f64::midpoint(side(0, 1), side(2, 1));
        let [grip_w, grip_l] = KEY_GRIP_MM;
        let peg_x = peg["centre_mm"][0].as_f64().unwrap();
        assert!(key_x - grip_w / 2.0 - (peg_x + PEG_GRIP_D_MM / 2.0) >= GAP_MM);
        assert!(key_y + grip_l / 2.0 <= -PLATE_W_MM / 2.0 - GAP_MM);
        assert!(
            peg["centre_mm"][1].as_f64().unwrap() + PEG_GRIP_D_MM / 2.0
                <= -PLATE_W_MM / 2.0 - GAP_MM
        );
    }
}
