//! The fit-test coupon as a feature graph (F-501).
//!
//! The calibration wizard prints the coupon of the R0 spike (ACW-16,
//! `spike/fit-coupon/coupon.py`): a plate with a row of round holes and a
//! row of slots, one column per clearance step, each engraved with its
//! step in hundredths of a millimetre per side, and a piece with a peg
//! and a key at the nominal size. The steps and the peg come from the
//! rules engine ([`acw_rules::fit::COUPON`]); the layout here only places
//! them (AD-04). The app builds the coupon like any part: the graph goes
//! through the core's request and the geometry worker's replay, so the
//! holes are exactly the sizes the steps name.
//!
//! Two changes from the spike: the key is as wide as the peg, as it is
//! there (6 mm), and the digits' segments keep a gap between them, since
//! a sketch's loops may not touch.

use acw_core::graph::{
    BasePlane, BasePlaneRef, Chamfer, Circle, CircleEntity, Direction, Entity, Extrude, FaceRef,
    Feature, Hole, HoleAt, HoleKind, HolePoint, Line, LineEntity, NamedEdgeRef, Operation,
    PartGraph, PlaneRef, Point, SCHEMA_VERSION, Sketch,
};
use acw_core::params::ParameterSet;
use acw_rules::fit::Coupon;
use serde_json::Value;

/// The coupon's part id.
pub const PART: &str = "fit_coupon";
/// The plate's body and the peg piece's body.
pub const PLATE: &str = "plate";
pub const PEGS: &str = "pegs";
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
/// How deep the digits go into the plate.
const LABEL_DEPTH_MM: f64 = 0.6;
const PEG_H_MM: f64 = 8.0;
/// The peg piece's base: length, width and thickness.
const BASE_MM: [f64; 3] = [30.0, 14.0, 3.0];
/// The peg and the key stand this far either side of the base's centre.
const PEG_X_MM: f64 = 7.0;
/// Eases insertion; the shank below it is what is tested.
const TIP_CHAMFER_MM: f64 = 0.5;
/// Space between the two pieces on the build plate.
const GAP_MM: f64 = 10.0;
/// A slot is cut this much deeper than the plate, so its floor lies below it.
const THROUGH_MARGIN_MM: f64 = 1.0;

/// A seven-segment digit: width, height, stroke (two 0.4 mm lines) and the
/// gap between segments.
const DIGIT_W_MM: f64 = 4.0;
const DIGIT_H_MM: f64 = 6.0;
const STROKE_MM: f64 = 0.8;
const SEGMENT_GAP_MM: f64 = 0.3;
/// How far each digit's centre lies from its column's centre.
const DIGIT_OFFSET_MM: f64 = DIGIT_W_MM / 2.0 + 0.5;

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

fn sketch(id: &str, body: &str, on: PlaneRef, entities: Vec<Entity>) -> Feature {
    Feature::Sketch(Sketch {
        id: id.into(),
        intent: INTENT.into(),
        name: None,
        suppressed: false,
        body: Some(body.into()),
        on,
        entities,
        constraints: Vec::new(),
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

fn xy() -> PlaneRef {
    PlaneRef::Base(BasePlaneRef {
        plane: BasePlane::Xy,
        offset: None,
    })
}

fn face(name: &str) -> PlaneRef {
    PlaneRef::Face(face_ref(name))
}

fn face_ref(name: &str) -> FaceRef {
    FaceRef {
        face: name.into(),
        expect: None,
    }
}

/// The segments of each digit, as in the R0 coupon.
fn segments(digit: char) -> &'static str {
    match digit {
        '0' => "abcdef",
        '1' => "bc",
        '2' => "abdeg",
        '3' => "abcdg",
        '4' => "bcfg",
        '5' => "acdfg",
        '6' => "acdefg",
        '7' => "abc",
        '8' => "abcdefg",
        _ => "abcdfg",
    }
}

/// One segment's rectangle, from the digit's centre: the four upright
/// segments run the full half height, and the three across fit between
/// them with a gap, so no two touch.
fn segment(name: char) -> [f64; 4] {
    let (w, h, s, g) = (
        DIGIT_W_MM / 2.0,
        DIGIT_H_MM / 2.0,
        STROKE_MM,
        SEGMENT_GAP_MM,
    );
    let across = w - s - g;
    match name {
        'a' => [-across, h - s, across, h],
        'b' => [w - s, g / 2.0, w, h],
        'c' => [w - s, -h, w, -g / 2.0],
        'd' => [-across, -h, across, -h + s],
        'e' => [-w, -h, -w + s, -g / 2.0],
        'f' => [-w, g / 2.0, -w + s, h],
        _ => [-across, -s / 2.0, across, s / 2.0],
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

/// The coupon's feature graph: the plate with its holes, slots and labels,
/// and the peg piece in front of it.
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

    // The digits come last on the plate: every feature after them checks
    // a plate with hundreds of faces.
    let mut digits = Vec::new();
    for (i, &step) in steps.iter().enumerate() {
        let x = column_x(i, count);
        for (j, digit) in label(step).chars().enumerate() {
            let centre = if j == 0 {
                x - DIGIT_OFFSET_MM
            } else {
                x + DIGIT_OFFSET_MM
            };
            for name in segments(digit).chars() {
                let [x0, y0, x1, y1] = segment(name);
                digits.extend(rect(
                    &format!("l{i}_{j}{name}"),
                    centre + x0,
                    LABEL_Y_MM + y0,
                    centre + x1,
                    LABEL_Y_MM + y1,
                ));
            }
        }
    }
    features.push(sketch("labels", PLATE, face("plate.end"), digits));
    features.push(extrude(
        "label_cut",
        PLATE,
        "labels",
        LABEL_DEPTH_MM,
        Direction::Reverse,
        Operation::Cut,
    ));

    let [base_l, base_w, base_t] = BASE_MM;
    let y = -(PLATE_W_MM / 2.0 + GAP_MM + base_w / 2.0);
    let half_key = coupon.peg_mm / 2.0;
    features.extend([
        sketch(
            "base_outline",
            PEGS,
            xy(),
            rect(
                "b",
                -base_l / 2.0,
                y - base_w / 2.0,
                base_l / 2.0,
                y + base_w / 2.0,
            ),
        ),
        extrude(
            "base",
            PEGS,
            "base_outline",
            base_t,
            Direction::Normal,
            Operation::New,
        ),
        sketch(
            "peg_sketch",
            PEGS,
            face("base.end"),
            vec![circle("c", -PEG_X_MM, y, coupon.peg_mm)],
        ),
        extrude(
            "peg",
            PEGS,
            "peg_sketch",
            PEG_H_MM,
            Direction::Normal,
            Operation::Add,
        ),
        sketch(
            "key_sketch",
            PEGS,
            face("base.end"),
            rect(
                "k",
                PEG_X_MM - half_key,
                y - KEY_L_MM / 2.0,
                PEG_X_MM + half_key,
                y + KEY_L_MM / 2.0,
            ),
        ),
        extrude(
            "key",
            PEGS,
            "key_sketch",
            PEG_H_MM,
            Direction::Normal,
            Operation::Add,
        ),
    ]);
    let tip = |id: &str, top: &str, side: &str| NamedEdgeRef {
        id: id.into(),
        edge: [top.into(), side.into()],
        expect: None,
    };
    features.push(Feature::Chamfer(Chamfer {
        id: "tips".into(),
        intent: INTENT.into(),
        name: None,
        suppressed: false,
        body: Some(PEGS.into()),
        edges: vec![
            tip("peg", "peg.end", "peg.side[c]"),
            tip("key_front", "key.end", "key.side[k_front]"),
            tip("key_right", "key.end", "key.side[k_right]"),
            tip("key_back", "key.end", "key.side[k_back]"),
            tip("key_left", "key.end", "key.side[k_left]"),
        ],
        distance: mm(TIP_CHAMFER_MM),
        distance2: None,
    }));

    PartGraph {
        schema_version: SCHEMA_VERSION,
        part: PART.into(),
        name: None,
        target: None,
        bodies: vec![PLATE.into(), PEGS.into()],
        orientation: None,
        accepted: Vec::new(),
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
    fn no_two_segments_of_a_digit_touch() {
        for digit in "0123456789".chars() {
            let rects: Vec<_> = segments(digit).chars().map(segment).collect();
            for (i, a) in rects.iter().enumerate() {
                for b in &rects[i + 1..] {
                    let apart = a[2] < b[0] || b[2] < a[0] || a[3] < b[1] || b[3] < a[1];
                    assert!(apart, "{digit}: {a:?} touches {b:?}");
                }
            }
        }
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
        assert!(last + widest < half && last + DIGIT_OFFSET_MM + DIGIT_W_MM / 2.0 < half);
        let base = &feature(&request, "base_outline")["entities"][0]["line"];
        assert!(base["from_mm"][1].as_f64().unwrap() + BASE_MM[1] < -PLATE_W_MM / 2.0);
    }
}
