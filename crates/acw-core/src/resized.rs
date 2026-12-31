//! The sizes of a part's features and the faces each one acts at, and those
//! a change alters (F-109, F-205).
//!
//! The viewport writes "+3.00 mm" beside the face a new thickness moves, and
//! "7.00 mm" there once the feature is picked (ACW-151). The core works out
//! both: the numbers are those of the rebuild requests, with every
//! parameter, fit and strength rule already in them, so a new target says
//! the same here as in the list of what it changed (F-805), and no number
//! comes from the window (AD-04).
//!
//! A size is a length or an angle that says how large something is or how
//! far apart things stand. A position, a turn and a count are none.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::graph::{Entity, Feature, PartGraph, SketchOn, SlotRun};
use crate::interface::{Outline, named_in};
use crate::names::{FaceName, Role, Tail};
use crate::params::Evaluation;
use crate::rebuild::part_build;
use crate::state::ProjectState;
use crate::units::Dimension;

/// The app shows two decimals (NF-21): a smaller change would read as none.
const SHOWN: f64 = 0.005;

/// What a size is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Mm,
    Deg,
}

/// One size of a feature before and after a change.
#[derive(Debug, Clone, PartialEq)]
pub struct Resized {
    pub feature: String,
    /// The size as the rebuild request names it, such as `distance_mm` or
    /// `linear.spacing_mm`; for a sketch's curve with the curve's id in
    /// front, such as `plate.length_mm`.
    pub size: String,
    pub unit: Unit,
    pub was: f64,
    pub now: f64,
    /// Where it acts, the best place first.
    places: Vec<Place>,
}

impl Resized {
    /// The faces of `names` it acts at: those of the best place that has
    /// any, in the order given. A size whose places are all cut away acts at
    /// what is left of its feature, and one without any face at none.
    pub fn faces<'n>(&self, names: impl Iterator<Item = &'n str> + Clone) -> Vec<&'n str> {
        let parsed: Vec<(&str, FaceName)> = names
            .filter_map(|text| Some((text, FaceName::parse(text).ok()?)))
            .collect();
        let made_by = self.places.iter().map(|place| Place {
            feature: place.feature.clone(),
            at: At::Any,
        });
        let mut found = self.places.iter().cloned().chain(made_by).map(|place| {
            let faces = parsed.iter().filter(|(_, name)| place.holds(name));
            faces.map(|(text, _)| *text).collect::<Vec<_>>()
        });
        found.find(|faces| !faces.is_empty()).unwrap_or_default()
    }
}

/// Faces one feature makes.
#[derive(Debug, Clone, PartialEq)]
struct Place {
    feature: String,
    at: At,
}

impl Place {
    fn holds(&self, name: &FaceName) -> bool {
        name.feature == self.feature
            && match (&self.at, &name.tail) {
                (At::Any, _) | (At::Copy, Tail::Copy(_)) => true,
                (At::Role(word), Tail::Role(role)) => role.word() == *word,
                (At::Side(curve), Tail::Role(Role::Side(id))) => id == curve,
                _ => false,
            }
    }
}

/// Which of a feature's faces.
#[derive(Debug, Clone, PartialEq)]
enum At {
    /// Those with this role, such as `end` or `wall`.
    Role(&'static str),
    /// The one swept from this curve, or on this hand.
    Side(String),
    /// Those of a pattern's or a mirror's copies.
    Copy,
    Any,
}

/// How the table below names a place: `side:left` is `f.side[left]`, `copy`
/// any `f[1]/...`, and any other word a role.
fn at(place: &'static str) -> At {
    match place.strip_prefix("side:") {
        Some(curve) => At::Side(curve.to_string()),
        None if place == "copy" => At::Copy,
        None => At::Role(place),
    }
}

/// The sizes a feature's request holds, by its type: the path to the number
/// and the faces it acts at, the best first (Appendix B, 4.3). The unit is
/// the end of the name. A type without a row has no sizes to show.
fn sizes_of(kind: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match kind {
        "extrude" => &[("distance_mm", &["end", "start"])],
        "revolve" => &[("angle_deg", &["end", "start"])],
        "fillet" => &[("radius_mm", &["face"])],
        "chamfer" => &[("distance_mm", &["face"]), ("distance2_mm", &["face"])],
        "shell" => &[("thickness_mm", &["inner"])],
        "pattern" => &[
            ("linear.spacing_mm", &["copy"]),
            ("polar.angle_deg", &["copy"]),
        ],
        "mirror" => &[("plane.offset_mm", &["copy"])],
        "hole" => &[
            ("diameter_mm", &["wall"]),
            ("depth_mm", &["floor", "seat"]),
            ("nut_flats_mm", &["nut"]),
            ("nut_depth_mm", &["nut"]),
            ("opening_d_mm", &["opening"]),
        ],
        // A component's sizes change when the project takes them from the
        // library again (F-402).
        "component" => &[
            ("solid.body.d_mm", &["outer"]),
            ("solid.body.to_mm", &["top"]),
            ("solid.shaft.d_mm", &["side:shaft"]),
        ],
        "pin" | "alignment_pin" => &[
            ("diameter_mm", &["outer", "wall"]),
            ("length_mm", &["top", "floor"]),
            ("chamfer_mm", &["chamfer"]),
        ],
        "dovetail" => &[
            ("neck_mm", &["side:left", "side:right"]),
            ("depth_mm", &["top", "floor"]),
            ("length_mm", &["end", "start"]),
        ],
        // A hook's length runs to its barb's underside, a catch's to its end.
        "snap_fit" => &[
            ("length_mm", &["under", "side:front"]),
            ("width_mm", &["side:left", "side:right"]),
            ("undercut_mm", &["side:front"]),
            ("thickness_mm", &["side:back"]),
            ("depth_mm", &["floor"]),
        ],
        "split_joint" => &[("length_mm", &["end", "start"])],
        // Raised letters have an outside and a top, engraved ones a wall and
        // a floor.
        "text" => &[
            ("height_mm", &["outer", "wall"]),
            ("depth_mm", &["top", "floor"]),
        ],
        "gear" => &[
            ("tip_d_mm", &["teeth"]),
            ("width_mm", &["end", "start"]),
            ("bore.diameter_mm", &["bore"]),
            ("bore.across_flat_mm", &["flat"]),
        ],
        "standard_part" => &[
            ("nominal.length_mm", &["bottom"]),
            ("nominal.d_mm", &["shank", "bore", "outer"]),
            ("nominal.outer_d_mm", &["outer"]),
        ],
        _ => &[],
    }
}

/// The sizes of `part` that turning `before` into `after` changes, in the
/// order of its features. Only a feature both sides build, as the same type,
/// is compared: what the change adds or takes away has no size to compare.
/// A part one side does not have, or whose graph the core refuses, has none:
/// its rebuild says why.
pub fn sizes(
    part: &str,
    (before, was): (&ProjectState, &Evaluation),
    (after, now): (&ProjectState, &Evaluation),
) -> Vec<Resized> {
    let sides = (
        SizedPart::of(before, part, was),
        SizedPart::of(after, part, now),
    );
    let (Some(was), Some(now)) = sides else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    for (id, feature) in &now.features {
        let old = was.features.iter().find(|(old, _)| old == id);
        let Some((_, old)) = old.filter(|(_, old)| old["type"] == feature["type"]) else {
            continue;
        };
        let measured = now.measured(id, feature);
        let earlier = was.measured(id, old);
        changed.extend(measured.into_iter().filter_map(|size| {
            let was = earlier.iter().find(|e| e.size == size.size)?.now;
            ((size.now - was).abs() >= SHOWN).then_some(Resized { was, ..size })
        }));
    }
    changed
}

/// A part as one model builds it: its features as the rebuild gets them, and
/// as the file holds them, for the shapes and outlines the core draws itself.
pub struct SizedPart<'a> {
    features: Vec<(String, Value)>,
    graph: PartGraph,
    /// The outlines of the interfaces it takes a side of (F-118).
    outlines: BTreeMap<String, Outline>,
    values: &'a Evaluation,
}

impl<'a> SizedPart<'a> {
    /// `None` for a part the model does not have, or whose graph the core
    /// refuses.
    pub fn of(state: &ProjectState, part: &str, values: &'a Evaluation) -> Option<Self> {
        let built = part_build(state, part, values).ok()??;
        let features = built.request.get("features")?.as_array()?;
        let named = |f: &Value| Some((f.get("id")?.as_str()?.to_string(), f.clone()));
        let graph = PartGraph::deserialize(state.part(part)?).ok()?;
        let outline =
            |name: &str| Some((name.to_string(), state.interface(name)?.outline.clone()?));
        Some(Self {
            features: features.iter().filter_map(named).collect(),
            outlines: named_in(&graph).into_iter().filter_map(outline).collect(),
            graph,
            values,
        })
    }

    /// Feature `id` as the rebuild request holds it. `None` for one that is
    /// not built, such as a suppressed one.
    pub fn request(&self, id: &str) -> Option<&Value> {
        let (_, request) = self.features.iter().find(|(feature, _)| feature == id)?;
        Some(request)
    }

    /// Every feature as the rebuild request holds it, in the order they are
    /// built.
    pub fn requests(&self) -> impl Iterator<Item = &Value> {
        self.features.iter().map(|(_, request)| request)
    }

    /// Whether `other` builds feature `id`, and all before it, the same.
    pub fn same_up_to(&self, other: &Self, id: &str) -> bool {
        let at = self.features.iter().position(|(feature, _)| feature == id);
        at.is_some_and(|at| self.features.get(..=at) == other.features.get(..=at))
    }

    /// Which of the features `a` and `b` is built later. `None` when one of
    /// them is not built.
    pub fn later<'n>(&self, a: &'n str, b: &'n str) -> Option<&'n str> {
        let at = |id: &str| self.features.iter().position(|(feature, _)| feature == id);
        Some(if at(b)? > at(a)? { b } else { a })
    }

    /// The sizes of feature `id` as it is built, each with `was` the same as
    /// `now`: those of a sketch act at the faces made of it.
    pub fn sizes(&self, id: &str) -> Vec<Resized> {
        let request = self.request(id);
        request.map_or_else(Vec::new, |request| self.measured(id, request))
    }

    /// The sketches whose shapes give feature `id` its size: its profile, or
    /// the first and the last of a loft. Those between them shape its sides
    /// too, but at no face of their own.
    pub fn profiles(&self, id: &str) -> Vec<&str> {
        let Some(request) = self.request(id) else {
            return Vec::new();
        };
        let all = request["profiles"].as_array().into_iter().flatten();
        let mut sketches: Vec<&str> = all.filter_map(Value::as_str).collect();
        if sketches.len() > 2 {
            sketches.drain(1..sketches.len() - 1);
        }
        sketches.extend(request["profile"].as_str());
        sketches
    }

    /// The sizes of feature `id`, whose request is `feature`.
    fn measured(&self, id: &str, feature: &Value) -> Vec<Resized> {
        let kind = feature["type"].as_str().unwrap_or_default();
        if kind == "sketch" {
            return self.sketch(id, feature);
        }
        let own = |places: &[&'static str]| -> Vec<Place> {
            let place = |&word| Place {
                feature: id.to_string(),
                at: at(word),
            };
            places.iter().map(place).collect()
        };
        let mut sizes: Vec<Resized> = sizes_of(kind)
            .iter()
            .filter_map(|&(path, places)| {
                let number = path.split('.').try_fold(feature, |v, key| v.get(key))?;
                Some(size(id, path, number.as_f64()?, own(places)))
            })
            .collect();
        // The request holds a joint's outline, not the sizes it is drawn from.
        if let Some(Feature::SplitJoint(joint)) = self.written(id) {
            let across: &[&'static str] = &["side:front", "side:back", "outer", "wall"];
            for (name, source, places) in [
                ("width_mm", &joint.width, across),
                ("depth_mm", &joint.depth, &["top", "floor"]),
            ] {
                let mm = source.as_deref().and_then(|source| self.length(source));
                sizes.extend(mm.map(|mm| size(id, name, mm, own(places))));
            }
        }
        sizes
    }

    /// The feature as the file holds it.
    fn written(&self, id: &str) -> Option<&Feature> {
        self.graph.features.iter().find(|f| f.common().id == id)
    }

    fn length(&self, source: &str) -> Option<f64> {
        self.values.resolve(source, Dimension::LENGTH).ok()
    }

    /// The sizes of a sketch: how far its plane stands off a base plane, and
    /// its curves' own. They act at the faces the sketch's users make of it.
    fn sketch(&self, id: &str, request: &Value) -> Vec<Resized> {
        let users = self.users(id);
        let mut sizes = Vec::new();
        let Some(Feature::Sketch(sketch)) = self.written(id) else {
            return sizes;
        };
        // The request of a tilted plane holds only where it ends up.
        if let SketchOn::Base(on) = &sketch.on
            && let Some(offset) = on.offset.as_ref().map_or(Some(0.0), |at| self.length(at))
        {
            let places = users.iter().map(|user| user.cap()).collect();
            sizes.push(size(id, "on.offset_mm", offset, places));
        }
        let drawn = request["entities"].as_array();
        let drawn: BTreeMap<&str, &Value> = drawn
            .into_iter()
            .flatten()
            .filter_map(|e| Some((e["id"].as_str()?, e)))
            .collect();
        for entity in &sketch.entities {
            let curve = entity.id();
            for (name, mm, side) in self.curve(entity, drawn.get(curve).copied()) {
                let swept = match side {
                    Some(side) => format!("{curve}.{side}"),
                    None => curve.to_string(),
                };
                let places = users.iter().map(|user| user.side(&swept)).collect();
                sizes.push(size(id, &format!("{curve}.{name}"), mm, places));
            }
        }
        sizes
    }

    /// A curve's sizes in mm, each with the side of a shape it moves. `drawn`
    /// is a line, an arc or a circle as the request holds it.
    fn curve(
        &self,
        entity: &Entity,
        drawn: Option<&Value>,
    ) -> Vec<(&'static str, f64, Option<&'static str>)> {
        let point = |key: &str| -> Option<[f64; 2]> {
            let (_, curve) = drawn?.as_object()?.iter().find(|(key, _)| *key != "id")?;
            let at = curve.get(key)?.as_array()?;
            Some([at.first()?.as_f64()?, at.get(1)?.as_f64()?])
        };
        let shape = |sizes: &[(&'static str, Option<&str>, &'static str)]| {
            let length = |&(name, source, side): &(&'static str, Option<&str>, &'static str)| {
                Some((name, self.length(source?)?, Some(side)))
            };
            sizes.iter().filter_map(length).collect()
        };
        match entity {
            // A spline has points, and none of them is a size of its own.
            Entity::Point(_) | Entity::Spline(_) => Vec::new(),
            Entity::Line(_) => {
                let length = point("from_mm").zip(point("to_mm"));
                let length = length.map(|([ax, ay], [bx, by])| (bx - ax).hypot(by - ay));
                length
                    .map(|mm| ("length_mm", mm, None))
                    .into_iter()
                    .collect()
            }
            Entity::Arc(_) => {
                let radius = point("from_mm")
                    .zip(point("through_mm"))
                    .zip(point("to_mm"))
                    .and_then(|((a, b), c)| radius(a, b, c));
                radius
                    .map(|mm| ("radius_mm", mm, None))
                    .into_iter()
                    .collect()
            }
            Entity::Circle(e) => {
                let d = self.length(&e.circle.d);
                d.map(|mm| ("d_mm", mm, None)).into_iter().collect()
            }
            Entity::Rect(e) => shape(&[
                ("length_mm", Some(&e.rect.length), "east"),
                ("width_mm", Some(&e.rect.width), "north"),
                (
                    "corner_radius_mm",
                    e.rect.corner_radius.as_deref(),
                    "north_east",
                ),
            ]),
            // Between two points, its length is how far apart they are.
            Entity::Slot(e) => {
                let run = match e.slot.run() {
                    Some(SlotRun::Around {
                        between_centres, ..
                    }) => self.length(between_centres),
                    Some(SlotRun::Between { from, to }) => {
                        let at = |[x, y]: &[String; 2]| Some([self.length(x)?, self.length(y)?]);
                        let ends = at(from).zip(at(to));
                        ends.map(|([ax, ay], [bx, by])| (bx - ax).hypot(by - ay))
                    }
                    None => None,
                };
                let width = self.length(&e.slot.width);
                [
                    ("between_centres_mm", run, "east"),
                    ("width_mm", width, "north"),
                ]
                .into_iter()
                .filter_map(|(name, mm, side)| Some((name, mm?, Some(side))))
                .collect()
            }
            Entity::Polygon(e) => shape(&[
                ("across_flats_mm", e.polygon.across_flats.as_deref(), "s1"),
                (
                    "across_corners_mm",
                    e.polygon.across_corners.as_deref(),
                    "s1",
                ),
            ]),
            Entity::Wing(e) => shape(&[
                ("chord_mm", Some(&e.wing.chord), "trailing"),
                (
                    "trailing_edge_mm",
                    e.wing.trailing_edge.as_deref(),
                    "trailing",
                ),
            ]),
            Entity::Drawing(e) => {
                let width = self.length(&e.drawing.width);
                let width = width.map(|mm| ("width_mm", mm, None));
                width.into_iter().collect()
            }
            Entity::Outline(e) => match self.outlines.get(&e.outline.interface) {
                None => Vec::new(),
                Some(Outline::Circle(circle)) => {
                    let d = self.length(&circle.d);
                    d.map(|mm| ("d_mm", mm, None)).into_iter().collect()
                }
                Some(Outline::Rect(rect)) => shape(&[
                    ("length_mm", Some(&rect.length), "east"),
                    ("width_mm", Some(&rect.width), "north"),
                    (
                        "corner_radius_mm",
                        rect.corner_radius.as_deref(),
                        "north_east",
                    ),
                ]),
            },
        }
    }

    /// The features built from sketch `id`'s curves.
    fn users(&self, id: &str) -> Vec<User> {
        let uses = |(feature, request): &(String, Value)| {
            let profiles = request["profiles"].as_array();
            let place = profiles.and_then(|all| {
                let at = all.iter().position(|p| p.as_str() == Some(id))?;
                Some(match at {
                    0 => Section::First,
                    at if at + 1 == all.len() => Section::Last,
                    _ => Section::Between,
                })
            });
            let whole = (request["profile"].as_str() == Some(id)).then_some(Section::First);
            // A sweep ends where its path does, so a longer path moves its end.
            let path = (request["path"].as_str() == Some(id)).then_some(Section::Last);
            Some(User {
                feature: feature.clone(),
                section: whole.or(place).or(path)?,
            })
        };
        self.features.iter().filter_map(uses).collect()
    }
}

/// A feature that uses a sketch, and what the sketch is to it.
struct User {
    feature: String,
    section: Section,
}

#[derive(Clone, Copy)]
enum Section {
    /// The only one, or a loft's first: it names the sides.
    First,
    /// Within a loft.
    Between,
    /// A loft's last one, or the path of a sweep.
    Last,
}

impl User {
    fn place(&self, at: At) -> Place {
        Place {
            feature: self.feature.clone(),
            at,
        }
    }

    /// The faces that lie in the sketch's plane.
    fn cap(&self) -> Place {
        self.place(At::Role(match self.section {
            Section::First => "start",
            Section::Between => "side",
            Section::Last => "end",
        }))
    }

    /// The face swept from `curve`.
    fn side(&self, curve: &str) -> Place {
        match self.section {
            Section::First => self.place(At::Side(curve.to_string())),
            Section::Between | Section::Last => self.cap(),
        }
    }
}

fn size(feature: &str, name: &str, value: f64, places: Vec<Place>) -> Resized {
    Resized {
        feature: feature.to_string(),
        size: name.to_string(),
        unit: if name.ends_with("_deg") {
            Unit::Deg
        } else {
            Unit::Mm
        },
        was: value,
        now: value,
        places,
    }
}

/// The radius of the circle through three points, unless they lie in line.
fn radius(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> Option<f64> {
    let side = |p: [f64; 2], q: [f64; 2]| (q[0] - p[0]).hypot(q[1] - p[1]);
    let twice_area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let radius = side(a, b) * side(b, c) * side(c, a) / (2.0 * twice_area.abs());
    radius.is_finite().then_some(radius)
}
