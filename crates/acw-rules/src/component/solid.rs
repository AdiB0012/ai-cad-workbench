//! A component's shape in numbers, for the geometry worker (F-407): what
//! the spec says and what follows from it, so the worker decides nothing
//! (AD-04). Every length is the component's own: no scale reaches it.

use serde::Serialize;

use super::{Component, Shaft, ShaftSide, Shape};
use crate::error::Error;
use crate::standard;

/// The solid a component stands for, in the frame of its spec: the
/// mounting face on Z = 0, X along the length, Z out of the mount.
///
/// The rebuild request holds it as it is, so what is left out here, such as
/// a mass or a price, changes no part.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Solid {
    /// A body on its mounting face, with what sticks out of it.
    Standing(Box<Standing>),
    /// A component with two ends ([`super::link`]).
    Linked(Linked),
}

/// The solids of a component with two ends. A shock's housing, spring and
/// rod are one each, so they can move against each other.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Linked {
    pub pieces: Vec<Piece>,
    /// The holes through its eyes. The pieces have them already: this is
    /// where Verify looks for a mount.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Hole>,
}

/// One solid: `bars` joined, with `bores` taken out.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    /// What it is, such as `housing`.
    pub name: &'static str,
    pub bars: Vec<Bar>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bores: Vec<Bar>,
}

/// A round bar whose axis lies over the X axis or stands on it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bar {
    pub along: Along,
    /// Along X: how high the axis lies. Along Z: where on X it stands.
    pub at_mm: f64,
    pub d_mm: f64,
    pub from_mm: f64,
    pub to_mm: f64,
    /// What its round side and its two ends are called, as what follows the
    /// feature's id in a face's name. None for one inside the component.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high: Option<String>,
}

/// Which way a bar runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Along {
    X,
    Z,
}

impl Piece {
    pub(super) fn new(name: &'static str) -> Self {
        Self {
            name,
            bars: Vec::new(),
            bores: Vec::new(),
        }
    }
}

impl Bar {
    fn along(along: Along, at_mm: f64, d_mm: f64, from_mm: f64, to_mm: f64) -> Self {
        Self {
            along,
            at_mm,
            d_mm,
            from_mm,
            to_mm,
            side: None,
            low: None,
            high: None,
        }
    }

    /// One that lies `high` over the X axis.
    pub(super) fn along_x(high: f64, d_mm: f64, from_mm: f64, to_mm: f64) -> Self {
        Self::along(Along::X, high, d_mm, from_mm, to_mm)
    }

    /// One that stands at `x` on the X axis.
    pub(super) fn along_z(x: f64, d_mm: f64, from_mm: f64, to_mm: f64) -> Self {
        Self::along(Along::Z, x, d_mm, from_mm, to_mm)
    }
}

/// A body on its mounting face: a motor, a servo, a battery, a wheel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Standing {
    pub body: Body,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flange: Option<Plate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boss: Option<Round>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shaft: Option<Axle>,
    /// The second shaft, out of the far end of a body that has one each way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shaft_far: Option<Axle>,
    /// The room inside a rim, from the lower end of the body to the mounting
    /// face.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rim_d_mm: Option<f64>,
    /// A six-sided pocket from the mounting face up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hex: Option<HexPocket>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bore_d_mm: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Hole>,
}

/// The body, from `from_mm` to `to_mm` along Z. It starts on top of the
/// ears, where it has some and does not reach below them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Body {
    /// A round one's diameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub d_mm: Option<f64>,
    /// A square one's length and width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_mm: Option<[f64; 2]>,
    pub from_mm: f64,
    pub to_mm: f64,
}

/// The ears: a plate that stands on the mounting face.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Plate {
    pub size_mm: [f64; 2],
    pub to_mm: f64,
}

/// The boss, which reaches below the mounting face.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Round {
    pub d_mm: f64,
    pub x_mm: f64,
    pub height_mm: f64,
}

/// The shaft, from the face it comes out of to its end, along Z.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Axle {
    pub d_mm: f64,
    pub x_mm: f64,
    pub from_mm: f64,
    pub to_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flat: Option<Flat>,
}

/// The flat of a shaft, from `from_mm` to the shaft's end.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flat {
    /// From the flat to the far side of the shaft.
    pub across_mm: f64,
    pub from_mm: f64,
}

/// A six-sided pocket, with two of its flats along X.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HexPocket {
    pub across_mm: f64,
    pub to_mm: f64,
}

/// One mounting hole, from the face it opens in to its end, along Z.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hole {
    pub id: String,
    pub at_mm: [f64; 2],
    pub d_mm: f64,
    pub from_mm: f64,
    pub to_mm: f64,
    /// Whether it ends in the component, as a threaded hole does.
    pub floor: bool,
}

impl Component {
    /// The component's shape in numbers. What the spec lists as unknown is
    /// left out: nobody can draw it. A threaded hole is as wide as its
    /// screw, as every thread is drawn (F-401).
    pub fn solid(&self) -> Result<Solid, Error> {
        match self.link() {
            Some((pieces, holes)) => Ok(Solid::Linked(Linked { pieces, holes })),
            None => self
                .standing()
                .map(|solid| Solid::Standing(Box::new(solid))),
        }
    }

    fn standing(&self) -> Result<Standing, Error> {
        let [sunk_mm, to_mm] = self.envelope.span_mm();
        let sinks = sunk_mm < 0.0;
        let across = self.envelope.across_mm();
        let round = self.envelope.shape == Shape::Cylinder;
        let flange = self.flange.as_ref().map(|f| Plate {
            size_mm: [f.length_mm, f.width_mm],
            to_mm: f.thickness_mm,
        });
        let threads = standard::builtin()?;
        let holes = self
            .mounting_holes()
            .into_iter()
            .map(|hole| {
                let d_mm = match hole.diameter_mm {
                    Some(d) => d,
                    None => threads.thread(&hole.thread)?.1.d_mm,
                };
                // Where the component has material at the hole: the whole
                // body, or an ear beside it.
                let [from, far] = match &flange {
                    Some(ears) if !self.body_holds(hole.x_mm, hole.y_mm) => [0.0, ears.to_mm],
                    _ => [sunk_mm, to_mm],
                };
                let end = hole.depth_mm.map(|depth| from + depth);
                let end = end.filter(|&end| end < far);
                Ok(Hole {
                    id: hole.id,
                    at_mm: [hole.x_mm, hole.y_mm],
                    d_mm,
                    from_mm: from,
                    to_mm: end.unwrap_or(far),
                    floor: end.is_some(),
                })
            })
            .collect::<Result<_, Error>>()?;
        // The boss stands round a shaft that comes out of the same face.
        let mount_side = |s: &&Shaft| s.side != ShaftSide::Away;
        let shaft_x = self
            .shaft
            .as_ref()
            .filter(mount_side)
            .and_then(|s| s.offset_mm);
        Ok(Standing {
            body: Body {
                d_mm: round.then_some(across[0]),
                size_mm: (!round).then_some(across),
                from_mm: match &flange {
                    Some(ears) if !sinks => ears.to_mm,
                    _ => sunk_mm,
                },
                to_mm,
            },
            flange,
            boss: self.boss.as_ref().map(|b| Round {
                d_mm: b.diameter_mm,
                x_mm: shaft_x.unwrap_or(0.0),
                height_mm: b.height_mm,
            }),
            shaft: self.shaft.as_ref().map(|shaft| {
                let top = (shaft.side == ShaftSide::Away).then_some(to_mm);
                axle(shaft, top)
            }),
            shaft_far: self
                .shaft
                .as_ref()
                .filter(|shaft| shaft.side == ShaftSide::Both)
                .map(|shaft| axle(shaft, Some(to_mm))),
            rim_d_mm: self.rim.as_ref().map(|rim| rim.diameter_mm),
            hex: self.hex.as_ref().and_then(|hex| {
                Some(HexPocket {
                    across_mm: hex.across_mm,
                    to_mm: hex.depth_mm?,
                })
            }),
            bore_d_mm: self.bore.as_ref().map(|b| b.diameter_mm),
            holes,
        })
    }
}

/// A shaft that comes out of the mounting face, or out of the far end of a
/// body that ends at `top_mm`.
fn axle(shaft: &Shaft, top_mm: Option<f64>) -> Axle {
    // The way it points along Z.
    let way = if top_mm.is_some() { 1.0 } else { -1.0 };
    let from_mm = top_mm.unwrap_or(0.0);
    let to_mm = from_mm + way * shaft.length_mm;
    Axle {
        d_mm: shaft.diameter_mm,
        x_mm: shaft.offset_mm.unwrap_or(0.0),
        from_mm,
        to_mm,
        flat: shaft.flat_mm.map(|across_mm| Flat {
            across_mm,
            from_mm: shaft
                .flat_length_mm
                .map_or(from_mm, |run| to_mm - way * run),
        }),
    }
}
