//! How good a way to lay a part on the plate is (F-506).
//!
//! The geometry worker measures each way; the rules here turn the numbers
//! into four points, and the points into one score (AD-04):
//!
//! - **support**: how little support the part needs, against its own
//!   volume;
//! - **strength**: how much of the material's strength along the layers is
//!   left for the main load;
//! - **surface**: how much of the surface comes out without steps or marks
//!   of support;
//! - **bed**: how well the part holds on to the plate, from its height and
//!   what lies flat on it.
//!
//! Each point runs from 0 to 100, 100 the best, and so does the score. The
//! weights and the values where a point is one half are in
//! `data/printability.toml`, with their sources.
//!
//! **Whether it holds.** Points that add up cannot say that a part does not
//! stand at all: one that needs no support, is smooth and strong has 80 of
//! them, on however small a foot. So a way holds only while the plate keeps
//! its foot down against a push at the top ([`OrientationRules::holds`]). A way
//! that does not hold has to be propped up, and loses points the taller it
//! stands for the room it takes.
//!
//! **The main load.** A part is weakest across its layers, so a way is good
//! when the load runs along them. The user may name the axis the part is
//! loaded along. Without that, the longer the part is along an axis, the
//! more it is taken to be loaded along it, by the square of its length: a
//! wing along its span, a cube along no axis more than another.

use serde::{Deserialize, Serialize};

use crate::material::Strength;

/// An axis of the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// The name the project's files and the tools use.
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// The direction of the model that points up when the part prints.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum Up {
    #[serde(rename = "+X")]
    PlusX,
    #[serde(rename = "-X")]
    MinusX,
    #[serde(rename = "+Y")]
    PlusY,
    #[serde(rename = "-Y")]
    MinusY,
    /// As modeled.
    #[default]
    #[serde(rename = "+Z")]
    PlusZ,
    #[serde(rename = "-Z")]
    MinusZ,
}

impl Up {
    pub const ALL: [Self; 6] = [
        Self::PlusX,
        Self::MinusX,
        Self::PlusY,
        Self::MinusY,
        Self::PlusZ,
        Self::MinusZ,
    ];

    /// The name the project's files, the tools and the worker use.
    pub fn name(self) -> &'static str {
        match self {
            Self::PlusX => "+X",
            Self::MinusX => "-X",
            Self::PlusY => "+Y",
            Self::MinusY => "-Y",
            Self::PlusZ => "+Z",
            Self::MinusZ => "-Z",
        }
    }
}

/// How the ways to lay a part down are scored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrientationRules {
    pub support_weight: f64,
    pub strength_weight: f64,
    pub surface_weight: f64,
    pub bed_weight: f64,
    /// The support, as a share of the part's volume, that halves its point.
    pub half_support_share: f64,
    /// The height, against the width of the foot ([`Laid::foot`]), that
    /// halves the bed's point.
    pub half_slenderness: f64,
    /// How hard the nozzle may push the top of a part aside, in N.
    pub push_n: f64,
    /// What the plate holds a part with, in MPa, before its foot comes off.
    pub hold_mpa: f64,
    pub cite: Vec<String>,
}

impl OrientationRules {
    /// Whether the plate holds the part that lies as `laid` when the nozzle
    /// pushes its top aside. The push turns the part over the edge of its
    /// foot, so the pull there is the push times the height over the foot's
    /// section modulus, a sixth of its area times its width. Feet that stand
    /// apart count as one of their whole area ([`Laid::foot`]): a few small
    /// points do not hold a tall part, since each has to stick by itself.
    pub fn holds(&self, laid: &Laid) -> bool {
        let section_mm3 = laid.contact_mm2 * laid.foot() / 6.0;
        section_mm3 > 0.0 && self.push_n * laid.height_mm <= self.hold_mpa * section_mm3
    }

    /// The weights add up to 1 and none is negative; both halves, the push
    /// and the hold are numbers above zero.
    pub(crate) fn validate(&self) -> Result<(), String> {
        let weights = [
            ("support_weight", self.support_weight),
            ("strength_weight", self.strength_weight),
            ("surface_weight", self.surface_weight),
            ("bed_weight", self.bed_weight),
        ];
        for (name, weight) in weights {
            if !(weight.is_finite() && weight >= 0.0) {
                return Err(format!(
                    "orientation.{name} must be a number of at least 0, not {weight}"
                ));
            }
        }
        let sum: f64 = weights.iter().map(|(_, weight)| weight).sum();
        if (sum - 1.0).abs() > 1e-9 {
            return Err(format!(
                "the weights of orientation must add up to 1, not {sum}"
            ));
        }
        for (name, half) in [
            ("half_support_share", self.half_support_share),
            ("half_slenderness", self.half_slenderness),
            ("push_n", self.push_n),
            ("hold_mpa", self.hold_mpa),
        ] {
            if !(half.is_finite() && half > 0.0) {
                return Err(format!(
                    "orientation.{name} must be a number above 0, not {half}"
                ));
            }
        }
        Ok(())
    }
}

/// What the kernel measured of a part laid one way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Laid {
    /// The direction of the model that points up, one unit long.
    pub up: [f64; 3],
    /// How high the part stands.
    pub height_mm: f64,
    /// How much of the plate the box around it takes.
    pub room_mm2: f64,
    /// How much of the part lies flat on the plate.
    pub contact_mm2: f64,
    /// How wide that is at its narrowest, against tipping over.
    pub foot_mm: f64,
    /// The volume between what overhangs too far and what lies under it.
    pub support_mm3: f64,
    /// The share of the surface that comes out rough, 0 to 1.
    pub rough_share: f64,
}

impl Laid {
    /// How wide the part's foot counts: as wide as what lies on the plate is
    /// at its narrowest, so a long strip is a poor one, and no wider than a
    /// square of the same area, so four pins that stand apart are one too.
    fn foot(&self) -> f64 {
        self.foot_mm.min(self.contact_mm2.max(0.0).sqrt())
    }

    /// How much of the points is left of a way that does not hold: half of
    /// them when the part stands as high as the room it takes is wide.
    fn propped(&self) -> f64 {
        if self.room_mm2 > 0.0 {
            halved(self.height_mm / self.room_mm2.sqrt(), 1.0)
        } else {
            0.0
        }
    }
}

/// What of the part itself the score needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Whole {
    pub volume_mm3: f64,
    /// The box of the part as modeled, along X, Y and Z.
    pub size_mm: [f64; 3],
}

/// The points of one way, each from 0 to 100, to a tenth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Points {
    pub score: f64,
    pub support: f64,
    pub strength: f64,
    pub surface: f64,
    pub bed: f64,
    /// Whether the plate holds it ([`OrientationRules::holds`]).
    pub holds: bool,
}

/// The points of a part laid as `laid`, printed from a material of
/// `strength` and loaded along `load`, or as its shape suggests.
pub fn points(
    laid: &Laid,
    whole: &Whole,
    strength: &Strength,
    load: Option<Axis>,
    rules: &OrientationRules,
) -> Points {
    let support = if whole.volume_mm3 > 0.0 {
        halved(
            laid.support_mm3 / whole.volume_mm3,
            rules.half_support_share,
        )
    } else {
        0.0
    };
    // A part that touches the plate in a line or a point holds on to nothing.
    let foot = laid.foot();
    let bed = if foot > 0.0 {
        halved(laid.height_mm / foot, rules.half_slenderness)
    } else {
        0.0
    };
    let surface = 1.0 - laid.rough_share.clamp(0.0, 1.0);
    let strength = strength_left(strength, across(laid.up, load_shares(whole.size_mm, load)));
    let sum = rules.support_weight * support
        + rules.strength_weight * strength
        + rules.surface_weight * surface
        + rules.bed_weight * bed;
    let holds = rules.holds(laid);
    Points {
        score: tenths(if holds { sum } else { sum * laid.propped() }),
        support: tenths(support),
        strength: tenths(strength),
        surface: tenths(surface),
        bed: tenths(bed),
        holds,
    }
}

/// 1 at zero, one half at `half`, and ever less past it.
fn halved(value: f64, half: f64) -> f64 {
    1.0 / (1.0 + value.max(0.0) / half)
}

/// A share as points out of 100, to a tenth, so two ways that differ by
/// less than anyone can see score the same (NF-09).
fn tenths(share: f64) -> f64 {
    (share * 1000.0).round() / 10.0
}

/// How the load splits over X, Y and Z: all on the axis the user names, or
/// by the square of the part's length along each.
fn load_shares(size: [f64; 3], load: Option<Axis>) -> [f64; 3] {
    match load {
        Some(Axis::X) => [1.0, 0.0, 0.0],
        Some(Axis::Y) => [0.0, 1.0, 0.0],
        Some(Axis::Z) => [0.0, 0.0, 1.0],
        None => {
            let squares = size.map(|side| side * side);
            let sum: f64 = squares.iter().sum();
            if sum > 0.0 {
                squares.map(|square| square / sum)
            } else {
                [1.0 / 3.0; 3]
            }
        }
    }
}

/// How much of the load runs across the layers, 0 to 1: the square of the
/// sine of its angle to them.
fn across(up: [f64; 3], load: [f64; 3]) -> f64 {
    let sum: f64 = (0..3).map(|i| load[i] * up[i] * up[i]).sum();
    sum.clamp(0.0, 1.0)
}

/// The strength at an angle to the layers, as a share of the greater of the
/// two the material has: Hankinson's equation, with `across` the square of
/// the angle's sine.
fn strength_left(strength: &Strength, across: f64) -> f64 {
    let (along, over) = (strength.tensile_xy_mpa, strength.tensile_z_mpa);
    let at_angle = along * over / (along * across + over * (1.0 - across));
    (at_angle / along.max(over)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> OrientationRules {
        crate::printability::builtin().unwrap().orientation
    }

    fn material(id: &str) -> Strength {
        crate::builtin_material(id).unwrap().unwrap().strength
    }

    /// A 40 mm cube on the plate.
    const CUBE: Whole = Whole {
        volume_mm3: 64_000.0,
        size_mm: [40.0, 40.0, 40.0],
    };
    const FLAT: Laid = Laid {
        up: [0.0, 0.0, 1.0],
        height_mm: 40.0,
        room_mm2: 1600.0,
        contact_mm2: 1600.0,
        foot_mm: 40.0,
        support_mm3: 0.0,
        rough_share: 0.0,
    };

    fn of(laid: Laid, whole: Whole) -> Points {
        points(&laid, &whole, &material("pla"), None, &rules())
    }

    #[test]
    fn support_halves_at_its_share_of_the_part() {
        assert_eq!(of(FLAT, CUBE).support, 100.0);
        let quarter = Laid {
            support_mm3: 16_000.0,
            ..FLAT
        };
        assert_eq!(of(quarter, CUBE).support, 50.0);
        let as_much = Laid {
            support_mm3: 64_000.0,
            ..FLAT
        };
        assert_eq!(of(as_much, CUBE).support, 20.0);
        // A part without a volume has nothing to score.
        let empty = Whole {
            volume_mm3: 0.0,
            ..CUBE
        };
        assert_eq!(of(FLAT, empty).support, 0.0);
    }

    #[test]
    fn the_bed_wants_a_low_part_on_a_wide_foot() {
        // As high as its foot is wide: 1 / (1 + 1/5).
        assert_eq!(of(FLAT, CUBE).bed, 83.3);
        let tall = Laid {
            height_mm: 200.0,
            ..FLAT
        };
        assert_eq!(of(tall, CUBE).bed, 50.0);
        let on_a_line = Laid {
            contact_mm2: 0.0,
            ..FLAT
        };
        assert_eq!(of(on_a_line, CUBE).bed, 0.0);
        // A strip of the same area tips over its narrow side, and four pins
        // as far apart as the cube is wide hold on by their area alone.
        let strip = Laid {
            foot_mm: 2.0,
            ..FLAT
        };
        assert_eq!(of(strip, CUBE).bed, 20.0);
        let pins = Laid {
            contact_mm2: 16.0,
            foot_mm: 60.0,
            ..FLAT
        };
        assert_eq!(of(pins, CUBE).bed, 33.3);
    }

    #[test]
    fn the_surface_counts_what_is_not_rough() {
        let half = Laid {
            rough_share: 0.5,
            ..FLAT
        };
        assert_eq!(of(half, CUBE).surface, 50.0);
        assert_eq!(of(FLAT, CUBE).surface, 100.0);
    }

    #[test]
    fn a_load_across_the_layers_has_the_material_s_strength_across_them() {
        let strength = Strength {
            tensile_xy_mpa: 40.0,
            tensile_z_mpa: 20.0,
            condition: "as printed".into(),
            cite: vec![],
        };
        let at = |load| points(&FLAT, &CUBE, &strength, load, &rules()).strength;
        assert_eq!(at(Some(Axis::Z)), 50.0);
        assert_eq!(at(Some(Axis::X)), 100.0);
        assert_eq!(at(Some(Axis::Y)), 100.0);
        // At 45 degrees Hankinson's equation gives 2ab / (a + b).
        let leaning = Laid {
            up: [0.5_f64.sqrt(), 0.0, 0.5_f64.sqrt()],
            ..FLAT
        };
        let points = points(&leaning, &CUBE, &strength, Some(Axis::Z), &rules());
        assert_eq!(points.strength, 66.7);
        // A material stronger across its layers prints best that way.
        let odd = Strength {
            tensile_xy_mpa: 20.0,
            tensile_z_mpa: 40.0,
            ..strength
        };
        let across = super::points(&FLAT, &CUBE, &odd, Some(Axis::Z), &rules());
        assert_eq!(across.strength, 100.0);
    }

    #[test]
    fn without_a_named_load_a_long_part_is_loaded_along_its_length() {
        let bar = Whole {
            volume_mm3: 20_000.0,
            size_mm: [200.0, 10.0, 10.0],
        };
        let lying = of(FLAT, bar);
        let standing = of(
            Laid {
                up: [1.0, 0.0, 0.0],
                ..FLAT
            },
            bar,
        );
        assert!(lying.strength > 99.9, "{lying:?}");
        assert!(standing.strength < 90.0, "{standing:?}");
        // A cube has no long side, so every way is as strong.
        let sideways = of(
            Laid {
                up: [1.0, 0.0, 0.0],
                ..FLAT
            },
            CUBE,
        );
        assert_eq!(sideways.strength, of(FLAT, CUBE).strength);
        // Carbon fibre lies along the layers, so its strength across them
        // is far less.
        let fibre = points(&FLAT, &CUBE, &material("pa-cf"), Some(Axis::Z), &rules());
        assert!(fibre.strength < 60.0, "{fibre:?}");
    }

    #[test]
    fn the_score_adds_the_points_by_their_weights() {
        let laid = Laid {
            support_mm3: 16_000.0,
            rough_share: 0.25,
            ..FLAT
        };
        let p = points(
            &laid,
            &CUBE,
            &material("pla"),
            Some(Axis::X),
            &OrientationRules {
                support_weight: 0.5,
                strength_weight: 0.3,
                surface_weight: 0.2,
                bed_weight: 0.0,
                ..rules()
            },
        );
        assert_eq!(p.score, 0.5 * 50.0 + 0.3 * 100.0 + 0.2 * 75.0);
    }

    #[test]
    fn a_wing_section_scores_best_on_its_end() {
        // Measured by the worker on a 60 mm wing section, 180 mm long.
        let whole = Whole {
            volume_mm3: 52_606.0,
            size_mm: [60.0, 180.0, 10.3],
        };
        let standing = of(
            Laid {
                up: [0.0, 1.0, 0.0],
                height_mm: 180.0,
                room_mm2: 618.0,
                contact_mm2: 292.0,
                foot_mm: 6.2,
                support_mm3: 0.0,
                rough_share: 0.0,
            },
            whole,
        );
        let lying = of(
            Laid {
                up: [0.0, 0.0, 1.0],
                height_mm: 10.3,
                room_mm2: 10_800.0,
                contact_mm2: 0.0,
                foot_mm: 0.0,
                support_mm3: 14_000.0,
                rough_share: 0.95,
            },
            whole,
        );
        assert!(
            standing.score > lying.score + 30.0,
            "{standing:?} {lying:?}"
        );
        assert!(standing.holds && !lying.holds);
    }

    /// A plate that needs more support lying down than its own volume, and
    /// none when it stands on the tips of two cones (ACW-278).
    #[test]
    fn a_tall_part_on_a_tiny_foot_does_not_hold() {
        let whole = Whole {
            volume_mm3: 140_000.0,
            size_mm: [240.0, 120.0, 31.0],
        };
        let lying = Laid {
            height_mm: 31.0,
            room_mm2: 28_800.0,
            contact_mm2: 1200.0,
            foot_mm: 10.0,
            support_mm3: 350_000.0,
            rough_share: 0.5,
            ..FLAT
        };
        let on_tips = Laid {
            up: [1.0, 0.0, 0.0],
            height_mm: 244.0,
            room_mm2: 3720.0,
            contact_mm2: 6.0,
            foot_mm: 1.7,
            ..FLAT
        };
        let [low, tall] = [lying, on_tips].map(|laid| of(laid, whole));
        assert!(low.holds && !tall.holds, "{low:?} {tall:?}");
        assert!(tall.support == 100.0 && tall.surface == 100.0, "{tall:?}");
        assert!(low.score > tall.score + 20.0, "{low:?} {tall:?}");
        // Sharp tips put nothing flat on the plate, and are no better.
        let sharp = Laid {
            contact_mm2: 0.0,
            foot_mm: 0.0,
            ..on_tips
        };
        let sharp = of(sharp, whole);
        assert!(!sharp.holds && sharp.score <= tall.score, "{sharp:?}");
    }

    #[test]
    fn a_way_holds_by_its_height_and_the_size_and_width_of_its_foot() {
        let rules = rules();
        let square = |side: f64, height_mm: f64| {
            rules.holds(&Laid {
                height_mm,
                contact_mm2: side * side,
                foot_mm: side,
                ..FLAT
            })
        };
        // 6 x 0.1 N x h / side^3 = 0.3 MPa at h = side^3 / 2.
        assert!(square(4.0, 31.9) && !square(4.0, 32.1));
        assert!(square(10.0, 250.0) && !square(2.0, 5.0) && square(2.0, 3.0));
        // Four legs of 5 mm square hold a part as high as the printer. Three
        // cone tips 100 mm apart do not, and hold only a low one.
        let apart = |contact_mm2: f64, height_mm: f64| {
            rules.holds(&Laid {
                height_mm,
                contact_mm2,
                foot_mm: 100.0,
                ..FLAT
            })
        };
        assert!(apart(4.0 * 25.0, 250.0));
        assert!(!apart(9.4, 244.0) && apart(9.4, 14.0));
        // A long strip holds by its length where a square as wide does not.
        let strip = Laid {
            height_mm: 200.0,
            contact_mm2: 5.0 * 120.0,
            foot_mm: 5.0,
            ..FLAT
        };
        assert!(rules.holds(&strip) && !square(5.0, 200.0));
    }

    #[test]
    fn a_way_that_does_not_hold_loses_points_for_its_height() {
        let round = Laid {
            contact_mm2: 0.0,
            foot_mm: 0.0,
            ..FLAT
        };
        // As high as the room it takes is wide: half of what is left
        // without the hold.
        let sum = 0.4 * 100.0 + 0.2 * of(FLAT, CUBE).strength + 0.2 * 100.0;
        assert!((of(round, CUBE).score - sum / 2.0).abs() <= 0.1);
        let tall = Laid {
            height_mm: 120.0,
            ..round
        };
        assert!((of(tall, CUBE).score - sum / 4.0).abs() <= 0.1);
        // The box of nothing takes no room.
        let nothing = Laid {
            room_mm2: 0.0,
            ..round
        };
        assert_eq!(of(nothing, CUBE).score, 0.0);
    }

    #[test]
    fn rules_that_do_not_add_up_are_refused() {
        assert!(rules().validate().is_ok());
        let heavy = OrientationRules {
            bed_weight: 0.3,
            ..rules()
        };
        assert!(heavy.validate().unwrap_err().contains("add up to 1"));
        let negative = OrientationRules {
            bed_weight: -0.2,
            support_weight: 0.8,
            ..rules()
        };
        assert!(negative.validate().unwrap_err().contains("bed_weight"));
        for bad in [0.0, -1.0, f64::NAN] {
            let half = OrientationRules {
                half_slenderness: bad,
                ..rules()
            };
            assert!(half.validate().unwrap_err().contains("half_slenderness"));
            let weak = OrientationRules {
                hold_mpa: bad,
                ..rules()
            };
            assert!(weak.validate().unwrap_err().contains("hold_mpa"));
        }
    }

    #[test]
    fn a_direction_reads_as_it_is_named() {
        for up in Up::ALL {
            let text = serde_json::to_string(&up).unwrap();
            assert_eq!(text, format!("{:?}", up.name()));
            assert_eq!(serde_json::from_str::<Up>(&text).unwrap(), up);
        }
    }
}
