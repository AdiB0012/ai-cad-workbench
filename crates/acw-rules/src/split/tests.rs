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
        hole_shrink_even_mm: 0.0,
        not_measured: Default::default(),
    }
}

fn layout(width: Option<f64>, depth: Option<f64>, wall: Option<f64>) -> Layout {
    Layout {
        width_mm: width,
        depth_mm: depth,
        wall_mm: wall,
        tip_mm: None,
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
    // 45 degree flanks up to a tip 0.9 mm wide: 2.55 mm high.
    assert_eq!(
        places(&p),
        [[-3.0, 0.0], [3.0, 0.0], [0.45, 2.55], [-0.45, 2.55]]
    );
    let s = socket(Shape::V, l);
    assert_eq!(s.depth_mm, 2.75);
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
    // 1.8 mm of slope at 15 degrees: 6.718 mm long.
    assert_eq!(p.depth_mm, 6.718);
    let at = places(&p);
    assert_eq!((at[0], at[3]), ([-0.9, 0.0], [0.9, 6.718]));
    let s = socket(Shape::Scarf, l);
    // The socket's flank lies 0.2 mm square to the plug's.
    let shift = -0.9 - s.outline[0].at_mm[0];
    assert!((shift * SCARF_DEG.to_radians().cos() - 0.2).abs() < 1e-3);
    // The other piece keeps a tip of about 0.9 mm, two lines and more.
    assert!(2.0 + s.outline[0].at_mm[0] > 0.89);
    assert!(scarf_length(2.2, SCARF_TIP_MM).is_err());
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
        Shape::Cone,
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
            if !shape.turned() {
                given.extend(["start", "end"]);
            }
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

/// F-504: its flank leans 45 degrees from any way up, so it needs no support
/// however the face prints; and the hole keeps the fit square to the flank.
#[test]
fn a_cone_leans_45_degrees_and_its_hole_keeps_the_fit() {
    let l = layout(Some(6.0), None, None);
    let p = plug(Shape::Cone, l);
    assert_eq!(places(&p), [[0.0, 0.0], [3.0, 0.0], [1.0, 2.0], [0.0, 2.0]]);
    assert_eq!(corners(&p), [None, Some("outer"), Some("top"), None]);
    assert_eq!((p.width_mm, p.depth_mm), (6.0, 2.0));
    assert!(!p.trim && p.uses.is_empty());
    let s = socket(Shape::Cone, l);
    assert_eq!(corners(&s), [None, Some("wall"), Some("floor"), None]);
    let [_, base, tip, _] = places(&s)[..] else {
        panic!("{s:?}")
    };
    let clearance = pla().sliding_mm;
    // 45 degrees: as far in as up.
    assert!((base[0] - tip[0] - tip[1]).abs() < 2e-3);
    let square = (base[0] - 3.0) / 2f64.sqrt();
    assert!((square - clearance).abs() < 1e-3, "{square}");
    assert!((tip[1] - 2.0 - clearance).abs() < 1e-9);
    // It is turned, so it runs nowhere.
    assert_eq!((p.extend_mm, s.extend_mm), (0.0, 0.0));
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
        let (least, most) = kind.thickness_mm(0.84, 0.2);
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
        let (thin, _) = kind.thickness_mm(0.84, 0.2);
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
                assert_eq!(kind::pin_diameter_mm(thin, 0.84), Some(2.0));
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

/// The limits of the cut and the tips before ACW-227, which are those of a
/// 0.4 mm nozzle.
#[test]
fn a_0_4_mm_nozzle_keeps_its_cuts_and_its_tips() {
    for gap in [0.1, 0.2] {
        let least = |kind: Kind| kind.thickness_mm(0.84, gap).0;
        assert_eq!(least(Kind::Lap), 3.0);
        assert_eq!(least(Kind::Scarf), 4.0);
        assert_eq!(least(Kind::BowTie), 4.0);
        assert_eq!(least(Kind::VGuide), 8.0);
        assert_eq!(least(Kind::TongueGroove), 4.8);
        assert_eq!(least(Kind::Pins), 5.0);
        assert_eq!(kind::scarf_tip_mm(0.84, gap), SCARF_TIP_MM);
        assert_eq!(kind::stop_mm(0.84, gap), 2.5);
    }
    assert_eq!(kind::tip_mm(0.84), V_TIP_MM);
    assert_eq!(kind::tip_mm(0.0), V_TIP_MM);
    assert_eq!(kind::tab_thickness_mm(0.84), 2.0);
    // At a loose fit the socket takes more of the other piece's tip.
    assert_eq!(kind::scarf_tip_mm(0.84, 0.4), 1.35);
}

/// F-504: at the thinnest cut a kind takes, nothing it leaves is thinner
/// than the wall two lines of the nozzle make, whichever way the pieces lie.
#[test]
fn no_nozzle_and_no_fit_leaves_a_wall_too_thin() {
    let mut table = pla();
    for wall in [0.42, 0.84, 1.24, 1.64, 2.1] {
        for gap in [0.05, 0.1, 0.2, 0.4] {
            table.sliding_mm = gap;
            let built = |shape, end, l| split(shape, end, l, FitClass::Sliding, Some(&table));
            let thin = |kind: Kind| kind.thickness_mm(wall, gap).0;
            let says = format!("wall {wall}, gap {gap}");

            let t = thin(Kind::Lap);
            let l = layout(Some(t), Some(kind::lap_overlap_mm(t)), None);
            let left = t / 2.0 + built(Shape::Lap, End::Socket, l).unwrap().outline[0].at_mm[0];
            assert!(left > wall, "lap, {says}: {left}");

            let t = thin(Kind::Scarf);
            let l = Layout {
                width_mm: Some(t),
                tip_mm: Some(kind::scarf_tip_mm(wall, gap)),
                ..Layout::default()
            };
            let plug = built(Shape::Scarf, End::Plug, l).unwrap();
            let own = t / 2.0 - plug.outline[3].at_mm[0];
            let socket = built(Shape::Scarf, End::Socket, l).unwrap();
            let other = t / 2.0 + socket.outline[0].at_mm[0];
            assert!(own.min(other) > wall, "scarf, {says}: {own} {other}");

            let t = thin(Kind::VGuide);
            let l = Layout {
                width_mm: Some(kind::v_width_mm(t)),
                tip_mm: Some(kind::tip_mm(wall)),
                ..Layout::default()
            };
            let tip = built(Shape::V, End::Plug, l).unwrap().outline[2].at_mm[0] * 2.0;
            let mouth = built(Shape::V, End::Socket, l).unwrap().width_mm;
            assert!(tip > wall, "V, {says}: {tip}");
            assert!((t - mouth) / 2.0 > wall, "V, {says}: {mouth}");

            let l = Layout {
                tip_mm: Some(kind::tip_mm(wall)),
                ..Layout::default()
            };
            let tip = built(Shape::Catch, End::Plug, l).unwrap().outline[2].at_mm[0] * 2.0;
            assert!(tip > wall, "catch, {says}: {tip}");

            let t = thin(Kind::TongueGroove);
            let w = kind::tongue_mm(t);
            let groove = built(Shape::Tongue, End::Socket, layout(Some(w), Some(w), None));
            let lip = (t - groove.unwrap().width_mm) / 2.0;
            assert!(w.min(lip) > wall, "tongue, {says}: {w} {lip}");

            let t = thin(Kind::BowTie);
            let left = t - kind::bow_tie_thickness_mm(t) - gap;
            assert!(left > wall, "bow tie, {says}: {left}");

            // Beside the bevel of a pin's hole.
            let t = thin(Kind::Pins);
            let d = kind::pin_diameter_mm(t, wall).unwrap();
            let hole = crate::joint::pin(
                crate::joint::PinKind::Alignment,
                crate::joint::PinEnd::Hole,
                d,
                kind::pin_length_mm(d),
                FitClass::Sliding,
                Some(&table),
            );
            let hole = hole.unwrap();
            let mouth = hole.diameter_mm + 2.0 * hole.chamfer_mm.unwrap();
            assert!((t - mouth) / 2.0 > wall, "pin, {says}: {mouth}");

            // What stays beyond a stop whose slope has moved out by the gap.
            let left = kind::stop_mm(wall, gap) - gap * 2f64.sqrt();
            assert!(left > wall, "stop, {says}: {left}");
            assert!(kind::tab_thickness_mm(wall) >= wall);
        }
    }
}

#[test]
fn only_a_shape_with_a_tip_takes_one() {
    let l = Layout {
        tip_mm: Some(1.7),
        ..layout(Some(6.0), None, None)
    };
    // The flat is as wide as the call says, and the flanks stay at 45
    // degrees.
    assert_eq!(
        places(&plug(Shape::V, l)),
        [[-3.0, 0.0], [3.0, 0.0], [0.85, 2.15], [-0.85, 2.15]]
    );
    let err = split(Shape::Puzzle, End::Plug, l, FitClass::Sliding, None).unwrap_err();
    assert!(err.to_string().contains("takes no tip"), "{err}");
    let none = Layout {
        tip_mm: Some(0.0),
        ..l
    };
    let err = split(Shape::V, End::Plug, none, FitClass::Sliding, None).unwrap_err();
    assert!(err.to_string().contains("above zero"), "{err}");
}

/// The ends of a tab and a lug may slope, and no other shape's.
#[test]
fn a_tab_and_a_lug_may_slope_to_their_wall() {
    let lug = plug(Shape::Lug, layout(Some(12.0), Some(4.5), Some(1.5)));
    assert_eq!(lug.sloped(1.5).unwrap().extend_mm, 10.986);
    let tab = plug(Shape::Tab, layout(Some(2.0), Some(10.0), Some(1.5)));
    let sloped = tab.sloped(1.5).unwrap();
    assert_eq!((sloped.extend_mm, sloped.planes.len()), (14.7, 2));
    for shape in [Shape::Tongue, Shape::Finger, Shape::Lap] {
        assert!(!shape.slopes());
        let size = plug(shape, layout(Some(4.0), Some(4.0), None));
        assert_eq!(size.sloped(0.0), None);
    }
}

#[test]
fn sizes_follow_the_cut() {
    assert_eq!(kind::lap_overlap_mm(3.0), 10.0);
    assert_eq!(kind::lap_overlap_mm(4.0), 12.0);
    assert_eq!(kind::lap_overlap_mm(8.0), 15.0);
    assert_eq!(kind::pin_diameter_mm(4.9, 0.84), None);
    assert_eq!(kind::pin_diameter_mm(9.0, 0.84), Some(3.0));
    assert_eq!(kind::pin_diameter_mm(60.0, 0.84), Some(5.0));
    // Two lines of a 0.6 and a 0.8 mm nozzle where its sides lean 45 degrees.
    assert_eq!(kind::pin_diameter_mm(6.0, 1.24), Some(2.0));
    assert_eq!(kind::pin_diameter_mm(6.0, 1.64), Some(2.5));
    assert_eq!(kind::pin_diameter_mm(9.0, 1.64), Some(3.0));
    assert_eq!(kind::count(60.0, 70.0, 2, 6), 2);
    assert_eq!(kind::count(150.0, 70.0, 2, 6), 3);
    assert_eq!(kind::count(5000.0, 70.0, 2, 6), 6);
}

/// F-504: a loose pin lies on its flat, whose sides lean less than the
/// overhang limit, and no pin's hole is wider than a round roof may be.
#[test]
fn a_loose_pin_and_its_holes_print_without_support() {
    let limits = crate::printability::builtin().unwrap();
    for thickness in [5.0, 6.0, 9.0, 12.0, 60.0] {
        let d = kind::pin_diameter_mm(thickness, 0.84).unwrap();
        let pin = kind::loose_pin(d);
        assert_eq!(pin.length_mm, 4.0 * d);
        let lean = (pin.flat_mm / (d / 2.0)).asin().to_degrees();
        assert!(lean < 45.0 && lean > 40.0, "{d}: {lean}");
        let hole = crate::joint::pin(
            crate::joint::PinKind::Alignment,
            crate::joint::PinEnd::Hole,
            d,
            kind::pin_length_mm(d),
            FitClass::Loose,
            Some(&pla()),
        )
        .unwrap();
        assert!(hole.diameter_mm <= limits.horizontal_hole.max_d_mm, "{d}");
        assert!(thickness - hole.diameter_mm >= 2.0 * 0.84, "{thickness}");
    }
}

#[test]
fn an_m3_flange_takes_a_10_mm_screw_into_its_insert() {
    let parts = standard::builtin().unwrap();
    let m3 = kind::lug("M3", parts, 0.84).unwrap();
    assert_eq!(m3.reach_mm, 12.0);
    assert_eq!((m3.clearance_lug_mm, m3.insert_lug_mm), (4.5, 7.9));
    assert_eq!(m3.screw_length_mm, 10.0);
    assert_eq!((m3.cone_width_mm, m3.cone_height_mm), (6.0, 2.0));
    assert_eq!(m3.length_mm, 21.0);
    for thread in ["M2", "M2.5", "M4", "M5", "M6"] {
        let lug = kind::lug(thread, parts, 0.84).unwrap();
        // The screw reaches at least half way into the insert.
        let insert = parts.insert(thread).unwrap().1;
        let into = lug.screw_length_mm - lug.clearance_lug_mm;
        assert!(into >= insert.length_mm / 2.0, "{thread}: {into}");
        assert!(into < insert.hole_depth_mm, "{thread}");
        // The cone's hole keeps three lines to the insert's, to the edges
        // of the lug and to its far face, at a sliding fit.
        let hole = socket(Shape::Cone, layout(Some(lug.cone_width_mm), None, None));
        let mouth = hole.width_mm / 2.0;
        let apart = lug.cone_at_mm[1] - lug.screw_at_mm[1];
        assert!(
            apart - mouth - insert.hole_d_mm / 2.0 >= 1.2,
            "{thread}: {apart}"
        );
        let edge = lug.length_mm / 2.0 - lug.cone_at_mm[1];
        assert!(edge - mouth >= 1.2, "{thread}: {edge}");
        assert!(lug.reach_mm - lug.cone_at_mm[0] - mouth >= 1.2, "{thread}");
        assert!(lug.insert_lug_mm - hole.depth_mm >= 1.2, "{thread}");
    }
    assert!(kind::lug("M7", parts, 0.84).is_err());
}

/// F-504: the floor under the insert and the edge beside the cone's hole are
/// as thick as the thinnest wall a wide nozzle prints.
#[test]
fn a_flange_for_a_wide_nozzle_has_thicker_walls() {
    let parts = standard::builtin().unwrap();
    for (wall, floor, length) in [(0.44, 1.2, 21.0), (1.24, 1.24, 21.08), (1.64, 1.64, 21.88)] {
        let lug = kind::lug("M3", parts, wall).unwrap();
        let insert = parts.insert("M3").unwrap().1;
        let under = lug.insert_lug_mm - insert.hole_depth_mm;
        assert!((under - floor).abs() < 1e-9, "{wall}: {under}");
        assert!((lug.length_mm - length).abs() < 1e-9, "{wall}: {lug:?}");
    }
}

/// The groove beside a slot at an interface keeps two lines of a 0.8 mm
/// nozzle, 1.6 mm, to the slot and to the edge it starts at, whatever the
/// fit class.
#[test]
fn the_ridge_of_a_sliding_joint_at_an_interface_leaves_a_wall_beside_its_slot() {
    use crate::joint::{DovetailEnd, dovetail};
    use crate::split::kind::{CATCH_LENGTH_MM, SHORTEST_SLIDE_MM, catch_at_mm};
    let t = crate::fit::default_table("bambu-lab-p1s", "pla")
        .unwrap()
        .unwrap();
    for fit in [FitClass::Press, FitClass::Sliding, FitClass::Loose] {
        for (depth, width) in [(2.0, None), (3.0, Some(6.0)), (5.0, Some(12.0))] {
            let size = |end| dovetail(end, depth, width, fit, Some(&t)).unwrap();
            let tail = size(DovetailEnd::Tail).wide_mm;
            let slot = size(DovetailEnd::Slot)
                .neck_mm
                .max(size(DovetailEnd::Slot).wide_mm);
            let groove =
                split(Shape::Catch, End::Socket, Layout::default(), fit, Some(&t)).unwrap();
            let half = CATCH_LENGTH_MM / 2.0 + groove.extend_mm;
            for length in [SHORTEST_SLIDE_MM, 40.0] {
                let [along, beside] = catch_at_mm(length, tail);
                assert!(
                    beside - half - slot / 2.0 >= 1.6,
                    "{fit:?} {depth} {width:?}"
                );
                let start = along + length / 2.0 - groove.width_mm / 2.0;
                assert!(start >= 1.6, "{fit:?}: {start}");
            }
        }
    }
}
