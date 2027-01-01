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

use crate::carried;
use crate::component;
use crate::graph::{
    Count, CrossPartRef, Entity, Extrude, Feature, Gear, Hole, HoleAt, HoleKind, InterfaceRef,
    JointAt, Mirror, Operation, Pattern, StandardAt, StandardKind, StandardPart, StandardStyle,
};
use crate::params::Evaluation;
use crate::rebuild::THROUGH;
use crate::shopping::{pieces, taken};
use crate::standard;
use crate::state::ProjectState;
use crate::units::Dimension;
use acw_rules::component::Category;
use acw_rules::joint::{DovetailEnd, PinEnd};
use acw_rules::snap::SnapEnd;
use acw_rules::standard::{Head, NutStyle};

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

/// A bought part: a standard part by its size, a component by its spec, or a
/// part of the project that is bought, by its name.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    /// `screw`, `nut`, `heat_insert`, `bearing`, `shaft`, `gear`,
    /// `component` or `part`.
    pub kind: &'static str,
    /// The size's name in the tables, such as `M3`, `M3x5.7` or `608`. A
    /// gear's is its pitch, its teeth and its shaft: `48P 20T 5 mm`.
    pub size: Option<String>,
    /// The head or the shape, unless it is the usual one: a socket head, or
    /// a regular hexagon nut.
    pub style: Option<&'static str>,
    /// A screw's or a shaft's length.
    pub length_mm: Option<f64>,
    pub component: Option<Named>,
    /// The part of the project that it is, when the user marked one as bought
    /// ([`ProjectState::is_bought`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<BoughtPart>,
}

/// A part of the project that is bought and not printed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BoughtPart {
    pub id: String,
    /// What it is called (D-03).
    pub name: String,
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

/// The bought parts that stand in the whole project, each kind once:
/// inserts, screws, nuts, bearings, shafts, then components, the smallest
/// first. What is to be bought, also for the holes that hold nothing yet,
/// is [`crate::shopping`]'s to say.
///
/// A suppressed feature places nothing. A part counts as often as
/// [`crate::shopping::pieces`] says: once for each place it stands at.
pub fn bought(state: &ProjectState, values: &Evaluation) -> Vec<Bought> {
    let pieces = pieces(state, values);
    let mut all: Vec<Bought> = Vec::new();
    for part in state.part_ids() {
        let times = pieces.get(part).copied().unwrap_or(1);
        for placed in Graph::of(state, part, values).placed() {
            if let Put::Bought { item, .. } = placed.put
                && !taken(state, part, &placed.feature)
            {
                let holder = Holder {
                    part: part.to_string(),
                    feature: placed.feature,
                    count: placed.count.saturating_mul(times),
                };
                add(&mut all, item, holder);
            }
        }
    }
    sort(&mut all);
    all
}

/// The bought parts that stand in `part` once, by the feature whose solids
/// they are in a rebuild: the one that places them, or the pattern or the
/// mirror that copies them. Each kind comes with how many of it that is.
pub fn stand_under(
    state: &ProjectState,
    part: &str,
    values: &Evaluation,
) -> BTreeMap<String, Vec<(Item, u32)>> {
    let mut all: BTreeMap<String, Vec<(Item, u32)>> = BTreeMap::new();
    for placed in Graph::of(state, part, values).placed() {
        let Put::Bought { item, .. } = placed.put else {
            continue;
        };
        for (feature, count) in placed.under {
            all.entry(feature).or_default().push((item.clone(), count));
        }
    }
    all
}

/// Counts what `holder` holds of `item` in `all`.
pub(crate) fn add(all: &mut Vec<Bought>, item: Item, holder: Holder) {
    match all.iter_mut().find(|b| b.item == item) {
        Some(known) => {
            known.count = known.count.saturating_add(holder.count);
            known.at.push(holder);
        }
        None => all.push(Bought {
            item,
            count: holder.count,
            at: vec![holder],
        }),
    }
}

/// Puts `all` in the order of the list.
pub(crate) fn sort(all: &mut [Bought]) {
    all.sort_by(|a, b| {
        a.item
            .order()
            .partial_cmp(&b.item.order())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

impl Item {
    /// A standard part of `kind`. A size the tables do not have stays as it
    /// is written: the rebuild says what is wrong with it.
    pub(crate) fn standard(
        kind: StandardKind,
        style: Option<StandardStyle>,
        size: &str,
        length_mm: Option<f64>,
    ) -> Self {
        let known = standard::size(kind, style, size).ok();
        Self {
            kind: standard::kind_name(kind),
            size: Some(known.map_or_else(|| size.to_string(), |s| s.name)),
            style: match (kind, style) {
                (StandardKind::Screw, Some(StandardStyle::ButtonHead)) => Some("button_head"),
                (StandardKind::Screw, Some(StandardStyle::Countersunk)) => Some("countersunk"),
                (StandardKind::Nut, Some(StandardStyle::Thin)) => Some("thin"),
                _ => None,
            },
            // As the app shows it (NF-21), so two screws that read the same are one kind.
            length_mm: length_mm.map(|mm| (mm * 100.0).round() / 100.0),
            component: None,
            part: None,
        }
    }

    /// The part `id` of the project, which is bought, by its `name`.
    pub(crate) fn part(id: &str, name: String) -> Self {
        Self {
            kind: "part",
            size: None,
            style: None,
            length_mm: None,
            component: None,
            part: Some(BoughtPart {
                id: id.to_string(),
                name,
            }),
        }
    }

    /// Tells one kind of bought part from the others, such as
    /// `screw.M3.button_head.8`, `bearing.608`, `component.<id>` or
    /// `part.<id>`. A price is kept under it, so it never changes for a kind.
    pub fn key(&self) -> String {
        let mut key = self.kind.to_string();
        let mut say = |word: &str| {
            key.push('.');
            key.push_str(word);
        };
        if let Some(component) = &self.component {
            say(&component.id);
            return key;
        }
        if let Some(part) = &self.part {
            say(&part.id);
            return key;
        }
        if let Some(size) = &self.size {
            say(size);
        }
        if let Some(style) = self.style {
            say(style);
        }
        if let Some(length) = self.length_mm {
            say(&length.to_string());
        }
        key
    }

    /// What one of it weighs, in g (F-406). None for a component, whose spec
    /// says it, for a bought gear, whose material nobody named, and for a size
    /// or a length nobody knows.
    pub fn mass_g(&self) -> Option<f64> {
        let tables = acw_rules::standard::builtin().ok()?;
        let size = self.size.as_deref()?;
        let mass = match (self.kind, self.style) {
            ("screw", style) => {
                let head = match style {
                    Some("button_head") => Head::ButtonHead,
                    Some("countersunk") => Head::Countersunk,
                    _ => Head::SocketHead,
                };
                tables.screw_g(head, size, self.length_mm?)
            }
            ("nut", Some("thin")) => tables.nut_g(NutStyle::Thin, size),
            ("nut", _) => tables.nut_g(NutStyle::Hex, size),
            ("heat_insert", _) => tables.insert_g(size),
            ("bearing", _) => tables.bearing_g(size),
            ("shaft", _) => tables.shaft_g(size, self.length_mm?),
            _ => return None,
        };
        mass.ok()
    }

    /// Where it comes in the list: by kind, then the size as a number, so
    /// that M10 comes after M3.
    fn order(&self) -> (usize, f64, &str, &str, f64, &str, &str) {
        const KINDS: [&str; 8] = [
            "heat_insert",
            "screw",
            "nut",
            "bearing",
            "shaft",
            "gear",
            "component",
            "part",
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
            match &self.part {
                Some(part) => &part.name,
                None => component.map_or("", |c| &c.model),
            },
        )
    }
}

/// A part's features as its file holds them.
pub(crate) struct Graph<'a> {
    pub features: Vec<Option<Feature>>,
    state: &'a ProjectState,
    values: &'a Evaluation,
}

impl<'a> Graph<'a> {
    pub fn of(state: &'a ProjectState, part: &str, values: &'a Evaluation) -> Self {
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

    pub fn feature(&self, id: &str) -> Option<&Feature> {
        self.features.iter().flatten().find(|f| f.common().id == id)
    }

    pub fn length(&self, source: &str) -> Option<f64> {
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
                (
                    what,
                    mm(&f.depth),
                    f.at.as_ref().and_then(|on| self.places(on)),
                )
            }
            Feature::SnapFit(f) => {
                let what = match f.end {
                    SnapEnd::Hook => "snap_hook",
                    SnapEnd::Catch => "snap_catch",
                };
                (what, mm(&f.length), self.at(&f.at))
            }
            Feature::SplitJoint(f) => {
                let count = match &f.at {
                    JointAt::Points(points) => counted(points.len()),
                    JointAt::Interface(on) => self.places(on),
                };
                ("split_joint", None, count)
            }
            Feature::Text(f) => ("text", mm(&f.height), None),
            Feature::Gear(f) if f.bought => ("gear", Some(Main::Bought(self.gear(f))), None),
            Feature::Gear(f) => ("gear", Some(Main::Size(self.gear_name(f))), None),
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
        let item = match &f.at {
            HoleAt::CrossPart(CrossPartRef::Component { item, .. }) => item,
            HoleAt::CrossPart(CrossPartRef::Placed(on)) => &on.item,
            _ => return self.at(&f.at),
        };
        if [component::SHAFT, component::MIDDLE].contains(&item.as_str())
            || component::is_hole_id(item)
        {
            return Some(1);
        }
        let spec = self.drilled_for(f)?;
        let holes = component::holes_for(&spec, f.kind, f.size.as_deref()).ok()?;
        counted(holes.len())
    }

    pub fn at(&self, at: &HoleAt) -> Option<u32> {
        match at {
            HoleAt::Points(points) => counted(points.len()),
            HoleAt::Sketch { sketch } => self.drawn(sketch),
            HoleAt::CrossPart(CrossPartRef::Interface(on)) => self.places(on),
            HoleAt::CrossPart(_) => None,
        }
    }

    /// The places of an interface.
    fn places(&self, on: &InterfaceRef) -> Option<u32> {
        counted(self.state.interface(&on.interface)?.holes.len())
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

    fn standard(&self, f: &StandardPart) -> Item {
        let length = f.length.as_deref().and_then(|source| self.length(source));
        Item::standard(f.kind, f.style, &f.size, length)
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
            part: None,
        }
    }

    /// What a gear is called where RC gears are sold: its pitch and its
    /// teeth, such as `48P 20T`, or `mod 0.5 20T`.
    fn gear_name(&self, f: &Gear) -> String {
        let count = |count: &Count| match count {
            Count::Number(n) => Some(f64::from(*n)),
            Count::Expr(source) => {
                let n = self.values.resolve(source, Dimension::NONE).ok();
                n.map(f64::round)
            }
        };
        let pitch = f.diametral_pitch.as_ref().and_then(count);
        let module = f.module.as_deref().and_then(|source| self.length(source));
        let module = module.map(thousandths);
        let pitch = match (pitch, module) {
            (Some(pitch), _) => format!("{pitch}P"),
            (None, Some(mm)) => format!("mod {mm}"),
            (None, None) => "?".to_string(),
        };
        let teeth = count(&f.teeth).map_or_else(|| "?".to_string(), |n| n.to_string());
        format!("{pitch} {teeth}T")
    }

    /// A bought gear, by its name and the shaft it is bored for.
    fn gear(&self, f: &Gear) -> Item {
        let shaft = f.bore.as_ref().and_then(|bore| self.length(&bore.diameter));
        let shaft = shaft.map_or_else(String::new, |mm| format!(" {} mm", thousandths(mm)));
        Item {
            kind: "gear",
            size: Some(format!("{}{shaft}", self.gear_name(f))),
            style: None,
            length_mm: None,
            component: None,
            part: None,
        }
    }

    /// The component `f` has its holes for: one of the part, or one that stands
    /// in the project by itself (F-404).
    fn drilled_for(&self, f: &Hole) -> Option<component::Spec> {
        match &f.at {
            HoleAt::CrossPart(CrossPartRef::Component { component, .. }) => {
                let Feature::Component(placed) = self.feature(component)? else {
                    return None;
                };
                let spec = self.state.component(&placed.component)?;
                component::pinned(&placed.component, spec).ok()
            }
            HoleAt::CrossPart(CrossPartRef::Placed(on)) => {
                carried::spec_at(self.state, &on.placed).ok()
            }
            _ => None,
        }
    }

    /// The holes of `f` whose screw goes into a thread of the component they
    /// are drilled at.
    fn ends_in_component(&self, f: &Hole) -> bool {
        self.drilled_for(f)
            .and_then(|spec| component::holes_for(&spec, f.kind, f.size.as_deref()).ok())
            // `holes_for` gives the holes of one thread, which are all
            // threaded or all plain.
            .is_some_and(|holes| holes.iter().any(|hole| hole.depth_mm.is_some()))
    }

    /// Every feature that places bought parts or makes holes by kind, in
    /// graph order, with how many stand in the part because of it: its own,
    /// and the copies that patterns and mirrors make. A copy counts for the
    /// feature it is a copy of, also a copy of copies.
    pub(crate) fn placed(&self) -> Vec<Placed> {
        let mut placed: Vec<Placed> = Vec::new();
        // What each feature adds itself, by the feature that placed it first.
        let mut adds: HashMap<&str, BTreeMap<usize, u32>> = HashMap::new();
        for feature in self.features.iter().flatten() {
            let common = feature.common();
            if common.suppressed {
                continue;
            }
            // Points nobody can count, as in a part that fails: one at least.
            let (put, count) = match feature {
                Feature::StandardPart(f) => {
                    let hole = match &f.at {
                        StandardAt::Hole(at) => Some(at.hole.clone()),
                        _ => None,
                    };
                    let item = self.standard(f);
                    (Put::Bought { item, hole }, self.stood(f).unwrap_or(1))
                }
                // Each is placed by a feature of its own, and none is copied.
                Feature::Component(f) => {
                    let item = self.component(&f.component);
                    (Put::Bought { item, hole: None }, 1)
                }
                Feature::Gear(f) if f.bought => {
                    let item = self.gear(f);
                    (Put::Bought { item, hole: None }, 1)
                }
                Feature::Hole(f) if f.kind != HoleKind::Plain => {
                    let put = Put::Holes {
                        kind: f.kind,
                        size: f.size.clone().unwrap_or_default(),
                        into_component: self.ends_in_component(f),
                    };
                    (put, self.points(f).unwrap_or(1))
                }
                Feature::Pattern(Pattern { features, .. })
                | Feature::Mirror(Mirror { features, .. }) => {
                    let times = match feature {
                        Feature::Pattern(f) => self.instances(f).unwrap_or(1).saturating_sub(1),
                        _ => 1,
                    };
                    let mut own: BTreeMap<usize, u32> = BTreeMap::new();
                    for (&at, &count) in features
                        .iter()
                        .filter_map(|id| adds.get(id.as_str()))
                        .flatten()
                    {
                        let more = count.saturating_mul(times);
                        let sum = own.entry(at).or_default();
                        *sum = sum.saturating_add(more);
                    }
                    for (&at, &more) in own.iter().filter(|(_, more)| **more > 0) {
                        if let Some(first) = placed.get_mut(at) {
                            first.count = first.count.saturating_add(more);
                            first.under.push((common.id.to_string(), more));
                        }
                    }
                    adds.insert(common.id, own);
                    continue;
                }
                _ => continue,
            };
            if !matches!(feature, Feature::Component(_) | Feature::Gear(_)) {
                adds.insert(common.id, BTreeMap::from([(placed.len(), count)]));
            }
            placed.push(Placed {
                feature: common.id.to_string(),
                put,
                count,
                under: vec![(common.id.to_string(), count)],
            });
        }
        placed
    }
}

/// What a feature puts into its part, as the lists of bought parts count it.
pub(crate) enum Put {
    Bought {
        item: Item,
        /// The hole feature whose holes it stands in.
        hole: Option<String>,
    },
    /// Holes by kind (F-503), each made for one standard part.
    Holes {
        kind: HoleKind,
        size: String,
        /// Their screws go into threads of a component the part holds.
        into_component: bool,
    },
}

/// A feature that puts something into its part, and how often.
pub(crate) struct Placed {
    pub feature: String,
    pub put: Put,
    pub count: u32,
    /// The same count by the feature whose solids they are: its own, and those
    /// of the patterns and mirrors that copy it.
    pub under: Vec<(String, u32)>,
}

fn counted(n: usize) -> Option<u32> {
    u32::try_from(n).ok()
}

/// A length as a gear's name writes it: a module such as 0.529 mm has no
/// round value.
fn thousandths(mm: f64) -> f64 {
    (mm * 1000.0).round() / 1000.0
}
