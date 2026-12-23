use super::kind::{self, Glue, Kind};
use super::*;
use crate::fit::Calibration;
use crate::standard;

/// The P1S default for PLA: press 0.10, sliding 0.20, loose 0.40 mm.
fn pla() -> FitTable {
    FitTable {
        printer: "bambu-lab-p1s".into(),
        material: "pla".into(),
        calibration: Calibration::Uncalibrated,
        press_mm: 0.10,
        sliding_mm: 0.20,
        loose_mm: 0.40,
        hole_shrink_mm: 0.186,
    }
}

fn layout(width: Option<f64>, depth: Option<f64>, wall: Option<f64>) -> Layout {
    Layout {
        width_mm: width,
        depth_mm: depth,
        wall_mm: wall,
    }
}

fn plug(shape: Shape, l: Layout) -> SplitSize {
    split(shape, End::Plug, l, FitClass::Sliding, Some(&pla())).unwrap()
}

fn socket(shape: Shape, l: Layout) -> SplitSize {
    split(shape, End::Socket, l, FitClass::Sliding, Some(&pla())).unwrap()
}

fn places(size: &SplitSize) -> Vec<[f64; 2]> {
    size.outline.iter().map(|c| c.at_mm).collect()
}

fn corners(size: &SplitSize) -> Vec<Option<&str>> {
    size.outline.iter().map(|c| c.role.as_deref()).collect()
}

#[test]
fn a_tongue_is_the_layout_and_its_groove_grows_by_the_fit() {
    let l = layout(Some(4.0), Some(5.0), None);
    let p = split(Shape::Tongue, End::Plug, l, FitClass::Sliding, None).unwrap();
    assert_eq!(
        places(&p),
        [[-2.0, 0.0], [2.0, 0.0], [2.0, 5.0], [-2.0, 5.0]]
    );
    assert_eq!(
        corners(&p),
        [None, Some("side[front]"), Some("top"), Some("side[back]")]
    );
    assert_eq!((p.extend_mm, p.trim), (0.0, false));
    assert!(p.uses.is_empty());
    let s = socket(Shape::Tongue, l);
    assert_eq!(
        places(&s),
        [[-2.2, 0.0], [2.2, 0.0], [2.2, 5.2], [-2.2, 5.2]]
    );
    assert_eq!(corners(&s)[2], Some("floor"));
    assert_eq!((s.width_mm, s.depth_mm, s.extend_mm), (4.4, 5.2, 0.2));
    assert_eq!(s.uses, [FitValue::Sliding]);
}

#[test]
fn a_shape_through_the_cut_is_trimmed_and_its_socket_runs_out() {
    for shape in [
        Shape::V,
        Shape::Lap,
        Shape::Scarf,
        Shape::Finger,
        Shape::Puzzle,
    ] {
        let depth = shape.takes().depth.then_some(6.0);
        let l = layout(Some(6.0), depth, None);
        let (p, s) = (plug(shape, l), socket(shape, l));
        assert!(p.trim && !s.trim, "{shape:?}");
        assert_eq!((p.extend_mm, s.extend_mm), (PAST_MM, PAST_MM), "{shape:?}");
    }
}

#[test]
fn a_v_keeps_the_fit_from_its_groove_on_the_flanks_and_the_floor() {
    let l = layout(Some(6.0), None, None);
    let p = plug(Shape::V, l);
    // 45 degree flanks up to a tip 0.8 mm wide: 2.6 mm high.
    assert_eq!(
        places(&p),
        [[-3.0, 0.0], [3.0, 0.0], [0.4, 2.6], [-0.4, 2.6]]
    );
    let s = socket(Shape::V, l);
    assert_eq!(s.depth_mm, 2.8);
    // The flank of the plug lies 0.2 mm from the groove's.
    let [a, _] = s.outline[1].at_mm;
    assert!(((a - 3.0) / 2f64.sqrt() - 0.2).abs() < 1e-3);
    let err = split(
        Shape::V,
        End::Plug,
        layout(Some(0.8), None, None),
        FitClass::Sliding,
        None,
    )
    .unwrap_err();
    assert!(err.to_string().contains("tip"), "{err}");
}

#[test]
fn a_lap_shares_the_thickness_and_leaves_a_gap_for_the_glue() {
    // A cut 4 mm thick, 12 mm of overlap: the plug fills the half on the
    // side it points to, the socket takes that half away and 0.2 mm more.
    let l = layout(Some(4.0), Some(12.0), None);
    let p = plug(Shape::Lap, l);
    assert_eq!(
        places(&p),
        [[0.0, 0.0], [3.0, 0.0], [3.0, 12.0], [0.0, 12.0]]
    );
    let s = socket(Shape::Lap, l);
    assert_eq!(
        places(&s),
        [[-0.2, 0.0], [3.0, 0.0], [3.0, 12.2], [-0.2, 12.2]]
    );
}

#[test]
fn a_scarf_rises_at_fifteen_degrees_between_blunt_tips() {
    let l = layout(Some(4.0), None, None);
    let p = plug(Shape::Scarf, l);
    // 2 mm of slope at 15 degrees: 7.464 mm long.
    assert_eq!(p.depth_mm, 7.464);
    let at = places(&p);
    assert_eq!((at[0], at[3]), ([-1.0, 0.0], [1.0, 7.464]));
    let s = socket(Shape::Scarf, l);
    // The socket's flank lies 0.2 mm square to the plug's.
    let shift = -1.0 - s.outline[0].at_mm[0];
    assert!((shift * SCARF_DEG.to_radians().cos() - 0.2).abs() < 1e-3);
    // The other piece keeps a tip of about 0.8 mm.
    assert!(2.0 + s.outline[0].at_mm[0] > 0.79);
    assert!(scarf_length(2.0).is_err());
}

#[test]
fn a_puzzle_head_locks_and_its_socket_keeps_the_fit_all_round() {
    let l = layout(Some(5.0), None, None);
    let p = plug(Shape::Puzzle, l);
    let r = puzzle_radius(5.0);
    // The neck, between the hollows, is what the call gives.
    let hollow = p.outline[1].at_mm[0];
    assert!((2.0 * (hollow - r) - 5.0).abs() < 2e-3);
    let (head, foot) = puzzle_widths(5.0);
    assert!(head > 7.8 && head < 7.9 && foot > 12.8 && foot < 12.9);
    assert!((p.depth_mm - puzzle_height(5.0)).abs() < 1e-3);
    // Every corner of the head's arc lies the fit further out.
    let s = socket(Shape::Puzzle, l);
    let centre = [0.0, p.depth_mm - r];
    let far = |c: &Corner| (c.at_mm[0] - centre[0]).hypot(c.at_mm[1] - centre[1]);
    let of = |size: &SplitSize, role: &str| {
        size.outline
            .iter()
            .find(|c| c.role.as_deref() == Some(role))
            .cloned()
            .unwrap()
    };
    assert!((far(&of(&p, "top")) - r).abs() < 2e-3);
    assert!((far(&of(&s, "floor")) - r - 0.2).abs() < 2e-3);
    assert_eq!(
        corners(&s),
        [
            None,
            Some("chamfer"),
            Some("side[front]"),
            Some("floor"),
            Some("side[back]"),
            Some("chamfer")
        ]
    );
}

#[test]
fn every_role_an_outline_gives_is_one_the_shape_names() {
    for shape in [
        Shape::Tongue,
        Shape::V,
        Shape::Lap,
        Shape::Scarf,
        Shape::Finger,
        Shape::Puzzle,
        Shape::Catch,
        Shape::Tab,
        Shape::Lug,
    ] {
        let takes = shape.takes();
        let l = layout(
            takes.width.then_some(6.0),
            takes.depth.then_some(6.0),
            takes.wall.then_some(1.0),
        );
        for end in [End::Plug, End::Socket] {
            if end == End::Socket && !shape.has_socket() {
                continue;
            }
            let size = split(shape, end, l, FitClass::Sliding, Some(&pla())).unwrap();
            let mut given: Vec<&str> = roles_of(&size);
            given.extend(["start", "end"]);
            if size.trim {
                given.push("outer");
            }
            given.sort_unstable();
            given.dedup();
            let mut named = super::roles(shape, end).to_vec();
            named.sort_unstable();
            assert_eq!(given, named, "{shape:?} {end:?}");
        }
    }
}

fn roles_of(size: &SplitSize) -> Vec<&str> {
    size.outline
        .iter()
        .filter_map(|c| c.role.as_deref())
        .collect()
}

#[test]
fn a_catch_stands_above_the_play_of_a_dovetail() {
    // 0.2 mm on flanks at 60 degrees lets the pieces part by 0.4 mm; the
    // ridge holds with 0.1 mm more.
    let p = plug(Shape::Catch, Layout::default());
    assert_eq!(p.depth_mm, 0.5);
    assert_eq!(p.uses, [FitValue::Sliding]);
    let s = socket(Shape::Catch, Layout::default());
    assert_eq!(s.depth_mm, 0.7);
    // The flanks, at 45 degrees, lie 0.2 mm from the groove's.
    let [a, _] = p.outline[1].at_mm;
    let [b, _] = s.outline[1].at_mm;
    assert!(((b - a) / 2f64.sqrt() - 0.2).abs() < 1e-3);
    assert!(
        split(
            Shape::Catch,
            End::Plug,
            Layout::default(),
            FitClass::Loose,
            None
        )
        .is_err()
    );
}

#[test]
fn a_tab_keeps_the_fit_from_the_other_wall_and_a_lug_takes_none() {
    let l = layout(Some(2.0), Some(10.0), Some(1.0));
    let tab = plug(Shape::Tab, l);
    assert_eq!(tab.gap_mm, Some(0.2));
    assert_eq!(
        places(&tab),
        [
            [0.0, -10.0],
            [0.0, 0.0],
            [1.2, 0.0],
            [1.2, 10.0],
            [3.2, 10.0],
            [3.2, -10.0]
        ]
    );
    let lug = split(
        Shape::Lug,
        End::Plug,
        layout(Some(12.0), Some(4.5), Some(1.0)),
        FitClass::Sliding,
        None,
    )
    .unwrap();
    assert_eq!(
        places(&lug),
        [[0.0, -4.5], [0.0, 0.0], [13.0, 0.0], [13.0, -4.5]]
    );
    for shape in [Shape::Tab, Shape::Lug] {
        let err = split(shape, End::Socket, l, FitClass::Sliding, Some(&pla())).unwrap_err();
        assert!(err.to_string().contains("no socket"), "{err}");
    }
}

#[test]
fn a_layout_gives_the_numbers_its_shape_takes_and_no_others() {
    let bad = [
        (
            Shape::Tongue,
            layout(Some(4.0), None, None),
            "needs a depth",
        ),
        (
            Shape::Lug,
            layout(Some(4.0), Some(2.0), None),
            "needs a wall",
        ),
        (
            Shape::Scarf,
            layout(Some(4.0), Some(9.0), None),
            "takes no depth",
        ),
        (
            Shape::Finger,
            layout(Some(-4.0), Some(9.0), None),
            "above zero",
        ),
    ];
    for (shape, l, why) in bad {
        let err = split(shape, End::Plug, l, FitClass::Sliding, None).unwrap_err();
        assert!(err.to_string().contains(why), "{err}");
    }
    let err = split(
        Shape::Tongue,
        End::Socket,
        layout(Some(4.0), Some(4.0), None),
        FitClass::Sliding,
        None,
    )
    .unwrap_err();
    assert!(matches!(err, Error::NoFitTable { .. }));
}

#[test]
fn every_kind_says_what_it_is_good_for() {
    for kind in Kind::ALL {
        let facts = kind.facts();
        assert!((1..=3).contains(&facts.strength), "{kind:?}");
        // What needs glue does not come apart, and the other way round.
        assert_eq!(facts.comes_apart, facts.glue != Glue::Needed, "{kind:?}");
        let (least, most) = kind.thickness_mm();
        assert!(least < most, "{kind:?}");
        let name = serde_json::to_value(kind).unwrap();
        assert_eq!(name, kind.name());
    }
    assert!(Kind::TongueGroove.facts().avoid);
}

#[test]
fn each_kind_can_be_built_at_the_thinnest_cut_it_takes() {
    let t = pla();
    for kind in Kind::ALL {
        let (thin, _) = kind.thickness_mm();
        let sizes = match kind {
            Kind::Lap => Some((
                Shape::Lap,
                layout(Some(thin), Some(kind::lap_overlap_mm(thin)), None),
            )),
            Kind::Scarf => Some((Shape::Scarf, layout(Some(thin), None, None))),
            Kind::Finger => {
                let w = kind::finger_width_mm(thin);
                Some((Shape::Finger, layout(Some(w), Some(w), None)))
            }
            Kind::Puzzle => Some((
                Shape::Puzzle,
                layout(Some(kind::puzzle_neck_mm(thin)), None, None),
            )),
            Kind::VGuide => Some((Shape::V, layout(Some(kind::v_width_mm(thin)), None, None))),
            Kind::TongueGroove => {
                let w = kind::tongue_mm(thin);
                Some((Shape::Tongue, layout(Some(w), Some(w), None)))
            }
            Kind::Pins => {
                assert_eq!(kind::pin_diameter_mm(thin), Some(2.0));
                None
            }
            _ => None,
        };
        let Some((shape, l)) = sizes else { continue };
        for end in [End::Plug, End::Socket] {
            for fit in [FitClass::Press, FitClass::Sliding, FitClass::Loose] {
                split(shape, end, l, fit, Some(&t)).unwrap();
            }
        }
    }
}

#[test]
fn sizes_follow_the_cut() {
    assert_eq!(kind::lap_overlap_mm(3.0), 10.0);
    assert_eq!(kind::lap_overlap_mm(4.0), 12.0);
    assert_eq!(kind::lap_overlap_mm(8.0), 15.0);
    assert_eq!(kind::pin_diameter_mm(3.9), None);
    assert_eq!(kind::pin_diameter_mm(9.0), Some(3.0));
    assert_eq!(kind::pin_diameter_mm(60.0), Some(6.0));
    assert_eq!(kind::count(60.0, 70.0, 2, 6), 2);
    assert_eq!(kind::count(150.0, 70.0, 2, 6), 3);
    assert_eq!(kind::count(5000.0, 70.0, 2, 6), 6);
}

#[test]
fn an_m3_flange_takes_a_10_mm_screw_into_its_insert() {
    let parts = standard::builtin().unwrap();
    let m3 = kind::lug("M3", parts).unwrap();
    assert_eq!(m3.reach_mm, 12.0);
    assert_eq!((m3.clearance_lug_mm, m3.insert_lug_mm), (4.5, 7.9));
    assert_eq!(m3.screw_length_mm, 10.0);
    assert_eq!((m3.pin_diameter_mm, m3.pin_length_mm), (3.0, 4.5));
    assert_eq!(m3.length_mm, 21.0);
    // The screw and the pin keep apart, and both keep off the lug's edges.
    let apart = m3.pin_at_mm[1] - m3.screw_at_mm[1];
    assert!(apart > 3.0 + 1.5 + 2.0);
    for thread in ["M2", "M2.5", "M4", "M5", "M6"] {
        let lug = kind::lug(thread, parts).unwrap();
        // The screw reaches at least half way into the insert.
        let insert = parts.insert(thread).unwrap().1;
        let into = lug.screw_length_mm - lug.clearance_lug_mm;
        assert!(into >= insert.length_mm / 2.0, "{thread}: {into}");
        assert!(into < insert.hole_depth_mm, "{thread}");
    }
    assert!(kind::lug("M7", parts).is_err());
}
