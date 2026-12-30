//! The room a component takes and the room it needs free, as plain blocks
//! (F-402, F-404, F-407): its body, ears, boss and shaft at their real size,
//! and its keep-out zones. Whoever compares them with a space or a printed
//! part needs no kernel for it, and nothing here is a guess (AD-04).
//!
//! A keep-out zone lies next to the body, not next to the ears: on one of its
//! sides, all around it, below the mounting face or past the far end, as far
//! as its reach says. It holds none of the component itself.
//!
//! None of it is in a rebuild request: a zone the user changes gives no part
//! another version (AD-14).

use serde::Serialize;

use super::solid::{Along, Bar, Linked, Solid, Standing};
use super::{Component, Shape, Side, Zone, ZoneKind};

/// A plain block in the component's own frame, along its Z.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Block {
    Round {
        /// Where its axis stands.
        at_mm: [f64; 2],
        d_mm: f64,
        /// A ring leaves this much open in its middle.
        #[serde(skip_serializing_if = "Option::is_none")]
        inner_d_mm: Option<f64>,
        from_mm: f64,
        to_mm: f64,
    },
    Square {
        min_mm: [f64; 3],
        max_mm: [f64; 3],
    },
}

/// What of a component takes up a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Takes {
    Body,
    Ears,
    Boss,
    Shaft,
    Housing,
    Spring,
    Rod,
}

impl Takes {
    pub fn word(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Ears => "ears",
            Self::Boss => "boss",
            Self::Shaft => "shaft",
            Self::Housing => "housing",
            Self::Spring => "spring",
            Self::Rod => "rod",
        }
    }
}

/// One keep-out zone as blocks: four of them for the room all around a square
/// body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Free {
    pub zone: ZoneKind,
    /// How far it goes from the component at the most.
    pub reach_mm: f64,
    pub blocks: Vec<Block>,
}

impl ZoneKind {
    /// What the room is for, as a sentence names it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Cooling => "the room for its cooling",
            Self::Cables => "the room for its cables",
            Self::Connector => "the room for its connector",
            Self::Moving => "the room for what moves on it",
        }
    }
}

impl Block {
    fn volume_mm3(&self) -> f64 {
        match *self {
            Self::Square { min_mm, max_mm } => (0..3).map(|i| max_mm[i] - min_mm[i]).product(),
            Self::Round {
                d_mm,
                inner_d_mm,
                from_mm,
                to_mm,
                ..
            } => {
                let hollow = inner_d_mm.unwrap_or_default();
                std::f64::consts::PI / 4.0 * (d_mm * d_mm - hollow * hollow) * (to_mm - from_mm)
            }
        }
    }

    fn middle_mm(&self) -> [f64; 3] {
        match *self {
            Self::Square { min_mm, max_mm } => {
                std::array::from_fn(|i| (min_mm[i] + max_mm[i]) / 2.0)
            }
            Self::Round {
                at_mm: [x, y],
                from_mm,
                to_mm,
                ..
            } => [x, y, (from_mm + to_mm) / 2.0],
        }
    }

    /// How far the block reaches along the unit vector `way`, both ways, from
    /// the component's origin.
    pub fn reach(&self, way: [f64; 3]) -> [f64; 2] {
        let along = |min: [f64; 3], max: [f64; 3]| {
            let mut ends = [0.0; 2];
            for i in 0..3 {
                let (a, b) = (way[i] * min[i], way[i] * max[i]);
                ends[0] += a.min(b);
                ends[1] += a.max(b);
            }
            ends
        };
        match *self {
            Self::Square { min_mm, max_mm } => along(min_mm, max_mm),
            Self::Round {
                at_mm: [x, y],
                d_mm,
                from_mm,
                to_mm,
                ..
            } => {
                let [low, high] = along([x, y, from_mm], [x, y, to_mm]);
                let round = d_mm / 2.0 * way[0].hypot(way[1]);
                [low - round, high + round]
            }
        }
    }
}

/// Where a cable leaves the component, in its own frame (F-406).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Plug {
    pub at_mm: [f64; 3],
    /// The way out of it, a unit vector along an axis, and how far a plug or
    /// a bend needs the room there. None where the spec says nothing of a
    /// connector or of cables: the cable then starts at the middle.
    pub out: Option<([f64; 3], f64)>,
}

impl Component {
    /// Where its cable leaves it: at its connector, else where its spec keeps
    /// room for cables, else nobody knows and it is the middle.
    pub fn plug(&self) -> Plug {
        let [across, along, [low, high]] = self.extent_mm();
        let middle = |[a, b]: [f64; 2]| (a + b) / 2.0;
        let (x, y, z) = (middle(across), middle(along), (low + high) / 2.0);
        let zones = self.keep_out.iter().flat_map(|keep_out| &keep_out.zones);
        let zone = zones
            .filter(|zone| matches!(zone.zone, ZoneKind::Connector | ZoneKind::Cables))
            .min_by_key(|zone| zone.zone != ZoneKind::Connector);
        let Some(zone) = zone else {
            return Plug {
                at_mm: [x, y, z],
                out: None,
            };
        };
        let at = (zone.from_mm.unwrap_or(low) + zone.to_mm.unwrap_or(high)) / 2.0;
        let (at_mm, way) = match zone.side {
            Side::Mount => ([x, y, low], [0.0, 0.0, -1.0]),
            Side::Away => ([x, y, high], [0.0, 0.0, 1.0]),
            Side::East => ([across[1], y, at], [1.0, 0.0, 0.0]),
            Side::West => ([across[0], y, at], [-1.0, 0.0, 0.0]),
            Side::North => ([x, along[1], at], [0.0, 1.0, 0.0]),
            Side::South => ([x, along[0], at], [0.0, -1.0, 0.0]),
            // To any side: the way it takes is not known.
            Side::Around => {
                let at_mm = [x, y, at];
                return Plug { at_mm, out: None };
            }
        };
        Plug {
            at_mm,
            out: Some((way, zone.reach_mm)),
        }
    }

    /// The middle of what it takes up, by volume: where its weight sits, as far
    /// as its outside says. None for a component of no size (F-406).
    pub fn middle_mm(&self) -> Option<[f64; 3]> {
        let blocks = self.takes();
        let each = blocks
            .iter()
            .map(|(_, block)| (block.volume_mm3(), block.middle_mm()));
        let all: Vec<(f64, [f64; 3])> = each.collect();
        let whole: f64 = all.iter().map(|(volume, _)| volume).sum();
        (whole > 0.0).then(|| {
            std::array::from_fn(|i| all.iter().map(|(v, at)| v * at[i]).sum::<f64>() / whole)
        })
    }

    /// What the component takes up. The sizes nobody knows are not in it.
    pub fn takes(&self) -> Vec<(Takes, Block)> {
        self.solid().map(|solid| takes(&solid)).unwrap_or_default()
    }

    /// Its keep-out zones, in the order of the spec.
    pub fn keeps_free(&self) -> Vec<Free> {
        let zones = self.keep_out.iter().flat_map(|keep_out| &keep_out.zones);
        zones
            .map(|zone| Free {
                zone: zone.zone,
                reach_mm: zone.reach_mm,
                blocks: self.free(zone),
            })
            .collect()
    }

    fn free(&self, zone: &Zone) -> Vec<Block> {
        let [[west, east], [south, north], [low, high]] = self.extent_mm();
        let upright = self.envelope.shape == Shape::Cylinder && !self.lies();
        let round = self.envelope.diameter_mm.filter(|_| upright);
        let reach = zone.reach_mm;
        let square = |min_mm, max_mm| Block::Square { min_mm, max_mm };
        // Over the ends the zone is as wide as the body there.
        let end = |from_mm: f64, to_mm: f64| match round {
            Some(d_mm) => Block::Round {
                at_mm: [0.0; 2],
                d_mm,
                inner_d_mm: None,
                from_mm,
                to_mm,
            },
            None => square([west, south, from_mm], [east, north, to_mm]),
        };
        let from = zone.from_mm.unwrap_or(low);
        let to = zone.to_mm.unwrap_or(high);
        match zone.side {
            Side::Mount => vec![end(low - reach, low)],
            Side::Away => vec![end(high, high + reach)],
            Side::East => vec![square([east, south, from], [east + reach, north, to])],
            Side::West => vec![square([west - reach, south, from], [west, north, to])],
            Side::North => vec![square([west, north, from], [east, north + reach, to])],
            Side::South => vec![square([west, south - reach, from], [east, south, to])],
            Side::Around => match round {
                Some(d_mm) => vec![Block::Round {
                    at_mm: [0.0; 2],
                    d_mm: d_mm + 2.0 * reach,
                    inner_d_mm: Some(d_mm),
                    from_mm: from,
                    to_mm: to,
                }],
                None => vec![
                    square(
                        [east, south - reach, from],
                        [east + reach, north + reach, to],
                    ),
                    square(
                        [west - reach, south - reach, from],
                        [west, north + reach, to],
                    ),
                    square([west, north, from], [east, north + reach, to]),
                    square([west, south - reach, from], [east, south, to]),
                ],
            },
        }
    }
}

fn takes(solid: &Solid) -> Vec<(Takes, Block)> {
    match solid {
        Solid::Standing(standing) => standing_takes(standing),
        Solid::Linked(Linked { pieces, .. }) => pieces
            .iter()
            .flat_map(|piece| {
                let what = match piece.name {
                    "housing" => Takes::Housing,
                    "spring" => Takes::Spring,
                    "shaft" => Takes::Shaft,
                    _ => Takes::Rod,
                };
                piece.bars.iter().map(move |bar| (what, block(bar)))
            })
            .collect(),
    }
}

/// The block of one bar: one that lies along X takes up the box round it.
fn block(bar: &Bar) -> Block {
    let half = bar.d_mm / 2.0;
    match bar.along {
        Along::X => Block::Square {
            min_mm: [bar.from_mm, -half, bar.at_mm - half],
            max_mm: [bar.to_mm, half, bar.at_mm + half],
        },
        Along::Z => Block::Round {
            at_mm: [bar.at_mm, 0.0],
            d_mm: bar.d_mm,
            inner_d_mm: None,
            from_mm: bar.from_mm,
            to_mm: bar.to_mm,
        },
    }
}

fn standing_takes(solid: &Standing) -> Vec<(Takes, Block)> {
    let upright = |x: f64, d_mm: f64, a: f64, b: f64| Block::Round {
        at_mm: [x, 0.0],
        d_mm,
        inner_d_mm: None,
        from_mm: a.min(b),
        to_mm: a.max(b),
    };
    let plate = |[length, width]: [f64; 2], from: f64, to: f64| Block::Square {
        min_mm: [-length / 2.0, -width / 2.0, from],
        max_mm: [length / 2.0, width / 2.0, to],
    };
    let body = &solid.body;
    let mut all = Vec::new();
    match (body.d_mm, body.size_mm) {
        (Some(d), _) => all.push((Takes::Body, upright(0.0, d, body.from_mm, body.to_mm))),
        (None, Some(size)) => all.push((Takes::Body, plate(size, body.from_mm, body.to_mm))),
        (None, None) => {}
    }
    let ears = solid.flange.as_ref();
    all.extend(ears.map(|ears| (Takes::Ears, plate(ears.size_mm, 0.0, ears.to_mm))));
    let boss = solid.boss.as_ref();
    all.extend(boss.map(|b| (Takes::Boss, upright(b.x_mm, b.d_mm, -b.height_mm, 0.0))));
    let shafts = solid.shaft.iter().chain(&solid.shaft_far);
    all.extend(shafts.map(|s| (Takes::Shaft, upright(s.x_mm, s.d_mm, s.from_mm, s.to_mm))));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A component 40 mm long and 20 mm wide that sinks 27 mm into its mount
    /// and stands 10 mm above it, or a round one of 36 mm, with one zone.
    fn component(shape: &str, zone: &str) -> Component {
        let text = format!(
            "schema_version = 1\nid = \"user-thing\"\nmodel = \"Thing\"\ncategory = \"servo\"\n\
             [envelope]\n{shape}\nmeasured = true\n[keep_out]\nmeasured = true\n[[keep_out.zones]]\nzone = \"cables\"\n{zone}\n"
        );
        Component::parse("thing", &text).unwrap()
    }

    const SQUARE: &str =
        "shape = \"box\"\nlength_mm = 40\nwidth_mm = 20\nheight_mm = 37\nsinks_mm = 27";
    const ROUND: &str = "shape = \"cylinder\"\ndiameter_mm = 36\nlength_mm = 50";

    /// How far the only zone reaches along X, Y and Z.
    fn reaches(shape: &str, zone: &str) -> [[f64; 2]; 3] {
        let free = component(shape, zone).keeps_free();
        let [free] = free.as_slice() else {
            panic!("{free:?}");
        };
        let ways = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        ways.map(|way| {
            let along = free.blocks.iter().map(|block| block.reach(way));
            along
                .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
                .unwrap()
        })
    }

    /// F-402: a zone lies next to the body on its side, over the whole height
    /// of it, or between the heights it gives.
    #[test]
    fn a_zone_lies_next_to_its_side() {
        let body = [-27.0, 10.0];
        for (side, zone) in [
            ("mount", [[-20.0, 20.0], [-10.0, 10.0], [-32.0, -27.0]]),
            ("away", [[-20.0, 20.0], [-10.0, 10.0], [10.0, 15.0]]),
            ("east", [[20.0, 25.0], [-10.0, 10.0], body]),
            ("west", [[-25.0, -20.0], [-10.0, 10.0], body]),
            ("north", [[-20.0, 20.0], [10.0, 15.0], body]),
            ("south", [[-20.0, 20.0], [-15.0, -10.0], body]),
            ("around", [[-25.0, 25.0], [-15.0, 15.0], body]),
        ] {
            let on = format!("side = \"{side}\"\nreach_mm = 5");
            assert_eq!(reaches(SQUARE, &on), zone, "{side}");
        }
        let low = "side = \"east\"\nreach_mm = 5\nfrom_mm = -27\nto_mm = -20";
        assert_eq!(reaches(SQUARE, low)[2], [-27.0, -20.0]);
    }

    /// F-406: a cable starts at the middle of the side its zone is on, and
    /// goes on as far as that zone reaches.
    #[test]
    fn a_cable_leaves_at_the_connector() {
        let plug = |zone: &str| component(SQUARE, zone).plug();
        let low = "side = \"west\"\nreach_mm = 5\nfrom_mm = -27\nto_mm = -21";
        let west = Plug {
            at_mm: [-20.0, 0.0, -24.0],
            out: Some(([-1.0, 0.0, 0.0], 5.0)),
        };
        assert_eq!(plug(low), west);
        let up = plug("side = \"away\"\nreach_mm = 8");
        assert_eq!(up.at_mm, [0.0, 0.0, 10.0]);
        assert_eq!(up.out, Some(([0.0, 0.0, 1.0], 8.0)));
        // Nobody knows to which side it goes, or where it is at all.
        let middle = Plug {
            at_mm: [0.0, 0.0, -8.5],
            out: None,
        };
        assert_eq!(plug("side = \"around\"\nreach_mm = 5"), middle);
        let mut bare = component(SQUARE, low);
        bare.keep_out = None;
        assert_eq!(bare.plug(), middle);
        // The connector says it before the room for the cables does.
        let both = format!(
            "{low}\n[[keep_out.zones]]\nzone = \"connector\"\nside = \"east\"\nreach_mm = 9"
        );
        assert_eq!(plug(&both).out, Some(([1.0, 0.0, 0.0], 9.0)));
    }

    /// The room all round leaves out the component itself, square or round.
    #[test]
    fn the_room_all_round_is_a_ring() {
        let around = "side = \"around\"\nreach_mm = 5";
        let free = component(ROUND, around).keeps_free();
        let ring = Block::Round {
            at_mm: [0.0; 2],
            d_mm: 46.0,
            inner_d_mm: Some(36.0),
            from_mm: 0.0,
            to_mm: 50.0,
        };
        assert_eq!(free[0].blocks, [ring]);
        assert_eq!(reaches(ROUND, around)[0], [-23.0, 23.0]);

        let square = component(SQUARE, around).keeps_free();
        let area: f64 = (square[0].blocks.iter())
            .map(|block| match block {
                Block::Square { min_mm, max_mm } => {
                    (max_mm[0] - min_mm[0]) * (max_mm[1] - min_mm[1])
                }
                Block::Round { .. } => panic!("{block:?}"),
            })
            .sum();
        // 50 by 30 mm without the 40 by 20 mm of the body, and nothing twice.
        assert_eq!(area, 50.0 * 30.0 - 40.0 * 20.0);
    }
}
