use super::*;

const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// How exactly the solver has to agree with a formula: far below 0.01 mm.
const SAME: f64 = 1e-5;

fn at(point: [f64; 3], direction: [f64; 3]) -> Axle {
    let long = length(direction);
    Axle {
        point,
        direction: direction.map(|c| c / long),
    }
}

fn tie(kind: Kind, moves: usize, on: usize, axle: Axle, range: Option<(f64, f64)>) -> Tie {
    let (lowest, highest) = range.unwrap_or((-180.0, 180.0));
    Tie {
        kind,
        moves,
        on,
        axle,
        on_axle: axle,
        range: Some(Range {
            lowest,
            highest,
            free: range.is_none(),
        }),
    }
}

/// Whether two pieces went the same way: no point within 100 mm of the
/// origin is further than [`SAME`] from where it is in the other.
fn alike(one: &Pose, other: &Pose) -> bool {
    let mut corners = vec![[0.0; 3]];
    corners.extend(
        Pose::AS_MODELED
            .rotation
            .map(|axis| axis.map(|c| c * 100.0)),
    );
    corners
        .into_iter()
        .all(|point| length(sub(one.apply(point), other.apply(point))) < SAME)
}

/// How far apart the two sides of the worst joint are.
fn worst(linkage: &Linkage, stand: &Stand) -> f64 {
    linkage.widest(&stand.ways).gap_mm
}

/// A flat four-bar linkage in the project's XY plane, `a`, `b`, `c` and `d`
/// long, with the crank along X: all axes point up, so every joint holds the
/// parts in the plane once more than needed.
struct FourBar {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}

impl FourBar {
    /// Where the coupler meets the rocker while the crank stands at `angle`:
    /// the crossing of two circles, on the side the linkage starts on.
    fn elbow(&self, angle: f64) -> Option<[f64; 2]> {
        let (x, y) = (self.a * angle.cos(), self.a * angle.sin());
        let (to_x, to_y) = (self.d - x, -y);
        let gap = to_x.hypot(to_y);
        let along = (self.b.powi(2) - self.c.powi(2) + gap.powi(2)) / (2.0 * gap);
        let off = self.b.powi(2) - along.powi(2);
        (off >= 0.0).then(|| {
            let (ux, uy) = (to_x / gap, to_y / gap);
            let off = off.sqrt();
            [x + along * ux - off * uy, y + along * uy + off * ux]
        })
    }

    fn linkage(&self, start: f64) -> Linkage {
        let [x, y] = self.elbow(start).unwrap();
        let pin = |x: f64, y: f64| at([x, y, 0.0], Z);
        let turns = |moves, on, axle| tie(Kind::Revolute, moves, on, axle, None);
        Linkage::new(
            4,
            vec![
                turns(1, 0, pin(0.0, 0.0)),
                turns(2, 1, pin(self.a * start.cos(), self.a * start.sin())),
                turns(3, 0, pin(self.d, 0.0)),
                turns(3, 2, pin(x, y)),
            ],
        )
    }
}

#[test]
fn a_crank_goes_all_the_way_round_as_the_formula_says() {
    let bars = FourBar {
        a: 20.0,
        b: 50.0,
        c: 40.0,
        d: 60.0,
    };
    let mut linkage = bars.linkage(0.0);
    let mut stand = linkage.rest().unwrap();
    assert_eq!(stand.ways, vec![Pose::AS_MODELED; 4]);
    let [x0, y0] = bars.elbow(0.0).unwrap();
    for degrees in (0..=720).step_by(15) {
        let to = f64::from(degrees);
        assert_eq!(linkage.go(&mut stand, &[], Drive::Joint(0), to), None);
        assert!((stand.at[0] - to).abs() < SAME, "{to}: {}", stand.at[0]);
        let [x, y] = bars.elbow(to.to_radians()).unwrap();
        for piece in [2, 3] {
            let elbow = stand.ways[piece].apply([x0, y0, 0.0]);
            let off = length(sub(elbow, [x, y, 0.0]));
            assert!(off < SAME, "{to} degrees, piece {piece}: {off} mm off");
        }
    }
}

#[test]
fn a_linkage_that_cannot_turn_round_stops_where_two_links_are_in_line() {
    // The crank is too long to come round: its end can be at most b + c from
    // the rocker's foot.
    let bars = FourBar {
        a: 50.0,
        b: 30.0,
        c: 40.0,
        d: 60.0,
    };
    let start = 20.0_f64;
    let mut linkage = bars.linkage(start.to_radians());
    let mut stand = linkage.rest().unwrap();
    let stop = linkage.go(&mut stand, &[], Drive::Joint(0), 180.0);
    assert_eq!(stop, Some(Stop::Reach));
    let cos = (50.0_f64.powi(2) + 60.0_f64.powi(2) - 70.0_f64.powi(2)) / (2.0 * 50.0 * 60.0);
    let ends = cos.acos().to_degrees() - start;
    assert!((stand.at[0] - ends).abs() < 1e-3, "{} {ends}", stand.at[0]);
    assert!(worst(&linkage, &stand) < SAME);
}

#[test]
fn a_slider_follows_a_crank_and_stops_at_its_end() {
    // The crank 10 long, the rod 40, and the piston on the crank's axis.
    let pin = |x: f64| at([x, 0.0, 0.0], Z);
    let guide = at([50.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
    let mut linkage = Linkage::new(
        4,
        vec![
            tie(Kind::Revolute, 1, 0, pin(0.0), None),
            tie(Kind::Revolute, 2, 1, pin(10.0), None),
            tie(Kind::Revolute, 3, 2, pin(50.0), None),
            tie(Kind::Slider, 3, 0, guide, Some((-12.0, 0.0))),
        ],
    );
    let mut stand = linkage.rest().unwrap();
    assert_eq!(linkage.go(&mut stand, &[], Drive::Joint(0), 60.0), None);
    let far = |angle: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        10.0 * cos + (1600.0 - (10.0 * sin).powi(2)).sqrt() - 50.0
    };
    assert!((stand.at[3] - far(60.0)).abs() < SAME, "{}", stand.at[3]);
    let stop = linkage.go(&mut stand, &[], Drive::Joint(0), 180.0);
    let end = Stop::Joint {
        tie: 3,
        highest: false,
    };
    assert_eq!(stop, Some(end));
    assert!((stand.at[3] + 12.0).abs() < SAME);
    assert!((far(stand.at[0]) + 12.0).abs() < SAME);
    // And back: the end holds nothing.
    assert_eq!(linkage.go(&mut stand, &[], Drive::Joint(0), 0.0), None);
    assert!(stand.at[3].abs() < SAME);
}

/// The pieces of a suspension corner made for these tests: the car's left
/// side, X to the front, Y to the left and Z up.
mod corner {
    use super::*;

    pub const LOWER: usize = 1;
    pub const UPPER: usize = 2;
    pub const UPRIGHT: usize = 3;
    pub const PUSH_ROD: usize = 4;
    pub const ROCKER: usize = 5;
    pub const HOUSING: usize = 6;
    pub const ROD: usize = 7;
    pub const TIE_ROD: usize = 8;

    pub const LOWER_BALL: [f64; 3] = [0.0, 95.0, 22.0];
    pub const UPPER_BALL: [f64; 3] = [-3.0, 90.0, 58.0];
    pub const HUB: [f64; 3] = [0.0, 110.0, 40.0];
    pub const PUSH_FOOT: [f64; 3] = [4.0, 82.0, 28.0];
    pub const PUSH_HEAD: [f64; 3] = [16.0, 26.0, 62.0];
    pub const EYE: [f64; 3] = [-2.0, 10.0, 62.0];
    pub const MOUNT: [f64; 3] = [-82.0, 10.0, 64.0];
    pub const ARM: [f64; 3] = [-28.0, 92.0, 36.0];
    pub const RACK: [f64; 3] = [-28.0, 24.0, 32.0];

    /// Which joint is which.
    pub const LOWER_PIVOT: usize = 0;
    pub const UPPER_PIVOT: usize = 1;
    pub const LOWER_JOINT: usize = 2;
    pub const UPPER_JOINT: usize = 3;
    pub const SHOCK: usize = 9;

    /// The shock's rod may go this far in and out.
    pub const STROKE: (f64, f64) = (-8.0, 4.0);

    pub fn ties() -> Vec<Tie> {
        let forward = [1.0, 0.0, 0.0];
        let ball = |moves, on, point| tie(Kind::Ball, moves, on, at(point, Z), Some((0.0, 60.0)));
        let turns = |moves, axle| tie(Kind::Revolute, moves, 0, axle, None);
        vec![
            turns(LOWER, at([0.0, 24.0, 26.0], forward)),
            turns(UPPER, at([0.0, 30.0, 54.0], [1.0, 0.05, -0.03])),
            ball(UPRIGHT, LOWER, LOWER_BALL),
            ball(UPRIGHT, UPPER, UPPER_BALL),
            ball(PUSH_ROD, LOWER, PUSH_FOOT),
            turns(ROCKER, at([0.0, 24.0, 60.0], [0.0, 0.2, 1.0])),
            ball(PUSH_ROD, ROCKER, PUSH_HEAD),
            ball(HOUSING, 0, MOUNT),
            ball(ROD, ROCKER, EYE),
            tie(
                Kind::Slider,
                ROD,
                HOUSING,
                at(EYE, sub(EYE, MOUNT)),
                Some(STROKE),
            ),
            ball(TIE_ROD, UPRIGHT, ARM),
            ball(TIE_ROD, 0, RACK),
        ]
    }

    pub fn linkage() -> Linkage {
        Linkage::new(9, ties())
    }

    pub fn shock_length(stand: &Stand) -> f64 {
        length(sub(
            stand.ways[ROD].apply(EYE),
            stand.ways[HOUSING].apply(MOUNT),
        ))
    }
}

fn wheel_up() -> Drive {
    Drive::Point {
        piece: corner::UPRIGHT,
        point: corner::HUB,
        way: Z,
    }
}

#[test]
fn a_suspension_moves_as_one_from_end_to_end() {
    let mut linkage = corner::linkage();
    let rest = linkage.rest().unwrap();
    assert_eq!(rest.ways, vec![Pose::AS_MODELED; 9]);
    let drawn = corner::shock_length(&rest);
    for (way, highest, end) in [
        (100.0, false, corner::STROKE.0),
        (-100.0, true, corner::STROKE.1),
    ] {
        let mut stand = rest.clone();
        let stop = linkage.go(&mut stand, &[], wheel_up(), way);
        let tie = corner::SHOCK;
        assert_eq!(stop, Some(Stop::Joint { tie, highest }));
        assert!((stand.at[tie] - end).abs() < SAME, "{}", stand.at[tie]);
        assert!((corner::shock_length(&stand) - drawn - end).abs() < SAME);
        // The whole way, in steps as a user drags it.
        let far = linkage.position(&stand, wheel_up());
        assert!(far.abs() > 5.0, "the wheel goes {far} mm");
        let mut dragged = rest.clone();
        for i in 1..=20 {
            let to = far * f64::from(i) / 20.0;
            assert_eq!(linkage.go(&mut dragged, &[], wheel_up(), to), None);
            assert!(worst(&linkage, &dragged) < 1e-6);
            assert!((linkage.position(&dragged, wheel_up()) - to).abs() < 1e-6);
        }
        // Where it is depends on the position alone, not on the way there.
        for (piece, (one, other)) in dragged.ways.iter().zip(&stand.ways).enumerate() {
            assert!(alike(one, other), "piece {piece}: {one:?} {other:?}");
        }
    }
}

#[test]
fn moving_any_joint_of_a_suspension_leads_to_the_same_place() {
    let mut linkage = corner::linkage();
    let rest = linkage.rest().unwrap();
    let mut stand = rest.clone();
    assert_eq!(linkage.go(&mut stand, &[], wheel_up(), 6.0), None);
    for joint in [corner::LOWER_PIVOT, corner::UPPER_PIVOT, corner::SHOCK] {
        let mut other = rest.clone();
        let to = stand.at[joint];
        assert_eq!(linkage.go(&mut other, &[], Drive::Joint(joint), to), None);
        let hub = |stand: &Stand| stand.ways[corner::UPRIGHT].apply(corner::HUB);
        let off = length(sub(hub(&stand), hub(&other)));
        assert!(off < SAME, "joint {joint}: {off} mm off");
    }
}

#[test]
fn a_loop_with_one_freedom_takes_one_drive() {
    let mut linkage = corner::linkage();
    let rest = linkage.rest().unwrap();
    let shock = Drive::Joint(corner::SHOCK);
    let arm = Drive::Joint(corner::LOWER_PIVOT);
    assert!(linkage.is_free(&rest, &[], shock));
    assert!(linkage.is_free(&rest, &[], arm));
    assert!(!linkage.is_free(&rest, &[shock], arm));
    assert!(!linkage.is_free(&rest, &[arm], wheel_up()));
    // Steering is a second one: the inner end of the tie rod slides.
    let mut ties = corner::ties();
    let last = ties.len() - 1;
    ties[last].on = 9;
    let across = at(corner::RACK, [0.0, 1.0, 0.0]);
    ties.push(tie(Kind::Slider, 9, 0, across, Some((-8.0, 8.0))));
    let mut linkage = Linkage::new(10, ties);
    let rest = linkage.rest().unwrap();
    let rack = Drive::Joint(last + 1);
    assert!(linkage.is_free(&rest, &[rack], shock));
    assert!(!linkage.is_free(&rest, &[rack, shock], arm));
    // Both move, and the first stays where it was put.
    let mut stand = rest;
    assert_eq!(linkage.go(&mut stand, &[], rack, 5.0), None);
    assert_eq!(linkage.go(&mut stand, &[rack], shock, -6.0), None);
    assert!((stand.at[last + 1] - 5.0).abs() < SAME);
    assert!((stand.at[corner::SHOCK] + 6.0).abs() < SAME);
    assert!(worst(&linkage, &stand) < SAME);
}

#[test]
fn nothing_moves_in_a_frame() {
    // A triangle of three bars, one of them the piece that stands still.
    let pin = |x: f64, y: f64| at([x, y, 0.0], Z);
    let turns = |moves, on, axle| tie(Kind::Revolute, moves, on, axle, None);
    let mut linkage = Linkage::new(
        3,
        vec![
            turns(1, 0, pin(0.0, 0.0)),
            turns(2, 0, pin(50.0, 0.0)),
            turns(2, 1, pin(20.0, 30.0)),
        ],
    );
    let rest = linkage.rest().unwrap();
    for joint in 0..3 {
        assert!(!linkage.is_free(&rest, &[], Drive::Joint(joint)));
    }
}

#[test]
fn a_wishbone_on_two_ball_ends_turns_about_the_line_through_them() {
    let mut ties = corner::ties();
    let ball = |x: f64| at([x, 24.0, 26.0], Z);
    ties[corner::LOWER_PIVOT] = tie(Kind::Ball, 1, 0, ball(-30.0), Some((0.0, 60.0)));
    ties.push(tie(Kind::Ball, 1, 0, ball(30.0), Some((0.0, 60.0))));
    let mut linkage = Linkage::new(9, ties);
    let mut twice = linkage.rest().unwrap();
    assert_eq!(linkage.go(&mut twice, &[], wheel_up(), 7.0), None);
    assert!(worst(&linkage, &twice) < 1e-6);
    let mut once = corner::linkage();
    let mut stand = once.rest().unwrap();
    assert_eq!(once.go(&mut stand, &[], wheel_up(), 7.0), None);
    for piece in 1..9 {
        assert!(alike(&twice.ways[piece], &stand.ways[piece]), "{piece}");
    }
}

#[test]
fn parts_that_do_not_meet_where_they_stand_are_brought_together() {
    // The lower wishbone got 3 mm longer, and the upright stands where it
    // stood.
    let mut ties = corner::ties();
    ties[corner::LOWER_JOINT].on_axle.point[1] += 3.0;
    let mut linkage = Linkage::new(9, ties);
    let rest = linkage.rest().unwrap();
    assert!(worst(&linkage, &rest) < 1e-6);
    let hub = rest.ways[corner::UPRIGHT].apply(corner::HUB);
    let went = length(sub(hub, corner::HUB));
    assert!(went > 0.5 && went < 6.0, "the hub went {went} mm");
    // It moves from there as before.
    let mut stand = rest;
    let from = linkage.position(&stand, wheel_up());
    assert_eq!(linkage.go(&mut stand, &[], wheel_up(), from + 4.0), None);
    assert!(worst(&linkage, &stand) < 1e-6);
}

#[test]
fn a_loop_that_cannot_close_says_where_it_stays_open() {
    let bars = FourBar {
        a: 20.0,
        b: 50.0,
        c: 40.0,
        d: 60.0,
    };
    let mut ties = bars.linkage(0.0).ties;
    // The rocker's foot moves 100 mm away: 20 + 50 + 40 reach 110 of 160.
    ties[2].on_axle.point[0] += 100.0;
    let open = Linkage::new(4, ties).rest().unwrap_err();
    assert!(open.gap_mm > 10.0, "{open:?}");
}

#[test]
fn a_ball_tilts_no_further_than_it_may() {
    let mut ties = corner::ties();
    ties[corner::UPPER_JOINT].range = Some(Range {
        lowest: 0.0,
        highest: 3.0,
        free: false,
    });
    let mut linkage = Linkage::new(9, ties);
    let mut stand = linkage.rest().unwrap();
    let stop = linkage.go(&mut stand, &[], wheel_up(), 60.0);
    let tie = corner::UPPER_JOINT;
    assert_eq!(stop, Some(Stop::Joint { tie, highest: true }));
    assert!((stand.at[tie] - 3.0).abs() < SAME);
}

#[test]
fn what_is_not_asked_for_stays_as_it_is() {
    // The corner with a rack that steers: raising the wheel does not steer.
    let mut ties = corner::ties();
    let last = ties.len() - 1;
    ties[last].on = 9;
    let across = at(corner::RACK, [0.0, 1.0, 0.0]);
    ties.push(tie(Kind::Slider, 9, 0, across, Some((-8.0, 8.0))));
    let mut linkage = Linkage::new(10, ties);
    let rest = linkage.rest().unwrap();
    let rack = Drive::Joint(last + 1);
    let arm = Drive::Joint(corner::LOWER_PIVOT);
    let shock = Drive::Joint(corner::SHOCK);
    assert_eq!(
        linkage.settled(&rest, &[wheel_up()]),
        (vec![wheel_up()], vec![rack])
    );
    // Steering leaves one more freedom, and one joint of the travel holds it.
    let (wanted, still) = linkage.settled(&rest, &[rack]);
    assert_eq!((wanted, still.len()), (vec![rack], 1));
    // Of two that say the same, the last one counts.
    assert_eq!(
        linkage.settled(&rest, &[arm, rack, shock]),
        (vec![rack, shock], vec![])
    );
    assert_eq!(linkage.settled(&rest, &[]).1.len(), 2);
}

/// How far apart the two sides of the worst joint are, in millimetres or
/// degrees, on pieces made as `made` has them.
fn worst_as(made: &Linkage, stand: &Stand) -> f64 {
    let open = made.widest(&stand.ways);
    open.gap_mm.max(open.gap_deg)
}

/// The corner, whose lower wishbone hangs on two balls instead of a hinge, as
/// one with ball ends does. Its two pivots are further apart in the chassis
/// than in the wishbone by `off`.
fn on_two_balls(off: f64) -> Linkage {
    let mut ties = corner::ties();
    let hinge = ties[corner::LOWER_PIVOT].clone();
    let ball = |away: f64, off: f64| {
        let along = |far: f64| {
            let way = hinge.axle.direction;
            at(add(hinge.axle.point, way.map(|c| c * far)), Z)
        };
        Tie {
            on_axle: along(away + off),
            ..tie(Kind::Ball, hinge.moves, hinge.on, along(away), None)
        }
    };
    ties[corner::LOWER_PIVOT] = ball(-15.0, 0.0);
    ties.push(ball(15.0, off));
    Linkage::new(9, ties)
}

#[test]
fn joints_that_say_the_same_twice_may_differ_by_what_nobody_can_read() {
    let hub = |stand: &Stand| stand.ways[corner::UPRIGHT].apply(corner::HUB);
    let mut exact = on_two_balls(0.0);
    let mut fits = exact.rest().unwrap();
    assert_eq!(exact.go(&mut fits, &[], wheel_up(), 12.0), None);
    // From 0.01 mm on the parts move, so that the two pivots share the gap.
    for off in [1e-7, 1e-5, 0.001, 0.004, 0.0099, -0.0099, 0.015] {
        let made = on_two_balls(off);
        let mut linkage = made.clone();
        let mut stand = linkage.rest().unwrap();
        let moved = stand.ways != vec![Pose::AS_MODELED; 9];
        assert_eq!(moved, off > MEETS, "{off}");
        for to in [12.0, -8.0, 12.0] {
            assert_eq!(linkage.go(&mut stand, &[], wheel_up(), to), None, "{off}");
            assert!((linkage.position(&stand, wheel_up()) - to).abs() < SAME);
            let gap = worst_as(&made, &stand);
            assert!(gap <= off.abs().min(MEETS) + SAME, "{off}: {gap}");
        }
        let aside = length(sub(hub(&stand), hub(&fits)));
        assert!(aside < 0.05, "{off}: the hub stands {aside} mm aside");
    }
    let open = on_two_balls(0.1).rest().unwrap_err();
    assert!((open.gap_mm - 0.05).abs() < 1e-3, "{open:?}");
}

/// A crank that goes round, on a flat linkage.
const ROUND: FourBar = FourBar {
    a: 20.0,
    b: 50.0,
    c: 40.0,
    d: 60.0,
};

#[test]
fn a_flat_linkage_need_not_be_flat_to_the_last_digit() {
    for (off, lean) in [(1e-5, 0.0), (0.004, 0.0), (0.0, 1e-5), (0.004, 5e-5)] {
        let mut ties = ROUND.linkage(0.0).ties;
        // One pin sits higher in one part than in the other, and the foot of
        // the rocker leans.
        ties[3].on_axle.point[2] += off;
        ties[2].axle.direction = [f64::sin(lean), 0.0, f64::cos(lean)];
        ties[2].on_axle.direction = ties[2].axle.direction;
        let made = Linkage::new(4, ties);
        let mut linkage = made.clone();
        let mut stand = linkage.rest().unwrap();
        for to in [90.0, 270.0, 360.0] {
            let stop = linkage.go(&mut stand, &[], Drive::Joint(0), to);
            assert_eq!(stop, None, "{off} {lean} {to}");
            let gap = worst_as(&made, &stand);
            assert!(gap <= MEETS, "{off} {lean} {to}: {gap}");
            let [x, y] = ROUND.elbow(to.to_radians()).unwrap();
            let [x0, y0] = ROUND.elbow(0.0).unwrap();
            let elbow = stand.ways[3].apply([x0, y0, 0.0]);
            let aside = length(sub(elbow, [x, y, 0.0]));
            assert!(aside < 0.02, "{off} {lean} {to}: {aside}");
        }
    }
}

#[test]
fn axes_that_lean_visibly_hold_a_flat_linkage() {
    // The foot of the rocker leans by half a degree in both parts it joins,
    // so the rocker leaves the plane as soon as it turns.
    let mut ties = ROUND.linkage(0.0).ties;
    ties[2].axle = at(ties[2].axle.point, [0.01, 0.0, 1.0]);
    ties[2].on_axle = ties[2].axle;
    let mut linkage = Linkage::new(4, ties);
    let mut stand = linkage.rest().unwrap();
    let stop = linkage.go(&mut stand, &[], Drive::Joint(0), 90.0);
    assert_eq!(stop, Some(Stop::Reach));
    assert!(worst_as(&linkage, &stand) <= MEETS);
    assert!(stand.at[0] < 10.0, "{:?}", stand.at);
}

#[test]
fn a_linkage_does_not_go_its_way_to_close_a_gap_nobody_can_read() {
    // The foot of the rocker is a little further off, so the parts have to
    // move. A pin that also sits a little higher makes no difference.
    let far = |high: f64| {
        let mut ties = ROUND.linkage(1.0).ties;
        ties[2].on_axle.point[0] += 0.5;
        ties[3].on_axle.point[2] += high;
        Linkage::new(4, ties).rest().unwrap()
    };
    let flat = far(0.0);
    for high in [1e-5, 0.001, 0.009] {
        let stand = far(high);
        for (one, other) in flat.at.iter().zip(&stand.at) {
            assert!((one - other).abs() < 0.05, "{high}: {flat:?} {stand:?}");
        }
    }
}
