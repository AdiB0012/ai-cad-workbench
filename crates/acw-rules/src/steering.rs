//! The steering of a car's front wheels (F-412): from the wheelbase, the
//! track and the wanted lock to the arms on the uprights, the rods and how
//! far the servo turns.
//!
//! The call names the lock and the servo. The rules give the numbers
//! (AD-04):
//!
//! | For | Numbers |
//! | --- | --- |
//! | the wheels | how far the outer wheel turns when the inner one is at full lock, and the angle of the steering arms |
//! | a rack | the length of the arms and of the rack between its joints, and how far it slides |
//! | a rocker | the length of the arms, how far from its pivot the rods are hinged, and their length |
//! | the servo | how far it turns, and the largest lock it can reach |
//!
//! **The wheels.** In a turn without slip the axes of both front wheels and
//! of the rear axle meet in one point. So `cot(outer) - cot(inner)` is the
//! distance of the king pins over the wheelbase, the Ackermann condition.
//! A share of it (`ackermann`, 1 for all of it) turns the outer wheel by
//! what `cot(outer) = cot(inner) + share * kingpins / wheelbase` gives.
//!
//! **The arms** point at the middle of the rear axle, which is the common
//! rule for their angle: `tan(angle) = share * kingpins / (2 * wheelbase)`.
//! A linkage of rods meets the condition only at some angles. The lengths
//! are the ones that meet it exactly straight ahead and at full lock both
//! ways; between them the outer wheel is off by a little, which
//! [`Linkage::worst_deg`] measures.
//!
//! **A rack** lies across the car and slides. With rods as long as the
//! wishbones a wheel steers least while it moves up, so their length is
//! given and the arms follow. **A rocker** is hinged on an upright pin in
//! the middle of the car: a servo's horn, or a lever the servo pulls. How
//! far it turns is given, and the arms, its holes and the rods follow. Each
//! side of it is a four-bar linkage with three positions to go through,
//! which has a closed solution (Freudenstein's equation).
//!
//! Everything is seen from above, with level rods and upright king pins. A
//! king pin that leans by a few degrees changes the angles a little; what
//! the joints of a project really do is measured in `acw-core`.
//!
//! These are agent choices from published practice, made before the first
//! printed steering (ACW-166); the owner can change them. Sources:
//!
//! - Firgelli Automations, "Ackermann Steering Linkage Mechanism"
//!   (<https://www.firgelliauto.com/blogs/mechanisms/ackermann-steering-linkage>,
//!   read 2026-12-29), on the condition and its share.
//! - Rama University, "Theory of Machines", lecture 14, on the angle of the
//!   arms
//!   (<https://ramauniversity.ac.in/online-study-material/fet/me/btech/vsemester/theoryofmachine-i/lecture-14.pdf>,
//!   read 2026-12-29).
//! - O'Neill and Jobes, "A Study of Ackerman Steering and Its Applicability
//!   to SAE Mini Baja", ASEE 2024 (<https://peer.asee.org/45592.pdf>, read
//!   2026-12-29), on a rack whose rods fit at both locks.
//! - Universidad de Almería, "Theory of Machines and Mechanisms", example
//!   6.1, on Freudenstein's equation
//!   (<https://ingmec.ual.es/tmm/L06_07_example1.html>, read 2026-12-29).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Lock};

/// The locks a front wheel takes, in degrees.
pub const LOCKS_DEG: (f64, f64) = (1.0, 60.0);

/// The shares of the Ackermann condition: from half of it the other way
/// round, as some race cars have it, to one and a half times.
pub const SHARES: (f64, f64) = (-0.5, 1.5);

/// How far a servo turns each way where nothing else is asked, in degrees.
/// It keeps a reserve of the travel most servos have, and the torque of the
/// horn stays above two thirds of what it is straight ahead.
pub const TURN_DEG: f64 = 45.0;

/// The most a servo may turn each way, in degrees: beyond a right angle its
/// horn pulls the rods back again.
pub const MOST_TURN_DEG: f64 = 90.0;

/// The smallest angle between a rod and what it turns, in degrees. Near
/// zero the rod pulls along the arm, and the steering locks.
pub const LEAST_PULL_DEG: f64 = 20.0;

/// The nearest a rack's or a rocker's line may lie to the king pins, in mm.
pub const LEAST_BEHIND_MM: f64 = 3.0;

/// The titles of the sources, for the user who asks (F-208).
pub const SOURCES: [&str; 4] = [
    "Ackermann Steering Linkage Mechanism (Firgelli Automations)",
    "Theory of Machines, lecture 14 (Rama University)",
    "A Study of Ackerman Steering and Its Applicability to SAE Mini Baja (O'Neill and Jobes, ASEE)",
    "Theory of Machines and Mechanisms, on Freudenstein's equation (Universidad de Almería)",
];

/// What a steering starts from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Car {
    /// The distance of the two king pins.
    pub kingpins_mm: f64,
    /// The distance of the axles.
    pub wheelbase_mm: f64,
    /// The share of the Ackermann condition: 1 for all of it.
    pub share: f64,
    /// How far the inner wheel turns at full lock.
    pub lock_deg: f64,
    /// How far the rack, or the pin of the rocker, lies behind the king
    /// pins. Negative is in front of them.
    pub behind_mm: f64,
}

/// What moves the rods.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drive {
    /// A rack across the car, with rods of this length.
    Rack { rod_mm: f64 },
    /// A rocker on an upright pin in the middle of the car, whose two holes
    /// are `apart_mm` from each other across the car. It turns by
    /// `turn_deg` each way.
    Rocker { apart_mm: f64, turn_deg: f64 },
}

/// The lengths of a steering, for one side: the other is its mirror image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Linkage {
    car: Car,
    drive: Drive,
    pub arm_mm: f64,
    pub rod_mm: f64,
    /// For a rack how far it slides each way in mm; for a rocker how far it
    /// turns in degrees.
    pub travel: f64,
    /// For a rack the distance of its two joints. For a rocker how far from
    /// its pin, along the car, its holes are.
    pub reach_mm: f64,
}

/// A point seen from above: how far it is forward of the front axle, and how
/// far to the left of the car's middle, in mm.
pub type Seen = [f64; 2];

/// The front wheels turned to the left as far as they go, seen from above
/// (F-412): what the window draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopView {
    /// The left wheel, which is the inner one, then the right.
    pub wheels: [WheelSeen; 2],
    /// The pin of the rocker, for a steering that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<Seen>,
    /// The middle of the rear axle.
    pub rear: Seen,
    /// The point the car turns about: where the axes of the front wheels
    /// meet the line of the rear axle, half way between the two when they
    /// do not meet it in one point.
    pub centre: Seen,
    /// How far from it the outer front wheel runs.
    pub radius_mm: f64,
}

/// One front wheel of a [`TopView`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WheelSeen {
    /// The king pin the wheel turns about.
    pub kingpin: Seen,
    /// How far the wheel is turned, to the left.
    pub turned_deg: f64,
    /// Where the rod is hinged on the arm.
    pub arm: Seen,
    /// Where it is hinged on the rack or the rocker.
    pub drive: Seen,
    /// Where its axis meets the line of the rear axle: it rolls about that.
    pub about: Seen,
}

impl Car {
    fn check(&self) -> Result<(), Error> {
        let range = |field, what: &str, value: f64, (from, to): (f64, f64), unit: &str| {
            if (from..=to).contains(&value) {
                Ok(())
            } else {
                Err(refused(
                    field,
                    format!(
                        "{what} is {}{unit}, and it must be {from} to {to}{unit}",
                        short(value)
                    ),
                ))
            }
        };
        for (field, what, value) in [
            (
                "kingpins",
                "the distance of the king pins",
                self.kingpins_mm,
            ),
            ("wheelbase", "the wheelbase", self.wheelbase_mm),
        ] {
            if !value.is_finite() || value <= 0.0 {
                return Err(refused(
                    field,
                    format!("{what} is {} mm, and it must be above 0", short(value)),
                ));
            }
        }
        // One that is too large is refused with the largest there is.
        if self.lock_deg.is_nan() || self.lock_deg < LOCKS_DEG.0 {
            return Err(Error::Steering {
                field: "lock_deg",
                message: format!(
                    "the lock is {}°, and it must be {} to {}°",
                    short(self.lock_deg),
                    LOCKS_DEG.0,
                    LOCKS_DEG.1
                ),
                lock: Some(Lock::AtLeast(LOCKS_DEG.0.to_string())),
            });
        }
        range(
            "ackermann_pct",
            "the share of the Ackermann condition",
            self.share * 100.0,
            (SHARES.0 * 100.0, SHARES.1 * 100.0),
            " %",
        )?;
        if !self.behind_mm.is_finite() || self.behind_mm.abs() < LEAST_BEHIND_MM {
            return Err(refused(
                "at",
                format!(
                    "the steering lies {} mm behind the king pins. It must be at least \
                     {LEAST_BEHIND_MM} mm behind or in front of them, or the arms have no length",
                    short(self.behind_mm)
                ),
            ));
        }
        Ok(())
    }

    /// How far the outer wheel turns when the inner one has turned by
    /// `inner_deg`, to meet the share of the Ackermann condition.
    pub fn outer_deg(&self, inner_deg: f64) -> f64 {
        let (sin, cos) = inner_deg.to_radians().sin_cos();
        sin.atan2(cos + self.share * self.kingpins_mm / self.wheelbase_mm * sin)
            .to_degrees()
    }

    /// The angle of the steering arms to the car's length, inward from the
    /// front wheels to the rear axle.
    pub fn arm_deg(&self) -> f64 {
        (self.share * self.kingpins_mm / 2.0)
            .atan2(self.wheelbase_mm)
            .to_degrees()
    }

    /// 1 for a steering behind the king pins, -1 for one in front.
    fn side(&self) -> f64 {
        1.0_f64.copysign(self.behind_mm)
    }

    /// The angle of an arm, from the car's length toward the steering,
    /// inward: when its wheel has turned by `inner` as the inner one.
    /// Radians, and negative for the outer wheel.
    fn arm(&self, inner: f64) -> f64 {
        self.side() * (self.arm_deg().to_radians() + inner)
    }

    /// Straight ahead, as the inner wheel at full lock and as the outer one.
    fn arms(&self) -> [f64; 3] {
        [
            self.arm(0.0),
            self.arm(self.lock_deg.to_radians()),
            self.arm(-self.outer_deg(self.lock_deg).to_radians()),
        ]
    }

    /// The king pin seen from the middle of the steering: along the car, on
    /// the side the pins are on, and across it.
    fn pin(&self) -> P {
        [self.behind_mm.abs(), self.kingpins_mm / 2.0]
    }
}

impl TopView {
    /// The same with every number to one part in `steps`: a picture needs no
    /// more.
    pub fn rounded(&self, steps: f64) -> Self {
        let round = |value: f64| (value * steps).round() / steps;
        let point = |point: Seen| point.map(round);
        Self {
            wheels: self.wheels.map(|wheel| WheelSeen {
                kingpin: point(wheel.kingpin),
                turned_deg: round(wheel.turned_deg),
                arm: point(wheel.arm),
                drive: point(wheel.drive),
                about: point(wheel.about),
            }),
            pin: self.pin.map(point),
            rear: point(self.rear),
            centre: point(self.centre),
            radius_mm: round(self.radius_mm),
        }
    }
}

impl Linkage {
    /// The angle of the steering arms to the car's length ([`Car::arm_deg`]).
    pub fn arm_deg(&self) -> f64 {
        self.car.arm_deg()
    }

    /// The lengths that meet the condition straight ahead and at full lock
    /// both ways, or why there are none.
    pub fn new(car: Car, drive: Drive) -> Result<Self, Error> {
        Self::find(car, drive)?.ok_or_else(|| {
            let fits = |car| matches!(Self::find(car, drive), Ok(Some(_)));
            no_rods(car, largest_lock(car, fits))
        })
    }

    /// The lengths, or none when no rods reach this lock.
    fn find(car: Car, drive: Drive) -> Result<Option<Self>, Error> {
        car.check()?;
        let found = match drive {
            Drive::Rack { rod_mm } => rack(&car, rod_mm)?,
            Drive::Rocker { apart_mm, turn_deg } => rocker(&car, apart_mm, turn_deg)?,
        };
        let found = found.filter(|_| car.lock_deg <= LOCKS_DEG.1);
        Ok(found
            .map(|(arm_mm, rod_mm, reach_mm, travel)| Self {
                car,
                drive,
                arm_mm,
                rod_mm,
                travel,
                reach_mm,
            })
            .filter(Self::pulls))
    }

    /// Whether every rod pulls across its arm, and never along it on the
    /// way from one lock to the other.
    fn pulls(&self) -> bool {
        let least = LEAST_PULL_DEG.to_radians().sin();
        let mut sides = self
            .car
            .arms()
            .into_iter()
            .zip([0.0, 1.0, -1.0])
            .map(|(arm, way)| {
                let hinge = self.hinge(arm);
                let hole = self.hole(way * self.travel);
                let rod = [hole[0] - hinge[0], hole[1] - hinge[1]];
                let across = |lever: P| cross(lever, rod) / (length(lever) * length(rod));
                // The pin is at the origin, and a rack has no lever.
                let lever = match self.drive {
                    Drive::Rack { .. } => 1.0,
                    Drive::Rocker { .. } => across(hole),
                };
                (across([-arm.cos(), -arm.sin()]), lever)
            });
        let Some((arm, lever)) = sides.next() else {
            return false;
        };
        arm.abs() >= least
            && lever != 0.0
            && sides.all(|(a, l)| a * arm.signum() >= least && l * lever > 0.0)
    }

    /// Where a rod is hinged on an arm at this angle, seen from the middle
    /// of the steering.
    fn hinge(&self, arm: f64) -> P {
        let pin = self.car.pin();
        [
            pin[0] - self.arm_mm * arm.cos(),
            pin[1] - self.arm_mm * arm.sin(),
        ]
    }

    /// Where it is hinged on the rack or the rocker, moved by `travel` in
    /// the way that turns this side's wheel as the inner one.
    fn hole(&self, travel: f64) -> P {
        match self.drive {
            Drive::Rack { .. } => [0.0, self.reach_mm / 2.0 - self.car.side() * travel],
            Drive::Rocker { apart_mm, .. } => hole(
                self.reach_mm,
                apart_mm,
                -self.car.side() * travel.to_radians(),
            ),
        }
    }

    /// The angle of this side's arm when the rack or the rocker has moved by
    /// `travel`, or none where the rod does not reach. Radians.
    fn follows(&self, travel: f64) -> Option<f64> {
        let pin = self.car.pin();
        // The hinge lies on one side of the line from the pin to the hole,
        // and stays there: the rod would pull along the arm to change it.
        let hinge = self.hinge(self.car.arm(0.0));
        let from_pin = |to: P| [pin[0] - to[0], pin[1] - to[1]];
        let way = cross(from_pin(self.hole(0.0)), from_pin(hinge)).signum();
        let to = from_pin(self.hole(travel));
        let far = length(to);
        let along =
            (self.arm_mm.powi(2) + far.powi(2) - self.rod_mm.powi(2)) / (2.0 * self.arm_mm * far);
        (along.abs() <= 1.0).then(|| to[1].atan2(to[0]) + way * along.acos())
    }

    /// How far both wheels turn when the rack or the rocker has moved by
    /// `travel`: the inner and the outer one, in degrees.
    fn turned(&self, travel: f64) -> Option<(f64, f64)> {
        let rest = self.car.arm(0.0);
        let turn = |travel| {
            self.follows(travel)
                .map(|arm| self.car.side() * (arm - rest).to_degrees())
        };
        Some((turn(travel)?, -turn(-travel)?))
    }

    /// How far the outer wheel is off, at most, on the way from straight
    /// ahead to full lock, in degrees.
    pub fn worst_deg(&self) -> f64 {
        let steps = 60;
        (0..=steps)
            .filter_map(|step| {
                let (inner, outer) =
                    self.turned(self.travel * f64::from(step) / f64::from(steps))?;
                Some((outer - self.car.outer_deg(inner)).abs())
            })
            .fold(0.0, f64::max)
    }

    /// Both wheels turned to the left as far as they go.
    pub fn top_view(&self) -> TopView {
        let (half, side) = (self.car.kingpins_mm / 2.0, self.car.side());
        let [_, inner, outer] = self.car.arms();
        // From the middle of the steering to forward and left, with `left`
        // -1 for the right half of the car.
        let seen = |p: P, left: f64| [side * p[0] - self.car.behind_mm, left * p[1]];
        let turned = [self.car.lock_deg, self.car.outer_deg(self.car.lock_deg)];
        let rear = self.car.wheelbase_mm;
        let meets = |i: usize, left: f64| left * half + rear / turned[i].to_radians().tan();
        let wheel = |i: usize, arm: f64, left: f64, way: f64| WheelSeen {
            kingpin: [0.0, left * half],
            turned_deg: turned[i],
            arm: seen(self.hinge(arm), left),
            drive: seen(self.hole(way * self.travel), left),
            about: [-rear, meets(i, left)],
        };
        let centre = (meets(0, 1.0) + meets(1, -1.0)) / 2.0;
        TopView {
            wheels: [wheel(0, inner, 1.0, 1.0), wheel(1, outer, -1.0, -1.0)],
            pin: matches!(self.drive, Drive::Rocker { .. }).then_some([-self.car.behind_mm, 0.0]),
            rear: [-rear, 0.0],
            centre: [-rear, centre],
            radius_mm: (centre + half).hypot(rear),
        }
    }
}

/// How far a servo turns each way to slide a rack by `travel_mm` with a horn
/// of this radius, in degrees. None when the horn is shorter than that.
pub fn horn_turn_deg(travel_mm: f64, horn_mm: f64) -> Option<f64> {
    let share = travel_mm / horn_mm;
    (0.0..=1.0)
        .contains(&share)
        .then(|| share.asin().to_degrees())
}

/// The arms of a rack that a servo's horn of a given length moves, or the
/// largest lock that servo can reach (F-412).
pub fn driven_rack(car: Car, rod_mm: f64, horn_mm: f64, most_deg: f64) -> Result<Linkage, Error> {
    check_turn(most_deg)?;
    if !horn_mm.is_finite() || horn_mm <= 0.0 {
        return Err(refused(
            "horn_mm",
            format!(
                "the horn is {} mm long, and it must be above 0",
                short(horn_mm)
            ),
        ));
    }
    let drive = Drive::Rack { rod_mm };
    let reaches = |linkage: &Linkage| {
        horn_turn_deg(linkage.travel, horn_mm).is_some_and(|turn| turn <= most_deg + 1e-9)
    };
    // The largest lock is one that both the rods and the horn reach.
    let most = || {
        let fits =
            |car| matches!(Linkage::find(car, drive), Ok(Some(linkage)) if reaches(&linkage));
        largest_lock(car, fits)
    };
    let Some(linkage) = Linkage::find(car, drive)? else {
        return Err(no_rods(car, most()));
    };
    if reaches(&linkage) {
        return Ok(linkage);
    }
    let most = most();
    Err(too_far(
        format!(
            "a lock of {}° needs the rack to slide {} mm each way, and a horn of {} mm on a servo \
             that turns {}° each way moves it by {} mm. {}",
            short(car.lock_deg),
            short(linkage.travel),
            short(horn_mm),
            short(most_deg),
            short(horn_mm * most_deg.to_radians().sin()),
            match most {
                Some(most) => format!("The largest lock it can reach is {most}°"),
                None => "It can turn the wheels by less than a degree".into(),
            }
        ),
        most,
    ))
}

/// The largest lock that `fits`, below the car's own: in tenths of a degree,
/// rounded down. None when not even the smallest one does.
pub fn largest_lock(car: Car, fits: impl Fn(Car) -> bool) -> Option<f64> {
    let at = |tenths: u32| Car {
        lock_deg: f64::from(tenths) / 10.0,
        ..car
    };
    let mut good = 10;
    if !fits(at(good)) {
        return None;
    }
    let mut bad = (good + 1..=600)
        .find(|tenths| f64::from(*tenths) / 10.0 >= car.lock_deg)
        .unwrap_or(600);
    if fits(at(bad)) {
        return Some(f64::from(bad) / 10.0);
    }
    while bad - good > 1 {
        let middle = u32::midpoint(good, bad);
        if fits(at(middle)) {
            good = middle;
        } else {
            bad = middle;
        }
    }
    Some(f64::from(good) / 10.0)
}

fn check_turn(turn_deg: f64) -> Result<(), Error> {
    if turn_deg > 0.0 && turn_deg <= MOST_TURN_DEG {
        Ok(())
    } else {
        Err(refused(
            "turn_deg",
            format!(
                "the servo turns {}° each way, and it must be above 0 and at most {MOST_TURN_DEG}°",
                short(turn_deg)
            ),
        ))
    }
}

/// A point or a way seen from the middle of the steering: along the car
/// toward the king pins, and across it.
type P = [f64; 2];

fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: P) -> f64 {
    a[0].hypot(a[1])
}

/// The hole of a rocker, turned about its pin by `turn` radians toward this
/// side.
fn hole(reach: f64, apart: f64, turn: f64) -> P {
    let (sin, cos) = turn.sin_cos();
    [
        reach * cos - apart / 2.0 * sin,
        reach * sin + apart / 2.0 * cos,
    ]
}

/// The arm, the rod, the distance of its joints and the travel of a rack.
type Lengths = (f64, f64, f64, f64);

/// The arm that slides the rack equally far for the inner and the outer
/// wheel, with a rod of the given length.
fn rack(car: &Car, rod: f64) -> Result<Option<Lengths>, Error> {
    let [behind, half] = car.pin();
    if !rod.is_finite() || rod <= 0.0 || rod >= half {
        return Err(refused(
            "rod_mm",
            format!(
                "the rods are {} mm long, and they must be above 0 and shorter than half the \
                 distance of the king pins, {} mm",
                short(rod),
                short(half)
            ),
        ));
    }
    let arms = car.arms();
    // How far inward of the king pin the rack's joint is, for each arm.
    let gaps = |arm: f64| {
        let mut gaps = [0.0; 3];
        for (gap, angle) in gaps.iter_mut().zip(arms) {
            let slope = rod * rod - (behind - arm * angle.cos()).powi(2);
            if slope <= 0.0 {
                return None;
            }
            *gap = arm * angle.sin() + slope.sqrt();
        }
        Some(gaps)
    };
    // Without an arm nothing moves, which is a solution of no use: dividing
    // by its length takes it out.
    let uneven = |arm: f64| gaps(arm).map(|[g, inner, outer]| (inner + outer - 2.0 * g) / arm);
    let steps = 400;
    let step = |i: u32| 4.0 * behind * f64::from(i) / f64::from(steps);
    let mut before: Option<(f64, f64)> = None;
    for arm in (1..=steps).map(step) {
        let Some(value) = uneven(arm) else {
            before = None;
            continue;
        };
        if let Some((mut low, at_low)) = before
            && at_low * value <= 0.0
        {
            let mut high = arm;
            // Sixty halvings use up every digit.
            for _ in 0..60 {
                let middle = f64::midpoint(low, high);
                match uneven(middle) {
                    Some(value) if value * at_low > 0.0 => low = middle,
                    _ => high = middle,
                }
            }
            let arm = f64::midpoint(low, high);
            if let Some([gap, inner, _]) = gaps(arm) {
                let (slides, apart) = (car.side() * (inner - gap), 2.0 * (half - gap));
                if slides > 0.0 && apart > 0.0 {
                    return Ok(Some((arm, rod, apart, slides)));
                }
            }
        }
        before = Some((arm, value));
    }
    Ok(None)
}

/// The arm, the hole and the rod of a rocker that turns by the same angle
/// for the inner and the outer wheel.
fn rocker(car: &Car, apart: f64, turn_deg: f64) -> Result<Option<Lengths>, Error> {
    check_turn(turn_deg)?;
    if !(0.0..car.kingpins_mm).contains(&apart) {
        return Err(refused(
            "apart_mm",
            format!(
                "the two rods are hinged {} mm apart, and it must be 0 or more and less than the \
                 distance of the king pins, {} mm",
                short(apart),
                short(car.kingpins_mm)
            ),
        ));
    }
    let turn = car.side() * turn_deg.to_radians();
    Ok(four_bar(car.pin(), car.arms(), [0.0, -turn, turn], apart)
        .map(|(arm, reach, rod)| (arm, rod, reach, turn_deg)))
}

/// The arm, the reach of the hole and the rod that go through three
/// positions: `arms` and `turns` are the angles of the arm and of the rocker
/// in each, and `pin` is the arm's pin seen from the rocker's. The square of
/// the rod's length is the same in all three. That gives two equations, each
/// linear in the arm and in the reach, and so one quadratic equation for the
/// arm. With the hole on the rocker's own line it is Freudenstein's. The
/// shortest linkage with positive lengths counts.
fn four_bar(pin: P, arms: [f64; 3], turns: [f64; 3], apart: f64) -> Option<Lengths3> {
    // Of the rod's square: what goes with the arm, with the reach, with
    // their product, and with neither. All over 2, without what is the same
    // in the three positions.
    let square = |arm: f64, turn: f64| {
        let (arm, along) = ([arm.cos(), arm.sin()], [turn.cos(), turn.sin()]);
        let aside = [-apart / 2.0 * along[1], apart / 2.0 * along[0]];
        [
            dot(arm, aside) - dot(pin, arm),
            -dot(pin, along),
            dot(arm, along),
            -dot(pin, aside),
        ]
    };
    let rest = square(arms[0], turns[0]);
    let differs = |i: usize| {
        let mut square = square(arms[i], turns[i]);
        for (value, rest) in square.iter_mut().zip(rest) {
            *value -= rest;
        }
        square
    };
    let ([a1, b1, c1, d1], [a2, b2, c2, d2]) = (differs(1), differs(2));
    let (a, b, c) = (
        a1 * c2 - a2 * c1,
        a1 * b2 + d1 * c2 - a2 * b1 - d2 * c1,
        d1 * b2 - d2 * b1,
    );
    let root = (b * b - 4.0 * a * c).sqrt();
    // The two forms that lose no digits, whichever sign `b` has.
    let half = -(b + root.copysign(b)) / 2.0;
    [half / a, c / half]
        .into_iter()
        .filter_map(|arm| {
            let reach = -(a1 * arm + d1) / (b1 + c1 * arm);
            let hole = hole(reach, apart, turns[0]);
            let hinge = [pin[0] - arm * arms[0].cos(), pin[1] - arm * arms[0].sin()];
            let rod = length([hole[0] - hinge[0], hole[1] - hinge[1]]);
            // A hair of an arm is the solution in which nothing moves.
            (arm > 1e-6 && reach > 1e-6 && rod.is_finite()).then_some((arm, reach, rod))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// The arm, the reach of the hole and the rod.
type Lengths3 = (f64, f64, f64);

fn refused(field: &'static str, message: String) -> Error {
    Error::Steering {
        field,
        message,
        lock: None,
    }
}

/// No linkage turns the wheels as far as `car` asks; `most` is the largest
/// lock there is.
fn no_rods(car: Car, most: Option<f64>) -> Error {
    too_far(
        format!(
            "no rods turn both wheels to a lock of {}° here{}. {}",
            short(car.lock_deg),
            if car.lock_deg > LOCKS_DEG.1 {
                format!(": a front wheel turns by {}° at most", LOCKS_DEG.1)
            } else {
                ": at least one would pull along its arm before".into()
            },
            match most {
                Some(most) => format!("The largest lock is {most}°"),
                None => "Move the steering further from the king pins, or change the length of \
                         the rods"
                    .into(),
            }
        ),
        most,
    )
}

/// A lock that is too large, with the largest one there is.
fn too_far(message: String, largest: Option<f64>) -> Error {
    Error::Steering {
        field: "lock_deg",
        message,
        lock: largest.map(|deg| Lock::AtMost(deg.to_string())),
    }
}

/// A number in a message: two decimals at most.
fn short(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A neutral car: the king pins 208 mm apart, the rack 40 mm behind.
    const CAR: Car = Car {
        kingpins_mm: 208.0,
        wheelbase_mm: 379.0,
        share: 1.0,
        lock_deg: 30.0,
        behind_mm: 40.0,
    };

    fn near(value: f64, wanted: f64, within: f64) {
        assert!(
            (value - wanted).abs() <= within,
            "{value} is not {wanted} within {within}"
        );
    }

    fn message(error: Error) -> (&'static str, String) {
        match error {
            Error::Steering { field, message, .. } => (field, message),
            other => panic!("{other:?}"),
        }
    }

    /// The largest lock that a refusal names, in its message as well.
    fn largest(error: Error) -> f64 {
        let Error::Steering {
            field: "lock_deg",
            message,
            lock: Some(Lock::AtMost(largest)),
        } = error
        else {
            panic!("{error:?}")
        };
        assert!(message.ends_with(&format!(" is {largest}°")), "{message}");
        largest
            .parse()
            .unwrap_or_else(|_| panic!("no number: {largest}"))
    }

    /// The table of Firgelli's article: king pins 1.30 m apart, wheelbase
    /// 1.95 m.
    #[test]
    fn the_outer_wheel_turns_as_the_published_table_says() {
        let car = Car {
            kingpins_mm: 1300.0,
            wheelbase_mm: 1950.0,
            ..CAR
        };
        for (inner, outer) in [(40.0, 28.2843), (25.0, 19.5817), (10.0, 8.9662)] {
            near(car.outer_deg(inner), outer, 0.0001);
        }
        // None of the condition turns both alike, and half of it is half of
        // the difference of the cotangents.
        near(Car { share: 0.0, ..car }.outer_deg(25.0), 25.0, 1e-9);
        let half = Car { share: 0.5, ..car }.outer_deg(25.0).to_radians();
        near(
            half.tan().recip() - 25.0_f64.to_radians().tan().recip(),
            0.5 * 1300.0 / 1950.0,
            1e-9,
        );
    }

    /// The example of the Rama University lecture: king pins 1.2 m apart,
    /// wheelbase 2.7 m, arms at 12.5 degrees.
    #[test]
    fn the_arms_point_at_the_rear_axle() {
        let car = Car {
            kingpins_mm: 1200.0,
            wheelbase_mm: 2700.0,
            ..CAR
        };
        near(car.arm_deg(), 12.5, 0.05);
    }

    /// The Baja car of O'Neill and Jobes, in inches: king pins 36.50 apart,
    /// wheelbase 60.00, the rack's joints 16.50 apart, 2.31 of travel each
    /// way for an inner wheel at 38.16 and an outer one at 28.00 degrees.
    /// They find arms of 4.78 and a rack 4.66 behind the king pins. Their
    /// table prints rods of 8.67, but their own three equations give 8.61
    /// with these numbers, which is what is used here.
    #[test]
    fn the_rack_of_the_published_car_comes_out() {
        let car = Car {
            kingpins_mm: 36.50,
            wheelbase_mm: 60.00,
            share: 1.0,
            lock_deg: 38.16,
            behind_mm: 4.669,
        };
        near(car.outer_deg(38.16), 28.00, 0.01);
        near(car.arm_deg(), 16.92, 0.01);
        let rack = Linkage::new(car, Drive::Rack { rod_mm: 8.609 }).unwrap();
        near(rack.arm_mm, 4.78, 0.005);
        near(rack.reach_mm, 16.50, 0.01);
        near(rack.travel, 2.31, 0.005);
    }

    /// Example 6.1 of the Universidad de Almería: a crank at 30, 50 and 130
    /// degrees and a rocker at 55, 60 and 100, with their pins 10 cm apart.
    /// The crank is 4.3784 cm, the rocker 9.0547 and the rod 12.5432.
    #[test]
    fn three_positions_give_the_published_four_bar() {
        // The crank's first position is the first axis here, and an arm's
        // angle counts from the hinge to its pin.
        let turned = |deg: f64| (deg - 30.0).to_radians();
        let pin = [100.0 * turned(0.0).cos(), 100.0 * turned(0.0).sin()];
        let arms = [55.0, 60.0, 100.0].map(|deg| turned(deg + 180.0));
        let turns = [30.0, 50.0, 130.0].map(turned);
        let (rocker, crank, rod) = four_bar(pin, arms, turns, 0.0).unwrap();
        near(crank, 43.784, 0.001);
        near(rocker, 90.547, 0.001);
        near(rod, 125.432, 0.001);
    }

    /// What a linkage is asked for, it does: the rods keep their length, and
    /// both wheels stand where they should at both locks.
    #[test]
    fn every_linkage_reaches_its_lock() {
        let mut tried = 0;
        for share in [-0.5, 0.0, 0.6, 1.0, 1.5] {
            for (kingpins_mm, wheelbase_mm) in [(208.0, 379.0), (120.0, 257.0), (190.0, 260.0)] {
                for lock_deg in [10.0, 20.0, 30.0] {
                    for behind_mm in [15.0, 40.0, -20.0, -50.0] {
                        for drive in [
                            Drive::Rack {
                                rod_mm: 0.27 * kingpins_mm,
                            },
                            Drive::Rocker {
                                apart_mm: 0.0,
                                turn_deg: 45.0,
                            },
                            Drive::Rocker {
                                apart_mm: 24.0,
                                turn_deg: 30.0,
                            },
                        ] {
                            let car = Car {
                                kingpins_mm,
                                wheelbase_mm,
                                share,
                                lock_deg,
                                behind_mm,
                            };
                            let Ok(linkage) = Linkage::new(car, drive) else {
                                continue;
                            };
                            tried += 1;
                            let (inner, outer) = linkage.turned(linkage.travel).unwrap();
                            near(inner, lock_deg, 1e-6);
                            near(outer, car.outer_deg(lock_deg), 1e-6);
                            let (left, right) = linkage.turned(0.0).unwrap();
                            near(left, 0.0, 1e-6);
                            near(right, 0.0, 1e-6);
                            for wheel in linkage.top_view().wheels {
                                let [x, y] = [0, 1].map(|i| wheel.arm[i] - wheel.drive[i]);
                                near(x.hypot(y), linkage.rod_mm, 1e-6);
                                let [x, y] = [0, 1].map(|i| wheel.arm[i] - wheel.kingpin[i]);
                                near(x.hypot(y), linkage.arm_mm, 1e-6);
                            }
                            assert!(linkage.worst_deg() < 4.0, "{linkage:?}");
                        }
                    }
                }
            }
        }
        assert!(tried > 450, "{tried}");
    }

    #[test]
    fn the_wheels_axes_meet_on_the_rear_axle() {
        let view = Linkage::new(CAR, Drive::Rack { rod_mm: 56.0 })
            .unwrap()
            .top_view();
        let [_, centre] = view.centre;
        for wheel in view.wheels {
            let axis = (centre - wheel.kingpin[1]).atan2(379.0).to_degrees();
            near(90.0 - axis, wheel.turned_deg, 1e-9);
            near(wheel.about[0], -379.0, 1e-9);
            near(wheel.about[1], centre, 1e-9);
        }
        assert_eq!(view.pin, None);
        // Turned alike, each wheel rolls about a point of its own, as far
        // apart as the king pins, and the car about the middle of the two.
        let alike = Linkage::new(Car { share: 0.0, ..CAR }, Drive::Rack { rod_mm: 56.0 })
            .unwrap()
            .top_view();
        let [left, right] = alike.wheels.map(|wheel| wheel.about[1]);
        near(left - right, 208.0, 1e-9);
        near(alike.centre[1], (left + right) / 2.0, 1e-9);
        // To the left, and the left wheel is the inner one.
        assert!(centre > 104.0 && view.wheels[0].turned_deg > view.wheels[1].turned_deg);
        near(view.radius_mm, (centre + 104.0).hypot(379.0), 1e-9);
        // The arms go back to the rack, and the rack slid to the right.
        for wheel in view.wheels {
            assert!(wheel.arm[0] < -20.0);
            near(wheel.drive[0], -40.0, 1e-9);
        }
        assert!(view.wheels[0].drive[1] < -view.wheels[1].drive[1]);
    }

    #[test]
    fn a_servo_that_reaches_less_is_told_the_largest_lock() {
        let rod = 56.0;
        let free = Linkage::new(CAR, Drive::Rack { rod_mm: rod }).unwrap();
        // A horn that just reaches is taken.
        let horn = free.travel / 60.0_f64.to_radians().sin();
        assert_eq!(driven_rack(CAR, rod, horn + 1e-6, 60.0).unwrap(), free);
        near(horn_turn_deg(free.travel, horn).unwrap(), 60.0, 1e-6);
        // A shorter one is not, and the lock it names is the largest.
        let most = largest(driven_rack(CAR, rod, 12.0, 60.0).unwrap_err());
        let at = |lock_deg| Car { lock_deg, ..CAR };
        assert!((15.0..30.0).contains(&most), "{most}");
        assert!(driven_rack(at(most), rod, 12.0, 60.0).is_ok());
        assert!(driven_rack(at(most + 0.1), rod, 12.0, 60.0).is_err());
        // One that moves nothing says so.
        let (_, text) = message(driven_rack(CAR, rod, 0.1, 60.0).unwrap_err());
        assert!(text.ends_with("less than a degree"), "{text}");
        // Where the rods end the lock before the horn does, the largest one
        // is still one that both reach.
        for (lock_deg, horn, turn) in [(55.0, 20.0, 45.0), (60.0, 12.0, 60.0), (75.0, 20.0, 45.0)] {
            assert!(Linkage::new(at(lock_deg), Drive::Rack { rod_mm: rod }).is_err());
            let most = largest(driven_rack(at(lock_deg), rod, horn, turn).unwrap_err());
            assert!(driven_rack(at(most), rod, horn, turn).is_ok(), "{most}");
            assert!(driven_rack(at(most + 0.1), rod, horn, turn).is_err());
        }
    }

    #[test]
    fn a_lock_no_rod_can_follow_is_refused_with_the_largest() {
        let far = Car {
            lock_deg: 58.0,
            ..CAR
        };
        for drive in [
            Drive::Rack { rod_mm: 40.0 },
            Drive::Rocker {
                apart_mm: 0.0,
                turn_deg: 45.0,
            },
        ] {
            let most = largest(Linkage::new(far, drive).unwrap_err());
            let at = |lock_deg| Linkage::new(Car { lock_deg, ..CAR }, drive);
            assert!(at(most).is_ok() && at(most + 0.1).is_err(), "{most}");
            // Beyond what any front wheel turns, it is the same one.
            for beyond in [60.1, 70.0, 200.0] {
                assert_eq!(largest(at(beyond).unwrap_err()), most);
            }
        }
        // Rods that reach every lock leave the limit of the wheels.
        let easy = Car {
            share: 0.0,
            behind_mm: 20.0,
            lock_deg: 60.0,
            ..CAR
        };
        let drive = Drive::Rack { rod_mm: 60.0 };
        assert!(Linkage::new(easy, drive).is_ok());
        let beyond = Car {
            lock_deg: 61.0,
            ..easy
        };
        assert_eq!(largest(Linkage::new(beyond, drive).unwrap_err()), 60.0);
    }

    #[test]
    fn values_that_make_no_steering_are_named() {
        let rack = Drive::Rack { rod_mm: 56.0 };
        let field = |car, drive| message(Linkage::new(car, drive).unwrap_err()).0;
        for lock_deg in [0.0, 0.9, -30.0, f64::NAN] {
            let small = Linkage::new(Car { lock_deg, ..CAR }, rack).unwrap_err();
            assert!(matches!(
                &small,
                Error::Steering { field: "lock_deg", lock: Some(Lock::AtLeast(least)), .. }
                    if least == "1"
            ));
        }
        assert_eq!(field(Car { share: 1.6, ..CAR }, rack), "ackermann_pct");
        assert_eq!(
            field(
                Car {
                    behind_mm: 1.0,
                    ..CAR
                },
                rack
            ),
            "at"
        );
        assert_eq!(
            field(
                Car {
                    wheelbase_mm: 0.0,
                    ..CAR
                },
                rack
            ),
            "wheelbase"
        );
        assert_eq!(
            field(
                Car {
                    kingpins_mm: -1.0,
                    ..CAR
                },
                rack
            ),
            "kingpins"
        );
        for rod_mm in [0.0, 104.0, f64::NAN] {
            assert_eq!(field(CAR, Drive::Rack { rod_mm }), "rod_mm");
        }
        let rocker = |apart_mm, turn_deg| Drive::Rocker { apart_mm, turn_deg };
        assert_eq!(field(CAR, rocker(-1.0, 45.0)), "apart_mm");
        assert_eq!(field(CAR, rocker(0.0, 91.0)), "turn_deg");
        assert_eq!(field(CAR, rocker(0.0, f64::NAN)), "turn_deg");
        let (field, _) = message(driven_rack(CAR, 56.0, 0.0, 60.0).unwrap_err());
        assert_eq!(field, "horn_mm");
    }
}
