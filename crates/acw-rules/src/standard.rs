//! Standard parts (F-401): the nominal sizes of ISO metric screws and
//! nuts, heat-set inserts, ball bearings and shafts.
//!
//! The tables are TOML files in `data/standard/`, compiled into the app;
//! every size cites its sources. The generators build the parts from these
//! numbers, and the holes, seats and pockets that take a standard part
//! start from them too (F-503). They are the parts' own sizes: what a
//! printed fit adds comes from the fit table ([`crate::fit`]).
//!
//! A size goes by the name people use, such as `M3`, `M3x5.7`, `608` or,
//! for a shaft, its diameter `8`. Upper and lower case are the same. A
//! name the tables lack is [`Error::UnknownSize`], which lists the names
//! there are; it never becomes the nearest size.

mod check;
pub mod weight;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::source::{Source, titles};

/// The version of the table layout this crate reads.
pub const SCHEMA_VERSION: u32 = 1;

/// An ISO metric thread with coarse pitch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    /// The nominal diameter: 3 mm for M3.
    pub d_mm: f64,
    pub pitch_mm: f64,
    pub cite: Vec<String>,
}

/// How deep an external thread is on each side, as a share of its pitch:
/// 17/24 of the height of the triangle it is cut from (DIN 13-1, h3).
pub const THREAD_DEPTH: f64 = 0.613_43;

/// How far a printed part gives way on each side of what is pressed into it
/// or onto it, such as a bearing or a shaft, in mm: past 0.2 mm in all,
/// parts split (QIDI, "How to 3D Print Interlocking Parts and Assemblies",
/// <https://qidi3d.com/en-br/blogs/news/how-to-3d-print-interlocking-parts-and-assemblies>,
/// read 2026-12-23).
pub const PRESSED_MM: f64 = 0.1;

/// The heads a screw can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Head {
    /// A cylinder with a hexagon socket, ISO 4762.
    SocketHead,
    /// A low dome with a hexagon socket, ISO 7380-1.
    ButtonHead,
    /// A 90 degree cone with a hexagon socket, ISO 10642. It sinks flush
    /// into the part, and its length includes the head.
    Countersunk,
}

impl Head {
    /// The head's name in the tables and in tool inputs.
    pub fn name(self) -> &'static str {
        match self {
            Self::SocketHead => "socket_head",
            Self::ButtonHead => "button_head",
            Self::Countersunk => "countersunk",
        }
    }
}

/// The hexagon nuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NutStyle {
    /// The regular nut, ISO 4032.
    Hex,
    /// The thin nut, ISO 4035.
    Thin,
}

impl NutStyle {
    /// The style's name in the tables and in tool inputs.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hex => "hex",
            Self::Thin => "thin",
        }
    }
}

/// A screw head on one thread, with the lengths the screw is made in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScrewHead {
    /// The largest head. For a countersunk head, the theoretical diameter
    /// where its cone would end in a sharp edge.
    pub head_d_mm: f64,
    pub head_h_mm: f64,
    /// The socket's width across flats.
    pub hex_mm: f64,
    pub hex_depth_mm: f64,
    /// The lengths sold, shortest first. A countersunk screw's length
    /// includes its head; the others count from under the head.
    pub lengths_mm: Vec<f64>,
    pub cite: Vec<String>,
}

/// A hexagon nut on one thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nut {
    /// The width across flats.
    pub flats_mm: f64,
    pub height_mm: f64,
    pub cite: Vec<String>,
}

/// A heat-set insert.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Insert {
    /// The thread inside, such as `M3`.
    pub thread: String,
    /// Whether the thread's name alone stands for this insert.
    #[serde(default)]
    pub default: bool,
    pub length_mm: f64,
    /// Over the knurls.
    pub outer_d_mm: f64,
    /// The smooth end that goes in first.
    pub pilot_d_mm: f64,
    /// The hole the maker asks for, before the printer's hole shrink.
    pub hole_d_mm: f64,
    /// The least depth of that hole.
    pub hole_depth_mm: f64,
    /// The thinnest wall around that hole.
    pub wall_mm: f64,
    pub cite: Vec<String>,
}

/// A single-row deep groove ball bearing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bearing {
    pub bore_d_mm: f64,
    pub outer_d_mm: f64,
    pub width_mm: f64,
    /// The smallest chamfer of its edges.
    pub chamfer_mm: f64,
    /// The opening of a housing shoulder the bearing can sit against.
    /// None where the maker's page does not give both ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shoulder_mm: Option<Range>,
    /// Whether a source shows that the shielded and sealed versions have
    /// this size too, so that `608ZZ` and `608-2RS` are a `608`.
    #[serde(default)]
    pub capped_same_size: bool,
    pub cite: Vec<String>,
}

/// A hexagon key for the sockets of screws, ISO 2936.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Its width across flats, as the socket's.
    pub hex_mm: f64,
    /// The largest width across corners.
    pub across_mm: f64,
    /// The length of the long arm.
    pub arm_mm: f64,
    pub cite: Vec<String>,
}

/// The soldering iron that melts heat inserts in, with the tip for them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Iron {
    /// The room its tip needs across.
    pub d_mm: f64,
    /// The iron with its tip, without the cord.
    pub length_mm: f64,
    pub cite: Vec<String>,
}

/// A range of lengths, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScrewFile {
    schema_version: u32,
    threads: BTreeMap<String, Thread>,
    heads: BTreeMap<Head, Standard<ScrewHead>>,
    sources: BTreeMap<String, Source>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct NutFile {
    schema_version: u32,
    styles: BTreeMap<NutStyle, Standard<Nut>>,
    sources: BTreeMap<String, Source>,
}

/// The sizes one standard gives, by thread.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Standard<T> {
    standard: String,
    sizes: BTreeMap<String, T>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct InsertFile {
    schema_version: u32,
    maker: String,
    inserts: BTreeMap<String, Insert>,
    sources: BTreeMap<String, Source>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct BearingFile {
    schema_version: u32,
    bearings: BTreeMap<String, Bearing>,
    sources: BTreeMap<String, Source>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaftFile {
    schema_version: u32,
    shafts: Shafts,
    sources: BTreeMap<String, Source>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shafts {
    diameters_mm: Vec<f64>,
    cite: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolFile {
    schema_version: u32,
    keys: BTreeMap<String, Key>,
    iron: Iron,
    sources: BTreeMap<String, Source>,
}

/// Every standard part the app knows, and the tools they are put in with.
#[derive(Debug, Clone, PartialEq)]
pub struct StandardParts {
    screws: ScrewFile,
    nuts: NutFile,
    inserts: InsertFile,
    bearings: BearingFile,
    shafts: ShaftFile,
    tools: ToolFile,
    weights: weight::Weights,
}

/// A size and the name the tables give it: `M3x5.7` for a lookup of `M3`.
pub type Named<'a, T> = (&'a str, &'a T);

impl StandardParts {
    /// The threads, thinnest first, such as `M3`.
    pub fn threads(&self) -> Vec<Named<'_, Thread>> {
        by_size(&self.screws.threads, |t| t.d_mm)
    }

    /// The thread with this name.
    pub fn thread(&self, size: &str) -> Result<Named<'_, Thread>, Error> {
        find(&self.screws.threads, size)
            .ok_or_else(|| unknown("thread", size, names(&self.threads())))
    }

    /// How deep, on each side, the thread of a screw with this nominal
    /// diameter cuts into a printed part (mm). None for a diameter the
    /// tables do not have.
    pub fn thread_depth_mm(&self, d_mm: f64) -> Option<f64> {
        self.screws
            .threads
            .values()
            .find(|thread| same(thread.d_mm, d_mm))
            .map(|thread| THREAD_DEPTH * thread.pitch_mm)
    }

    /// How deep, on each side, a heat insert of these sizes melts into a
    /// printed part (mm): its knurls stand out that far over the smooth end
    /// that goes in first. None for sizes the tables do not have.
    pub fn melted_mm(&self, d_mm: f64, outer_d_mm: f64, length_mm: f64) -> Option<f64> {
        self.inserts()
            .into_iter()
            .map(|(_, insert)| insert)
            .find(|insert| {
                self.thread(&insert.thread)
                    .is_ok_and(|(_, thread)| same(thread.d_mm, d_mm))
                    && same(insert.outer_d_mm, outer_d_mm)
                    && same(insert.length_mm, length_mm)
            })
            .map(|insert| (insert.outer_d_mm - insert.pilot_d_mm) / 2.0)
    }

    /// The threads a screw with this head is made in, thinnest first.
    pub fn screws(&self, head: Head) -> Vec<Named<'_, ScrewHead>> {
        self.screws
            .heads
            .get(&head)
            .map(|h| by_size(&h.sizes, |s| s.head_d_mm))
            .unwrap_or_default()
    }

    /// The head of a screw with this thread. Not every head comes in every
    /// thread: ISO 7380-1 starts at M3.
    pub fn screw(&self, head: Head, size: &str) -> Result<Named<'_, ScrewHead>, Error> {
        self.screws
            .heads
            .get(&head)
            .and_then(|h| find(&h.sizes, size))
            .ok_or_else(|| {
                let kind = format!("{} screw", head.name());
                unknown(&kind, size, names(&self.screws(head)))
            })
    }

    /// The standard a head follows, such as `ISO 4762`.
    pub fn screw_standard(&self, head: Head) -> Option<&str> {
        self.screws.heads.get(&head).map(|h| h.standard.as_str())
    }

    /// The threads a nut of this style is made in, thinnest first.
    pub fn nuts(&self, style: NutStyle) -> Vec<Named<'_, Nut>> {
        self.nuts
            .styles
            .get(&style)
            .map(|s| by_size(&s.sizes, |n| n.flats_mm))
            .unwrap_or_default()
    }

    /// The nut of this style with this thread.
    pub fn nut(&self, style: NutStyle, size: &str) -> Result<Named<'_, Nut>, Error> {
        self.nuts
            .styles
            .get(&style)
            .and_then(|s| find(&s.sizes, size))
            .ok_or_else(|| {
                let kind = format!("{} nut", style.name());
                unknown(&kind, size, names(&self.nuts(style)))
            })
    }

    /// The standard a nut style follows, such as `ISO 4032`.
    pub fn nut_standard(&self, style: NutStyle) -> Option<&str> {
        self.nuts.styles.get(&style).map(|s| s.standard.as_str())
    }

    /// Who makes the heat-set inserts in the table.
    pub fn insert_maker(&self) -> &str {
        &self.inserts.maker
    }

    /// The heat-set inserts, thinnest first and short before long.
    pub fn inserts(&self) -> Vec<Named<'_, Insert>> {
        // The checks refuse an insert whose thread is not in the table.
        let d_mm = |i: &Insert| self.screws.threads.get(&i.thread).map_or(0.0, |t| t.d_mm);
        by_size(&self.inserts.inserts, |i| d_mm(i) * 1000.0 + i.length_mm)
    }

    /// The insert with this name, such as `M3x5.7`, or the one its thread
    /// alone stands for, such as `M3`.
    pub fn insert(&self, size: &str) -> Result<Named<'_, Insert>, Error> {
        let inserts = &self.inserts.inserts;
        find(inserts, size)
            .or_else(|| {
                inserts
                    .iter()
                    .find(|(_, i)| i.default && same_name(&i.thread, size))
                    .map(|(name, i)| (name.as_str(), i))
            })
            .ok_or_else(|| unknown("heat insert", size, names(&self.inserts())))
    }

    /// Where a thread's sizes were published, by title.
    pub fn thread_sources(&self, thread: &Thread) -> Vec<String> {
        titles(&self.screws.sources, &thread.cite)
    }

    /// Where a nut's sizes were published, by title.
    pub fn nut_sources(&self, nut: &Nut) -> Vec<String> {
        titles(&self.nuts.sources, &nut.cite)
    }

    /// Where an insert's sizes were published, by title.
    pub fn insert_sources(&self, insert: &Insert) -> Vec<String> {
        titles(&self.inserts.sources, &insert.cite)
    }

    /// Where a bearing's sizes were published, by title.
    pub fn bearing_sources(&self, bearing: &Bearing) -> Vec<String> {
        titles(&self.bearings.sources, &bearing.cite)
    }

    /// The bearings, smallest bore first.
    pub fn bearings(&self) -> Vec<Named<'_, Bearing>> {
        by_size(&self.bearings.bearings, |b| {
            b.bore_d_mm * 1000.0 + b.outer_d_mm
        })
    }

    /// The bearing with this number. A shielded or sealed bearing, such as
    /// `608ZZ` or `608-2RS`, is the open one where a source shows that the
    /// sizes agree, and unknown where none does. `ZZ` and `2Z` both say
    /// shielded, so `688-2Z` is the `688ZZ`.
    pub fn bearing(&self, size: &str) -> Result<Named<'_, Bearing>, Error> {
        let bearings = &self.bearings.bearings;
        find(bearings, size)
            .or_else(|| {
                let (open, shielded) = open_number(size)?;
                find(bearings, open)
                    .filter(|(_, b)| b.capped_same_size)
                    .or_else(|| find(bearings, &format!("{open}ZZ")).filter(|_| shielded))
            })
            .ok_or_else(|| unknown("bearing", size, names(&self.bearings())))
    }

    /// The diameters shafts come in, thinnest first.
    pub fn shafts(&self) -> &[f64] {
        &self.shafts.shafts.diameters_mm
    }

    /// The diameter of the shaft with this size, such as `8`.
    pub fn shaft(&self, size: &str) -> Result<f64, Error> {
        let diameters = self.shafts();
        size.trim()
            .parse::<f64>()
            .ok()
            .and_then(|d| diameters.iter().copied().find(|have| *have == d))
            .ok_or_else(|| {
                let known: Vec<String> = diameters.iter().map(f64::to_string).collect();
                unknown("shaft", size, known.join(", "))
            })
    }
}

/// The hand tools (F-112).
impl StandardParts {
    /// The key for a socket this wide across flats (mm). None for a size the
    /// tables do not have.
    pub fn key(&self, hex_mm: f64) -> Option<&Key> {
        self.tools.keys.values().find(|k| same(k.hex_mm, hex_mm))
    }

    /// The iron a heat insert is melted in with.
    pub fn iron(&self) -> &Iron {
        &self.tools.iron
    }
}

/// Every standard part that ships with the app, read and checked once
/// (F-401). The files are part of the app, and the tests read each one, so
/// an error here means a broken build.
pub fn builtin() -> Result<&'static StandardParts, Error> {
    static PARTS: OnceLock<Result<StandardParts, Error>> = OnceLock::new();
    PARTS
        .get_or_init(|| {
            StandardParts::parse(Texts {
                screws: include_str!("../data/standard/screws.toml"),
                nuts: include_str!("../data/standard/nuts.toml"),
                inserts: include_str!("../data/standard/inserts.toml"),
                bearings: include_str!("../data/standard/bearings.toml"),
                shafts: include_str!("../data/standard/shafts.toml"),
                tools: include_str!("../data/standard/tools.toml"),
                weights: include_str!("../data/standard/weights.toml"),
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// The text of each table.
#[derive(Clone, Copy)]
struct Texts<'a> {
    screws: &'a str,
    nuts: &'a str,
    inserts: &'a str,
    bearings: &'a str,
    shafts: &'a str,
    tools: &'a str,
    weights: &'a str,
}

/// The endings a shielded or sealed bearing's number has, and whether they
/// say shielded. An ending comes before the shorter one it ends in.
const CAPPED: [(&str, bool); 7] = [
    ("-2RS1", false),
    ("-2RSH", false),
    ("-2RS", false),
    ("2RS", false),
    ("-2Z", true),
    ("2Z", true),
    ("ZZ", true),
];

/// The open bearing's number in a shielded or sealed one's, such as `608`
/// in `608ZZ` and `608-2RS`, and whether it is shielded.
fn open_number(size: &str) -> Option<(&str, bool)> {
    let size = size.trim();
    CAPPED.iter().find_map(|(end, shielded)| {
        let at = size.len().checked_sub(end.len())?;
        let (open, rest) = size.split_at_checked(at)?;
        (!open.is_empty() && rest.eq_ignore_ascii_case(end)).then_some((open, *shielded))
    })
}

/// Whether two nominal sizes are one: they come from the same tables, but
/// through JSON.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b.trim())
}

fn find<'a, T>(table: &'a BTreeMap<String, T>, size: &str) -> Option<Named<'a, T>> {
    table
        .iter()
        .find(|(name, _)| same_name(name, size))
        .map(|(name, row)| (name.as_str(), row))
}

/// A table's rows by a measure of their size, then by name.
fn by_size<T>(table: &BTreeMap<String, T>, size: impl Fn(&T) -> f64) -> Vec<Named<'_, T>> {
    let mut rows: Vec<Named<'_, T>> = table.iter().map(|(n, row)| (n.as_str(), row)).collect();
    rows.sort_by(|a, b| size(a.1).total_cmp(&size(b.1)));
    rows
}

fn names<T>(rows: &[Named<'_, T>]) -> String {
    let names: Vec<&str> = rows.iter().map(|(name, _)| *name).collect();
    names.join(", ")
}

fn unknown(kind: &str, size: &str, known: String) -> Error {
    Error::UnknownSize {
        kind: kind.to_string(),
        size: size.to_string(),
        known,
    }
}

#[cfg(test)]
mod tests;
