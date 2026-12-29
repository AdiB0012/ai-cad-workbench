//! How the wheels of a vehicle stand on their joints (F-412; architecture,
//! "Steering and wheel angles"): camber, toe, caster and king-pin angle,
//! measured where the parts stand.
//!
//! **A wheel** is a place that turns all the way round about a near level
//! axis, on a part that a joint moves and can turn about another axis than the
//! wheel's own: its upright. A gear turns that way too, but on a part that
//! stays, or on a motor mount that swings about an axis beside it or slides.
//! A part that no joint moves stays where it is ([`moved`](super::moved)), so
//! it is no upright.
//!
//! **Its steering axis** is the upright one that its upright turns about. That
//! is a joint of its own, or the line through the two balls that hold it on
//! its wishbones. A wishbone is hinged; a tie rod or a push rod hangs on
//! balls at both ends, so it holds no upright.
//!
//! **The signs** are the ones of the trade (ISO 8855 for the angles of a
//! wheel): camber is below zero when the top of the wheel leans in, toe above
//! zero when its front points in, caster above zero when the steering axis
//! leans back at its top, and the king-pin angle above zero when it leans in
//! there.
//!
//! The tests hold the angles against two published sources, both read
//! 2026-12-29:
//!
//! - Hunter Engineering, white paper on measuring caster, on the camber of a
//!   wheel that steers
//!   (<https://rennlist.com/forums/attachments/928-forum/1317404d1602722988-home-diy-alignment-master-thread-hunter-caster-white-paper.pdf>).
//! - Firgelli Automations, "Double Wishbone Suspension Mechanism", on the
//!   camber of a wheel that goes up
//!   (<https://www.firgelliauto.com/blogs/mechanisms/double-wishbone-suspension>).

use std::collections::BTreeMap;

use serde::Serialize;

use super::{Axle, Kind, Link, Moved};
use crate::assembly::{Pose, dot, times};

/// How much a wheel's axis may lean from level where the parts stand, as the
/// sine of 30 degrees.
const LEVEL: f64 = 0.5;

/// How far apart two directions are that count as one, as the sine of 0.06
/// degrees.
const SAME: f64 = 1e-3;

/// Two wheels are on one axle when one is no further ahead than this, in mm.
const BESIDE_MM: f64 = 20.0;

/// How a wheel stands, in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct WheelAngles {
    pub camber_deg: f64,
    /// With a steered wheel, how far it is turned in.
    pub toe_deg: f64,
    /// Of its steering axis. A wheel that is not steered has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caster_deg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kingpin_deg: Option<f64>,
}

/// Which way a vehicle drives whose rear and front axle are at these points:
/// along X or along Y.
pub fn drives([rear, front]: [[f64; 3]; 2]) -> Option<[f64; 3]> {
    let [x, y] = [front[0] - rear[0], front[1] - rear[1]];
    if x == 0.0 && y == 0.0 {
        None
    } else if x.abs() >= y.abs() {
        Some([x.signum(), 0.0, 0.0])
    } else {
        Some([0.0, y.signum(), 0.0])
    }
}

/// Every wheel by its place, with the joints as `moved` left them. `forward`
/// is the way the vehicle drives, a level unit vector ([`drives`]). Without
/// it, it drives across the axes of its wheels, the positive way.
pub fn wheel_angles(
    links: &[Link],
    placed: &BTreeMap<String, Pose>,
    moved: &Moved,
    forward: Option<[f64; 3]>,
) -> BTreeMap<String, WheelAngles> {
    // The way each piece went from its place.
    let went = |piece: &str| {
        let stands = moved.poses.get(piece)?;
        let place = placed.get(super::moved::place_of(piece))?;
        Some(stands.then(&Pose::AS_MODELED.seen_from(place)))
    };
    let there = |piece: &str, axle: Axle| {
        let way = went(piece).unwrap_or(Pose::AS_MODELED);
        Axle {
            point: way.apply(axle.point),
            direction: times(&way.rotation, axle.direction),
        }
    };
    let wheels: Vec<(&Link, &str, Axle)> = links
        .iter()
        .filter_map(|link| {
            let on = link.on.as_deref()?;
            let (_, axle) = link.axles?;
            let turns = link.kind == Kind::Revolute && link.range.is_some_and(|range| range.free);
            let level = axle.direction[2].abs() <= LEVEL;
            let tilts = links
                .iter()
                .any(|other| other.moves == on && tilts(other, axle.direction));
            (turns && level && tilts).then(|| (link, on, there(on, axle)))
        })
        .collect();
    let forward = forward.unwrap_or_else(|| {
        let lies = |i: usize| {
            wheels
                .iter()
                .map(|(_, _, a)| a.direction[i].abs())
                .sum::<f64>()
        };
        if lies(1) >= lies(0) {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        }
    });
    let left = [-forward[1], forward[0], 0.0];
    let across = |axle: &Axle| dot(axle.point, left);
    let ahead = |axle: &Axle| dot(axle.point, forward);
    wheels
        .iter()
        .map(|(link, on, axle)| {
            // Half way to the furthest wheel beside it is the middle of the
            // vehicle. A wheel alone counts from the project's own.
            let beside = wheels
                .iter()
                .filter(|(_, _, other)| (ahead(other) - ahead(axle)).abs() <= BESIDE_MM)
                .map(|(_, _, other)| across(other))
                .max_by(|a, b| {
                    let far = |at: &f64| (at - across(axle)).abs();
                    far(a).total_cmp(&far(b))
                })
                .filter(|other| (other - across(axle)).abs() > BESIDE_MM);
            let middle = beside.map_or(0.0, |other| f64::midpoint(other, across(axle)));
            let out = if across(axle) >= middle { 1.0 } else { -1.0 };
            let outward = left.map(|c| c * out);
            let spin = pointing(axle.direction, outward);
            let steers = steering_axis(links, on, &there).map(|way| pointing(way, [0.0, 0.0, 1.0]));
            let lean =
                |way: [f64; 3], toward: [f64; 3]| -dot(way, toward).atan2(way[2]).to_degrees();
            let angles = WheelAngles {
                camber_deg: clean(-spin[2].clamp(-1.0, 1.0).asin().to_degrees()),
                toe_deg: clean(dot(spin, forward).atan2(dot(spin, outward)).to_degrees()),
                caster_deg: steers.map(|way| clean(lean(way, forward))),
                kingpin_deg: steers.map(|way| clean(lean(way, outward))),
            };
            (link.moves.clone(), angles)
        })
        .collect()
}

/// `way` or its reverse, whichever points toward `toward`.
fn pointing(way: [f64; 3], toward: [f64; 3]) -> [f64; 3] {
    if dot(way, toward) < 0.0 {
        way.map(|c| -c)
    } else {
        way
    }
}

/// No "-0" for a wheel that stands straight.
fn clean(degrees: f64) -> f64 {
    (degrees * 1e9).round() / 1e9 + 0.0
}

fn touches(link: &Link, piece: &str) -> bool {
    link.moves == piece || link.on.as_deref() == Some(piece)
}

/// Whether `link` can turn a wheel with this axis to another direction.
fn tilts(link: &Link, wheel: [f64; 3]) -> bool {
    match link.kind {
        Kind::Fixed | Kind::Slider => false,
        Kind::Ball => true,
        Kind::Revolute => link.axles.is_none_or(|(own, _)| {
            let along = dot(own.direction, wheel);
            1.0 - along * along > SAME * SAME
        }),
    }
}

/// The axis the upright `piece` steers about, where it is now. None for one
/// that does not steer.
fn steering_axis(
    links: &[Link],
    piece: &str,
    there: &impl Fn(&str, Axle) -> Axle,
) -> Option<[f64; 3]> {
    let holds = links.iter().filter(|link| touches(link, piece));
    let mut balls = Vec::new();
    for link in holds {
        let Some((own, on)) = link.axles else {
            continue;
        };
        let axle = there(piece, if link.moves == piece { own } else { on });
        // What spins on the upright turns on it, and does not turn it.
        let spins = link.moves != piece && link.range.is_some_and(|range| range.free);
        match link.kind {
            Kind::Revolute if axle.direction[2].abs() > LEVEL && !spins => {
                return Some(axle.direction);
            }
            Kind::Ball => {
                let other = if link.moves == piece {
                    link.on.as_deref()
                } else {
                    Some(link.moves.as_str())
                };
                let hinged = other.is_none_or(|other| {
                    links
                        .iter()
                        .any(|link| link.kind == Kind::Revolute && touches(link, other))
                });
                if hinged {
                    balls.push(axle.point);
                }
            }
            _ => {}
        }
    }
    let [a, b] = balls.as_slice() else {
        return None;
    };
    let way: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
    let far = dot(way, way).sqrt();
    (far > 1e-6).then(|| way.map(|c| c / far))
}

#[cfg(test)]
mod tests {
    use super::super::{Asked, Range, moved};
    use super::*;

    const FORWARD: Option<[f64; 3]> = Some([1.0, 0.0, 0.0]);

    fn near(value: f64, wanted: f64, within: f64) {
        assert!(
            (value - wanted).abs() <= within,
            "{value} is not {wanted} within {within}"
        );
    }

    fn joint(kind: Kind, name: &str, ends: (&str, &str), point: [f64; 3], way: [f64; 3]) -> Link {
        let axle = Axle {
            point,
            direction: way,
        };
        let (lowest, highest) = match kind {
            Kind::Ball => (0.0, 60.0),
            _ => (-60.0, 60.0),
        };
        Link {
            name: name.into(),
            kind,
            moves: ends.0.into(),
            on: (!ends.1.is_empty()).then(|| ends.1.into()),
            axles: Some((axle, axle)),
            range: Some(Range {
                lowest,
                highest,
                free: name.starts_with("spin"),
            }),
            zero: 0.0,
        }
    }

    fn places(links: &[Link]) -> BTreeMap<String, Pose> {
        links
            .iter()
            .map(|link| (link.moves.clone(), Pose::AS_MODELED))
            .collect()
    }

    fn at(links: &[Link], asked: &[Asked]) -> BTreeMap<String, WheelAngles> {
        let placed = places(links);
        let there = moved(links, &placed, asked);
        assert!(there.open.is_empty(), "{:?}", there.open);
        wheel_angles(links, &placed, &there, FORWARD)
    }

    fn unit(way: [f64; 3]) -> [f64; 3] {
        let far = dot(way, way).sqrt();
        way.map(|c| c / far)
    }

    /// The left wheel on an upright that steers about one king pin.
    fn steered(caster: f64, kingpin: f64, camber: f64) -> Vec<Link> {
        let tan = |deg: f64| deg.to_radians().tan();
        let pin = unit([-tan(caster), -tan(kingpin), 1.0]);
        let (sin, cos) = camber.to_radians().sin_cos();
        vec![
            joint(
                Kind::Revolute,
                "steer",
                ("upright", ""),
                [0.0, 100.0, 50.0],
                pin,
            ),
            joint(
                Kind::Revolute,
                "spin",
                ("wheel", "upright"),
                [0.0, 120.0, 50.0],
                [0.0, cos, -sin],
            ),
        ]
    }

    /// Hunter Engineering's white paper on measuring caster gives the camber
    /// of a steered wheel in a closed form, with C the camber, K the caster,
    /// S the king-pin angle, T the toe and C0 the camber at zero toe:
    /// sin C = (cos C0 - cos C cos T) tan S - cos C sin T tan K + sin C0.
    #[test]
    fn a_steered_wheel_has_the_camber_of_the_published_formula() {
        for (caster, kingpin, camber) in [(4.0, 0.0, 0.0), (7.0, 12.0, -1.5), (-3.0, 5.0, 2.0)] {
            let links = steered(caster, kingpin, camber);
            for turn in [-40.0, -25.0, -10.0, 0.0, 10.0, 20.0, 35.0] {
                let wheel = at(&links, &[Asked::joint("steer", &[turn])])["wheel"];
                near(wheel.caster_deg.unwrap(), caster, 1e-9);
                near(wheel.kingpin_deg.unwrap(), kingpin, 1e-9);
                let [c, k, s, t, c0] =
                    [wheel.camber_deg, caster, kingpin, wheel.toe_deg, camber].map(f64::to_radians);
                let formula = (c0.cos() - c.cos() * t.cos()) * s.tan()
                    - c.cos() * t.sin() * k.tan()
                    + c0.sin();
                near(formula.asin().to_degrees(), wheel.camber_deg, 1e-6);
                if turn == 0.0 {
                    near(wheel.camber_deg, camber, 1e-9);
                    near(wheel.toe_deg, 0.0, 1e-9);
                } else {
                    // Turned to the left, the left wheel's front points out.
                    assert!(wheel.toe_deg * turn < 0.0);
                }
            }
        }
    }

    /// A double wishbone suspension as Firgelli's example has it: the upper
    /// arm 300 mm long, the lower one 450 mm, their balls 250 mm apart, and
    /// the wheel's middle half way between them and 70 mm outside. A bump of
    /// 50 mm of the lower ball leans the wheel in by 0.323 degrees and moves
    /// its middle up by 50.39 mm.
    fn wishbones() -> Vec<Link> {
        let (low, high) = ([0.0, 600.0, 200.0], [0.0, 600.0, 450.0]);
        let along = [1.0, 0.0, 0.0];
        let up = [0.0, 0.0, 1.0];
        vec![
            joint(
                Kind::Revolute,
                "low_in",
                ("low", ""),
                [0.0, 150.0, 200.0],
                along,
            ),
            joint(
                Kind::Revolute,
                "high_in",
                ("high", ""),
                [0.0, 300.0, 450.0],
                along,
            ),
            joint(Kind::Ball, "low_out", ("upright", "low"), low, up),
            joint(Kind::Ball, "high_out", ("upright", "high"), high, up),
            joint(
                Kind::Ball,
                "tie_out",
                ("tie", "upright"),
                [-80.0, 600.0, 200.0],
                up,
            ),
            joint(Kind::Ball, "tie_in", ("tie", ""), [-80.0, 150.0, 200.0], up),
            joint(
                Kind::Revolute,
                "spin",
                ("wheel", "upright"),
                [0.0, 670.0, 325.0],
                [0.0, 1.0, 0.0],
            ),
        ]
    }

    #[test]
    fn a_wishbone_suspension_leans_as_the_published_example_does() {
        let links = wishbones();
        let placed = places(&links);
        let rest = at(&links, &[])["wheel"];
        assert_eq!((rest.camber_deg, rest.toe_deg), (0.0, 0.0));
        assert_eq!((rest.caster_deg, rest.kingpin_deg), (Some(0.0), Some(0.0)));
        // Up by 50 mm at the ball of the lower arm.
        let turn = (50.0_f64 / 450.0).asin().to_degrees();
        let there = moved(&links, &placed, &[Asked::joint("low_in", &[turn])]);
        let wheel = wheel_angles(&links, &placed, &there, FORWARD)["wheel"];
        near(wheel.camber_deg, -0.323, 0.001);
        let middle = there.poses["wheel"].apply([0.0, 670.0, 325.0]);
        near(middle[2] - 325.0, 50.39, 0.01);
        // The upright leans in with its wheel. The tie rod is as long as the
        // lower arm and beside it, so the wheel does not steer.
        near(wheel.kingpin_deg.unwrap(), -wheel.camber_deg, 1e-6);
        near(wheel.toe_deg, 0.0, 0.001);
    }

    /// Left and right are mirror images, whichever way the car drives, and a
    /// pair of wheels far from the project's middle has its own.
    #[test]
    fn both_sides_have_the_same_signs() {
        let mirrored = |far: f64| {
            let mut links = steered(5.0, 8.0, -2.0);
            for mut link in steered(5.0, 8.0, -2.0) {
                let mirror = |[x, y, z]: [f64; 3]| [x, -y, z];
                if let Some((own, on)) = &mut link.axles {
                    for axle in [own, on] {
                        *axle = Axle {
                            point: mirror(axle.point),
                            direction: mirror(axle.direction),
                        };
                    }
                }
                link.name += "_right";
                link.moves += "_right";
                link.on = link.on.map(|on| on + "_right");
                links.push(link);
            }
            for link in &mut links {
                if let Some((own, on)) = &mut link.axles {
                    own.point[1] += far;
                    on.point[1] += far;
                }
            }
            links
        };
        for far in [0.0, 400.0] {
            let wheels = at(&mirrored(far), &[]);
            let [left, right] = [wheels["wheel"], wheels["wheel_right"]];
            for wheel in [left, right] {
                near(wheel.camber_deg, -2.0, 1e-9);
                near(wheel.kingpin_deg.unwrap(), 8.0, 1e-9);
                near(wheel.caster_deg.unwrap(), 5.0, 1e-9);
            }
        }
        // Driving the other way, what leaned back leans ahead.
        let links = mirrored(0.0);
        let placed = places(&links);
        let there = moved(&links, &placed, &[]);
        let wheel = wheel_angles(&links, &placed, &there, Some([-1.0, 0.0, 0.0]))["wheel"];
        near(wheel.caster_deg.unwrap(), -5.0, 1e-9);
        near(wheel.camber_deg, -2.0, 1e-9);
    }

    #[test]
    fn a_vehicle_drives_from_its_rear_to_its_front_axle() {
        let rear = [-100.0, 3.0, 40.0];
        assert_eq!(drives([rear, [90.0, 0.0, 40.0]]), FORWARD);
        assert_eq!(
            drives([rear, [-110.0, -200.0, 40.0]]),
            Some([0.0, -1.0, 0.0])
        );
        assert_eq!(drives([rear, rear]), None);
        // Nobody says so: across the wheels' axes.
        let links = steered(5.0, 8.0, -2.0);
        let placed = places(&links);
        let there = moved(&links, &placed, &[]);
        assert_eq!(
            wheel_angles(&links, &placed, &there, None),
            wheel_angles(&links, &placed, &there, FORWARD)
        );
    }

    /// The two halves of a joint may be named either way round. A part that
    /// only carries others and that no joint moves stays, so it is no upright.
    #[test]
    fn an_upright_is_a_part_that_a_joint_moves() {
        let reversed = |names: &[&str]| {
            let mut links = wishbones();
            for link in &mut links {
                if names.contains(&link.name.as_str()) {
                    let on = link.on.replace(link.moves.clone());
                    link.moves = on.unwrap();
                    link.axles = link.axles.map(|(own, on)| (on, own));
                }
            }
            links
        };
        let up = [Asked::joint("low_in", &[4.0])];
        let wanted = at(&wishbones(), &up)["wheel"];
        for one in ["low_out", "high_out"] {
            let wheel = at(&reversed(&[one]), &up)["wheel"];
            near(wheel.camber_deg, wanted.camber_deg, 1e-6);
            near(
                wheel.kingpin_deg.unwrap(),
                wanted.kingpin_deg.unwrap(),
                1e-6,
            );
        }
        let both = reversed(&["low_out", "high_out"]);
        let there = moved(&both, &places(&both), &up);
        assert!(!there.poses.contains_key("upright") && !there.lifts.contains_key("wheel"));
        assert!(at(&both, &[]).is_empty());
    }

    /// The pinion of a motor on a mount that swings beside it or slides, to
    /// set how the gears mesh.
    #[test]
    fn a_gear_on_a_motor_mount_is_no_wheel() {
        let across = [0.0, 1.0, 0.0];
        let on = |kind, way| {
            let links = vec![
                joint(kind, "mount", ("mount", ""), [30.0, 0.0, 20.0], way),
                joint(
                    Kind::Revolute,
                    "spin",
                    ("pinion", "mount"),
                    [0.0, 10.0, 40.0],
                    across,
                ),
            ];
            at(&links, &[]).len()
        };
        assert_eq!(on(Kind::Revolute, across), 0);
        assert_eq!(on(Kind::Slider, [1.0, 0.0, 0.0]), 0);
        // One that swings about another axis leans what it carries.
        assert_eq!(on(Kind::Revolute, [1.0, 0.0, 0.0]), 1);
        assert_eq!(on(Kind::Revolute, unit([0.0, 1.0, 0.01])), 1);
    }

    /// A gear on the chassis turns all the way round and is no wheel, and a
    /// wheel on a hinged carrier has no steering axis.
    #[test]
    fn only_a_wheel_counts() {
        let along = [1.0, 0.0, 0.0];
        let across = [0.0, 1.0, 0.0];
        let links = vec![
            joint(
                Kind::Revolute,
                "spin_gear",
                ("gear", "chassis"),
                [0.0; 3],
                across,
            ),
            joint(
                Kind::Revolute,
                "swing",
                ("carrier", ""),
                [0.0, 40.0, 30.0],
                along,
            ),
            joint(
                Kind::Revolute,
                "spin",
                ("wheel", "carrier"),
                [0.0, 90.0, 30.0],
                across,
            ),
            joint(
                Kind::Revolute,
                "spin_top",
                ("flag", "carrier"),
                [0.0, 90.0, 30.0],
                [0.0, 0.0, 1.0],
            ),
        ];
        let wheels = at(&links, &[Asked::joint("swing", &[3.0])]);
        assert_eq!(wheels.keys().collect::<Vec<_>>(), ["wheel"]);
        let wheel = wheels["wheel"];
        assert_eq!((wheel.caster_deg, wheel.kingpin_deg), (None, None));
        // The carrier lifts the wheel, whose top leans in.
        near(wheel.camber_deg, -3.0, 1e-9);
    }
}
