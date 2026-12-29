//! A bought component to design around (F-400, F-402, D-06): a motor, a
//! servo, a battery, and the other categories of F-400 that are not
//! standard parts.
//!
//! A spec holds the component's sizes and its mounting interface as typed
//! values, so a mount takes its holes from here and never from a language
//! model (AD-04). A component is always its real size: a spec has no
//! scale, and no value of it is an expression a project could change
//! (F-407).
//!
//! **Where it sits.** A spec counts from the mounting face: the plane the
//! component rests on, with its origin in the middle of the body. X runs
//! along the length, and Z points away from the mount, into the
//! component. So a motor's body stands on the plane and its boss and shaft
//! reach below it, into the mount; a servo's ears rest on the plane, and
//! `sinks_mm` says how far its body hangs below them. A wheel's hub rests on
//! the plane, and its rim reaches as far below it as the hub lies deep in the
//! wheel. A component that is held at its ends, as a shock is, lies on the
//! plane ([`link`]).
//!
//! **Where a value comes from.** Every group of values says so for itself.
//! It cites sources ([`crate::source`]), or the user measured it on the
//! real component (`measured`), or both, when the user confirmed a
//! published size. A group with neither was typed in. A size the source
//! leaves out is listed in `unknown`, so whoever uses the component hears
//! that a boss is there, though not how big. [`Component::unmeasured`]
//! names every size nobody has measured yet.
//!
//! The built-in components ship as TOML files in `data/components/`, each
//! with the sizes its maker publishes, and hold no file of the maker
//! (F-709). The user's own are rows of the library database
//! ([`catalog`]); [`edit`] decides which values still cite a source, and
//! [`reading`] fills one in from the maker's own files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::Error;
use crate::source::{Source, check_listed, is_word_list};
use link::{Eyes, Rod, Span};

pub mod catalog;
pub mod edit;
pub mod link;
pub mod reading;
pub mod room;
pub mod solid;

/// The version of the spec layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// The longest side of a component. The bound catches a typing error: the
/// reference car is about 800 mm long.
pub const MAX_MM: f64 = 1000.0;

/// The most mounting holes of one group, and the most groups.
pub const MAX_HOLES: u32 = 24;
const MAX_GROUPS: usize = 6;

/// The most keep-out zones.
const MAX_ZONES: usize = 8;

/// The longest maker or model, and the longest note or license.
const MAX_NAME: usize = 60;
const MAX_TEXT: usize = 300;

/// A component's spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Component {
    pub schema_version: u32,
    /// Lowercase words joined by hyphens, such as `hitec-hs-422`.
    pub id: String,
    /// Who makes it. Empty when nobody is named on it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub maker: String,
    /// The maker's name for it, such as `HS-422`.
    pub model: String,
    pub category: Category,
    /// What to know about it that no field holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The terms of the maker's drawing or file (F-709).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// What the component has, though nobody knows its size yet.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub unknown: BTreeSet<Feature>,
    /// The body without ears, boss and shaft.
    pub envelope: Envelope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flange: Option<Flange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss: Option<Boss>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft: Option<Shaft>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore: Option<Bore>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rim: Option<Rim>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex: Option<Hex>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bearings: Option<Bearings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eyes: Option<Eyes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rod: Option<Rod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mount: Option<Mount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_out: Option<KeepOut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<Mass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub electrical: Option<Electrical>,
    /// What the user paid or would pay for one, entered by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Price>,
    /// Where the values come from, by the key the values cite.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sources: BTreeMap<String, Source>,
}

/// The categories of F-400. Screws, nuts, heat inserts, bearings and
/// shafts are standard parts ([`crate::standard`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    MotorBrushless,
    MotorBrushed,
    Esc,
    Servo,
    Receiver,
    Battery,
    Wheel,
    Gear,
    Spring,
    Shock,
    BallJoint,
    Differential,
    DriveShaft,
    Other,
}

impl Category {
    /// Every category, in the order of F-400.
    pub const ALL: [Self; 14] = [
        Self::MotorBrushless,
        Self::MotorBrushed,
        Self::Esc,
        Self::Servo,
        Self::Receiver,
        Self::Battery,
        Self::Wheel,
        Self::Gear,
        Self::Spring,
        Self::Shock,
        Self::BallJoint,
        Self::Differential,
        Self::DriveShaft,
        Self::Other,
    ];
}

/// What a component can have beside its body: the groups of sizes that may
/// be missing from its spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Flange,
    Boss,
    Shaft,
    Bore,
    Rim,
    Hex,
    Bearings,
    Span,
    Eyes,
    Rod,
    Mount,
}

/// A group of sizes, as [`Component::unmeasured`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    Envelope,
    Flange,
    Boss,
    Shaft,
    Bore,
    Rim,
    Hex,
    Bearings,
    Span,
    Eyes,
    Rod,
    Mount,
}

impl Size {
    /// The size in words, for an answer to the assistant.
    pub fn words(self) -> &'static str {
        match self {
            Self::Envelope => "the body",
            Self::Flange => "the ears",
            Self::Boss => "the boss round the shaft",
            Self::Shaft => "the shaft",
            Self::Bore => "the bore",
            Self::Rim => "the room inside the rim and how deep the hub lies in it",
            Self::Hex => "the hex",
            Self::Bearings => "the bearings",
            Self::Span => "the length between its ends",
            Self::Eyes => "the eyes",
            Self::Rod => "the rod",
            Self::Mount => "the mounting holes",
        }
    }
}

impl From<Feature> for Size {
    fn from(feature: Feature) -> Self {
        match feature {
            Feature::Flange => Self::Flange,
            Feature::Boss => Self::Boss,
            Feature::Shaft => Self::Shaft,
            Feature::Bore => Self::Bore,
            Feature::Rim => Self::Rim,
            Feature::Hex => Self::Hex,
            Feature::Bearings => Self::Bearings,
            Feature::Span => Self::Span,
            Feature::Eyes => Self::Eyes,
            Feature::Rod => Self::Rod,
            Feature::Mount => Self::Mount,
        }
    }
}

/// A size nobody has measured on the real component.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Unmeasured {
    pub size: Size,
    pub basis: Basis,
}

/// What a size that nobody measured rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    /// A source publishes it.
    Published,
    /// It was typed in, and nothing says where it comes from.
    Typed,
    /// It is there, and its size is not known.
    Unknown,
}

/// The body's shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// Round, standing on the mounting face: `diameter_mm` and
    /// `length_mm` along Z.
    Cylinder,
    /// Square: `length_mm` along X, `width_mm` along Y and `height_mm`
    /// along Z.
    Box,
}

/// The body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub shape: Shape,
    /// A cylinder's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
    pub length_mm: f64,
    /// A box's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f64>,
    /// A box's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_mm: Option<f64>,
    /// How far the body reaches below the mounting face, as a servo hangs
    /// through the cut-out its ears rest on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sinks_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

impl Envelope {
    /// How tall the body is along Z.
    pub fn tall_mm(&self) -> f64 {
        match self.shape {
            Shape::Cylinder => self.length_mm,
            Shape::Box => self.height_mm.unwrap_or(0.0),
        }
    }

    /// The body's size along X and Y.
    pub fn across_mm(&self) -> [f64; 2] {
        match self.shape {
            Shape::Cylinder => [self.diameter_mm.unwrap_or(0.0); 2],
            Shape::Box => [self.length_mm, self.width_mm.unwrap_or(0.0)],
        }
    }

    /// Where the body ends below and above the mounting face, along Z.
    pub fn span_mm(&self) -> [f64; 2] {
        let sinks = self.sinks_mm.unwrap_or(0.0);
        // Not `-sinks`, which is -0 for a body that sinks nowhere.
        [0.0 - sinks, self.tall_mm() - sinks]
    }
}

/// The ears a component rests on: one plate on the mounting face, with
/// the body in its middle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flange {
    /// From the end of one ear to the end of the other, along X.
    pub length_mm: f64,
    pub width_mm: f64,
    pub thickness_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The round step on the mounting face, around the shaft, which reaches
/// into the mount.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boss {
    pub diameter_mm: f64,
    pub height_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// Which way a shaft points.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaftSide {
    /// Through the mount, as a motor's shaft does.
    Mount,
    /// Out of the far end of the body, as a servo's does.
    Away,
    /// Out of both, one shaft each way, as a differential's outputs do.
    Both,
}

/// The shaft that comes out of the component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shaft {
    pub diameter_mm: f64,
    /// How far it stands out: from the mounting face, so a boss counts
    /// with it, or from the far end of the body.
    pub length_mm: f64,
    pub side: ShaftSide,
    /// How far it sits from the middle of the body along X, as a servo's
    /// shaft does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<f64>,
    /// Across a flat: from the flat to the far side of the shaft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_mm: Option<f64>,
    /// How far the flat runs from the shaft's end. The whole shaft without
    /// it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_length_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The hole through the middle of the body that sits on a shaft, as a
/// wheel's or a gear's does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bore {
    pub diameter_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The room inside a wheel's rim, on the side of the mount: it goes from
/// the end of the body to the hub, which rests on the mounting face. How deep
/// that is, `envelope.sinks_mm` says.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rim {
    /// How wide the room is where it is narrowest.
    pub diameter_mm: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The six-sided pocket in a wheel's hub, by which the axle turns it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hex {
    /// From one flat to the opposite one, as wheels are sold: 12 or 17 mm.
    pub across_mm: f64,
    /// How deep the pocket goes into the hub. It is not drawn without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The bearings a component turns in, one on each side of it, as a
/// differential's. They are standard parts, which a mount has seats for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bearings {
    /// As the standard parts name it, such as `6800`.
    pub size: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The holes the component is screwed on by, in the mounting face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    pub holes: Vec<Holes>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// Mounting holes of one screw, on a circle or in a rectangle around the
/// middle of the body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holes {
    /// The screw that goes in or through, such as `M3`.
    pub thread: String,
    /// On a circle: its diameter, the distance between two opposite holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_circle_mm: Option<f64>,
    /// On a circle: how many, evenly spread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// On a circle: where the first one sits, counter-clockwise from X.
    /// Zero without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_deg: Option<f64>,
    /// In a rectangle: from hole to hole along X.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_x_mm: Option<f64>,
    /// In a rectangle: from hole to hole along Y.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_y_mm: Option<f64>,
    /// A threaded hole in the component: how far a screw may go in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// A plain hole through the component, as in a servo's ears: how wide
    /// it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
}

/// How a component stands in the mirror image of its mount
/// ([`Component::in_image`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InImage {
    AsItIs,
    HalfTurned,
    /// Its mounting holes meet those of the image neither way.
    OffItsHoles,
}

/// One mounting hole, as [`Component::mounting_holes`] places it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MountingHole {
    /// `m1`, `m2` and so on, in the order of the spec.
    pub id: String,
    pub thread: String,
    pub x_mm: f64,
    pub y_mm: f64,
    /// How far a screw may go into a threaded hole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth_mm: Option<f64>,
    /// How wide a plain hole is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter_mm: Option<f64>,
}

/// The room the component needs around it (F-402).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeepOut {
    pub zones: Vec<Zone>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// One keep-out zone: the room next to one side of the component.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub zone: ZoneKind,
    pub side: Side,
    /// How far the zone reaches from the component.
    pub reach_mm: f64,
    /// Beside the body: where the zone begins and ends, from the mounting
    /// face, such as at the end a servo's cable comes out of. The whole
    /// height of the body without them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_mm: Option<f64>,
}

/// What a keep-out zone is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    Cooling,
    Cables,
    Connector,
    /// What turns or swings, such as a servo's horn.
    Moving,
}

/// A side of a component: the mounting face, the far end, all around, or
/// one side as on a map, with the length running east.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Mount,
    Away,
    Around,
    East,
    West,
    North,
    South,
}

/// The weight.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mass {
    pub g: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// The electrical data that say what it can be combined with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Electrical {
    /// A motor's speed in turns a minute for each volt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kv: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_voltage_v: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_voltage_v: Option<f64>,
    /// A battery's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nominal_voltage_v: Option<f64>,
    /// What it takes, or gives, without pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_a: Option<f64>,
    /// A battery's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity_mah: Option<f64>,
    /// How far a servo turns each way from its middle, with the signal its
    /// maker names (F-412).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub measured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cite: Vec<String>,
}

/// What one costs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub amount: f64,
    /// The currency's three letters (ISO 4217), such as `EUR`.
    pub currency: String,
}

/// The built-in components, by id, with the text of their files.
const BUILTIN: [(&str, &str); 15] = [
    (
        "hobbywing-quicrun-3652sl-g2",
        include_str!("../data/components/hobbywing-quicrun-3652sl-g2.toml"),
    ),
    (
        "mabuchi-rs-540sh",
        include_str!("../data/components/mabuchi-rs-540sh.toml"),
    ),
    (
        "hobbywing-quicrun-wp-1060",
        include_str!("../data/components/hobbywing-quicrun-wp-1060.toml"),
    ),
    (
        "hitec-hs-422",
        include_str!("../data/components/hitec-hs-422.toml"),
    ),
    (
        "flysky-fs-ia6b",
        include_str!("../data/components/flysky-fs-ia6b.toml"),
    ),
    (
        "gens-ace-redline-2s-5000",
        include_str!("../data/components/gens-ace-redline-2s-5000.toml"),
    ),
    (
        "panasonic-ncr18650bd",
        include_str!("../data/components/panasonic-ncr18650bd.toml"),
    ),
    (
        "rc4wd-king-dual-spring-110",
        include_str!("../data/components/rc4wd-king-dual-spring-110.toml"),
    ),
    (
        "rc4wd-bilstein-sz-100",
        include_str!("../data/components/rc4wd-bilstein-sz-100.toml"),
    ),
    (
        "bambu-lab-m3-rod-end",
        include_str!("../data/components/bambu-lab-m3-rod-end.toml"),
    ),
    (
        "arrma-dboots-hoons-42-100",
        include_str!("../data/components/arrma-dboots-hoons-42-100.toml"),
    ),
    (
        "arrma-dboots-hoons-53-107",
        include_str!("../data/components/arrma-dboots-hoons-53-107.toml"),
    ),
    (
        "hsp-02024-differential",
        include_str!("../data/components/hsp-02024-differential.toml"),
    ),
    (
        "rc4me-dogbone-8x150",
        include_str!("../data/components/rc4me-dogbone-8x150.toml"),
    ),
    (
        "hsp-08029-drive-shaft",
        include_str!("../data/components/hsp-08029-drive-shaft.toml"),
    ),
];

/// Every built-in component, read and checked. The files are part of the
/// app, and the tests read each one, so an error here means a broken
/// build.
pub fn builtin() -> Result<Vec<Component>, Error> {
    BUILTIN
        .iter()
        .map(|(id, text)| read_builtin(id, text))
        .collect()
}

/// The built-in component with this id, if there is one.
pub fn builtin_component(id: &str) -> Result<Option<Component>, Error> {
    BUILTIN
        .iter()
        .find(|(file_id, _)| *file_id == id)
        .map(|(file_id, text)| read_builtin(file_id, text))
        .transpose()
}

fn read_builtin(id: &str, text: &str) -> Result<Component, Error> {
    let label = format!("{id}.toml");
    let component = Component::parse(&label, text)?;
    if component.id != id {
        return Err(Error::Component {
            component: label,
            message: format!("the file holds the component {:?}", component.id),
        });
    }
    Ok(component)
}

impl Component {
    /// Read a component from its TOML text and check it. `label` names it
    /// in errors, such as its file name.
    pub fn parse(label: &str, text: &str) -> Result<Self, Error> {
        let component = Self::read(label, text)?;
        component.validate()?;
        Ok(component)
    }

    /// Read a component the user edited or added, as the library database
    /// and a project keep it, and check it with
    /// [`Component::validate_edited`].
    pub fn parse_edited(label: &str, text: &str) -> Result<Self, Error> {
        let component = Self::read(label, text)?;
        component.validate_edited()?;
        Ok(component)
    }

    /// The component a project pins under `id` in `components.lock`, checked
    /// as an edited one.
    pub fn pinned<'de, D>(id: &str, spec: D) -> Result<Self, Error>
    where
        D: Deserializer<'de>,
        D::Error: Display,
    {
        let label = format!("{id} (components.lock)");
        let component = Self::deserialize(spec).map_err(|e| Error::ComponentParse {
            component: label.clone(),
            message: e.to_string(),
        })?;
        component.validate_edited()?;
        if component.id != id {
            return Err(Error::Component {
                component: label,
                message: format!("the entry holds the component {:?}", component.id),
            });
        }
        Ok(component)
    }

    fn read(label: &str, text: &str) -> Result<Self, Error> {
        toml::from_str(text).map_err(|e| Error::ComponentParse {
            component: label.to_string(),
            message: e.message().to_string(),
        })
    }

    /// The component as TOML, in the layout of a built-in one's file.
    pub fn to_toml(&self) -> Result<String, Error> {
        toml::to_string_pretty(self)
            .map_err(|e| self.invalid(format!("does not write as TOML: {e}")))
    }

    /// The name to show: its maker and model.
    pub fn title(&self) -> String {
        if self.maker.is_empty() {
            self.model.clone()
        } else {
            format!("{} {}", self.maker, self.model)
        }
    }

    /// Every size nobody has measured on the real component, in the order
    /// of the spec. Empty once each one is measured.
    pub fn unmeasured(&self) -> Vec<Unmeasured> {
        let basis = |cite: &[String]| {
            if cite.is_empty() {
                Basis::Typed
            } else {
                Basis::Published
            }
        };
        let mut open: Vec<Unmeasured> = self
            .sizes()
            .into_iter()
            .filter(|(_, measured, _)| !measured)
            .map(|(size, _, cite)| Unmeasured {
                size,
                basis: basis(cite),
            })
            .chain(self.unknown.iter().map(|&feature| Unmeasured {
                size: feature.into(),
                basis: Basis::Unknown,
            }))
            .collect();
        open.sort();
        open
    }

    /// The groups of sizes the spec has, with whether each is measured and
    /// what it cites.
    fn sizes(&self) -> Vec<(Size, bool, &[String])> {
        let mut all: Vec<(Size, bool, &[String])> =
            vec![(Size::Envelope, self.envelope.measured, &self.envelope.cite)];
        if let Some(g) = &self.flange {
            all.push((Size::Flange, g.measured, &g.cite));
        }
        if let Some(g) = &self.boss {
            all.push((Size::Boss, g.measured, &g.cite));
        }
        if let Some(g) = &self.shaft {
            all.push((Size::Shaft, g.measured, &g.cite));
        }
        if let Some(g) = &self.bore {
            all.push((Size::Bore, g.measured, &g.cite));
        }
        if let Some(g) = &self.rim {
            all.push((Size::Rim, g.measured, &g.cite));
        }
        if let Some(g) = &self.hex {
            all.push((Size::Hex, g.measured, &g.cite));
        }
        if let Some(g) = &self.bearings {
            all.push((Size::Bearings, g.measured, &g.cite));
        }
        if let Some(g) = &self.span {
            all.push((Size::Span, g.measured, &g.cite));
        }
        if let Some(g) = &self.eyes {
            all.push((Size::Eyes, g.measured, &g.cite));
        }
        if let Some(g) = &self.rod {
            all.push((Size::Rod, g.measured, &g.cite));
        }
        if let Some(g) = &self.mount {
            all.push((Size::Mount, g.measured, &g.cite));
        }
        all
    }

    /// Every mounting hole, with an id of its own and its place on the
    /// mounting face. The hole through an eye is one too.
    pub fn mounting_holes(&self) -> Vec<MountingHole> {
        if self.lies() {
            return self.eye_holes();
        }
        let groups = self.mount.iter().flat_map(|m| &m.holes);
        groups
            .flat_map(|g| g.places().into_iter().map(move |place| (g, place)))
            .enumerate()
            .map(|(i, (group, [x_mm, y_mm]))| MountingHole {
                id: format!("m{}", i + 1),
                thread: group.thread.clone(),
                x_mm,
                y_mm,
                depth_mm: group.depth_mm,
                diameter_mm: group.diameter_mm,
            })
            .collect()
    }

    /// How the component goes into the mirror image of its mount. A bought
    /// part is never mirrored itself, and all of it but the mounting holes is
    /// alike on both sides of its X axis. So it goes there as it is when its
    /// holes are alike side to side too. It is turned half round when they
    /// are alike front to back and its shaft is in the middle.
    pub fn in_image(&self) -> InImage {
        const ALIKE_MM: f64 = 1e-6;
        let holes = self.mounting_holes();
        let alike = |turn: [f64; 2]| {
            holes.iter().all(|hole| {
                holes.iter().any(|other| {
                    other.thread == hole.thread
                        && other.diameter_mm == hole.diameter_mm
                        && (other.x_mm - turn[0] * hole.x_mm).abs() < ALIKE_MM
                        && (other.y_mm - turn[1] * hole.y_mm).abs() < ALIKE_MM
                })
            })
        };
        let beside = |shaft: &Shaft| shaft.offset_mm.is_some_and(|x| x.abs() > ALIKE_MM);
        if alike([1.0, -1.0]) {
            InImage::AsItIs
        } else if alike([-1.0, 1.0]) && !self.shaft.as_ref().is_some_and(beside) {
            InImage::HalfTurned
        } else {
            InImage::OffItsHoles
        }
    }

    /// Check the rules a built-in spec keeps: those of
    /// [`Component::validate_edited`], that every group of values cites a
    /// source or is measured, and that every source has an address.
    pub fn validate(&self) -> Result<(), Error> {
        self.validate_edited()?;
        if let Some((key, _)) = self.sources.iter().find(|(_, s)| s.url.is_empty()) {
            return Err(self.invalid(format!("source {key:?} needs an https:// address")));
        }
        match self
            .provenance()
            .iter()
            .find(|(_, measured, cite)| !measured && cite.is_empty())
        {
            Some((group, _, _)) => {
                Err(self.invalid(format!("{group} cites no source and is not measured")))
            }
            None => Ok(()),
        }
    }

    /// Check the rules every spec keeps:
    ///
    /// - the id is lowercase words joined by hyphens, the model has a
    ///   name, and every text is one line of a bounded length;
    /// - every size is above zero and at most [`MAX_MM`];
    /// - the body has the sizes of its shape and does not sink below its
    ///   own height, the ears stand out from the body, a flat lies within
    ///   its shaft, and the boss, the bore and the shaft lie within the
    ///   body;
    /// - a group of mounting holes is a circle or a rectangle, of a known
    ///   screw, threaded or plain, every hole lies in the body or the
    ///   ears, and no two holes share a place;
    /// - a size listed as unknown is not in the spec as well;
    /// - every cited source is listed, and every listed one is cited. A
    ///   source without an address is a file the user has;
    /// - a rim, a hex, the bearings and the two ends of a component go with
    ///   the rest of it, as [`link`] and the groups themselves say.
    pub fn validate_edited(&self) -> Result<(), Error> {
        self.check().map_err(|message| self.invalid(message))
    }

    fn check(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "schema_version is {}, and this app reads version {SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        if !is_word_list(&self.id, '-') {
            return Err(format!(
                "id {:?} must be lowercase words joined by hyphens",
                self.id
            ));
        }
        if self.model.trim().is_empty() {
            return Err("model must not be empty".into());
        }
        line("maker", &self.maker, MAX_NAME)?;
        line("model", &self.model, MAX_NAME)?;
        if let Some(note) = &self.note {
            line("note", note, MAX_TEXT)?;
        }
        if let Some(license) = &self.license {
            line("license", license, MAX_TEXT)?;
        }
        self.check_unknown()?;
        self.check_body()?;
        self.check_wheel()?;
        if let Some(bearings) = &self.bearings {
            crate::standard::builtin()
                .and_then(|parts| parts.bearing(&bearings.size).map(|_| ()))
                .map_err(|e| e.to_string())?;
        }
        self.check_link()?;
        if let Some(mount) = &self.mount {
            self.check_mount(mount)?;
        }
        if let Some(keep_out) = &self.keep_out {
            if keep_out.zones.is_empty() || keep_out.zones.len() > MAX_ZONES {
                return Err(format!("keep_out needs 1 to {MAX_ZONES} zones"));
            }
            for (i, zone) in keep_out.zones.iter().enumerate() {
                size(&format!("keep_out.zones[{i}].reach_mm"), zone.reach_mm)?;
                self.check_heights(&format!("keep_out.zones[{i}]"), zone)?;
            }
        }
        if let Some(mass) = &self.mass {
            positive("mass.g", mass.g)?;
        }
        if let Some(electrical) = &self.electrical {
            electrical.check()?;
        }
        if let Some(price) = &self.price {
            positive("price.amount", price.amount)?;
            if price.currency.len() != 3 || !price.currency.chars().all(|c| c.is_ascii_uppercase())
            {
                return Err(format!(
                    "price.currency {:?} must be three capital letters, such as EUR",
                    price.currency
                ));
            }
        }
        let cited: Vec<(String, &[String])> = self
            .provenance()
            .into_iter()
            .filter(|(_, _, cite)| !cite.is_empty())
            .map(|(group, _, cite)| (group.to_string(), cite))
            .collect();
        check_listed(&self.sources, &cited)
    }

    /// A zone beside the body lies at the body's own height.
    fn check_heights(&self, field: &str, zone: &Zone) -> Result<(), String> {
        if zone.from_mm.is_none() && zone.to_mm.is_none() {
            return Ok(());
        }
        if matches!(zone.side, Side::Mount | Side::Away) {
            return Err(format!(
                "{field} lies at an end of the body, so it takes no from_mm and no to_mm"
            ));
        }
        let [_, _, [low, high]] = self.extent_mm();
        let (from, to) = (zone.from_mm.unwrap_or(low), zone.to_mm.unwrap_or(high));
        if !(low <= from && from < to && to <= high) {
            return Err(format!(
                "{field} runs from {from} to {to} mm, and the body from {low} to {high} mm"
            ));
        }
        Ok(())
    }

    fn check_unknown(&self) -> Result<(), String> {
        for feature in &self.unknown {
            let known = match feature {
                Feature::Flange => self.flange.is_some(),
                Feature::Boss => self.boss.is_some(),
                Feature::Shaft => self.shaft.is_some(),
                Feature::Bore => self.bore.is_some(),
                Feature::Rim => self.rim.is_some(),
                Feature::Hex => self.hex.is_some(),
                Feature::Bearings => self.bearings.is_some(),
                Feature::Span => self.span.is_some(),
                Feature::Eyes => self.eyes.is_some(),
                Feature::Rod => self.rod.is_some(),
                Feature::Mount => self.mount.is_some(),
            };
            if known {
                return Err(format!(
                    "{} is listed as unknown, and the spec gives its size",
                    Size::from(*feature).words()
                ));
            }
        }
        Ok(())
    }

    fn check_body(&self) -> Result<(), String> {
        let body = &self.envelope;
        size("envelope.length_mm", body.length_mm)?;
        match (body.shape, body.diameter_mm, body.width_mm, body.height_mm) {
            (Shape::Cylinder, Some(d), None, None) => size("envelope.diameter_mm", d)?,
            (Shape::Cylinder, ..) => {
                return Err("a cylinder has a diameter_mm and a length_mm, and no more".into());
            }
            (Shape::Box, None, Some(w), Some(h)) => {
                size("envelope.width_mm", w)?;
                size("envelope.height_mm", h)?;
            }
            (Shape::Box, ..) => {
                return Err(
                    "a box has a length_mm, a width_mm and a height_mm, and no more".into(),
                );
            }
        }
        let tall = body.tall_mm();
        if let Some(sinks) = body.sinks_mm {
            size("envelope.sinks_mm", sinks)?;
            if sinks >= tall {
                return Err(format!(
                    "envelope.sinks_mm {sinks} must be less than the body's height, {tall}"
                ));
            }
        }
        let [x, y] = body.across_mm();
        if let Some(flange) = &self.flange {
            size("flange.length_mm", flange.length_mm)?;
            size("flange.width_mm", flange.width_mm)?;
            size("flange.thickness_mm", flange.thickness_mm)?;
            if flange.length_mm <= x && flange.width_mm <= y {
                return Err(format!(
                    "the ears are {} x {} mm, no wider than the body of {x} x {y} mm",
                    flange.length_mm, flange.width_mm
                ));
            }
            if flange.thickness_mm >= body.span_mm()[1] {
                return Err(format!(
                    "flange.thickness_mm {} must be less than the body reaches above the \
                     mounting face, {}",
                    flange.thickness_mm,
                    body.span_mm()[1]
                ));
            }
        }
        if let Some(boss) = &self.boss {
            size("boss.diameter_mm", boss.diameter_mm)?;
            size("boss.height_mm", boss.height_mm)?;
            if boss.diameter_mm > x.min(y) {
                return Err(format!(
                    "boss.diameter_mm {} is more than the body is wide, {}",
                    boss.diameter_mm,
                    x.min(y)
                ));
            }
        }
        if let Some(shaft) = &self.shaft {
            shaft.check([x, y])?;
        }
        if let Some(bore) = &self.bore {
            size("bore.diameter_mm", bore.diameter_mm)?;
            if bore.diameter_mm >= x.min(y) {
                return Err(format!(
                    "bore.diameter_mm {} must be less than the body is wide, {}",
                    bore.diameter_mm,
                    x.min(y)
                ));
            }
        }
        Ok(())
    }

    /// The room inside a rim lies in the body, and the hub in that room.
    fn check_wheel(&self) -> Result<(), String> {
        let body = &self.envelope;
        let wide = body.across_mm()[0].min(body.across_mm()[1]);
        if let Some(rim) = &self.rim {
            size("rim.diameter_mm", rim.diameter_mm)?;
            if body.shape != Shape::Cylinder || body.sinks_mm.is_none() {
                return Err(
                    "a rim goes with a round body and envelope.sinks_mm, which says how deep the \
                     hub lies in it"
                        .into(),
                );
            }
            if rim.diameter_mm >= wide {
                return Err(format!(
                    "rim.diameter_mm {} must be less than the body is wide, {wide}",
                    rim.diameter_mm
                ));
            }
        }
        let Some(hex) = &self.hex else {
            return Ok(());
        };
        size("hex.across_mm", hex.across_mm)?;
        let corners = hex.corners_mm();
        let hub = self.rim.as_ref().map_or(wide, |rim| rim.diameter_mm);
        if corners >= hub {
            return Err(format!(
                "hex.across_mm {} is {corners:.1} mm over its corners, more than the hub is wide, \
                 {hub}",
                hex.across_mm
            ));
        }
        let Some(depth) = hex.depth_mm else {
            return Ok(());
        };
        size("hex.depth_mm", depth)?;
        let [_, top] = body.span_mm();
        if depth >= top {
            return Err(format!(
                "hex.depth_mm {depth} must be less than the body reaches past the mounting face, \
                 {top}"
            ));
        }
        Ok(())
    }

    fn check_mount(&self, mount: &Mount) -> Result<(), String> {
        if mount.holes.is_empty() || mount.holes.len() > MAX_GROUPS {
            return Err(format!("mount needs 1 to {MAX_GROUPS} groups of holes"));
        }
        for (i, group) in mount.holes.iter().enumerate() {
            group
                .check()
                .map_err(|message| format!("mount.holes[{i}]: {message}"))?;
        }
        let holes = self.mounting_holes();
        for (i, a) in holes.iter().enumerate() {
            if let Some(b) = holes[..i]
                .iter()
                .find(|b| (a.x_mm - b.x_mm).hypot(a.y_mm - b.y_mm) < 0.5)
            {
                return Err(format!("the mounting holes {} and {} overlap", b.id, a.id));
            }
        }
        // Ears of an unknown size may hold any hole.
        let outside = |hole: &&MountingHole| !self.holds(hole.x_mm, hole.y_mm);
        if !self.unknown.contains(&Feature::Flange)
            && let Some(hole) = holes.iter().find(outside)
        {
            return Err(format!(
                "the mounting hole {} lies {} mm along the length and {} mm across from the \
                 middle, outside the body and the ears",
                hole.id, hole.x_mm, hole.y_mm
            ));
        }
        Ok(())
    }

    /// Whether the body or the ears hold the point `x`, `y` of the mounting
    /// face.
    fn holds(&self, x: f64, y: f64) -> bool {
        self.body_holds(x, y)
            || self
                .flange
                .as_ref()
                .is_some_and(|ears| within([x, y], [ears.length_mm, ears.width_mm]))
    }

    /// Whether the body holds the point `x`, `y`, seen from the mounting
    /// face.
    fn body_holds(&self, x: f64, y: f64) -> bool {
        match self.envelope.diameter_mm {
            Some(diameter) => x.hypot(y) <= diameter / 2.0 + RIM_MM,
            None => within([x, y], self.envelope.across_mm()),
        }
    }

    /// Every group of values: its name in the TOML, whether it is
    /// measured, and what it cites.
    fn provenance(&self) -> Vec<(&'static str, bool, &[String])> {
        let mut all: Vec<(&'static str, bool, &[String])> = self
            .sizes()
            .into_iter()
            .map(|(size, measured, cite)| {
                let name = match size {
                    Size::Envelope => "envelope",
                    Size::Flange => "flange",
                    Size::Boss => "boss",
                    Size::Shaft => "shaft",
                    Size::Bore => "bore",
                    Size::Rim => "rim",
                    Size::Hex => "hex",
                    Size::Bearings => "bearings",
                    Size::Span => "span",
                    Size::Eyes => "eyes",
                    Size::Rod => "rod",
                    Size::Mount => "mount",
                };
                (name, measured, cite)
            })
            .collect();
        if let Some(g) = &self.keep_out {
            all.push(("keep_out", g.measured, &g.cite));
        }
        if let Some(g) = &self.mass {
            all.push(("mass", g.measured, &g.cite));
        }
        if let Some(g) = &self.electrical {
            all.push(("electrical", g.measured, &g.cite));
        }
        all
    }

    fn invalid(&self, message: String) -> Error {
        Error::Component {
            component: self.id.clone(),
            message,
        }
    }
}

/// How far outside an outline a point may lie and still count as on its
/// rim, however its coordinates round.
const RIM_MM: f64 = 1e-6;

/// Whether a rectangle of these sizes round the middle holds the point.
fn within([x, y]: [f64; 2], [wide, deep]: [f64; 2]) -> bool {
    x.abs() <= wide / 2.0 + RIM_MM && y.abs() <= deep / 2.0 + RIM_MM
}

impl Hex {
    /// From one corner to the opposite one.
    pub fn corners_mm(&self) -> f64 {
        self.across_mm / (std::f64::consts::PI / 6.0).cos()
    }
}

impl Shaft {
    /// `x` and `y` are how long the body is along X and Y.
    fn check(&self, [x, y]: [f64; 2]) -> Result<(), String> {
        size("shaft.diameter_mm", self.diameter_mm)?;
        size("shaft.length_mm", self.length_mm)?;
        if self.diameter_mm > x.min(y) {
            return Err(format!(
                "shaft.diameter_mm {} is more than the body is wide, {}",
                self.diameter_mm,
                x.min(y)
            ));
        }
        if let Some(offset) = self.offset_mm
            && !(offset.is_finite() && offset.abs() + self.diameter_mm / 2.0 <= x / 2.0)
        {
            return Err(format!(
                "shaft.offset_mm {offset} puts the shaft outside the body"
            ));
        }
        match (self.flat_mm, self.flat_length_mm) {
            (None, Some(_)) => {
                return Err("shaft.flat_length_mm needs a shaft.flat_mm".into());
            }
            (Some(flat), _)
                if !(flat.is_finite()
                    && flat > self.diameter_mm / 2.0
                    && flat < self.diameter_mm) =>
            {
                return Err(format!(
                    "shaft.flat_mm {flat} is measured across the flat, so it lies between half \
                     the shaft's diameter and all of it"
                ));
            }
            _ => {}
        }
        if let Some(run) = self.flat_length_mm {
            size("shaft.flat_length_mm", run)?;
            if run > self.length_mm {
                return Err(format!(
                    "shaft.flat_length_mm {run} is longer than the shaft, {}",
                    self.length_mm
                ));
            }
        }
        Ok(())
    }
}

impl Holes {
    fn check(&self) -> Result<(), String> {
        crate::standard::builtin()
            .and_then(|parts| parts.thread(&self.thread).map(|_| ()))
            .map_err(|e| e.to_string())?;
        match (self.depth_mm, self.diameter_mm) {
            (Some(depth), None) => size("depth_mm", depth)?,
            (None, Some(diameter)) => size("diameter_mm", diameter)?,
            _ => {
                return Err(
                    "give depth_mm for a threaded hole, or diameter_mm for a plain one".into(),
                );
            }
        }
        match (
            self.pitch_circle_mm,
            self.count,
            self.spacing_x_mm.is_some() || self.spacing_y_mm.is_some(),
        ) {
            (Some(circle), Some(count), false) => {
                size("pitch_circle_mm", circle)?;
                if !(2..=MAX_HOLES).contains(&count) {
                    return Err(format!("count {count} must be from 2 to {MAX_HOLES}"));
                }
            }
            (None, None, true) => {
                for (name, spacing) in [
                    ("spacing_x_mm", self.spacing_x_mm),
                    ("spacing_y_mm", self.spacing_y_mm),
                ] {
                    if let Some(mm) = spacing {
                        size(name, mm)?;
                    }
                }
            }
            _ => {
                return Err(
                    "give pitch_circle_mm and count for holes on a circle, or spacing_x_mm and \
                     spacing_y_mm for a rectangle"
                        .into(),
                );
            }
        }
        match self.first_deg {
            Some(_) if self.pitch_circle_mm.is_none() => {
                Err("first_deg turns holes on a circle".into())
            }
            Some(deg) if !(deg.is_finite() && (-360.0..=360.0).contains(&deg)) => {
                Err(format!("first_deg {deg} must be from -360 to 360"))
            }
            _ => Ok(()),
        }
    }

    /// Where the holes sit on the mounting face. The sines and cosines of
    /// the quarter turns come out exact, so opposite holes mirror each
    /// other to the last digit. The others are rounded to a millionth of a
    /// millimetre, so every computer gives the same places (NF-09).
    fn places(&self) -> Vec<[f64; 2]> {
        if let (Some(circle), Some(count)) = (self.pitch_circle_mm, self.count) {
            let step = 360.0 / f64::from(count.max(1));
            return (0..count)
                .map(|i| {
                    let deg = self.first_deg.unwrap_or(0.0) + step * f64::from(i);
                    [cos(deg), cos(deg - 90.0)].map(|c| (circle / 2.0 * c * 1e6).round() / 1e6)
                })
                .collect();
        }
        // Counter-clockwise from the corner at -X, -Y.
        match (self.spacing_x_mm, self.spacing_y_mm) {
            (Some(x), Some(y)) => vec![
                [-x / 2.0, -y / 2.0],
                [x / 2.0, -y / 2.0],
                [x / 2.0, y / 2.0],
                [-x / 2.0, y / 2.0],
            ],
            (Some(x), None) => vec![[-x / 2.0, 0.0], [x / 2.0, 0.0]],
            (None, Some(y)) => vec![[0.0, -y / 2.0], [0.0, y / 2.0]],
            (None, None) => Vec::new(),
        }
    }
}

/// The cosine of an angle in degrees, exact at every quarter turn.
fn cos(deg: f64) -> f64 {
    let turned = deg.rem_euclid(360.0);
    if turned == 0.0 {
        1.0
    } else if turned == 90.0 || turned == 270.0 {
        0.0
    } else if turned == 180.0 {
        -1.0
    } else {
        turned.to_radians().cos()
    }
}

impl Electrical {
    fn check(&self) -> Result<(), String> {
        let values = [
            ("kv", self.kv),
            ("min_voltage_v", self.min_voltage_v),
            ("max_voltage_v", self.max_voltage_v),
            ("nominal_voltage_v", self.nominal_voltage_v),
            ("current_a", self.current_a),
            ("capacity_mah", self.capacity_mah),
            ("turn_deg", self.turn_deg),
        ];
        if values.iter().all(|(_, value)| value.is_none()) {
            return Err("electrical holds no value".into());
        }
        for (name, value) in values {
            if let Some(value) = value {
                positive(&format!("electrical.{name}"), value)?;
            }
        }
        if self.turn_deg.is_some_and(|deg| deg > 180.0) {
            return Err("electrical.turn_deg is more than half a turn each way".into());
        }
        if let (Some(min), Some(max)) = (self.min_voltage_v, self.max_voltage_v)
            && min > max
        {
            return Err(format!(
                "electrical.min_voltage_v {min} is larger than electrical.max_voltage_v {max}"
            ));
        }
        Ok(())
    }
}

/// A size in millimetres.
fn size(field: &str, value: f64) -> Result<(), String> {
    positive(field, value)?;
    if value > MAX_MM {
        return Err(format!("{field} {value} is more than {MAX_MM} mm"));
    }
    Ok(())
}

fn positive(field: &str, value: f64) -> Result<(), String> {
    if value.is_finite() && value > 0.0 {
        Ok(())
    } else {
        Err(format!("{field} {value} must be a number above zero"))
    }
}

/// One line of text that is not too long.
fn line(field: &str, text: &str, longest: usize) -> Result<(), String> {
    if text.chars().any(char::is_control) {
        return Err(format!("{field} must be one line"));
    }
    if text.chars().count() > longest {
        return Err(format!("{field} is longer than {longest} characters"));
    }
    Ok(())
}
