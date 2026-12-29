use super::*;
use crate::assembly::Matrix;
use crate::motion::{about_point, moved, travel};

const X: [f64; 3] = [1.0, 0.0, 0.0];
const Z: [f64; 3] = [0.0, 0.0, 1.0];

fn axle(point: [f64; 3], direction: [f64; 3]) -> Axle {
    Axle { point, direction }
}

/// A joint of `moves` on `on`, `""` for the project, at `at` on both.
fn link(name: &str, kind: Kind, moves: &str, on: &str, at: Axle, ends: [f64; 2]) -> Link {
    let free = ends[0] == ends[1];
    let [lowest, highest] = if free { [-180.0, 180.0] } else { ends };
    Link {
        name: name.into(),
        kind,
        moves: moves.into(),
        on: (!on.is_empty()).then(|| on.into()),
        axles: Some((at, at)),
        range: Some(Range {
            lowest,
            highest,
            free,
        }),
        zero: 0.0,
    }
}

/// Four bars on pins along Z: a crank of 20 mm on the project, a coupler of
/// 60 mm and a rocker of 40 mm, whose pin on the project is 50 mm away.
fn four_bars() -> Vec<Link> {
    // The rocker stands where circles about both pins meet.
    let (crank, foot) = ([0.0, 20.0, 0.0], [50.0, 0.0, 0.0]);
    let head = meet(crank, 60.0, foot, 40.0);
    let pin = |name: &str, moves: &str, on: &str, at| {
        link(name, Kind::Revolute, moves, on, axle(at, Z), [0.0; 2])
    };
    vec![
        pin("turn", "crank", "", [0.0; 3]),
        pin("elbow", "coupler", "crank", crank),
        pin("swing", "rocker", "", foot),
        pin("wrist", "coupler", "rocker", head),
    ]
}

/// The upper point that is `r` from `a` and `s` from `b`, all at height 0.
fn meet(a: [f64; 3], r: f64, b: [f64; 3], s: f64) -> [f64; 3] {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let long = dx.hypot(dy);
    let along = (r * r - s * s + long * long) / (2.0 * long);
    let up = (r * r - along * along).sqrt();
    let (x, y) = (dx / long, dy / long);
    [a[0] + along * x - up * y, a[1] + along * y + up * x, 0.0]
}

fn placed(places: &[&str]) -> BTreeMap<String, Pose> {
    let at = |place: &&str| ((*place).to_string(), Pose::AS_MODELED);
    places.iter().map(at).collect()
}

fn ask(positions: &[(&str, f64)]) -> Vec<Asked> {
    let asked = positions.iter();
    asked
        .map(|(joint, to)| Asked::joint(joint, &[*to]))
        .collect()
}

fn near(a: [f64; 3], b: [f64; 3], within: f64) {
    let off = a
        .iter()
        .zip(b)
        .fold(0.0_f64, |o, (a, b)| o.max((a - b).abs()));
    assert!(off < within, "{a:?} is {off} from {b:?}");
}

/// The two sides of every joint but the sliders, once the parts stand as
/// `there` says.
fn sides(links: &[Link], there: &Moved) -> Vec<(String, [f64; 3], [f64; 3])> {
    let pose = |piece: Option<&String>| {
        let pose = piece.and_then(|piece| there.poses.get(piece));
        *pose.unwrap_or(&Pose::AS_MODELED)
    };
    let links = links.iter().filter(|link| link.kind != Kind::Slider);
    let ends = links.map(|link| {
        let (at, on) = link.axles.unwrap();
        let moves = pose(Some(&link.moves)).apply(at.point);
        (
            link.name.clone(),
            moves,
            pose(link.on.as_ref()).apply(on.point),
        )
    });
    ends.collect()
}

#[test]
fn whoever_moves_one_joint_of_a_loop_moves_them_all() {
    let links = four_bars();
    let places = placed(&["crank", "coupler", "rocker"]);
    let still = moved(&links, &places, &[]);
    assert!(still.poses.is_empty() && still.follows.is_empty());
    assert_eq!(still.positions.len(), 4);
    assert!(still.positions.values().all(|at| at[0].abs() < 1e-9));

    let there = moved(&links, &places, &ask(&[("turn", 35.0)]));
    let crank = about_point(&crate::motion::turn(Z, 35.0), [0.0; 3]).apply([0.0, 20.0, 0.0]);
    let head = meet(crank, 60.0, [50.0, 0.0, 0.0], 40.0);
    near(
        there.poses["rocker"].apply(links[3].axles.unwrap().0.point),
        head,
        1e-6,
    );
    for (name, a, b) in sides(&links, &there) {
        near(a, b, 1e-6);
        assert!(there.positions.contains_key(&name));
    }
    // The other way round it is the same.
    let swung = there.positions["swing"][0];
    let back = moved(&links, &places, &ask(&[("swing", swung)]));
    assert!((back.positions["turn"][0] - 35.0).abs() < 1e-6);
    // Two joints of a loop with one freedom: the last one counts.
    let both = moved(&links, &places, &ask(&[("swing", swung), ("turn", 10.0)]));
    assert!((both.positions["turn"][0] - 10.0).abs() < 1e-9);
    assert_eq!(both, moved(&links, &places, &ask(&[("turn", 10.0)])));
}

/// The loop stands on a turntable, and a lamp hangs on its coupler.
#[test]
fn a_loop_goes_along_with_what_it_hangs_on() {
    let mut links = four_bars();
    links[0].on = Some("table".into());
    links[2].on = Some("table".into());
    let table = axle([9.0, -4.0, 0.0], Z);
    let lamp = axle([5.0, 40.0, 0.0], X);
    links.push(link(
        "lamp",
        Kind::Revolute,
        "lamp",
        "coupler",
        lamp,
        [-30.0, 30.0],
    ));
    links.push(link("table", Kind::Revolute, "table", "", table, [0.0; 2]));
    let places = placed(&["crank", "coupler", "rocker", "table", "lamp"]);
    let turned = ask(&[("lamp", 45.0), ("turn", 35.0), ("table", 70.0)]);
    let there = moved(&links, &places, &turned);
    assert_eq!(there.positions["lamp"], [30.0]);
    for (_, a, b) in sides(&links, &there) {
        near(a, b, 1e-6);
    }
    // On the table all is as without it.
    let table = there.poses["table"];
    let alone = moved(&links, &places, &ask(&[("lamp", 30.0), ("turn", 35.0)]));
    for piece in ["crank", "coupler", "rocker", "lamp"] {
        let seen = there.poses[piece].seen_from(&table);
        near(seen.move_mm, alone.poses[piece].move_mm, 1e-6);
    }
    assert_eq!(there.stopped, None);
}

#[test]
fn a_loop_says_what_stops_it() {
    let mut links = four_bars();
    let places = placed(&["crank", "coupler", "rocker"]);
    // The crank and the coupler in line reach 80 mm, which is less than the
    // 90 mm to the furthest point of the rocker's circle.
    let far = moved(&links, &places, &ask(&[("swing", -170.0)]));
    assert_eq!(far.stopped, Some(Stopped::Reach));
    assert!(far.positions["swing"][0] > -170.0);
    // With an end on the elbow that is what stops it, and the elbow is there.
    let end = far.positions["elbow"][0] / 2.0;
    links[1].range = Some(Range {
        lowest: end.min(0.0),
        highest: end.max(0.0),
        free: false,
    });
    let held = moved(&links, &places, &ask(&[("swing", -170.0)]));
    let stopped = Stopped::Joint {
        joint: "elbow".into(),
        highest: end > 0.0,
    };
    assert_eq!(held.stopped, Some(stopped));
    assert!((held.positions["elbow"][0] - end).abs() < 1e-3, "{held:?}");
    // Its own end is one too, in a loop and out of one.
    links[1].range = links[0].range;
    links[2].range = Some(Range {
        lowest: -1.0,
        highest: 1.0,
        free: false,
    });
    for links in [&links[..], &links[2..3]] {
        let there = moved(links, &places, &ask(&[("swing", 5.0)]));
        let stopped = Stopped::Joint {
            joint: "swing".into(),
            highest: true,
        };
        assert_eq!(there.stopped, Some(stopped));
        assert!((there.positions["swing"][0] - 1.0).abs() < 1e-6);
    }
}

/// The coupler grew by 3 mm, and by 200.
#[test]
fn a_part_of_another_length_is_brought_in_or_named() {
    let grown = |by: f64| {
        let mut links = four_bars();
        let (at, on) = links[3].axles.unwrap();
        let elbow = links[1].axles.unwrap().0.point;
        let long = (at.point[0] - elbow[0]).hypot(at.point[1] - elbow[1]);
        let point = std::array::from_fn(|i| at.point[i] + (at.point[i] - elbow[i]) * by / long);
        links[3].axles = Some((axle(point, Z), on));
        links.push(link(
            "lamp",
            Kind::Revolute,
            "lamp",
            "",
            axle([0.0; 3], X),
            [0.0; 2],
        ));
        links
    };
    let places = placed(&["crank", "coupler", "rocker", "lamp"]);
    let links = grown(3.0);
    let there = moved(&links, &places, &ask(&[("turn", 20.0)]));
    assert!(there.open.is_empty());
    for (_, a, b) in sides(&links, &there) {
        near(a, b, 1e-6);
    }
    // Too long for the two pins it is on: they stay, and the rest moves.
    let there = moved(
        &grown(200.0),
        &places,
        &ask(&[("turn", 20.0), ("lamp", 20.0)]),
    );
    let [open] = there.open.as_slice() else {
        panic!("{:?}", there.open)
    };
    assert_eq!(open.places, ["coupler", "crank", "rocker"]);
    assert!(open.gap_mm > 50.0, "{open:?}");
    assert_eq!(there.poses.keys().collect::<Vec<_>>(), ["lamp"]);
}

/// A wheel's bore is 2 mm beside its axle and leans by 5 degrees.
#[test]
fn the_part_comes_to_the_one_it_hangs_on() {
    let (sin, cos) = f64::to_radians(5.0).sin_cos();
    let (own, on) = (
        axle([2.0, 0.0, 7.0], [sin, 0.0, cos]),
        axle([0.0, 0.0, 7.0], Z),
    );
    let mut wheel = link("spin", Kind::Revolute, "wheel", "", on, [0.0; 2]);
    wheel.axles = Some((own, on));
    let places = placed(&["wheel"]);
    for angle in [0.0, 40.0] {
        let there = moved(
            std::slice::from_ref(&wheel),
            &places,
            &ask(&[("spin", angle)]),
        );
        assert_eq!(there.positions["spin"], [angle]);
        let pose = there.poses["wheel"];
        near(pose.apply(own.point), on.point, 1e-9);
        let turned = |rotation: &Matrix, way| crate::assembly::times(rotation, way);
        near(turned(&pose.rotation, own.direction), Z, 1e-9);
    }
}

/// The eye of a rod stands 10 degrees off the pin it is on. Its ball gives 15.
#[test]
fn a_ball_counts_its_tilt_from_the_axis_of_the_other_part() {
    let (sin, cos) = f64::to_radians(10.0).sin_cos();
    let (own, on) = (axle([5.0; 3], [sin, 0.0, cos]), axle([5.0; 3], Z));
    let mut eye = link("eye", Kind::Ball, "rod", "", on, [0.0, 15.0]);
    eye.axles = Some((own, on));
    let places = placed(&["rod"]);
    let still = moved(std::slice::from_ref(&eye), &places, &[]);
    assert!(still.poses.is_empty(), "{:?}", still.poses);
    near(
        still.positions["eye"].clone().try_into().unwrap(),
        [10.0, 0.0, 0.0],
        1e-9,
    );
    let far = [Asked::joint("eye", &[40.0, 0.0, 0.0])];
    let there = moved(std::slice::from_ref(&eye), &places, &far);
    assert_eq!(there.positions["eye"][0], 15.0);
    let (sin, cos) = f64::to_radians(15.0).sin_cos();
    let way = crate::assembly::times(&there.poses["rod"].rotation, own.direction);
    near(way, [sin, 0.0, cos], 1e-9);
}

/// A shock of 80 mm along X on two eyes, whose rod is a half of its own.
#[test]
fn a_shock_is_two_halves_and_its_length_is_its_position() {
    let slides = |lowest, highest| {
        let (housing, rod) = ("shock", "shock/damper");
        let mut link = link(
            "shock/damper",
            Kind::Slider,
            rod,
            housing,
            axle([0.0; 3], X),
            [lowest, highest],
        );
        link.zero = 80.0;
        link
    };
    let ball = |name: &str, moves: &str, on: &str, at| {
        link(name, Kind::Ball, moves, on, axle(at, Z), [0.0, 20.0])
    };
    // By itself it stands still, and only its rod moves.
    let places = placed(&["shock", "arm"]);
    let there = moved(
        &[slides(-10.0, 5.0)],
        &places,
        &ask(&[("shock/damper", 60.0)]),
    );
    assert_eq!(there.positions["shock/damper"], [70.0]);
    assert_eq!(there.poses.keys().collect::<Vec<_>>(), ["shock/damper"]);
    near(
        there.poses["shock/damper"].move_mm,
        [-10.0, 0.0, 0.0],
        1e-12,
    );

    // Between the car and an arm it is as long as the arm lets it be.
    let links = [
        ball("back", "shock", "", [0.0; 3]),
        ball("front", "shock/damper", "arm", [80.0, 0.0, 0.0]),
        link(
            "arm",
            Kind::Revolute,
            "arm",
            "",
            axle([80.0, -30.0, 0.0], Z),
            [-90.0, 90.0],
        ),
        slides(-10.0, 5.0),
    ];
    let there = moved(&links, &places, &ask(&[("arm", 10.0)]));
    for (_, a, b) in sides(&links, &there) {
        near(a, b, 1e-6);
    }
    let (sin, cos) = f64::to_radians(10.0).sin_cos();
    let head = [80.0 - 30.0 * sin, -30.0 + 30.0 * cos];
    let long = head[0].hypot(head[1]);
    assert!((there.positions["shock/damper"][0] - long).abs() < 1e-6);
    assert_eq!(
        there.follows,
        BTreeSet::from(["back".into(), "front".into()])
    );
    // The arm goes no further than the shock's shortest and longest.
    for (to, length, highest) in [(80.0, 70.0, false), (-80.0, 85.0, true)] {
        let there = moved(&links, &places, &ask(&[("arm", to)]));
        assert!((there.positions["shock/damper"][0] - length).abs() < 1e-3);
        let stopped = Stopped::Joint {
            joint: "shock/damper".into(),
            highest,
        };
        assert_eq!(there.stopped, Some(stopped));
    }
    // And whoever makes the shock shorter moves the arm.
    let there = moved(&links, &places, &ask(&[("shock/damper", 75.0)]));
    assert!((there.positions["shock/damper"][0] - 75.0).abs() < 1e-9);
    assert!(there.positions["arm"][0] > 5.0);
}

#[test]
fn the_groups_go_from_the_project_outwards() {
    // A cap on a wheel on a loop, given from the outside in.
    let joints = [
        ("cap", Some("wheel")),
        ("wheel", Some("a")),
        ("b", Some("a")),
        ("a", None),
        ("b", Some("chassis")),
        ("lost", Some("found")),
        ("found", Some("lost")),
    ];
    let graph = Graph::of(&joints);
    assert_eq!(graph.groups, [vec![2, 3, 4], vec![1], vec![0]]);
    assert!(graph.holds("cap") && graph.holds("chassis") && graph.holds("nobody"));
    assert!(!graph.holds("lost") && !graph.holds("found"));
    assert_eq!(graph.carried(2), BTreeSet::from(["a", "b", "cap", "wheel"]));
    assert_eq!(graph.carried(1), BTreeSet::from(["cap", "wheel"]));
}

/// Two arms of 40 mm on `on` hold a wheel, whose centre is 12 mm out from
/// them, at [`WHEEL`].
fn two_arms(on: &str) -> Vec<Link> {
    let arm = |name: &str, z| {
        let joint = |end: &str, moves: &str, on: &str, y, ends| {
            let at = axle([0.0, y, z], X);
            link(
                &format!("{name}_{end}"),
                Kind::Revolute,
                moves,
                on,
                at,
                ends,
            )
        };
        [
            joint("in", name, on, 0.0, [-50.0, 50.0]),
            joint("out", "upright", name, 40.0, [0.0; 2]),
        ]
    };
    let mut links: Vec<Link> = arm("lower", 10.0)
        .into_iter()
        .chain(arm("upper", 30.0))
        .collect();
    let spin = axle(WHEEL, [0.0, 1.0, 0.0]);
    let free = [0.0; 2];
    links.push(link("spin", Kind::Revolute, "wheel", "upright", spin, free));
    links
}

const WHEEL: [f64; 3] = [0.0, 52.0, 20.0];

#[test]
fn a_place_on_a_loop_is_lifted_and_says_how_far_it_went() {
    let mut links = two_arms("");
    let spin = axle(WHEEL, [0.0, 1.0, 0.0]);
    links.push(link("lamp", Kind::Revolute, "lamp", "", spin, [0.0; 2]));
    let mut places = placed(&["lower", "upper", "upright", "wheel", "lamp"]);
    places.get_mut("wheel").unwrap().move_mm = WHEEL;
    for up in [15.0, -15.0] {
        let asked = [Asked::joint("spin", &[33.0]), Asked::lift("wheel", up)];
        let there = moved(&links, &places, &asked);
        assert_eq!(there.stopped, None);
        // The arms are as long as each other, so the wheel stays upright.
        let out = 40.0 - (40.0_f64.powi(2) - up * up).sqrt();
        near(
            there.poses["wheel"].move_mm,
            [0.0, 52.0 - out, 20.0 + up],
            1e-6,
        );
        assert!((there.lifts["wheel"] - up).abs() < 1e-6);
        assert_eq!(there.positions["spin"], [33.0]);
        let angle = (up / 40.0).asin().to_degrees();
        assert!((there.positions["lower_in"][0] - angle).abs() < 1e-6);
        // The ones on a loop can be lifted, and the lamp cannot.
        let lifted: Vec<&String> = there.lifts.keys().collect();
        assert_eq!(lifted, ["lower", "upper", "upright", "wheel"]);
    }
    let there = moved(&links, &places, &[Asked::lift("wheel", 39.0)]);
    let Some(Stopped::Joint { joint, highest }) = there.stopped else {
        panic!("{:?}", there.stopped)
    };
    assert!(joint.ends_with("_in") && highest, "{joint}");
    let top = 40.0 * f64::to_radians(50.0).sin();
    assert!((there.lifts["wheel"] - top).abs() < 1e-3);
    // Its whole travel, wherever it is now, with the wheel turned.
    let asked = [Asked::lift("wheel", 3.0), Asked::joint("spin", &[33.0])];
    let travel = travel(&links, &places, &asked, "wheel").unwrap();
    assert!((travel.highest - top).abs() < 1e-3 && (travel.lowest + top).abs() < 1e-3);
    let at = |highest: bool| travel.ends[usize::from(highest)].clone().unwrap();
    assert!(matches!(at(true), Stopped::Joint { highest: true, .. }));
    assert!(matches!(at(false), Stopped::Joint { highest: false, .. }));
    assert_eq!(super::super::travel(&links, &places, &asked, "lamp"), None);
    // What cannot be lifted stays, and so does all that has no number.
    for asked in [Asked::lift("lamp", 5.0), Asked::lift("wheel", f64::NAN)] {
        assert!(moved(&links, &places, &[asked]).poses.is_empty());
    }
}

#[test]
fn up_stays_up_when_the_loop_hangs_on_a_part_that_turned() {
    let mut links = two_arms("frame");
    let roll = axle([0.0, -30.0, 5.0], X);
    links.push(link("roll", Kind::Revolute, "frame", "", roll, [0.0; 2]));
    let mut places = placed(&["frame", "lower", "upper", "upright", "wheel"]);
    places.get_mut("wheel").unwrap().move_mm = WHEEL;
    for rolled in [0.0, 30.0, -70.0, 180.0] {
        let roll = Asked::joint("roll", &[rolled]);
        let before = moved(&links, &places, std::slice::from_ref(&roll));
        let there = moved(&links, &places, &[roll, Asked::lift("wheel", 5.0)]);
        let height = |there: &Moved| there.poses.get("wheel").map_or(WHEEL, |at| at.move_mm)[2];
        let up = height(&there) - height(&before);
        assert!((up - 5.0).abs() < 1e-6, "{rolled}: up by {up}");
        assert!((there.lifts["wheel"] - 5.0).abs() < 1e-6);
        assert!(before.lifts["wheel"].abs() < 1e-6);
    }
    // With the arms upright the wheel goes to and fro, and not up.
    let roll = Asked::joint("roll", &[90.0]);
    let there = moved(&links, &places, &[roll.clone(), Asked::lift("wheel", 5.0)]);
    assert!(!there.lifts.contains_key("wheel"));
    assert_eq!(there, moved(&links, &places, &[roll]));
}

#[test]
fn what_is_asked_reads_from_the_window() {
    let read = |text| serde_json::from_str::<Asked>(text);
    let joint = read(r#"{ "joint": "steer", "position": [3.5] }"#).unwrap();
    assert_eq!(joint, Asked::joint("steer", &[3.5]));
    let lift = read(r#"{ "place": "wheel_fl", "up_mm": -4 }"#).unwrap();
    assert_eq!(lift, Asked::lift("wheel_fl", -4.0));
    assert!(read(r#"{ "place": "wheel_fl", "position": [4] }"#).is_err());
}
