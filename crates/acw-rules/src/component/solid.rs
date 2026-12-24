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
pub struct Solid {
    pub body: Body,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flange: Option<Plate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boss: Option<Round>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shaft: Option<Axle>,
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
        let mount_side = |s: &&Shaft| s.side == ShaftSide::Mount;
        let shaft_x = self
            .shaft
            .as_ref()
            .filter(mount_side)
            .and_then(|s| s.offset_mm);
        Ok(Solid {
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
            shaft: self.shaft.as_ref().map(|shaft| axle(shaft, to_mm)),
            bore_d_mm: self.bore.as_ref().map(|b| b.diameter_mm),
            holes,
        })
    }
}

/// A shaft that comes out of the mounting face, or out of the far end of a
/// body that ends at `top_mm`.
fn axle(shaft: &Shaft, top_mm: f64) -> Axle {
    let (from_mm, to_mm) = match shaft.side {
        ShaftSide::Mount => (0.0, 0.0 - shaft.length_mm),
        ShaftSide::Away => (top_mm, top_mm + shaft.length_mm),
    };
    Axle {
        d_mm: shaft.diameter_mm,
        x_mm: shaft.offset_mm.unwrap_or(0.0),
        from_mm,
        to_mm,
        flat: shaft.flat_mm.map(|across_mm| Flat {
            across_mm,
            from_mm: match (shaft.side, shaft.flat_length_mm) {
                (_, None) => from_mm,
                (ShaftSide::Mount, Some(run)) => to_mm + run,
                (ShaftSide::Away, Some(run)) => to_mm - run,
            },
        }),
    }
}
