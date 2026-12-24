//! What a feature is in one line, and the bought parts a project holds
//! (F-107, F-401, F-407).
//!
//! The project panel lists a part's features with their kind and main size,
//! such as "Hole Ø13" or "Slot × 2", and the bought parts of the whole
//! project with how many of each there are. The numbers come from here, with
//! every parameter and table in them, so none comes from the window (AD-04).
//! The window puts them into words.
//!
//! All of it is read from the feature graphs, not from a rebuild: a part
//! that waits for its rebuild, or that fails, is listed as well.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::component;
use crate::graph::{
    Count, CrossPartRef, Entity, Extrude, Feature, Hole, HoleAt, HoleKind, Operation, Pattern,
    StandardAt, StandardKind, StandardPart, StandardStyle,
};
use crate::params::Evaluation;
use crate::rebuild::THROUGH;
use crate::standard;
use crate::state::ProjectState;
use crate::units::Dimension;
use acw_rules::component::Category;
use acw_rules::joint::{DovetailEnd, PinEnd};
use acw_rules::snap::SnapEnd;

/// What a feature is, in one line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gist {
    /// The feature type, or what its inputs make of it: an extrusion that
    /// cuts is a `cut`, and one that cuts nothing but slots a `slot`.
    pub what: &'static str,
    /// Its main size. `None` for a type without one, and for a size that
    /// does not evaluate.
    pub main: Option<Main>,
    /// How many of it the feature makes: holes, slots, pins, or a pattern's
    /// copies with the original. `None` where there is nothing to count.
    pub count: Option<u32>,
}

/// A feature's main size.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Main {
    DiameterMm(f64),
    RadiusMm(f64),
    LengthMm(f64),
    AngleDeg(f64),
    /// A cut that goes through the whole body.
    Through,
    /// A size the tables name, such as `M3` or `608`.
    Size(String),
    /// The bought part it places.
    Bought(Item),
}

/// A bought part: a standard part by its size, or a component by its spec.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `screw`, `nut`, `heat_insert`, `bearing`, `shaft` or `component`.
    pub kind: &'static str,
    /// The size's name in the tables, such as `M3`, `M3x5.7` or `608`.
    pub size: Option<String>,
    /// The head or the shape, unless it is the usual one: a socket head, or
    /// a regular hexagon nut.
    pub style: Option<&'static str>,
    /// A screw's or a shaft's length.
    pub length_mm: Option<f64>,
    pub component: Option<Named>,
}

/// A component as its spec in `components.lock` names it. The names may
/// come with a project from another computer: they are data (NF-12).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Named {
    pub id: String,
    /// Empty when the spec names no maker, or cannot be read.
    pub maker: String,
    /// The maker's name for it, or its id when the spec cannot be read.
    pub model: String,
    pub category: Option<Category>,
}

/// One kind of bought part, and how many of it the project holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bought {
    pub item: Item,
    pub count: u32,
    /// The features that place it, in the order of the parts and their
    /// features.
    pub at: Vec<Holder>,
}

/// A feature that places a bought part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Holder {
    pub part: String,
    pub feature: String,
    /// How many it places, with the copies patterns and mirrors make, at
    /// every place its part stands at.
    pub count: u32,
}

/// The gist of each feature of `part`, in graph order. `None` for a feature
/// this version cannot read.
pub fn of_part(state: &ProjectState, part: &str, values: &Evaluation) -> Vec<Option<Gist>> {
    let graph = Graph::of(state, part, values);
    graph
        .features
        .iter()
        .map(|feature| feature.as_ref().map(|f| graph.gist(f)))
        .collect()
}

/// The bought parts of the whole project, each kind once: inserts, screws,
/// nuts, bearings, shafts, then components, the smallest first.
///
/// A suppressed feature places nothing. A part counts once for each place it
/// stands at, and once while it has none (F-111).
pub fn bought(state: &ProjectState, values: &Evaluation) -> Vec<Bought> {
    let mut stands: HashMap<&str, u32> = HashMap::new();
    for (_, placement) in state.placements() {
        *stands.entry(placement.part.as_str()).or_default() += 1;
    }
    let mut all: Vec<Bought> = Vec::new();
    for part in state.part_ids() {
        let times = stands.get(part).copied().unwrap_or(1);
        for (feature, item, count) in Graph::of(state, part, values).places() {
            let count = count.saturating_mul(times);
            let holder = Holder {
                part: part.to_string(),
                feature,
                count,
            };
            match all.iter_mut().find(|b| b.item == item) {
                Some(known) => {
                    known.count = known.count.saturating_add(count);
                    known.at.push(holder);
                }
                None => all.push(Bought {
                    item,
                    count,
                    at: vec![holder],
                }),
            }
        }
    }
    all.sort_by(|a, b| {
        a.item
            .order()
            .partial_cmp(&b.item.order())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    all
}

impl Item {
    /// Where it comes in the list: by kind, then the size as a number, so
    /// that M10 comes after M3.
    fn order(&self) -> (usize, f64, &str, &str, f64, &str, &str) {
        const KINDS: [&str; 6] = [
            "heat_insert",
            "screw",
            "nut",
            "bearing",
            "shaft",
            "component",
        ];
        let size = self.size.as_deref().unwrap_or_default();
        let number: String = size
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let component = self.component.as_ref();
        (
            KINDS
                .iter()
                .position(|k| *k == self.kind)
                .unwrap_or(KINDS.len()),
            number.parse().unwrap_or(0.0),
            size,
            self.style.unwrap_or_default(),
            self.length_mm.unwrap_or(0.0),
            component.map_or("", |c| &c.maker),
            component.map_or("", |c| &c.model),
        )
    }
}

/// A part's features as its file holds them.
struct Graph<'a> {
    features: Vec<Option<Feature>>,
    state: &'a ProjectState,
    values: &'a Evaluation,
}

impl<'a> Graph<'a> {
    fn of(state: &'a ProjectState, part: &str, values: &'a Evaluation) -> Self {
        let listed = state.part(part).and_then(|graph| graph.get("features"));
        let listed = listed.and_then(Value::as_array);
        // One by one, so that a feature nobody can read costs no other its line.
        let features = listed.into_iter().flatten();
        Self {
            features: features.map(|f| Feature::deserialize(f).ok()).collect(),
            state,
            values,
        }
    }

    fn feature(&self, id: &str) -> Option<&Feature> {
        self.features.iter().flatten().find(|f| f.common().id == id)
    }

    fn length(&self, source: &str) -> Option<f64> {
        self.values.resolve(source, Dimension::LENGTH).ok()
    }

    fn gist(&self, feature: &Feature) -> Gist {
        let mm = |source: &str| self.length(source).map(Main::LengthMm);
        let across = |source: &str| self.length(source).map(Main::DiameterMm);
        let (what, main, count) = match feature {
            Feature::Extrude(f) => return self.extrude(f),
            Feature::Hole(f) => {
                let (what, main) = self.hole(f);
                (what, main, self.points(f))
            }
            Feature::Revolve(f) => {
                let angle = f.angle.as_deref();
                let angle = angle.and_then(|a| self.values.resolve(a, Dimension::ANGLE).ok());
                ("revolve", angle.map(Main::AngleDeg), None)
            }
            Feature::Fillet(f) => ("fillet", self.length(&f.radius).map(Main::RadiusMm), None),
            Feature::Chamfer(f) => ("chamfer", mm(&f.distance), None),
            Feature::Shell(f) => ("shell", mm(&f.thickness), None),
            Feature::Pattern(f) => ("pattern", None, self.instances(f)),
            Feature::StandardPart(f) => {
                let item = Main::Bought(self.standard(f));
                ("standard_part", Some(item), self.stood(f))
            }
            Feature::Component(f) => {
                let item = Main::Bought(self.component(&f.component));
                ("component", Some(item), None)
            }
            Feature::Pin(f) => {
                let what = match f.end {
                    PinEnd::Pin => "pin",
                    PinEnd::Hole => "pin_hole",
                };
                (what, across(&f.diameter), self.at(&f.at))
            }
            Feature::AlignmentPin(f) => {
                let what = match f.end {
                    PinEnd::Pin => "alignment_pin",
                    PinEnd::Hole => "alignment_hole",
                };
                (what, across(&f.diameter), self.at(&f.at))
            }
            Feature::Dovetail(f) => {
                let what = match f.end {
                    DovetailEnd::Tail => "dovetail",
                    DovetailEnd::Slot => "dovetail_slot",
                };
                (what, mm(&f.depth), None)
            }
            Feature::SnapFit(f) => {
                let what = match f.end {
                    SnapEnd::Hook => "snap_hook",
                    SnapEnd::Catch => "snap_catch",
                };
                (what, mm(&f.length), self.at(&f.at))
            }
            Feature::SplitJoint(f) => ("split_joint", None, counted(f.at.len())),
            Feature::Text(f) => ("text", mm(&f.height), None),
            other => (other.type_name(), None, None),
        };
        Gist { what, main, count }
    }

    /// An extrusion: material by its thickness, a cut by its depth, and a
    /// cut that makes nothing but slots by their number.
    fn extrude(&self, f: &Extrude) -> Gist {
        let main = if f.distance == THROUGH {
            Some(Main::Through)
        } else {
            self.length(&f.distance).map(Main::LengthMm)
        };
        if f.operation != Operation::Cut {
            return Gist {
                what: "extrude",
                main,
                count: None,
            };
        }
        let drawn = match self.feature(&f.profile) {
            Some(Feature::Sketch(sketch)) => sketch.entities.as_slice(),
            _ => &[],
        };
        let shapes = drawn.iter().filter(|e| !matches!(e, Entity::Point(_)));
        let (slots, others): (Vec<_>, Vec<_>) = shapes.partition(|e| matches!(e, Entity::Slot(_)));
        if others.is_empty() && !slots.is_empty() {
            return Gist {
                what: "slot",
                main,
                count: counted(slots.len()),
            };
        }
        Gist {
            what: "cut",
            main,
            count: None,
        }
    }

    fn hole(&self, f: &Hole) -> (&'static str, Option<Main>) {
        let what = match f.kind {
            HoleKind::Plain | HoleKind::Clearance => "hole",
            HoleKind::HeatInsert => "insert_hole",
            HoleKind::Tapped => "thread",
            HoleKind::CaptiveNut => "nut_pocket",
            HoleKind::BearingSeat => "bearing_seat",
        };
        let main = match (&f.size, &f.diameter) {
            (Some(size), _) => Some(Main::Size(size.clone())),
            (None, Some(diameter)) => self.length(diameter).map(Main::DiameterMm),
            (None, None) => None,
        };
        (what, main)
    }

    /// How many holes a hole feature makes. At a component's points, its
    /// spec says (F-404).
    fn points(&self, f: &Hole) -> Option<u32> {
        let HoleAt::CrossPart(CrossPartRef::Component { component, item }) = &f.at else {
            return self.at(&f.at);
        };
        if item == component::SHAFT {
            return Some(1);
        }
        let Feature::Component(placed) = self.feature(component)? else {
            return None;
        };
        let spec = self.state.component(&placed.component)?;
        let spec = component::pinned(&placed.component, spec).ok()?;
        let holes = component::holes_for(&spec, f.kind, f.size.as_deref()).ok()?;
        counted(holes.len())
    }

    fn at(&self, at: &HoleAt) -> Option<u32> {
        match at {
            HoleAt::Points(points) => counted(points.len()),
            HoleAt::Sketch { sketch } => self.drawn(sketch),
            HoleAt::CrossPart(_) => None,
        }
    }

    /// The point entities of sketch `id`.
    fn drawn(&self, id: &str) -> Option<u32> {
        let Feature::Sketch(sketch) = self.feature(id)? else {
            return None;
        };
        let points = sketch.entities.iter();
        counted(points.filter(|e| matches!(e, Entity::Point(_))).count())
    }

    /// How many standard parts a feature places, without copies.
    fn stood(&self, f: &StandardPart) -> Option<u32> {
        match &f.at {
            StandardAt::Points(points) => counted(points.len()),
            StandardAt::Sketch(at) => self.drawn(&at.sketch),
            StandardAt::Hole(at) => match self.feature(&at.hole)? {
                Feature::Hole(hole) => self.points(hole),
                _ => None,
            },
        }
    }

    /// A pattern's instances, the original included.
    fn instances(&self, f: &Pattern) -> Option<u32> {
        let linear = f.linear.as_ref().map(|l| &l.count);
        let n = match linear.or(f.polar.as_ref().map(|p| &p.count))? {
            Count::Number(n) => return Some(*n),
            Count::Expr(source) => self.values.resolve(source, Dimension::NONE).ok()?,
        };
        // The rebuild refuses what is no whole number from 1 on.
        let whole = n.round();
        (1.0..=f64::from(u32::MAX))
            .contains(&whole)
            .then_some(whole as u32)
    }

    /// A size the tables do not have stays as it is written: the rebuild
    /// says what is wrong with it.
    fn standard(&self, f: &StandardPart) -> Item {
        let known = standard::size(f.kind, f.style, &f.size).ok();
        let length = f.length.as_deref().and_then(|source| self.length(source));
        Item {
            kind: standard::kind_name(f.kind),
            size: Some(known.map_or_else(|| f.size.clone(), |s| s.name)),
            style: match (f.kind, f.style) {
                (StandardKind::Screw, Some(StandardStyle::ButtonHead)) => Some("button_head"),
                (StandardKind::Screw, Some(StandardStyle::Countersunk)) => Some("countersunk"),
                (StandardKind::Nut, Some(StandardStyle::Thin)) => Some("thin"),
                _ => None,
            },
            // As the app shows it (NF-21), so two screws that read the same are one kind.
            length_mm: length.map(|mm| (mm * 100.0).round() / 100.0),
            component: None,
        }
    }

    fn component(&self, id: &str) -> Item {
        let spec = self.state.component(id);
        let spec = spec.and_then(|spec| component::pinned(id, spec).ok());
        Item {
            kind: "component",
            size: None,
            style: None,
            length_mm: None,
            component: Some(match spec {
                Some(spec) => Named {
                    id: id.to_string(),
                    maker: spec.maker,
                    model: spec.model,
                    category: Some(spec.category),
                },
                None => Named {
                    id: id.to_string(),
                    maker: String::new(),
                    model: id.to_string(),
                    category: None,
                },
            }),
        }
    }

    /// Every feature that places bought parts, in graph order, with how many
    /// stand in the part because of it: its own, and the copies that
    /// patterns and mirrors make. A copy counts for the feature it is a copy
    /// of, also a copy of copies.
    fn places(&self) -> Vec<(String, Item, u32)> {
        let mut placed: Vec<(String, Item, u32)> = Vec::new();
        // What each feature adds itself, by the feature that placed it first.
        let mut adds: HashMap<&str, BTreeMap<usize, u32>> = HashMap::new();
        for feature in self.features.iter().flatten() {
            let common = feature.common();
            if common.suppressed {
                continue;
            }
            let (copied, times) = match feature {
                Feature::Pattern(f) => {
                    let instances = self.instances(f).unwrap_or(1);
                    (&f.features, instances.saturating_sub(1))
                }
                Feature::Mirror(f) => (&f.features, 1),
                Feature::StandardPart(f) => {
                    // Points nobody can count, as in a part that fails: one at least.
                    let count = self.stood(f).unwrap_or(1);
                    adds.insert(common.id, BTreeMap::from([(placed.len(), count)]));
                    placed.push((common.id.to_string(), self.standard(f), count));
                    continue;
                }
                // Each is placed by a feature of its own, and none is copied.
                Feature::Component(f) => {
                    placed.push((common.id.to_string(), self.component(&f.component), 1));
                    continue;
                }
                _ => continue,
            };
            let mut own: BTreeMap<usize, u32> = BTreeMap::new();
            for (&at, &count) in copied
                .iter()
                .filter_map(|id| adds.get(id.as_str()))
                .flatten()
            {
                let more = count.saturating_mul(times);
                let sum = own.entry(at).or_default();
                *sum = sum.saturating_add(more);
            }
            for (&at, &more) in &own {
                if let Some((_, _, count)) = placed.get_mut(at) {
                    *count = count.saturating_add(more);
                }
            }
            adds.insert(common.id, own);
        }
        placed
    }
}

fn counted(n: usize) -> Option<u32> {
    u32::try_from(n).ok()
}
