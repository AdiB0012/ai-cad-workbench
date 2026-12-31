//! Joints planned on cuts of straight pieces, whose material the tests know
//! without the kernel. The kernel's own answers are in
//! `crates/acw-app/tests/joint_halves.rs`.

use super::super::hang::Lay as Lying;
use super::super::section::{Outline, Section};
use super::*;
use acw_checks::Limits;
use acw_rules::fit::{Calibration, FitClass, FitTable};
use acw_rules::standard;

/// Two lines of a 0.4 mm nozzle, which PLA's walls need.
const WALL_MM: f64 = 0.84;

/// Two pieces with the same section, `deep` mm long on each side of the
/// cut. `walls` close the pieces off at that distance behind the cut.
struct Pieces {
    cut: Cut,
    strip: Option<Strip>,
    lug: LugSize,
    wall_mm: f64,
    deep: [f64; 2],
    walls: [Option<f64>; 2],
    /// They lie flat on the plate, `v` up.
    lays: [Lying; 2],
}

/// A piece that prints on a P1S in PLA as it stands, with `up` along its own
/// first and second axis and out of its face, from 0 to `top` high.
fn lying(up: [f64; 3], top: f64) -> Lying {
    Lying {
        up,
        plate_mm: 0.0,
        top_mm: top,
        limits: Limits {
            overhang_max_deg: 45.0,
            max_ledge_mm: 0.8,
            max_rim_mm: 0.4,
            min_gap_mm: 0.32,
            hole_max_d_mm: 6.35,
            bridge_max_span_mm: 10.0,
            corner_max_turn_deg: 45.0,
            load: None,
            wall_max_lean_deg: 45.0,
            min_wall_mm: Ok(WALL_MM),
            smallest_feature_mm: 0.4,
            text_detail_mm: 0.6,
            tooth_module_mm: 1.0,
        },
        table: FitTable {
            printer: "bambu-lab-p1s".into(),
            material: "pla".into(),
            calibration: Calibration::Uncalibrated,
            press_mm: 0.1,
            sliding_mm: 0.2,
            loose_mm: 0.4,
            hole_shrink_mm: 0.0,
            hole_shrink_even_mm: 0.0,
            not_measured: Default::default(),
        },
        fit: FitClass::Sliding,
    }
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<P> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

impl Pieces {
    fn new(loops: Vec<Vec<P>>) -> Self {
        let top = loops.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
        let face = |side: f64| Outline {
            origin: [0.0; 3],
            x: [0.0, 1.0, 0.0],
            y: [0.0, 0.0, side],
            normal: [side, 0.0, 0.0],
            section: Section {
                loops: loops
                    .iter()
                    .map(|line| line.iter().map(|[u, v]| [*u, v * side]).collect())
                    .collect(),
            },
            body: "main".into(),
            bbox: [[0.0; 3]; 2],
        };
        let cut = Cut::new(&face(1.0), &face(-1.0));
        assert!(cut.in_place);
        let strip = cut.strip();
        Self {
            cut,
            strip,
            lug: kind::lug("M3", standard::builtin().unwrap(), WALL_MM).unwrap(),
            wall_mm: WALL_MM,
            deep: [60.0; 2],
            walls: [None; 2],
            // The second piece's own frame hangs upside down.
            lays: [lying([0.0, 1.0, 0.0], top), lying([0.0, -1.0, 0.0], top)],
        }
    }

    fn plate(length: f64, thickness: f64) -> Self {
        Self::new(vec![rect(0.0, 0.0, length, thickness)])
    }

    /// A box with walls 2.4 mm thick, open where it is cut.
    fn tube() -> Self {
        Self::new(vec![rect(0.0, 0.0, 90.0, 60.0), rect(2.4, 2.4, 87.6, 57.6)])
    }

    fn solid(&self, probe: &Probe) -> bool {
        let (section, away, deep, wall) = match probe.piece {
            Piece::First => (&self.cut.a, -probe.out, self.deep[0], self.walls[0]),
            Piece::Second => (&self.cut.b, probe.out, self.deep[1], self.walls[1]),
        };
        if probe.onward {
            return away < deep && (section.inside(probe.at) || wall.is_some());
        }
        let closed = wall.is_some_and(|w| away > w);
        away > 0.0 && away < deep && (closed || section.inside(probe.at))
    }

    fn with(&self, kind: Kind, count: Option<usize>, flip: bool) -> Result<Joint, WhyNot> {
        let ask = Ask {
            cut: &self.cut,
            strip: self.strip.as_ref(),
            gap_mm: 0.2,
            wall_mm: self.wall_mm,
            lug: &self.lug,
            count,
            flip,
            lays: [&self.lays[0], &self.lays[1]],
        };
        let mut settled = Err(WhyNot::NoRoom);
        for draft in drafts(kind, &ask)? {
            let answers: Vec<bool> = draft.probes().map(|p| self.solid(p)).collect();
            settled = draft.settle(&answers);
            if settled.is_ok() {
                break;
            }
        }
        settled
    }

    fn joint(&self, kind: Kind) -> Result<Joint, WhyNot> {
        self.with(kind, None, false)
    }
}

fn places(joint: &Joint, suffix: &str) -> Vec<Place> {
    let made = joint.features.iter().find(|f| f.suffix == suffix).unwrap();
    match &made.what {
        What::Split { places, .. } | What::PinHoles { places, .. } | What::Holes { places, .. } => {
            places.clone()
        }
        What::Dovetail { .. } => panic!("{suffix} is a dovetail"),
    }
}

fn near(a: P, b: P) -> bool {
    len(sub(a, b)) < 1e-6
}

#[test]
fn a_plate_takes_every_joint_made_for_its_thickness() {
    let fitting = |thickness: f64| -> Vec<&str> {
        let plate = Pieces::plate(120.0, thickness);
        Kind::ALL
            .into_iter()
            .filter(|k| plate.joint(*k).is_ok())
            .map(Kind::name)
            .collect()
    };
    assert_eq!(
        fitting(2.0),
        ["screw_flange", "glue_tabs", "finger", "puzzle"]
    );
    assert_eq!(
        fitting(6.0),
        [
            "screw_flange",
            "pins",
            "glue_tabs",
            "lap",
            "scarf",
            "finger",
            "puzzle",
            "bow_tie",
            "dovetail",
            "tongue_groove"
        ]
    );
    assert_eq!(
        fitting(20.0),
        [
            "screw_flange",
            "pins",
            "glue_tabs",
            "bow_tie",
            "dovetail",
            "slide_catch",
            "v_guide",
            "tongue_groove"
        ]
    );
}

#[test]
fn a_joint_that_does_not_fit_says_why() {
    let thin = Pieces::plate(120.0, 2.0);
    assert_eq!(
        thin.joint(Kind::Lap),
        Err(WhyNot::TooThin { needs_mm: 3.0 })
    );
    let thick = Pieces::plate(120.0, 20.0);
    assert_eq!(
        thick.joint(Kind::Finger),
        Err(WhyNot::TooThick { most_mm: 12.0 })
    );
    assert_eq!(Pieces::tube().joint(Kind::Finger), Err(WhyNot::NotAStrip));
    let short = Pieces::plate(12.0, 6.0);
    assert_eq!(short.joint(Kind::Dovetail), Err(WhyNot::NoRoom));
    // A second piece 10 mm deep holds no lap 15 mm long.
    let mut shallow = Pieces::plate(120.0, 6.0);
    shallow.deep[1] = 10.0;
    assert_eq!(shallow.joint(Kind::Lap), Err(WhyNot::NoDepth));
    assert!(shallow.joint(Kind::Pins).is_ok());
    // More pins than there is room for.
    assert_eq!(
        Pieces::plate(30.0, 6.0).with(Kind::Pins, Some(8), false),
        Err(WhyNot::NoRoom)
    );
}

#[test]
fn the_screws_of_a_flange_go_in_from_the_open_side() {
    let mut tube = Pieces::tube();
    let heads = |joint: &Joint| {
        joint
            .features
            .iter()
            .find(|f| f.suffix == "head_lugs")
            .map(|f| f.piece)
    };
    assert_eq!(
        heads(&tube.joint(Kind::ScrewFlange).unwrap()),
        Some(Piece::First)
    );
    // The cones stand beside the heads, and count for the piece they are on.
    let joint = tube.joint(Kind::ScrewFlange).unwrap();
    assert_eq!((joint.adds_mm, joint.adds_b_mm), (2.0, 0.0));
    // A bulkhead behind the first piece's cut keeps the screwdriver out of
    // it, however thin and far it is, and so the heads go to the second.
    for wall in [20.0, 59.6] {
        tube.walls[0] = Some(wall);
        let joint = tube.joint(Kind::ScrewFlange).unwrap();
        assert_eq!(heads(&joint), Some(Piece::Second));
        assert_eq!((joint.adds_mm, joint.adds_b_mm), (0.0, 2.0));
    }
    tube.walls[1] = Some(30.0);
    assert_eq!(tube.joint(Kind::ScrewFlange), Err(WhyNot::NoAccess));
}

/// A leg or a rib on a plate makes no thick strip of it: the walls of an L
/// and a T are as thick as they are.
#[test]
fn a_cut_with_a_leg_is_no_strip() {
    let ell = vec![
        [0.0, 0.0],
        [60.0, 0.0],
        [60.0, 6.0],
        [6.0, 6.0],
        [6.0, 60.0],
        [0.0, 60.0],
    ];
    let tee = vec![
        [0.0, 0.0],
        [80.0, 0.0],
        [80.0, 6.0],
        [43.0, 6.0],
        [43.0, 40.0],
        [37.0, 40.0],
        [37.0, 6.0],
        [0.0, 6.0],
    ];
    for section in [ell, tee] {
        let pieces = Pieces::new(vec![section]);
        assert!(pieces.strip.is_none());
        let thickness = pieces.cut.thickness(None);
        assert!((thickness - 6.0).abs() < 1e-9, "{thickness}");
        let fitting: Vec<&str> = Kind::ALL
            .into_iter()
            .filter(|k| pieces.joint(*k).is_ok())
            .map(Kind::name)
            .collect();
        assert_eq!(fitting, ["screw_flange", "pins", "glue_tabs"]);
    }
}

/// A round wall's outline is a chain of short lines, a hair thinner than the
/// wall: one that just fits still does.
#[test]
fn a_round_wall_as_thin_as_a_pin_takes_still_takes_it() {
    let circle = |r: f64| -> Vec<P> {
        (0..64)
            .map(|i| (f64::from(i) * std::f64::consts::TAU / 64.0).sin_cos())
            .map(|(sin, cos)| [r * cos, r * sin])
            .collect()
    };
    let pipe = Pieces::new(vec![circle(30.0), circle(25.0)]);
    let thickness = pipe.cut.thickness(None);
    assert!(thickness < 5.0 && thickness > 4.98, "{thickness}");
    assert!(pipe.joint(Kind::Pins).is_ok());
}

#[test]
fn lugs_and_tabs_hide_inside_a_shell_and_stand_on_top_of_a_plate() {
    let tube = Pieces::tube();
    for (kind, suffix) in [(Kind::ScrewFlange, "head_lugs"), (Kind::GlueTabs, "tabs")] {
        let joint = tube.joint(kind).unwrap();
        assert!(joint.count >= 4, "{kind:?}: {}", joint.count);
        for place in places(&joint, suffix) {
            // Pointing to the middle of the box.
            let middle = sub([45.0, 30.0], place.at);
            assert!(dot(middle, place.toward) > 0.0, "{place:?}");
        }
        let plate = Pieces::plate(150.0, 3.0);
        for (flip, up) in [(false, 1.0), (true, -1.0)] {
            let joint = plate.with(kind, None, flip).unwrap();
            assert_eq!(joint.count, 3);
            for place in places(&joint, suffix) {
                assert!(near(place.toward, [0.0, up]), "{place:?}");
                // Its root lies half the wall deep.
                let surface = if flip { 0.0 } else { 3.0 };
                assert!((place.at[1] - (surface - up * 1.5)).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn a_flanges_screws_and_cones_lie_in_its_lugs() {
    let joint = Pieces::plate(150.0, 3.0).joint(Kind::ScrewFlange).unwrap();
    let size = joint.lug.clone().unwrap();
    let (lugs, screws, cones) = (
        places(&joint, "head_lugs"),
        places(&joint, "screw_holes"),
        places(&joint, "cones"),
    );
    assert_eq!(places(&joint, "inserts"), screws);
    assert_eq!(places(&joint, "cone_holes"), cones);
    for ((lug, screw), cone) in lugs.iter().zip(&screws).zip(&cones) {
        for place in [screw, cone] {
            let from = sub(place.at, lug.at);
            let (out, run) = (dot(from, lug.toward), dot(from, left(lug.toward)));
            assert!(out > 1.5 && out < 1.5 + size.reach_mm, "{out}");
            assert!(run.abs() < size.length_mm / 2.0, "{run}");
        }
        assert!(len(sub(screw.at, cone.at)) > 5.0);
    }
}

#[test]
fn a_row_moves_off_a_place_that_does_not_hold() {
    let plate = Pieces::plate(200.0, 6.0);
    let ask = Ask {
        cut: &plate.cut,
        strip: plate.strip.as_ref(),
        gap_mm: 0.2,
        wall_mm: WALL_MM,
        lug: &plate.lug,
        count: Some(2),
        flip: false,
        lays: [&plate.lays[0], &plate.lays[1]],
    };
    let draft = &drafts(Kind::Dovetail, &ask).unwrap()[0];
    let middles = |inside: &dyn Fn(&Probe) -> bool| -> Vec<f64> {
        let answers: Vec<bool> = draft.probes().map(inside).collect();
        let joint = draft.settle(&answers).unwrap();
        joint
            .features
            .iter()
            .filter(|f| f.piece == Piece::First)
            .map(|f| match &f.what {
                What::Dovetail { from, to, .. } => {
                    assert!((from[0] - to[0]).abs() < 1e-9);
                    from[0]
                }
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(middles(&|p| plate.solid(p)), [50.0, 150.0]);
    // A hole through the second piece round x = 50.
    let moved =
        middles(&|p| plate.solid(p) && !(p.piece == Piece::Second && (p.at[0] - 50.0).abs() < 4.0));
    assert!((moved[0] - 50.0).abs() > 4.0 && (moved[0] - 50.0).abs() < 20.0);
    assert_eq!(moved[1], 150.0);
}

#[test]
fn fingers_leave_a_gap_at_both_ends_and_follow_a_wing() {
    let joint = Pieces::plate(90.0, 6.0).joint(Kind::Finger).unwrap();
    assert_eq!(joint.count, 7);
    let xs: Vec<f64> = places(&joint, "plug").iter().map(|p| p.at[0]).collect();
    assert!((xs[0] - 9.0).abs() < 1e-9 && (xs[6] - 81.0).abs() < 1e-9);
    // A lens 90 mm long and 8 mm thick, bent up in its middle.
    let edge = |x: f64, side: f64| {
        let t = 1.0 - ((x - 45.0) / 45.0).powi(2);
        [x, 6.0 * t + side * 4.0 * t]
    };
    let below = (0..45).map(|i| edge(2.0 * f64::from(i), -1.0));
    let above = (0..45).map(|i| edge(90.0 - 2.0 * f64::from(i), 1.0));
    let wing = Pieces::new(vec![below.chain(above).collect()]);
    let joint = wing.joint(Kind::Finger).unwrap();
    for place in places(&joint, "plug") {
        assert!(wing.cut.margin(place.at) > 0.9, "{place:?}");
    }
    assert!(wing.joint(Kind::Pins).is_ok());
    assert_eq!(wing.joint(Kind::Scarf), Err(WhyNot::NotAStrip));
}

#[test]
fn a_sliding_joints_ridge_meets_the_plate_beside_its_tail_at_the_open_side() {
    let plate = Pieces::plate(120.0, 20.0);
    for (flip, open, inward) in [(false, 0.0, 1.0), (true, 20.0, -1.0)] {
        let joint = plate.with(Kind::SlideCatch, None, flip).unwrap();
        let What::Dovetail { from, to, .. } = &joint.features[0].what else {
            panic!("{:?}", joint.features[0]);
        };
        assert_eq!(from[1], open);
        assert!((to[1] - (open + inward * 17.5)).abs() < 1e-9);
        let ridge = &places(&joint, "ridges")[0];
        assert_eq!(places(&joint, "grooves")[0], *ridge);
        assert!((ridge.at[1] - (open + 3.0 * inward)).abs() < 1e-9);
        // Clear of the tail, which is 30.9 mm wide at its top.
        assert!(ridge.at[0] - kind::CATCH_LENGTH_MM / 2.0 > from[0] + 30.9 / 2.0);
    }
}

#[test]
fn bow_tie_keys_go_in_from_the_top() {
    let plate = Pieces::plate(120.0, 6.0);
    let joint = plate.joint(Kind::BowTie).unwrap();
    let slots: Vec<_> = joint
        .features
        .iter()
        .map(|f| match &f.what {
            What::Dovetail { end, from, to, .. } => (f.piece, *end, *from, *to),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(slots.len(), 2 * joint.count);
    for (_, end, from, to) in &slots {
        assert_eq!(*end, DovetailEnd::Slot);
        assert_eq!((from[1], to[1]), (6.0, 3.0));
    }
    let Some(Loose::Key(key)) = joint.loose else {
        panic!("{:?}", joint.loose)
    };
    assert_eq!(key.thickness_mm, 3.0);
}

/// A pin of its own goes half its length into each piece, so neither gets
/// longer, and each needs the depth of its hole and a floor under it.
#[test]
fn a_pin_joint_has_a_hole_in_each_piece_and_a_loose_pin() {
    let joint = Pieces::plate(120.0, 9.0).joint(Kind::Pins).unwrap();
    let [first, second] = &joint.features[..] else {
        panic!("{:?}", joint.features)
    };
    assert_eq!((first.piece, second.piece), (Piece::First, Piece::Second));
    let hole = |made: &Made| match &made.what {
        What::PinHoles {
            held,
            diameter,
            length,
            ..
        } => (*held, *diameter, *length),
        other => panic!("{other:?}"),
    };
    // The first piece holds the pin; the second goes on at the joint's fit.
    assert_eq!(hole(first), (true, 3.0, 6.0));
    assert_eq!(hole(second), (false, 3.0, 6.0));
    assert_eq!(places(&joint, "holes_a"), places(&joint, "holes_b"));
    assert_eq!((joint.adds_mm, joint.adds_b_mm), (0.0, 0.0));
    let Some(Loose::Pin(pin)) = joint.loose else {
        panic!("{:?}", joint.loose)
    };
    assert_eq!((pin.diameter_mm, pin.length_mm), (3.0, 12.0));
    for piece in 0..2 {
        let mut shallow = Pieces::plate(120.0, 9.0);
        shallow.deep[piece] = 7.0;
        assert_eq!(shallow.joint(Kind::Pins), Err(WhyNot::NoDepth), "{piece}");
    }
}

/// F-504: from a 0.8 mm nozzle two lines are 1.64 mm, beside the bevel at the
/// mouth of a pin's hole and across the pin.
#[test]
fn a_wide_nozzle_takes_a_thicker_pin_in_a_thicker_cut() {
    let from_wide = |thickness| {
        let mut plate = Pieces::plate(120.0, thickness);
        plate.wall_mm = 1.64;
        plate.joint(Kind::Pins)
    };
    assert_eq!(from_wide(5.0), Err(WhyNot::TooThin { needs_mm: 7.1 }));
    let Some(Loose::Pin(pin)) = from_wide(7.1).unwrap().loose else {
        panic!("no loose pin")
    };
    assert_eq!(pin.diameter_mm, 2.5);
}

#[test]
fn the_same_cut_gives_the_same_joint() {
    let tube = Pieces::tube();
    for kind in Kind::ALL {
        assert_eq!(tube.joint(kind), tube.joint(kind));
    }
}

#[test]
fn a_place_with_an_end_that_leans_counts_once() {
    // One place holds, with an end that leans and as it is drawn, and no
    // screwdriver reaches the other one.
    let probe = |solid, need| Probe {
        piece: Piece::First,
        at: [0.0, 0.0],
        out: 0.0,
        onward: false,
        solid,
        need,
    };
    let spot = |x: f64, need| Spot::plain([x, 0.0], [0.0, 1.0], vec![probe(true, need)]);
    let leaning = Spot {
        sloped: [Some(RunEnd::Start), Some(RunEnd::End)],
        grows: 8.5,
        ..spot(0.0, Need::Room)
    };
    let draft = Draft {
        kind: Kind::Pins,
        spots: vec![leaning, spot(0.0, Need::Room), spot(40.0, Need::Access)],
        pick: Pick::Spread,
        want: 2,
        least: 2,
        apart: 20.0,
        lay: Lay::Pins { diameter: 3.0 },
    };
    assert_eq!(draft.settle(&[true, true, false]), Err(WhyNot::NoAccess));
    // With both, the reason is the room between them.
    let near = Draft {
        apart: 80.0,
        ..draft
    };
    assert_eq!(near.settle(&[true, true, true]), Err(WhyNot::NoRoom));
}
