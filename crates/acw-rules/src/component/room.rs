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

use super::solid::Solid;
use super::{Component, Side, Zone, ZoneKind};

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
}

impl Takes {
    pub fn word(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Ears => "ears",
            Self::Boss => "boss",
            Self::Shaft => "shaft",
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

impl Component {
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
        let [low, high] = self.envelope.span_mm();
        let [length, width] = self.envelope.across_mm();
        let round = self.envelope.diameter_mm;
        let reach = zone.reach_mm;
        let (x, y) = (length / 2.0, width / 2.0);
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
            None => square([-x, -y, from_mm], [x, y, to_mm]),
        };
        let from = zone.from_mm.unwrap_or(low);
        let to = zone.to_mm.unwrap_or(high);
        match zone.side {
            Side::Mount => vec![end(low - reach, low)],
            Side::Away => vec![end(high, high + reach)],
            Side::East => vec![square([x, -y, from], [x + reach, y, to])],
            Side::West => vec![square([-x - reach, -y, from], [-x, y, to])],
            Side::North => vec![square([-x, y, from], [x, y + reach, to])],
            Side::South => vec![square([-x, -y - reach, from], [x, -y, to])],
            Side::Around => match round {
                Some(d_mm) => vec![Block::Round {
                    at_mm: [0.0; 2],
                    d_mm: d_mm + 2.0 * reach,
                    inner_d_mm: Some(d_mm),
                    from_mm: from,
                    to_mm: to,
                }],
                None => vec![
                    square([x, -y - reach, from], [x + reach, y + reach, to]),
                    square([-x - reach, -y - reach, from], [-x, y + reach, to]),
                    square([-x, y, from], [x, y + reach, to]),
                    square([-x, -y - reach, from], [x, -y, to]),
                ],
            },
        }
    }
}

fn takes(solid: &Solid) -> Vec<(Takes, Block)> {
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
    let shaft = solid.shaft.as_ref();
    all.extend(shaft.map(|s| (Takes::Shaft, upright(s.x_mm, s.d_mm, s.from_mm, s.to_mm))));
    all
}
