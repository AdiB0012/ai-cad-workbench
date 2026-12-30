//! What a vehicle weighs, where its weight sits and what each axle carries
//! (F-406; architecture, "The vehicle's balance").
//!
//! Plain statics on where things stand: the centre of mass is the mean of all
//! things by their mass, and on level ground an axle carries the more the
//! nearer the centre is to it. Nothing here knows a part or a wheel; the gate
//! says what weighs what and where the axles are.
//!
//! **What an estimate leaves open is said.** The mass of a printed part is
//! known to so many percent, so the split is too: [`Split::off_points`] is how
//! far it goes when every estimate is off to the worst side at once.

use serde::Serialize;

/// Something that weighs, where it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Load {
    pub mass_g: f64,
    pub centre_mm: [f64; 3],
    /// How far the mass may be off, to each side, in %.
    pub off_pct: f64,
}

/// Several things as one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Together {
    pub mass_g: f64,
    pub centre_mm: [f64; 3],
    /// How far the mass may be off, to each side, in g.
    pub off_g: f64,
}

/// All `loads` as one. None while nothing weighs.
pub fn together(loads: &[Load]) -> Option<Together> {
    let mass_g: f64 = loads.iter().map(|load| load.mass_g).sum();
    if !(mass_g.is_finite() && mass_g > 0.0) {
        return None;
    }
    let share = |i: usize| -> f64 {
        let sum: f64 = loads.iter().map(|one| one.mass_g * one.centre_mm[i]).sum();
        sum / mass_g
    };
    Some(Together {
        mass_g,
        centre_mm: [share(0), share(1), share(2)],
        off_g: loads
            .iter()
            .map(|one| one.mass_g * one.off_pct / 100.0)
            .sum(),
    })
}

/// Where a vehicle with two axles stands on the ground, along the way it
/// drives.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rests {
    /// The axis it drives along: 0 for X and 1 for Y.
    pub along: usize,
    pub rear_mm: f64,
    pub front_mm: f64,
}

/// What the two axles carry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Split {
    pub front_g: f64,
    pub rear_g: f64,
    /// The share of the front axle. Below 0 or above 100 the vehicle tips over
    /// its rear or its front axle.
    pub front_pct: f64,
    /// How far that share may be off, to each side, in points of a percent.
    pub off_points: f64,
}

impl Rests {
    /// From the rear axle to the front one, below zero for a vehicle that
    /// drives towards the lower end of its axis.
    fn base_mm(&self) -> f64 {
        self.front_mm - self.rear_mm
    }

    /// Two axles that stand apart. Without it nothing can be split.
    pub fn stand_apart(&self) -> bool {
        self.base_mm().is_finite() && self.base_mm().abs() >= 1.0
    }

    /// Whether something at `mm` along the way it drives is between the axles.
    pub fn between(&self, mm: f64) -> bool {
        let (low, high) = (
            self.rear_mm.min(self.front_mm),
            self.rear_mm.max(self.front_mm),
        );
        (low..=high).contains(&mm)
    }

    /// How `loads` rest on the two axles.
    pub fn split(&self, loads: &[Load]) -> Option<Split> {
        let all = together(loads).filter(|_| self.stand_apart())?;
        let share = |mm: f64| (mm - self.rear_mm) / self.base_mm();
        let centre = all.centre_mm[self.along];
        let front = share(centre);
        let off: f64 = loads
            .iter()
            .map(|one| one.mass_g * one.off_pct * (one.centre_mm[self.along] - centre).abs())
            .sum();
        Some(Split {
            front_g: all.mass_g * front,
            rear_g: all.mass_g * (1.0 - front),
            front_pct: 100.0 * front,
            off_points: off / (all.mass_g * self.base_mm().abs()),
        })
    }

    /// By how many points the share of the front axle grows when `mass_g` of
    /// the `all_g` goes `mm` towards the front.
    pub fn points(&self, mass_g: f64, all_g: f64, mm: f64) -> f64 {
        100.0 * mass_g / all_g * mm / self.base_mm().abs()
    }

    /// Which way along its axis the front lies: 1 or -1.
    pub fn ahead(&self) -> f64 {
        self.base_mm().signum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(mass_g: f64, x: f64, off_pct: f64) -> Load {
        Load {
            mass_g,
            centre_mm: [x, 0.0, 20.0],
            off_pct,
        }
    }

    const CAR: Rests = Rests {
        along: 0,
        rear_mm: -100.0,
        front_mm: 100.0,
    };

    /// By hand: 300 g at -50, 100 g at 50 and 600 g at 10 make 1000 g at -4,
    /// which is 96 mm of 200 before the rear axle: 48 % in front.
    #[test]
    fn the_axles_carry_what_the_lever_gives_them() {
        let car = [
            load(300.0, -50.0, 0.0),
            load(100.0, 50.0, 0.0),
            load(600.0, 10.0, 0.0),
        ];
        let all = together(&car).unwrap();
        assert_eq!((all.mass_g, all.off_g), (1000.0, 0.0));
        assert!((all.centre_mm[0] + 4.0).abs() < 1e-9);
        assert_eq!(all.centre_mm[2], 20.0);
        let split = CAR.split(&car).unwrap();
        assert!((split.front_pct - 48.0).abs() < 1e-9);
        assert!((split.front_g - 480.0).abs() < 1e-9);
        assert!((split.rear_g - 520.0).abs() < 1e-9);
        assert_eq!(split.off_points, 0.0);

        // The same car that drives the other way.
        let back = Rests {
            rear_mm: 100.0,
            front_mm: -100.0,
            ..CAR
        };
        assert!((back.split(&car).unwrap().front_pct - 52.0).abs() < 1e-9);
        assert_eq!((CAR.ahead(), back.ahead()), (1.0, -1.0));
    }

    #[test]
    fn a_thing_that_goes_ahead_takes_weight_with_it() {
        let at = |x| [load(200.0, x, 0.0), load(800.0, 0.0, 0.0)];
        let share = |x| CAR.split(&at(x)).unwrap().front_pct;
        let points = CAR.points(200.0, 1000.0, 10.0);
        // 200 g of 1000 g over 10 mm of 200 mm.
        assert!((points - 1.0).abs() < 1e-9);
        assert!((share(10.0) - share(0.0) - points).abs() < 1e-9);
    }

    /// The worst an estimate can do is a little more than what it does when it
    /// is off to one side.
    #[test]
    fn an_estimate_that_is_off_moves_the_split_no_further_than_it_says() {
        let car = |a: f64, b: f64| [load(200.0 * a, -80.0, 15.0), load(300.0 * b, 60.0, 15.0)];
        let split = CAR.split(&car(1.0, 1.0)).unwrap();
        for (a, b) in [(1.15, 0.85), (0.85, 1.15), (1.15, 1.15)] {
            let other = CAR.split(&car(a, b)).unwrap();
            let off = (other.front_pct - split.front_pct).abs();
            assert!(off <= split.off_points * 1.05, "{off} {}", split.off_points);
        }
        assert!((together(&car(1.0, 1.0)).unwrap().off_g - 75.0).abs() < 1e-9);
    }

    #[test]
    fn a_car_whose_weight_is_behind_its_wheels_tips_over() {
        let split = CAR.split(&[load(500.0, -120.0, 0.0)]).unwrap();
        assert!(split.front_pct < 0.0 && split.front_g < 0.0);
    }

    #[test]
    fn nothing_to_weigh_or_to_stand_on_has_no_split() {
        assert_eq!(together(&[]), None);
        assert_eq!(CAR.split(&[]), None);
        let one = Rests {
            front_mm: -100.0,
            ..CAR
        };
        assert!(!one.stand_apart());
        assert_eq!(one.split(&[load(1.0, 0.0, 0.0)]), None);
    }
}
