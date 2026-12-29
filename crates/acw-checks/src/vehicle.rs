//! The measures of a vehicle, taken from its placed parts (F-411;
//! architecture, "The vehicle's measures"): from axle to axle, from wheel to
//! wheel and from its lowest point to the ground.
//!
//! All of it is plain arithmetic on where things stand. The model keeps no
//! list of its wheels, so they are found by what every wheel does:
//!
//! - **A wheel is round about a level axis, across the vehicle, and reaches
//!   the ground.** What is round and stops higher is a gear. Of what is round
//!   on one axle only the largest rolls ([`axles`]), so a brake disc is none.
//! - **What lies in a wheel belongs to it**: the lowest point of a rim or an
//!   upright says nothing about the ground clearance ([`Lowest`]).
//!
//! The vehicle drives along X or Y, as the model was laid out, and Z is up.

use serde::{Deserialize, Serialize};

use crate::spaces::Extent;

/// How far a wheel may stop above the ground, or sink into it, as a share of
/// its diameter: a rim without its tyre still counts.
const REACHES: f64 = 0.1;

/// What is round on an axle rolls when its diameter is at least this share of
/// the largest one there.
const AS_LARGE: f64 = 0.9;

/// How much an axle may lean from level, and a wheel be steered, as the sine
/// of 15 degrees and of 30.
const LEANS: f64 = 0.259;
const STEERED: f64 = 0.5;

/// How far something may stand out of the box of a wheel and still lies in
/// it, as a share of the wheel's diameter.
const LIES_IN: f64 = 0.05;

/// How far a distance may be off (mm): no caliper finds less on a car.
const OFF_MM: f64 = 0.1;

/// The same between two wheels that were not bought. The middle of a printed
/// wheel is that of its box, and a hub that stands out on one side moves it.
const PRINTED_OFF_MM: f64 = 2.0;

/// What is measured on a vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    Wheelbase,
    FrontTrack,
    RearTrack,
    GroundClearance,
}

impl Measure {
    pub const ALL: [Self; 4] = [
        Self::Wheelbase,
        Self::FrontTrack,
        Self::RearTrack,
        Self::GroundClearance,
    ];

    /// The parameters that can hold its limit, the first that a model has
    /// counts. The layouts to start from use these names (F-413).
    pub fn limits(self) -> &'static [&'static str] {
        match self {
            Self::Wheelbase => &["wheelbase"],
            Self::FrontTrack => &["front_track", "track_front", "track", "track_width"],
            Self::RearTrack => &["rear_track", "track_rear", "track", "track_width"],
            Self::GroundClearance => &["ground_clearance", "ride_height"],
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Wheelbase => "the wheelbase",
            Self::FrontTrack => "the track at the front",
            Self::RearTrack => "the track at the rear",
            Self::GroundClearance => "the ground clearance",
        }
    }
}

/// Something round that may be a wheel, where it stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Round {
    pub place: String,
    /// What was bought in the part at that place, for a wheel that was put
    /// into another part. None where the whole part is the wheel.
    pub item: Option<String>,
    pub middle_mm: [f64; 3],
    /// The way its axis runs, a unit vector.
    pub axis: [f64; 3],
    pub d_mm: f64,
    pub width_mm: f64,
    /// It is a bought wheel, whose middle its spec says.
    pub bought: bool,
}

/// The wheels that turn about one line.
#[derive(Debug, Clone, PartialEq)]
pub struct Axle {
    /// Where it stands along the way the vehicle drives.
    pub at_mm: f64,
    /// Its wheels from one side to the other.
    pub wheels: Vec<Round>,
}

/// The axles of a vehicle, from its rear to its front.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Axles {
    /// The axis it drives along: 0 for X and 1 for Y.
    pub along: usize,
    pub axles: Vec<Axle>,
}

/// The wheels among `rounds` over a ground at the height `ground_mm`, by
/// their axles. `front` is where the skeleton has the rear and the front
/// axle; without it the front lies towards +X or +Y.
pub fn axles(rounds: &[Round], ground_mm: f64, front: Option<[[f64; 3]; 2]>) -> Axles {
    let stands = |round: &&Round| {
        let gap = round.middle_mm[2] - round.d_mm / 2.0 - ground_mm;
        round.axis[2].abs() <= LEANS && gap.abs() <= REACHES * round.d_mm
    };
    let mut rolls: Vec<&Round> = rounds.iter().filter(stands).collect();
    let lies = |i: usize| rolls.iter().map(|r| r.axis[i].abs()).sum::<f64>();
    let across = usize::from(lies(1) >= lies(0));
    let along = 1 - across;
    rolls.retain(|round| round.axis[along].abs() <= STEERED);
    rolls.sort_by(|a, b| {
        let at = |round: &Round| (round.middle_mm[along], round.middle_mm[across]);
        let ((a_at, a_side), (b_at, b_side)) = (at(a), at(b));
        a_at.total_cmp(&b_at)
            .then(a_side.total_cmp(&b_side))
            .then_with(|| a.place.cmp(&b.place))
    });
    let mut lines: Vec<Vec<&Round>> = Vec::new();
    for round in rolls {
        // Two wheels in line behind each other need a diameter between them.
        let beside = lines
            .last()
            .and_then(|line| line.last())
            .is_some_and(|last| {
                round.middle_mm[along] - last.middle_mm[along] < round.d_mm.min(last.d_mm) / 2.0
            });
        match lines.last_mut() {
            Some(line) if beside => line.push(round),
            _ => lines.push(vec![round]),
        }
    }
    let mut axles: Vec<Axle> = lines
        .into_iter()
        .map(|line| {
            let largest = line.iter().map(|round| round.d_mm).fold(0.0, f64::max);
            let mut wheels: Vec<Round> = line
                .into_iter()
                .filter(|round| round.d_mm >= AS_LARGE * largest)
                .cloned()
                .collect();
            wheels.sort_by(|a, b| a.middle_mm[across].total_cmp(&b.middle_mm[across]));
            let sum: f64 = wheels.iter().map(|wheel| wheel.middle_mm[along]).sum();
            Axle {
                at_mm: sum / wheels.len() as f64,
                wheels,
            }
        })
        .collect();
    if front.is_some_and(|[rear, front]| front[along] < rear[along]) {
        axles.reverse();
    }
    Axles { along, axles }
}

/// What a distance between wheels comes to.
#[derive(Debug, Clone, PartialEq)]
pub struct Between {
    pub mm: f64,
    /// How far it may be off.
    pub off_mm: f64,
    pub places: Vec<String>,
}

impl Axles {
    /// From the last axle to the first. None with fewer than two.
    pub fn wheelbase(&self) -> Option<Between> {
        let [rear, .., front] = self.axles.as_slice() else {
            return None;
        };
        Some(Between {
            mm: (front.at_mm - rear.at_mm).abs(),
            off_mm: OFF_MM,
            places: places(rear.wheels.iter().chain(&front.wheels)),
        })
    }

    /// Between the middles of the outermost wheels of an axle. `near` is
    /// where the skeleton has that axle and the other one, which tells the two
    /// apart while only one has its wheels.
    pub fn track(&self, front: bool, near: Option<[[f64; 3]; 2]>) -> Option<Between> {
        let axle = match (self.axles.as_slice(), near) {
            ([one], Some([this, other])) => {
                let away = |point: [f64; 3]| (point[self.along] - one.at_mm).abs();
                (away(this) <= away(other)).then_some(one)?
            }
            ([rear, .., foremost], _) => {
                if front {
                    foremost
                } else {
                    rear
                }
            }
            _ => return None,
        };
        let [right, .., left] = axle.wheels.as_slice() else {
            return None;
        };
        let across = 1 - self.along;
        let mm = left.middle_mm[across] - right.middle_mm[across];
        // Twin wheels side by side leave no track.
        if mm < (left.width_mm + right.width_mm) / 2.0 {
            return None;
        }
        let bought = left.bought && right.bought;
        Some(Between {
            mm,
            off_mm: if bought { OFF_MM } else { PRINTED_OFF_MM },
            places: places([left, right]),
        })
    }

    /// Whether `item` of what stands at `place` is one of the wheels. `None`
    /// is what the part there is made of.
    pub fn is_wheel(&self, place: &str, item: Option<&str>) -> bool {
        let mut wheels = self.axles.iter().flat_map(|axle| &axle.wheels);
        wheels.any(|wheel| {
            wheel.place == place && (wheel.item.is_none() || wheel.item.as_deref() == item)
        })
    }

    /// Whether what reaches over `extent` lies in one of the wheels: in the
    /// box round it as it stands, steered or leaning.
    pub fn holds(&self, extent: &Extent) -> bool {
        let mut wheels = self.axles.iter().flat_map(|axle| &axle.wheels);
        wheels.any(|wheel| {
            let more = LIES_IN * wheel.d_mm;
            (0..3).all(|i| {
                let along = wheel.axis[i].abs().min(1.0);
                let round = (1.0 - along * along).sqrt();
                let far = (wheel.width_mm * along + wheel.d_mm * round) / 2.0 + more;
                let middle = wheel.middle_mm[i];
                extent[i][0] >= middle - far && extent[i][1] <= middle + far
            })
        })
    }
}

/// Where `wheels` stand, each place once.
fn places<'w>(wheels: impl IntoIterator<Item = &'w Round>) -> Vec<String> {
    let mut places: Vec<String> = Vec::new();
    for wheel in wheels {
        if !places.contains(&wheel.place) {
            places.push(wheel.place.clone());
        }
    }
    places
}

/// How low one thing reaches.
#[derive(Debug, Clone, PartialEq)]
pub struct Reach {
    pub low_mm: f64,
    /// It is exactly there. A thing turned by an odd angle may stop higher
    /// than the box round it.
    pub exact: bool,
}

/// The lowest of several things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lowest {
    /// This one, by its place among them.
    Is(usize),
    /// It cannot be told before this one is measured.
    Measure(usize),
    /// There is none.
    Nothing,
}

/// Which of `things` reaches lowest.
pub fn lowest(things: &[Reach]) -> Lowest {
    let low = things
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a.low_mm.total_cmp(&b.low_mm).then(b.exact.cmp(&a.exact)));
    match low {
        None => Lowest::Nothing,
        Some((at, thing)) if thing.exact => Lowest::Is(at),
        Some((at, _)) => Lowest::Measure(at),
    }
}

/// How far `measured_mm` is outside its limit: above zero for too much, below
/// for too little. None while it holds. A distance has to be the limit, within
/// `off_mm`. The ground clearance has to be the limit at least.
pub fn off(measure: Measure, measured_mm: f64, limit_mm: f64, off_mm: f64) -> Option<f64> {
    let off = measured_mm - limit_mm;
    let holds = match measure {
        Measure::GroundClearance => off >= -OFF_MM / 10.0,
        Measure::Wheelbase | Measure::FrontTrack | Measure::RearTrack => off.abs() <= off_mm,
    };
    (!holds).then_some(off)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wheel(place: &str, at: [f64; 3], d_mm: f64) -> Round {
        Round {
            place: place.into(),
            item: None,
            middle_mm: at,
            axis: [0.0, 1.0, 0.0],
            d_mm,
            width_mm: 26.0,
            bought: true,
        }
    }

    /// Four wheels of 60 mm, 270 mm and 164 mm apart.
    fn car() -> Vec<Round> {
        vec![
            wheel("front_left", [135.0, 82.0, 30.0], 60.0),
            wheel("rear_left", [-135.0, 80.0, 30.0], 60.0),
            wheel("front_right", [135.0, -82.0, 30.0], 60.0),
            wheel("rear_right", [-135.0, -80.0, 30.0], 60.0),
        ]
    }

    #[test]
    fn a_car_is_measured_between_the_middles_of_its_wheels() {
        let found = axles(&car(), 0.0, None);
        assert_eq!(found.along, 0);
        let base = found.wheelbase().unwrap();
        assert_eq!(base.mm, 270.0);
        assert_eq!(
            base.places,
            ["rear_right", "rear_left", "front_right", "front_left"]
        );
        assert_eq!(found.track(true, None).unwrap().mm, 164.0);
        assert_eq!(found.track(false, None).unwrap().mm, 160.0);

        // The skeleton says which way it drives.
        let ends = Some([[135.0, 0.0, 30.0], [-135.0, 0.0, 30.0]]);
        let back = axles(&car(), 0.0, ends);
        assert_eq!(back.track(true, None).unwrap().mm, 160.0);
        assert_eq!(back.wheelbase().unwrap().mm, 270.0);
    }

    #[test]
    fn a_car_that_drives_along_y_is_measured_along_y() {
        let turned: Vec<Round> = car()
            .into_iter()
            .map(|mut round| {
                let [x, y, z] = round.middle_mm;
                round.middle_mm = [y, x, z];
                round.axis = [-1.0, 0.0, 0.0];
                round
            })
            .collect();
        let found = axles(&turned, 0.0, None);
        assert_eq!(found.along, 1);
        assert_eq!(found.wheelbase().unwrap().mm, 270.0);
        assert_eq!(found.track(true, None).unwrap().mm, 164.0);
    }

    /// A spur gear on the rear axle reaches nearly as low as the wheels, a
    /// flywheel turns about an upright axis, and a pulley stops high above
    /// the ground.
    #[test]
    fn what_is_round_and_rolls_on_no_ground_is_no_wheel() {
        let mut rounds = car();
        rounds.push(wheel("spur", [-135.0, 20.0, 30.0], 53.0));
        rounds.push(Round {
            axis: [0.0, 0.0, 1.0],
            ..wheel("flywheel", [0.0, 0.0, 20.0], 40.0)
        });
        rounds.push(wheel("pulley", [40.0, 0.0, 40.0], 30.0));
        assert_eq!(axles(&rounds, 0.0, None), axles(&car(), 0.0, None));
        // On a ground 30 mm lower nothing rolls.
        assert_eq!(axles(&rounds, -30.0, None).axles, []);
    }

    #[test]
    fn a_wheel_that_is_missing_leaves_what_cannot_be_measured() {
        let car = car();
        let front = axles(&[car[0].clone(), car[2].clone()], 0.0, None);
        assert_eq!(front.wheelbase(), None);
        assert_eq!(front.track(true, None), None);
        let (here, there) = ([135.0, 0.0, 30.0], [-135.0, 0.0, 30.0]);
        let track = front.track(true, Some([here, there]));
        assert_eq!(track.unwrap().mm, 164.0);
        assert_eq!(front.track(false, Some([there, here])), None);
        // A bicycle has a wheelbase and no track.
        let mut bike = vec![car[0].clone(), car[1].clone()];
        bike[0].middle_mm[1] = 0.0;
        bike[1].middle_mm[1] = 0.0;
        let bike = axles(&bike, 0.0, None);
        assert_eq!(bike.wheelbase().unwrap().mm, 270.0);
        assert_eq!(bike.track(true, None), None);
    }

    #[test]
    fn a_printed_wheel_may_have_a_hub_that_stands_out() {
        let mut car = car();
        car[0].bought = false;
        let found = axles(&car, 0.0, None);
        let (front, rear) = (found.track(true, None), found.track(false, None));
        assert_eq!(front.unwrap().off_mm, PRINTED_OFF_MM);
        assert_eq!(rear.unwrap().off_mm, OFF_MM);
    }

    #[test]
    fn what_lies_in_a_wheel_belongs_to_it() {
        let found = axles(&car(), 0.0, None);
        let upright = [[120.0, 150.0], [72.0, 90.0], [6.0, 50.0]];
        assert!(found.holds(&upright));
        let plate = [[-150.0, 150.0], [-40.0, 40.0], [5.0, 8.0]];
        assert!(!found.holds(&plate));
        // An axle goes from one wheel to the other.
        assert!(!found.holds(&[[130.0, 140.0], [-90.0, 90.0], [25.0, 35.0]]));
    }

    /// The box round a wheel that is steered or leans is wider than the
    /// wheel, and it still lies in itself.
    #[test]
    fn a_wheel_that_is_steered_or_leans_holds_what_lies_in_it() {
        for degrees in [0.0_f64, 5.0, 10.0, 20.0, 29.0] {
            let (sin, cos) = degrees.to_radians().sin_cos();
            for axis in [[sin, cos, 0.0], [0.0, cos, sin / 2.0]] {
                let mut car = car();
                car[0].axis = axis;
                let found = axles(&car, 0.0, None);
                assert_eq!(found.track(true, None).unwrap().mm, 164.0);
                let reach = |i: usize| {
                    let along: f64 = axis[i];
                    let half = 13.0 * along.abs() + 30.0 * (1.0 - along * along).max(0.0).sqrt();
                    let middle = car[0].middle_mm[i];
                    [middle - half, middle + half]
                };
                assert!(found.holds(&[reach(0), reach(1), reach(2)]), "{degrees}");
                // A plate under the whole car does not lie in it.
                assert!(!found.holds(&[[-150.0, 150.0], [-90.0, 90.0], [5.0, 8.0]]));
            }
        }
    }

    /// Two wheels bought into one axle part: they are its wheels, and the
    /// rest of the part is none.
    #[test]
    fn a_wheel_in_a_part_is_one_thing_of_it() {
        let mut car = car();
        for (at, item) in [(0, "left"), (2, "right")] {
            car[at].place = "axle".into();
            car[at].item = Some(item.into());
        }
        let found = axles(&car, 0.0, None);
        let base = found.wheelbase().unwrap();
        assert_eq!(base.places, ["rear_right", "rear_left", "axle"]);
        assert_eq!(found.track(true, None).unwrap().places, ["axle"]);
        assert!(found.is_wheel("axle", Some("left")) && found.is_wheel("axle", Some("right")));
        assert!(!found.is_wheel("axle", None) && !found.is_wheel("axle", Some("screw")));
        // Where the whole part is the wheel, so is what was put into it.
        assert!(found.is_wheel("rear_left", None) && found.is_wheel("rear_left", Some("nut")));
        assert!(!found.is_wheel("chassis", None));
    }

    #[test]
    fn the_lowest_is_known_once_nothing_can_be_lower() {
        let reach = |low_mm, exact| Reach { low_mm, exact };
        assert_eq!(lowest(&[]), Lowest::Nothing);
        let things = [reach(5.0, true), reach(6.0, false)];
        assert_eq!(lowest(&things), Lowest::Is(0));
        let things = [reach(5.0, true), reach(4.0, false), reach(9.0, true)];
        assert_eq!(lowest(&things), Lowest::Measure(1));
        let things = [reach(5.0, false), reach(5.0, true)];
        assert_eq!(lowest(&things), Lowest::Is(1));
    }

    #[test]
    fn a_distance_has_to_be_met_and_the_clearance_only_kept() {
        let base = |mm| off(Measure::Wheelbase, mm, 270.0, OFF_MM);
        assert_eq!(base(270.05), None);
        assert_eq!(base(276.0), Some(6.0));
        assert_eq!(base(264.0), Some(-6.0));
        let clears = |mm| off(Measure::GroundClearance, mm, 5.0, OFF_MM);
        assert_eq!((clears(5.0), clears(12.0)), (None, None));
        assert_eq!(clears(3.0), Some(-2.0));
    }
}
