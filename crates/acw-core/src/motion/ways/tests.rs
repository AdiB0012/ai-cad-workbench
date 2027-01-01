use super::*;
use crate::motion::{Axle, HALF, Range};

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Y: [f64; 3] = [0.0, 1.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

/// A joint of `moves` on `on`, `""` for the project. Without `ends` it turns
/// all the way round.
fn link(
    name: &str,
    kind: Kind,
    [moves, on]: [&str; 2],
    (point, direction): ([f64; 3], [f64; 3]),
    ends: Option<[f64; 2]>,
) -> Link {
    let at = Axle { point, direction };
    let [lowest, highest] = ends.unwrap_or([-180.0, 180.0]);
    Link {
        name: name.into(),
        kind,
        moves: moves.into(),
        on: (!on.is_empty()).then(|| on.into()),
        axles: Some((at, at)),
        range: Some(Range {
            lowest,
            highest,
            free: ends.is_none(),
        }),
        zero: 0.0,
    }
}

fn placed(places: &[&str]) -> BTreeMap<String, Pose> {
    let at = |place: &&str| ((*place).to_string(), Pose::AS_MODELED);
    places.iter().map(at).collect()
}

/// A corner of a car: two arms of 40 mm that swing about X hold an upright on
/// two balls, one above the other. A rack along Y steers it with a tie rod
/// that is as long as the arms, 20 mm in front of the balls.
fn corner() -> (Vec<Link>, BTreeMap<String, Pose>) {
    let hinge = |name: &str, arm: &str, z| {
        let ends = Some([-50.0, 50.0]);
        link(name, Kind::Revolute, [arm, ""], ([0.0, 0.0, z], X), ends)
    };
    let ball = |name: &str, sides, at| link(name, Kind::Ball, sides, (at, Z), Some([0.0, 80.0]));
    let links = vec![
        hinge("lower_in", "lower", 10.0),
        hinge("upper_in", "upper", 30.0),
        ball("lower_out", ["upright", "lower"], [0.0, 40.0, 10.0]),
        ball("upper_out", ["upright", "upper"], [0.0, 40.0, 30.0]),
        link(
            "steer",
            Kind::Slider,
            ["rack", ""],
            ([20.0, 0.0, 20.0], Y),
            Some([-6.0, 8.0]),
        ),
        ball("tie_in", ["tie", "rack"], [20.0, 0.0, 20.0]),
        ball("tie_out", ["tie", "upright"], [20.0, 40.0, 20.0]),
        link(
            "roll",
            Kind::Revolute,
            ["wheel", "upright"],
            ([0.0, 52.0, 20.0], Y),
            None,
        ),
    ];
    let places = placed(&["lower", "upper", "upright", "rack", "tie", "wheel"]);
    (links, places)
}

fn names(drives: &[Drive]) -> Vec<&str> {
    drives.iter().map(Drive::name).collect()
}

#[test]
fn every_joint_of_a_tree_goes_through_its_range() {
    let links = [
        link(
            "lid",
            Kind::Revolute,
            ["lid", ""],
            ([0.0; 3], X),
            Some([0.0, 95.0]),
        ),
        link(
            "drawer",
            Kind::Slider,
            ["drawer", ""],
            ([0.0; 3], Y),
            Some([-5.0, 60.0]),
        ),
        link(
            "knob",
            Kind::Revolute,
            ["knob", "drawer"],
            ([0.0; 3], Y),
            None,
        ),
        link(
            "eye",
            Kind::Ball,
            ["eye", ""],
            ([0.0; 3], Z),
            Some([0.0, 25.0]),
        ),
    ];
    let places = placed(&["lid", "drawer", "knob", "eye"]);
    let (found, open) = drives(&links, &places);
    assert!(open.is_empty());
    assert_eq!(
        names(&found),
        ["lid", "drawer", "eye", "eye", "eye", "eye", "eye", "knob"]
    );
    let of = |drive: &Drive| (drive.lowest, drive.highest, drive.turns, drive.free);
    assert_eq!(of(&found[0]), (0.0, 95.0, true, false));
    assert_eq!(of(&found[1]), (-5.0, 60.0, false, false));
    assert_eq!(of(&found[7]), (-180.0, 180.0, true, true));
    assert_eq!(of(&found[2]), (-25.0, 25.0, true, false));

    let way = |nth: usize| Way {
        drive: found[nth].clone(),
        held: None,
    };
    let lid = walk(&links, &places, &way(0));
    // It begins in its place, and there is no way down.
    assert_eq!(lid.from, 0);
    assert_eq!((lid.steps[0].at, lid.steps[0].poses.len()), (0.0, 0));
    assert_eq!(lid.steps.last().unwrap().at, 95.0);
    assert!(lid.steps.windows(2).all(|w| w[1].at - w[0].at <= TURN_DEG));
    assert!((lid.at(0.5) - lid.steps[1].at / 2.0).abs() < 1e-9);
    assert_eq!((lid.at(-3.0), lid.at(99.0)), (0.0, 95.0));

    let drawer = walk(&links, &places, &way(1));
    assert_eq!(drawer.steps[drawer.from].at, 0.0);
    assert_eq!(drawer.steps[0].at, -5.0);
    let out = drawer.steps.last().unwrap();
    // What hangs on it goes along.
    assert_eq!(out.poses["drawer"].move_mm, [0.0, 60.0, 0.0]);
    assert_eq!(out.poses["knob"].move_mm, [0.0, 60.0, 0.0]);

    // A ball leans to a side and to the one across, and goes round.
    let lean = walk(&links, &places, &way(2));
    let tip = |step: &Step| step.poses["eye"].apply([0.0, 0.0, 10.0]);
    let (one, other) = (tip(&lean.steps[0]), tip(lean.steps.last().unwrap()));
    assert!((one[0] + other[0]).abs() + (one[1] + other[1]).abs() < 1e-9);
    assert!((one[2] - 10.0 * 25f64.to_radians().cos()).abs() < 1e-9);
    assert!(
        lean.steps
            .iter()
            .all(|step| (step.tilts["eye"] - step.at.abs()).abs() < 1e-9)
    );
    let round = walk(&links, &places, &way(6));
    assert!(
        round
            .steps
            .iter()
            .all(|step| (step.tilts["eye"] - 25.0).abs() < 1e-9)
    );
    assert_eq!(round.steps[0].at, -180.0);
}

#[test]
fn a_suspension_is_moved_by_its_wheel_and_its_rack() {
    let (links, places) = corner();
    let (found, open) = drives(&links, &places);
    assert!(open.is_empty());
    assert_eq!(locked(&links, &places, &found), []);
    // The rack ends the steering by its own range, so it gives the name, and
    // no arm is a third way: the wheel's lift moves them.
    assert_eq!(names(&found), ["wheel", "steer", "roll"]);
    let (lift, steer) = (&found[0], &found[1]);
    assert!((steer.lowest + 6.0).abs() + (steer.highest - 8.0).abs() < 1e-9);
    assert!(!steer.turns && !lift.turns);
    // The arms end the lift, at 50 degrees either way.
    let top = 40.0 * 50f64.to_radians().sin();
    assert!(
        (lift.highest - top).abs() < 0.01 && (lift.lowest + top).abs() < 0.01,
        "{lift:?}"
    );

    // A wheel that turns all the way round has no end to stay at.
    let rolls = Way::together(steer, &found[2]);
    assert_eq!(rolls.len(), 2);
    assert!(rolls.iter().all(|way| way.drive == found[2]));

    let ways = Way::together(lift, steer);
    assert_eq!(ways.len(), 4);
    let up = |way: &&Way| way.drive == *steer && way.held.as_ref().unwrap().1 > 0.0;
    let way = ways.iter().find(up).unwrap();
    let steps = walk(&links, &places, way);
    // The rack goes through its whole range while the wheel stays up.
    assert!((steps.steps[0].at + 6.0).abs() < 1e-6);
    assert!((steps.steps.last().unwrap().at - 8.0).abs() < 1e-6);
    assert!(steps.steps[steps.from].at.abs() < 1e-6);
    for step in &steps.steps {
        // The upright is as high all the way, and turned by the rack.
        let hub = step.poses["upright"].apply([0.0, 40.0, 20.0]);
        assert!((hub[2] - 20.0 - top).abs() < 0.05, "{hub:?}");
    }
    let turned = |step: &Step| step.poses["upright"].rotation[0][1].asin().to_degrees();
    let (one, other) = (turned(&steps.steps[0]), turned(steps.steps.last().unwrap()));
    assert!(
        one * other < 0.0 && (one - other).abs() > 30.0,
        "{one} {other}"
    );
    // No part turns far between two steps, the wheel included.
    for pair in steps.steps.windows(2) {
        assert!(super::turned(&pair[0], &pair[1]) <= FASTEST_DEG);
    }
}

#[test]
fn a_loop_without_a_wheel_is_moved_by_the_joint_that_ends_it() {
    // Four bars: a crank of 20 mm that turns by 40 degrees, a coupler of
    // 60 mm and a rocker of 40 mm, whose pin is 50 mm away.
    let along = (60.0_f64.powi(2) - 40.0_f64.powi(2) + 2900.0) / (2.0 * 2900f64.sqrt());
    let up = (3600.0 - along * along).sqrt();
    let (x, y) = (50.0 / 2900f64.sqrt(), -20.0 / 2900f64.sqrt());
    let head = [along * x - up * y, 20.0 + along * y + up * x, 0.0];
    let pin = |name: &str, sides, at, ends| link(name, Kind::Revolute, sides, (at, Z), ends);
    let links = [
        pin("elbow", ["coupler", "crank"], [0.0, 20.0, 0.0], None),
        pin("swing", ["rocker", ""], [50.0, 0.0, 0.0], None),
        pin("turn", ["crank", ""], [0.0; 3], Some([-20.0, 20.0])),
        pin("wrist", ["coupler", "rocker"], head, None),
    ];
    let places = placed(&["crank", "coupler", "rocker"]);
    let (found, open) = drives(&links, &places);
    assert!(open.is_empty());
    assert_eq!(names(&found), ["turn"]);
    let off = (found[0].lowest + 20.0).abs() + (found[0].highest - 20.0).abs();
    assert!(off < 1e-9, "{found:?}");

    // The rocker has no range of its own, but that of the crank ends its way.
    let track = Track::Joint {
        joint: "swing".into(),
        zero: 0.0,
    };
    let round = Drive {
        track,
        lowest: -ROUND_DEG,
        highest: ROUND_DEG,
        free: true,
        ..found[0].clone()
    };
    assert_eq!(locked(&links, &places, &found), []);
    let (swing, _) = travelled(&links, &places, &[], &round).unwrap();
    assert!(swing.highest - swing.lowest < 180.0, "{swing:?}");
    assert!(!swing.free && swing.ends().len() == 2);
}

#[test]
fn parts_that_do_not_meet_go_no_way_and_are_named() {
    let (mut links, places) = corner();
    // The lower arm reaches 110 mm further than the upper one.
    let ball = links.iter_mut().find(|link| link.name == "lower_out");
    ball.unwrap().axles.as_mut().unwrap().1.point = [0.0, 150.0, 10.0];
    let (found, open) = drives(&links, &places);
    assert_eq!(names(&found), ["roll"]);
    assert_eq!(open.len(), 1);
    assert_eq!(locked(&links, &places, &found), []);
    assert!(open[0].places.contains(&"lower".to_string()));
}

/// A push rod from the lower arm to a rocker. A rod that is only what the
/// other two are on stands still, as the project does (ACW-278).
#[test]
fn a_rod_that_no_joint_moves_locks_what_hangs_on_it() {
    let (corner, mut places) = corner();
    places.extend(placed(&["rod", "rocker"]));
    let tilt = Some([0.0, 80.0]);
    let linkage = |low: [&str; 2], high: [&str; 2]| {
        let mut links = corner.clone();
        let pivot = ([0.0, 0.0, 60.0], X);
        let ends = Some([-40.0, 40.0]);
        links.push(link("pivot", Kind::Revolute, ["rocker", ""], pivot, ends));
        let (below, above) = (([0.0, 30.0, 10.0], X), ([0.0, 20.0, 60.0], X));
        links.push(link("rod_low", Kind::Ball, low, below, tilt));
        links.push(link("rod_high", Kind::Ball, high, above, tilt));
        links
    };
    let links = linkage(["lower", "rod"], ["rocker", "rod"]);
    let (found, open) = drives(&links, &places);
    assert!(open.is_empty());
    // The rack still steers, so the count of drives alone says nothing.
    assert_eq!(names(&found), ["steer", "roll"]);
    let held = locked(&links, &places, &found);
    let joints: Vec<_> = held.iter().map(|one| one.joints.join(" ")).collect();
    assert_eq!(joints, ["lower_in upper_in", "pivot"]);
    // The rack is in the loop of the arms and moves, so it is not named.
    assert_eq!(held[0].places, ["lower", "upper"]);
    assert_eq!(held[1].places, ["rocker"]);
    assert!(held.iter().all(|one| one.still == ["rod"]), "{held:?}");

    // Screwed to the rod, the arm is held as well, and the joint has no axis.
    let mut screwed = links.clone();
    let low = screwed.iter_mut().find(|link| link.name == "rod_low");
    let low = low.unwrap();
    (low.kind, low.axles, low.range) = (Kind::Fixed, None, None);
    let (found, _) = drives(&screwed, &places);
    let held = locked(&screwed, &places, &found);
    assert_eq!(held[0].joints, ["lower_in", "upper_in"]);

    // A joint that waits for its part holds nothing: its loop was not solved.
    let mut waiting = links.clone();
    let tie = waiting.iter_mut().find(|link| link.name == "tie_out");
    tie.unwrap().axles = None;
    let (found, _) = drives(&waiting, &places);
    assert_eq!(names(&found), ["roll"]);
    let held = locked(&waiting, &places, &found);
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].joints, ["pivot"]);

    // Moved by one of its two joints, it goes along.
    let links = linkage(["rod", "lower"], ["rocker", "rod"]);
    let (found, open) = drives(&links, &places);
    assert!(open.is_empty());
    assert_eq!(names(&found), ["wheel", "steer", "roll"]);
    assert_eq!(locked(&links, &places, &found), []);
}

#[test]
fn a_shock_follows_and_a_joint_without_numbers_moves_nothing() {
    // A shock from the lower arm to the project, 40 mm above the hinge.
    let (mut links, mut places) = corner();
    places.insert("shock".into(), Pose::AS_MODELED);
    let rod = format!("shock{HALF}damper");
    let ball = |name: &str, sides, at| link(name, Kind::Ball, sides, (at, X), Some([0.0, 80.0]));
    links.push(ball("shock_in", ["shock", ""], [0.0, 0.0, 60.0]));
    links.push(ball("shock_out", [&rod, "lower"], [0.0, 20.0, 10.0]));
    let long = 20f64.hypot(50.0);
    let way = [0.0, 20.0 / long, -50.0 / long];
    let mut slide = link(
        &rod,
        Kind::Slider,
        [&rod, "shock"],
        ([0.0, 0.0, 60.0], way),
        Some([-8.0, 8.0]),
    );
    slide.zero = long;
    links.push(slide);
    links.push(Link {
        axles: None,
        ..link("lost", Kind::Revolute, ["cap", ""], ([0.0; 3], X), None)
    });
    places.insert("cap".into(), Pose::AS_MODELED);
    let (found, _) = drives(&links, &places);
    assert_eq!(names(&found), ["wheel", "steer", "roll"]);
    // Now the shock ends the lift.
    assert!(
        found[0].highest < 25.0 && found[0].lowest > -25.0,
        "{found:?}"
    );
}
