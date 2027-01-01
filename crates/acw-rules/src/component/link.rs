//! A component that reaches from one end to another: a shock, a ball joint, a
//! turnbuckle, a drive shaft (F-400, F-402). What holds it is not one face
//! but its two ends, so its spec says how far these are apart.
//!
//! **One held by its eyes lies on its mounting face.** An eye is a flat ring
//! with a ball, and its screw goes through along Z. So Z = 0 is the flat side
//! of the eyes, the origin the middle of the first eye, and the component
//! runs along X to its other end: a shock's second eye, or the end of a ball
//! joint's shank. The eyes are its mounting holes, `m1` and `m2`.
//!
//! **One that turns stands on its mounting face** as every other component
//! does: Z is the axis of a drive shaft, and Z = 0 its near end.
//!
//! **What can be pushed together has a length of its own at each place**
//! ([`Component::at_length`]). Everything else is as the maker made it.
//!
//! **A differential whose outputs nobody has measured** is as long as it is
//! over them ([`Component::hides_its_case`]). A part that is made for it says
//! how long its case is there, by the same length: the case then stands on Z =
//! 0, as that of a measured one does, and the outputs are not drawn.
//!
//! **What a drawing of it shows.** A maker publishes the widths and the
//! lengths, and hardly ever where the housing begins or the spring sits. So a
//! housing is drawn as long as it can be: with the shock pushed together, it
//! nearly meets the other eye. The spring is a sleeve over the whole length
//! between the eyes. A mount that clears these clears the real part.

use serde::{Deserialize, Serialize};

use super::solid::{Bar, Hole, Piece};
use super::{
    Category, Component, Envelope, Feature, MountingHole, Shaft, ShaftSide, Shape, positive, size,
};

/// A bar wider than this share of its eye's width meets the eye in a neck of
/// this share. One as wide as the eye would touch its flat sides in a line.
const NECK: f64 = 0.9;

/// How far such a bar stays off the eye's rim, which it would touch in a line
/// as well (mm).
const RIM_GAP_MM: f64 = 0.5;

/// Two lengths this near each other are one (mm).
const SAME_MM: f64 = 1e-6;

/// How much of a differential's length over both outputs the cup of one takes
/// at most. The outputs stand out of the case at both ends, and no maker was
/// found that publishes how deep their cups are. In more than half of it, two
/// shafts would leave no room for the gears between them.
const CUP_SHARE: f64 = 0.25;

/// How far the two ends are apart: from the middle of one eye or ball to the
/// middle of the other. For a ball joint it goes from the middle of its ball
/// to the end of its shank.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub longest_mm: f64,
    /// Pushed together. Left out for a component of one length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortest_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The eyes it is held by, one at each end. A ball joint has one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Eyes {
    /// The hole through the ball.
    pub hole_mm: f64,
    /// The ball along its hole: what lies between two washers.
    pub width_mm: f64,
    /// The screw that goes through, such as `M3`.
    pub thread: String,
    /// How far the ball swings, from one side to the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The round bar between the ends: a shock's piston rod, a drive shaft's bar
/// or a ball joint's shank.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rod {
    pub diameter_mm: f64,
    /// A shock's housing, which the rod slides into. A body that is wider has
    /// its spring round it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub housing_mm: Option<f64>,
    /// A ball joint's: the thread in the end of its shank, such as `M3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// How deep that thread goes in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

impl Span {
    /// From the shortest to the longest.
    pub fn range_mm(&self) -> [f64; 2] {
        [self.shortest_mm.unwrap_or(self.longest_mm), self.longest_mm]
    }

    fn check(&self) -> Result<(), String> {
        size("span.longest_mm", self.longest_mm)?;
        if let Some(shortest) = self.shortest_mm {
            size("span.shortest_mm", shortest)?;
            if shortest >= self.longest_mm {
                return Err(format!(
                    "span.shortest_mm {shortest} must be less than span.longest_mm {}; leave it \
                     out for a component of one length",
                    self.longest_mm
                ));
            }
        }
        Ok(())
    }
}

/// A component with eyes, in numbers: where it lies along X and Z.
struct Lying {
    /// How far each end reaches past its middle: half an eye.
    past_mm: f64,
    /// From the first eye's middle to the other end.
    span: Span,
    /// How high its axis lies over the mounting face.
    high_mm: f64,
    /// Whether the other end is an eye as well.
    two: bool,
}

impl Component {
    /// Whether it lies on its mounting face, held by its eyes. One whose eyes
    /// nobody knows lies there too. One whose length nobody knows is no more
    /// than its body, and stands as any other does.
    pub fn lies(&self) -> bool {
        self.span.is_some() && (self.eyes.is_some() || self.unknown.contains(&Feature::Eyes))
    }

    fn lying(&self) -> Option<Lying> {
        if !self.lies() {
            return None;
        }
        let span = self.span.clone()?;
        let two = self.category != Category::BallJoint;
        let beyond = (self.envelope.length_mm - span.longest_mm).max(0.0);
        Some(Lying {
            past_mm: if two { beyond / 2.0 } else { beyond },
            high_mm: match &self.eyes {
                Some(eyes) => eyes.width_mm / 2.0,
                None => across(&self.envelope)[1] / 2.0,
            },
            span,
            two,
        })
    }

    /// The box round the body in the component's own frame: its ends along X,
    /// Y and Z.
    pub fn extent_mm(&self) -> [[f64; 2]; 3] {
        let Some(lying) = self.lying() else {
            let [x, y] = self.envelope.across_mm();
            return [
                [-x / 2.0, x / 2.0],
                [-y / 2.0, y / 2.0],
                self.envelope.span_mm(),
            ];
        };
        let [wide, tall] = across(&self.envelope);
        let end = lying.span.longest_mm + if lying.two { lying.past_mm } else { 0.0 };
        [
            [0.0 - lying.past_mm, end],
            [-wide / 2.0, wide / 2.0],
            [lying.high_mm - tall / 2.0, lying.high_mm + tall / 2.0],
        ]
    }

    /// How far its ends can be apart, from the shortest to the longest. None
    /// for a component that has no two ends, or none anybody knows.
    pub fn lengths_mm(&self) -> Option<[f64; 2]> {
        self.span.as_ref().map(Span::range_mm)
    }

    /// Whether it is a differential whose spec does not give its outputs,
    /// though every one has two. Its length goes over them too, so how long
    /// the case is between them is known only where a part was made for it.
    pub fn hides_its_case(&self) -> bool {
        self.category == Category::Differential && self.shaft.is_none()
    }

    /// Whether it is the same the other way round, in the same room: one whose
    /// shaft comes out on both sides, as every differential's does.
    pub fn is_alike_both_ways(&self) -> bool {
        let through = |shaft: &Shaft| shaft.side == ShaftSide::Both;
        self.hides_its_case() || self.shaft.as_ref().is_some_and(through)
    }

    /// How far along its axis the end of this one is from the end of `set`,
    /// the same one [`at_length`](Self::at_length): a case lies in the middle
    /// between its two outputs. Zero for what does not hide its case.
    pub fn ends_before_mm(&self, set: &Self) -> f64 {
        if self.hides_its_case() {
            (self.envelope.length_mm - set.envelope.length_mm) / 2.0
        } else {
            0.0
        }
    }

    /// The component with its ends `length_mm` apart, as it stands in one
    /// place: its body and its eyes are where they are then. Of a
    /// differential that hides its case, `length_mm` is how long that is.
    pub fn at_length(&self, length_mm: f64) -> Result<Self, String> {
        if self.hides_its_case() {
            let whole = self.envelope.length_mm;
            if !(length_mm > 0.0 && length_mm <= whole + SAME_MM) {
                return Err(format!(
                    "{} is {whole} mm long over both outputs, so its case cannot be \
                     {length_mm} mm",
                    self.id
                ));
            }
            let mut set = self.clone();
            set.envelope.length_mm = length_mm;
            return Ok(set);
        }
        let Some([shortest, longest]) = self.lengths_mm() else {
            return Err(if self.unknown.contains(&Feature::Span) {
                format!(
                    "nobody knows how long {} is between its ends; measure it on the real one and \
                     add it in the component library",
                    self.id
                )
            } else {
                format!("{} has no length to set", self.id)
            });
        };
        if !(shortest - SAME_MM..=longest + SAME_MM).contains(&length_mm) {
            return Err(if shortest < longest {
                format!(
                    "{} is {shortest} to {longest} mm long between its ends, so it cannot be \
                     {length_mm} mm",
                    self.id
                )
            } else {
                format!("{} is always {longest} mm long between its ends", self.id)
            });
        }
        let mut set = self.clone();
        set.envelope.length_mm -= longest - length_mm;
        if let Some(span) = &mut set.span {
            span.longest_mm = length_mm;
        }
        Ok(set)
    }

    /// From the one end to the other along its axis, with the shafts that come
    /// out on both sides, such as the outputs of a differential. One whose
    /// outputs nobody has measured is as long as that by itself.
    pub fn over_outputs_mm(&self) -> [f64; 2] {
        let both = (self.shaft.as_ref()).filter(|shaft| shaft.side == ShaftSide::Both);
        let out = both.map_or(0.0, |shaft| shaft.length_mm);
        [0.0 - out, self.envelope.length_mm + out]
    }

    /// Whether it is a differential, and what it shares with the drive shaft
    /// `shaft` is no more than an end of the shaft in the cup of an output,
    /// where it belongs. `at_mm` is the middle of what they share in the
    /// differential's own space, and `at_shaft_mm` in the shaft's.
    pub fn takes_end_of(&self, shaft: &Self, at_mm: [f64; 3], at_shaft_mm: [f64; 3]) -> bool {
        // The shaft reaches in from the end of the output to the middle of what
        // they share, and on from there to its own end. The two are not the
        // same where the rod is thinner than the ends.
        let from_end = |[low, high]: [f64; 2], [_, _, z]: [f64; 3]| (z - low).min(high - z);
        let [low, high] = self.over_outputs_mm();
        let deep =
            from_end([low, high], at_mm) + from_end([0.0, shaft.envelope.length_mm], at_shaft_mm);
        let shaft_r = shaft.envelope.diameter_mm.map_or(0.0, |d| d / 2.0);
        self.category == Category::Differential
            && shaft.category == Category::DriveShaft
            && deep <= CUP_SHARE * (high - low) + SAME_MM
            && at_mm[0].hypot(at_mm[1]) <= shaft_r
    }

    /// The holes through its eyes, as mounting holes.
    pub(super) fn eye_holes(&self) -> Vec<MountingHole> {
        let (Some(eyes), Some(lying)) = (&self.eyes, self.lying()) else {
            return Vec::new();
        };
        let ends = [0.0, lying.span.longest_mm];
        ends[..if lying.two { 2 } else { 1 }]
            .iter()
            .enumerate()
            .map(|(i, &x_mm)| MountingHole {
                id: format!("m{}", i + 1),
                thread: eyes.thread.clone(),
                x_mm,
                y_mm: 0.0,
                depth_mm: None,
                diameter_mm: Some(eyes.hole_mm),
            })
            .collect()
    }

    pub(super) fn check_link(&self) -> Result<(), String> {
        if let Some(span) = &self.span {
            span.check()?;
            if span.longest_mm > self.envelope.length_mm + SAME_MM {
                return Err(format!(
                    "span.longest_mm {} is more than the whole length, {}: it goes from the \
                     middle of one end to the middle of the other",
                    span.longest_mm, self.envelope.length_mm
                ));
            }
        }
        if let Some(rod) = &self.rod {
            self.check_rod(rod)?;
        }
        if self.eyes.is_some() && self.span.is_none() {
            return Err(
                "a component with eyes needs span.longest_mm, how far they are apart".into(),
            );
        }
        let Some(lying) = self.lying() else {
            // Drawn as a drive shaft, a shock would lose its housing.
            return match (self.category, &self.span) {
                (Category::Shock | Category::BallJoint, Some(_)) => Err(
                    "a component of this kind is held by its eyes: give their sizes, or say in \
                     unknown that nobody knows the eyes"
                        .into(),
                ),
                _ => Ok(()),
            };
        };
        let others = [
            ("ears", self.flange.is_some()),
            ("boss", self.boss.is_some()),
            ("shaft", self.shaft.is_some()),
            ("bore", self.bore.is_some()),
            ("mounting holes", self.mount.is_some()),
            ("rim", self.rim.is_some()),
            ("hex", self.hex.is_some()),
        ];
        if let Some((what, _)) = others.iter().find(|(_, there)| *there) {
            return Err(format!(
                "a component held by its eyes has no {what}: a screw goes through each eye"
            ));
        }
        if self.envelope.sinks_mm.is_some() {
            return Err(
                "envelope.sinks_mm does not go with eyes: these say how high the body lies".into(),
            );
        }
        let [shortest, _] = lying.span.range_mm();
        let ends = if lying.two { 2.0 } else { 1.0 };
        if shortest <= ends * (lying.past_mm + RIM_GAP_MM) + RIM_GAP_MM + SAME_MM {
            return Err(format!(
                "{shortest} mm between the ends leave no room for what is between them"
            ));
        }
        let Some(eyes) = &self.eyes else {
            return Ok(());
        };
        size("eyes.hole_mm", eyes.hole_mm)?;
        size("eyes.width_mm", eyes.width_mm)?;
        known_thread(&eyes.thread)?;
        if let Some(tilt) = eyes.tilt_deg {
            positive("eyes.tilt_deg", tilt)?;
            if tilt >= 180.0 {
                return Err(format!("eyes.tilt_deg {tilt} must be less than 180"));
            }
        }
        if eyes.hole_mm / 2.0 >= lying.past_mm {
            return Err(format!(
                "eyes.hole_mm {} leaves nothing of an eye that reaches {} mm past its middle: \
                 envelope.length_mm goes over everything, span.longest_mm from middle to middle",
                eyes.hole_mm, lying.past_mm
            ));
        }
        Ok(())
    }

    fn check_rod(&self, rod: &Rod) -> Result<(), String> {
        if self.span.is_none() {
            return Err("rod goes with a span: it runs from one end to the other".into());
        }
        size("rod.diameter_mm", rod.diameter_mm)?;
        let wide = across(&self.envelope)[0];
        let within = |field: &str, inner: f64, outer: f64, of: &str| {
            if inner > outer {
                Err(format!(
                    "{field} {inner} is more than {of} is wide, {outer}"
                ))
            } else {
                Ok(())
            }
        };
        match rod.housing_mm {
            Some(housing) => {
                size("rod.housing_mm", housing)?;
                if self.span.as_ref().is_some_and(|s| s.shortest_mm.is_none()) {
                    return Err(
                        "rod.housing_mm needs span.shortest_mm: the rod slides into it".into(),
                    );
                }
                within("rod.housing_mm", housing, wide, "the body")?;
                if rod.diameter_mm >= housing {
                    return Err(format!(
                        "rod.diameter_mm {} must be less than rod.housing_mm {housing}",
                        rod.diameter_mm
                    ));
                }
            }
            None => within("rod.diameter_mm", rod.diameter_mm, wide, "the body")?,
        }
        let Some(thread) = &rod.thread else {
            return match rod.depth_mm {
                Some(_) => Err("rod.depth_mm needs a rod.thread".into()),
                None => Ok(()),
            };
        };
        if self.category != Category::BallJoint {
            return Err("rod.thread is the thread in the end of a ball joint's shank".into());
        }
        let d_mm = known_thread(thread)?;
        if d_mm >= rod.diameter_mm {
            return Err(format!(
                "a shank {} mm wide has no room for an {thread} thread",
                rod.diameter_mm
            ));
        }
        if let Some(depth) = rod.depth_mm {
            size("rod.depth_mm", depth)?;
            let longest = self.span.as_ref().map_or(0.0, |s| s.longest_mm);
            if depth >= longest {
                return Err(format!(
                    "rod.depth_mm {depth} is longer than the shank, {longest}"
                ));
            }
        }
        Ok(())
    }

    /// The solids of a component with two ends, and its mounting holes. None
    /// for one that is a body on a face.
    pub(super) fn link(&self) -> Option<(Vec<Piece>, Vec<Hole>)> {
        match self.lying() {
            Some(lying) => {
                let holes = self.eye_holes().into_iter().map(|hole| Hole {
                    id: hole.id,
                    at_mm: [hole.x_mm, hole.y_mm],
                    d_mm: hole.diameter_mm.unwrap_or_default(),
                    from_mm: 0.0,
                    to_mm: 2.0 * lying.high_mm,
                    floor: false,
                });
                Some((self.lying_pieces(&lying), holes.collect()))
            }
            None => Some((vec![self.turning()?], Vec::new())),
        }
    }

    /// A shock's housing, spring and rod, or one bar from end to end.
    fn lying_pieces(&self, lying: &Lying) -> Vec<Piece> {
        let wide = across(&self.envelope)[0];
        let rod = self.rod.as_ref();
        let rod_mm = rod.map_or(wide, |rod| rod.diameter_mm);
        let [shortest, longest] = lying.span.range_mm();
        let clear = lying.past_mm + RIM_GAP_MM;
        if !lying.two || lying.span.shortest_mm.is_none() {
            let mut piece = Piece::new("rod");
            let far = lying.two.then_some("m2");
            self.reach(
                &mut piece,
                "rod",
                rod_mm,
                [Some("m1"), far],
                [0.0, longest],
                lying,
            );
            if let Some((thread, depth)) =
                rod.and_then(|rod| rod.thread.as_deref().zip(rod.depth_mm))
                && let Ok(d_mm) = known_thread(thread)
            {
                piece.bores.push(Bar {
                    side: Some("[rod].wall".into()),
                    low: Some("[rod].floor".into()),
                    ..Bar::along_x(lying.high_mm, d_mm, longest - depth, longest)
                });
            }
            return vec![piece];
        }
        let housing_mm = rod.and_then(|rod| rod.housing_mm).unwrap_or(wide);
        // The rod still shows then, however wide it is.
        let end = shortest - clear - RIM_GAP_MM;
        let mut housing = Piece::new("housing");
        self.reach(
            &mut housing,
            "housing",
            housing_mm,
            [Some("m1"), None],
            [0.0, end],
            lying,
        );
        let mut slides = Piece::new("rod");
        self.reach(
            &mut slides,
            "rod",
            rod_mm,
            [None, Some("m2")],
            [end, longest],
            lying,
        );
        let mut pieces = vec![housing];
        if housing_mm < wide {
            let mut spring = Piece::new("spring");
            spring.bars.push(Bar {
                side: Some(".side[spring]".into()),
                low: Some(".face[spring_near]".into()),
                high: Some(".face[spring]".into()),
                ..Bar::along_x(lying.high_mm, wide, clear, longest - clear)
            });
            spring.bores.push(Bar {
                side: Some(".side[spring_in]".into()),
                ..Bar::along_x(lying.high_mm, housing_mm, clear, longest - clear)
            });
            pieces.push(spring);
        }
        pieces.push(slides);
        pieces
    }

    /// Adds to `piece` the bar `name` between the ends at `[from, to]`, with
    /// the eye at each end that has one, and the hole through it.
    fn reach(
        &self,
        piece: &mut Piece,
        name: &str,
        d_mm: f64,
        eyes: [Option<&str>; 2],
        [from, to]: [f64; 2],
        lying: &Lying,
    ) {
        let axis = lying.high_mm;
        let (mut low, mut high) = (from, to);
        let mut ends = [
            Some(format!(".face[{name}_near]")),
            Some(format!(".face[{name}]")),
        ];
        for (i, at) in [from, to].into_iter().enumerate() {
            let Some(id) = eyes[i] else { continue };
            // Out of the eye, towards the other end.
            let way = if i == 0 { 1.0 } else { -1.0 };
            let edge = if i == 0 { &mut low } else { &mut high };
            let Some(eye) = &self.eyes else {
                // Nobody knows the eye, so it takes all the body is wide:
                // what clears that clears the real one.
                let wide = across(&self.envelope)[0];
                if d_mm >= wide || lying.past_mm <= SAME_MM {
                    *edge = at - way * lying.past_mm;
                    continue;
                }
                let mut faces = [
                    Some(format!(".face[{id}_end]")),
                    Some(format!(".face[{id}_end_in]")),
                ];
                if i == 1 {
                    faces.reverse();
                }
                let [low, high] = faces;
                piece.bars.push(Bar {
                    side: Some(format!(".side[{id}_end]")),
                    low,
                    high,
                    ..Bar::along_x(axis, wide, at - lying.past_mm, at + lying.past_mm)
                });
                // The bar ends inside it.
                ends[i] = None;
                continue;
            };
            piece.bars.push(Bar {
                side: Some(format!(".side[{id}]")),
                low: Some(format!(".face[{id}]")),
                high: Some(format!(".face[{id}_far]")),
                ..Bar::along_z(at, 2.0 * lying.past_mm, 0.0, eye.width_mm)
            });
            piece.bores.push(Bar {
                side: Some(format!("[{id}].wall")),
                ..Bar::along_z(at, eye.hole_mm, 0.0, eye.width_mm)
            });
            let neck = NECK * eye.width_mm;
            if d_mm <= neck {
                // It ends inside the eye.
                ends[i] = None;
                continue;
            }
            *edge = at + way * (lying.past_mm + RIM_GAP_MM);
            // Into the bar, and no further than its middle.
            let into = (*edge + (from + to) / 2.0) / 2.0;
            piece.bars.push(Bar {
                side: Some(format!(".side[{id}_neck]")),
                ..Bar::along_x(axis, neck, at.min(into), at.max(into))
            });
        }
        let [near, far] = ends;
        piece.bars.push(Bar {
            side: Some(format!(".side[{name}]")),
            low: near,
            high: far,
            ..Bar::along_x(axis, d_mm, low, high)
        });
    }

    /// A bar with a thicker end on both sides, as a drive shaft has: what its
    /// whole length has over its span is one end, half on each side.
    fn turning(&self) -> Option<Piece> {
        let (span, rod) = (self.span.as_ref()?, self.rod.as_ref()?);
        let round = self.envelope.shape == Shape::Cylinder;
        let (wide, long) = (across(&self.envelope)[0], self.envelope.length_mm);
        let end = long - span.longest_mm;
        if !round || rod.diameter_mm >= wide || end <= SAME_MM || 2.0 * end >= long {
            return None;
        }
        let mut piece = Piece::new("shaft");
        let named = |side: &str, low: &str, high: &str, bar: Bar| Bar {
            side: Some(side.into()),
            low: Some(low.into()),
            high: Some(high.into()),
            ..bar
        };
        piece.bars = vec![
            named(
                ".side[near]",
                ".seat",
                ".face[near]",
                Bar::along_z(0.0, wide, 0.0, end),
            ),
            named(
                ".side[far]",
                ".face[far]",
                ".top",
                Bar::along_z(0.0, wide, long - end, long),
            ),
            Bar {
                side: Some(".side[rod]".into()),
                ..Bar::along_z(0.0, rod.diameter_mm, end / 2.0, long - end / 2.0)
            },
        ];
        Some(piece)
    }
}

/// How wide and how tall a body is that lies along X.
fn across(envelope: &Envelope) -> [f64; 2] {
    match envelope.shape {
        Shape::Cylinder => [envelope.diameter_mm.unwrap_or(0.0); 2],
        Shape::Box => [
            envelope.width_mm.unwrap_or(0.0),
            envelope.height_mm.unwrap_or(0.0),
        ],
    }
}

/// The diameter a thread is named by, or that no standard part has it.
fn known_thread(name: &str) -> Result<f64, String> {
    crate::standard::builtin()
        .and_then(|parts| parts.thread(name).map(|(_, thread)| thread.d_mm))
        .map_err(|err| err.to_string())
}
