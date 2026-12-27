//! Interfaces: what two parts share where they meet (F-118, D-14;
//! architecture, "Interfaces between parts").
//!
//! An interface lies on a plane of the skeleton. It holds the hole pattern,
//! what joins the two sides at each hole, and the outline both sides have
//! there. A part takes a side of it: its hole or pin feature goes `at` the
//! interface's points, and a sketch draws its outline (Appendix B, 5.3). No
//! part holds a copy of a position, so the two sides cannot drift apart.
//!
//! **Where it lies in a part** follows from where the part stands
//! ([`seat_in`]): on the interface itself, or on another element of the
//! skeleton. So the holes of both sides meet in the project whatever moves,
//! and a part that moves together with its interface keeps its geometry and
//! its version (AD-14). That needs a part whose place does not hang on its
//! own faces: they come from its rebuild, which would need the holes first.
//!
//! **What a side has** follows from the joint ([`Joint::side`]): the hole's
//! kind and size, or the pin's diameter, length and fit. The feature holds
//! them too, for everything that reads a part's file, and a rebuild refuses
//! a feature that says otherwise.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::assembly::{Mount, OnSkeleton, Pose};
use crate::error::Error;
use crate::graph::{FitClass, HoleKind, HolePoint, PinEnd, Point, Quantity};
use crate::names::is_identifier;
use crate::params::Evaluation;
use crate::rebuild::hole_kind;
use crate::shape;
use crate::skeleton::Element;
use crate::state::ProjectState;
use crate::units::Dimension;
use crate::why::Why;

/// The schema version of `interfaces.json` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The interface's hole pattern, as a feature's `at.item` names it.
pub const HOLE_POINTS: &str = "hole_points";

/// One interface, with its values as written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interface {
    /// The plane of the skeleton it lies on. The attached part stands on the
    /// side the plane faces.
    pub on: OnSkeleton,
    /// Its middle, in the plane's frame (Appendix B, 4.2); the plane's own
    /// point when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Point>,
    /// How far it is turned about the plane's normal, from the plane's first
    /// axis toward the second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<Quantity>,
    /// The hole pattern, around the middle. The ids name the holes on both
    /// sides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<HolePoint>,
    /// What joins the two sides at each hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<Joint>,
    /// The outline both sides have where they meet, around the middle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<Outline>,
}

/// The two sides of an interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// The side the screws come through, or that takes the pins.
    Base,
    /// The side the screws hold on to, or that the pins stand on.
    Attached,
}

impl Side {
    pub const BOTH: [Self; 2] = [Self::Base, Self::Attached];

    pub fn word(self) -> &'static str {
        match self {
            Self::Base => "base",
            Self::Attached => "attached",
        }
    }
}

/// What joins the two sides at each hole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Joint {
    /// A screw through the base into the attached part.
    Screws {
        /// The thread, such as `M3`, or a heat insert's size, `M3x5.7`.
        size: String,
        /// What holds the screw in the attached part.
        into: Thread,
    },
    /// A pin that stands on the attached part, in a hole of the base.
    Pins {
        diameter: Quantity,
        length: Quantity,
        fit: FitClass,
    },
}

/// What the attached part has for a screw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thread {
    HeatInsert,
    Tapped,
    CaptiveNut,
    /// The screw goes through this side too, into a loose nut.
    Clearance,
}

impl Thread {
    /// The kind of the attached part's hole.
    pub fn hole(self) -> HoleKind {
        match self {
            Self::HeatInsert => HoleKind::HeatInsert,
            Self::Tapped => HoleKind::Tapped,
            Self::CaptiveNut => HoleKind::CaptiveNut,
            Self::Clearance => HoleKind::Clearance,
        }
    }
}

/// What one side has at each point of the pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Made<'j> {
    Hole {
        kind: HoleKind,
        size: &'j str,
    },
    Pin {
        end: PinEnd,
        diameter: &'j str,
        length: &'j str,
        fit: FitClass,
    },
}

impl fmt::Display for Made<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Hole { kind, size } => {
                let word = hole_kind(*kind).replace('_', " ");
                write!(f, "{word} holes for {size}")
            }
            Self::Pin {
                end,
                diameter,
                length,
                fit,
            } => {
                let what = match end {
                    PinEnd::Pin => "pins",
                    PinEnd::Hole => "holes for pins",
                };
                let fit = match fit {
                    FitClass::Press => "press",
                    FitClass::Sliding => "sliding",
                    FitClass::Loose => "loose",
                };
                write!(f, "{what} {diameter} wide and {length} long, fit {fit}")
            }
        }
    }
}

impl Made<'_> {
    /// Whether both make the same, where `equal` compares two quantities as
    /// written.
    pub fn agrees(&self, other: &Made<'_>, equal: impl Fn(&str, &str) -> bool) -> bool {
        match (self, other) {
            (
                Self::Pin {
                    end,
                    diameter,
                    length,
                    fit,
                },
                Made::Pin {
                    end: other_end,
                    diameter: other_diameter,
                    length: other_length,
                    fit: other_fit,
                },
            ) => {
                (end, fit) == (other_end, other_fit)
                    && equal(diameter, other_diameter)
                    && equal(length, other_length)
            }
            _ => self == other,
        }
    }
}

impl Joint {
    pub fn side(&self, side: Side) -> Made<'_> {
        match self {
            Self::Screws { size, into } => {
                let kind = match side {
                    Side::Base => HoleKind::Clearance,
                    Side::Attached => into.hole(),
                };
                // Only an insert's hole hangs on more than the thread.
                let size = match kind {
                    HoleKind::HeatInsert => size,
                    _ => size.split('x').next().unwrap_or(size),
                };
                Made::Hole { kind, size }
            }
            Self::Pins {
                diameter,
                length,
                fit,
            } => Made::Pin {
                end: match side {
                    Side::Base => PinEnd::Hole,
                    Side::Attached => PinEnd::Pin,
                },
                diameter,
                length,
                fit: *fit,
            },
        }
    }
}

/// The outline of an interface, around its middle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Outline {
    Rect(OutlineRect),
    Circle(OutlineCircle),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineRect {
    /// Along the interface's first axis.
    pub length: Quantity,
    pub width: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<Quantity>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineCircle {
    pub d: Quantity,
}

/// An interface as numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    /// Where it lies in the project. X and Y of its own space are the axes in
    /// its plane, and Z is the way the plane faces.
    pub pose: Pose,
    /// The hole pattern around its middle, by id.
    pub holes: Vec<(String, [f64; 2])>,
    pub outline: Option<Drawn>,
}

/// An interface's outline as numbers, around its middle.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// A rectangle's sides, with its round corners.
    Sides(Vec<shape::Side>),
    /// A circle's diameter.
    Circle(f64),
}

/// What a quantity of an interface may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Takes {
    Length,
    /// A length above zero.
    Size,
    Angle,
}

impl Interface {
    /// What is wrong with the entry whatever the rest of the project is, or
    /// `None`. A file edited by hand is read by the same rules as a call.
    pub fn problem(&self) -> Option<String> {
        if self.holes.is_empty() && self.outline.is_none() {
            return Some("it needs holes, an outline or both".into());
        }
        match (&self.joint, self.holes.is_empty()) {
            (None, false) => return Some("its holes need a joint: what goes through them".into()),
            (Some(_), true) => return Some("its joint needs holes".into()),
            _ => {}
        }
        let mut seen = BTreeSet::new();
        for hole in &self.holes {
            if !is_identifier(&hole.id) {
                return Some(format!(
                    "a hole's id is a lower-case letter, then a-z, 0-9 or _, not {:?}",
                    hole.id
                ));
            }
            if !seen.insert(hole.id.as_str()) {
                return Some(format!("two of its holes have the id {:?}", hole.id));
            }
        }
        None
    }

    /// Every expression of the entry, with the field it stands in.
    pub fn quantities(&self) -> Vec<(String, &str)> {
        let typed = self.typed().into_iter();
        typed.map(|(field, source, _)| (field, source)).collect()
    }

    fn typed(&self) -> Vec<(String, &str, Takes)> {
        let mut all = Vec::new();
        for (axis, source) in self.at.iter().flatten().enumerate() {
            all.push((format!("at[{axis}]"), source.as_str(), Takes::Length));
        }
        if let Some(turn) = &self.turn {
            all.push(("turn".into(), turn, Takes::Angle));
        }
        for (i, hole) in self.holes.iter().enumerate() {
            for (axis, source) in hole.at.iter().enumerate() {
                all.push((format!("holes[{i}].at[{axis}]"), source, Takes::Length));
            }
        }
        if let Some(Joint::Pins {
            diameter, length, ..
        }) = &self.joint
        {
            all.push(("joint.diameter".into(), diameter, Takes::Size));
            all.push(("joint.length".into(), length, Takes::Size));
        }
        match &self.outline {
            None => {}
            Some(Outline::Rect(rect)) => {
                all.push(("outline.rect.length".into(), &rect.length, Takes::Size));
                all.push(("outline.rect.width".into(), &rect.width, Takes::Size));
                if let Some(radius) = &rect.corner_radius {
                    all.push(("outline.rect.corner_radius".into(), radius, Takes::Size));
                }
            }
            Some(Outline::Circle(circle)) => {
                all.push(("outline.circle.d".into(), &circle.d, Takes::Size));
            }
        }
        all
    }

    /// The same expressions, to be written anew, as when a parameter gets
    /// another name.
    pub fn quantities_mut(&mut self) -> Vec<&mut Quantity> {
        let mut all: Vec<&mut Quantity> = Vec::new();
        all.extend(self.at.iter_mut().flatten());
        all.extend(&mut self.turn);
        all.extend(self.holes.iter_mut().flat_map(|hole| &mut hole.at));
        if let Some(Joint::Pins {
            diameter, length, ..
        }) = &mut self.joint
        {
            all.extend([diameter, length]);
        }
        match &mut self.outline {
            None => {}
            Some(Outline::Rect(rect)) => {
                all.extend([&mut rect.length, &mut rect.width]);
                all.extend(&mut rect.corner_radius);
            }
            Some(Outline::Circle(circle)) => all.push(&mut circle.d),
        }
        all
    }

    /// The interface as numbers. `name` is what the error calls it. An
    /// element of the skeleton that is gone is a reference that is not
    /// found; nothing falls back to another one (F-106).
    pub fn resolve(
        &self,
        name: &str,
        state: &ProjectState,
        values: &Evaluation,
    ) -> Result<Resolved, Error> {
        let wrong = |field: &str, message: String| Error::Interface {
            name: name.to_string(),
            field: field.to_string(),
            message,
            gone: None,
            why: None,
        };
        for (field, source, takes) in self.typed() {
            let dimension = match takes {
                Takes::Angle => Dimension::ANGLE,
                Takes::Length | Takes::Size => Dimension::LENGTH,
            };
            let value = values
                .resolve(source, dimension)
                .map_err(|err| Error::Interface {
                    name: name.to_string(),
                    field: field.clone(),
                    message: err.to_string(),
                    gone: None,
                    why: Why::of(&err).map(Box::new),
                })?;
            if takes == Takes::Size && value <= 0.0 {
                return Err(wrong(&field, format!("{value} mm is not above zero")));
            }
        }
        // Every one of them resolves, as just seen.
        let number = |source: &str, dimension| values.resolve(source, dimension);
        let point = |[x, y]: &Point| -> Result<[f64; 2], Error> {
            Ok([number(x, Dimension::LENGTH)?, number(y, Dimension::LENGTH)?])
        };
        let element = &self.on.skeleton;
        let on = state
            .skeleton_element(element)
            .ok_or_else(|| Error::Interface {
                name: name.to_string(),
                field: "on.skeleton".into(),
                message: format!("the skeleton has no {element:?}"),
                gone: Some(element.clone()),
                why: None,
            })?;
        let Element::Plane { plane, .. } = on else {
            return Err(wrong(
                "on.skeleton",
                format!("an interface lies on a plane, and {element:?} is none"),
            ));
        };
        let origin = on
            .resolve(element, values)
            .map_err(|err| wrong("on.skeleton", err.to_string()))?
            .point;
        let turn = match &self.turn {
            Some(turn) => number(turn, Dimension::ANGLE)?,
            None => 0.0,
        };
        let [x, y] = match &self.at {
            Some(at) => point(at)?,
            None => [0.0; 2],
        };
        let level = Pose::on_plane(*plane, origin);
        let mut holes = Vec::new();
        for hole in &self.holes {
            holes.push((hole.id.clone(), point(&hole.at)?));
        }
        let mm = |source: &Quantity| number(source, Dimension::LENGTH);
        let outline = match &self.outline {
            None => None,
            Some(Outline::Circle(circle)) => Some(Drawn::Circle(mm(&circle.d)?)),
            Some(Outline::Rect(rect)) => {
                let radius = rect.corner_radius.as_ref().map(mm).transpose()?;
                let place = shape::Place::new([0.0; 2], 0.0);
                let sides = shape::rect(place, mm(&rect.length)?, mm(&rect.width)?, radius);
                let sides = sides.map_err(|shape::RadiusTooLarge { largest_mm }| {
                    let largest = (largest_mm * 1e3 + 1e-6).floor() / 1e3;
                    Error::Interface {
                        name: name.to_string(),
                        field: "outline.rect.corner_radius".into(),
                        message: format!(
                            "the corner radius does not fit the outline; the largest that fits \
                             is {largest} mm, half its shorter side"
                        ),
                        gone: None,
                        why: Some(Box::new(Why::RadiusTooLarge {
                            largest: largest.to_string(),
                        })),
                    }
                })?;
                Some(Drawn::Sides(sides))
            }
        };
        Ok(Resolved {
            pose: level.then(&Pose::AS_MODELED.turned_about_z(turn).moved([x, y, 0.0])),
            holes,
            outline,
        })
    }
}

/// Where the interface `name` lies in the part `part`: a point of the
/// interface's own space, as [`Resolved::pose`] has it, in the part's.
///
/// It follows from where the part stands. The message says what stands in
/// the way: a part that stands nowhere, one that stands in several places of
/// which none is on this interface, and one that a face of its own holds.
pub fn seat_in(
    state: &ProjectState,
    values: &Evaluation,
    name: &str,
    part: &str,
) -> Result<Pose, String> {
    let interface = state
        .interface(name)
        .ok_or_else(|| format!("the project has no interface {name:?}"))?;
    let of_part = || state.placements().filter(|(_, held)| held.part == part);
    // The part as it stands at `id`, without its rebuild.
    let stands = |id: &str| -> Result<(Mount, Pose), String> {
        let held = state
            .placement(id)
            .ok_or_else(|| format!("there is no place {id:?}"))?;
        if let Some(face) = held.face() {
            return Err(format!(
                "{part} is held at {id:?} by its own face {face:?}, whose place comes after the \
                 holes; hold it by its origin or one of its axes, so that the app knows where \
                 interface {name:?} lies in it"
            ));
        }
        let mount = held
            .mount(id, state, values)
            .map_err(|err| err.to_string())?;
        let anchor = held
            .anchored(id, state, None)
            .map_err(|err| err.to_string())?;
        let pose = mount.on_its_base(&anchor);
        Ok((mount, pose))
    };
    let mut on_it = of_part()
        .filter(|(_, held)| held.on.interface() == Some(name))
        .map(|(id, _)| id);
    if let Some(first) = on_it.next() {
        // The part goes along with the interface, so where that lies says
        // nothing: the part keeps its geometry when both move (AD-14).
        let (_, pose) = stands(first)?;
        for other in on_it {
            if stands(other)?.1.differs(&pose) {
                return Err(format!(
                    "{part} stands on interface {name:?} in two ways, at {first:?} and {other:?}, \
                 so its holes would have two places"
                ));
            }
        }
        return Ok(tidy(Pose::AS_MODELED.seen_from(&pose)));
    }
    let places: Vec<&str> = of_part().map(|(id, _)| id).collect();
    match places.as_slice() {
        [] => Err(format!(
            "{part} stands nowhere yet, so the app cannot tell where interface {name:?} lies in \
                 it; put the part on the interface or on the skeleton with place_part"
        )),
        [id] => {
            let (mount, pose) = stands(id)?;
            let lies = interface
                .resolve(name, state, values)
                .map_err(|err| err.to_string())?;
            Ok(tidy(lies.pose.seen_from(&mount.base.then(&pose))))
        }
        all => Err(format!(
            "{part} stands in {} places, and interface {name:?} would lie elsewhere in it at each; \
                 put one of them on the interface",
            all.len()
        )),
    }
}

/// `pose` without the noise of the arithmetic, so that a part whose place
/// and interface move together has the same numbers as before (AD-14,
/// NF-09).
fn tidy(pose: Pose) -> Pose {
    let to = |digits: f64| move |c: f64| (c * digits).round() / digits + 0.0;
    Pose {
        rotation: pose.rotation.map(|row| row.map(to(1e12))),
        move_mm: pose.move_mm.map(to(1e9)),
    }
}

/// A feature that takes a side of an interface.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Taken {
    pub part: String,
    pub feature: String,
    /// `None` for a sketch that draws the outline, which both sides share.
    pub side: Option<Side>,
}

/// The features that take a side of the interface `name` or draw its
/// outline, suppressed ones too, by part and in the order of its features.
pub fn taken_by(state: &ProjectState, name: &str) -> Vec<Taken> {
    let mut taken = Vec::new();
    for part in state.part_ids() {
        let features = state.part(part).and_then(|graph| graph.get("features"));
        for feature in features.and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = feature.get("id").and_then(Value::as_str) else {
                continue;
            };
            let mut found = |side| {
                taken.push(Taken {
                    part: part.to_string(),
                    feature: id.to_string(),
                    side,
                });
            };
            if feature["at"]["interface"] == name {
                found(Side::deserialize(&feature["at"]["side"]).ok());
            }
            let drawn = feature["entities"].as_array().into_iter().flatten();
            if drawn.into_iter().any(|e| e["outline"]["interface"] == name) {
                found(None);
            }
        }
    }
    taken
}

/// The interfaces that the features of `graph` name, each once.
pub(crate) fn named_in(graph: &crate::graph::PartGraph) -> BTreeSet<&str> {
    use crate::graph::{CrossPartRef, Entity, Feature, HoleAt};
    let mut names = BTreeSet::new();
    for feature in &graph.features {
        let at = match feature {
            Feature::Hole(f) => Some(&f.at),
            Feature::Pin(f) => Some(&f.at),
            Feature::AlignmentPin(f) => Some(&f.at),
            _ => None,
        };
        if let Some(HoleAt::CrossPart(CrossPartRef::Interface(on))) = at {
            names.insert(on.interface.as_str());
        }
        if let Feature::Sketch(sketch) = feature {
            names.extend(sketch.entities.iter().filter_map(|entity| match entity {
                Entity::Outline(e) => Some(e.outline.interface.as_str()),
                _ => None,
            }));
        }
    }
    names
}
