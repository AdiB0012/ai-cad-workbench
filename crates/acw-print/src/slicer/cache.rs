//! The binary file OrcaSlicer keeps a vendor's presets in (F-500).
//!
//! From version 2.5 OrcaSlicer ships its own presets only as such files,
//! one `<Vendor>.opc` per vendor, in place of a folder of JSON files. The
//! layout below was read from the source of OrcaSlicer 2.5.4
//! (`PresetCacheFormat.cpp`) and holds for every 2.5 release: layout
//! version 2. A file of another version is refused by its number, so a
//! later OrcaSlicer gives a clear message and never wrong values.
//!
//! The header has 20 bytes: a mark, the layout version, the body's length
//! and its CRC-32. The body starts with the version again and the vendor,
//! then a dictionary of setting names with the type of each one's value,
//! and the words that settings with a fixed choice use. The vendor's
//! printer models follow, then three lists of presets: process, filament
//! and printer. All numbers are little-endian; a text or a list starts
//! with its length in 64 bits.
//!
//! The import reads the printers ([`read`]). Slicing on the command line
//! needs all three lists with every value, and what Bambu Lab calls the
//! printer's model and the filament ([`read_all`], F-510, F-807).
//!
//! The file is outside data: every length is checked against the bytes
//! that are left before anything is read.

use std::sync::Arc;

use serde_json::Value;

use super::convert::{Point, Raw, Settings};
use super::presets::{Bundle, Preset};

/// `ORCZ`, read as a little-endian number.
const MARK: u32 = 0x4F52_435A;
/// The layout version this reader knows.
const VERSION: u32 = 2;
/// Set in a value's type when it is a list.
const LIST: u16 = 0x4000;

/// A vendor's printers, and the version of its profile the file was made
/// from.
pub(super) struct Cache {
    pub bundle: Bundle,
    pub version: String,
}

/// Reads the printers of the file of the vendor `id`. The error says why
/// the file does not read.
pub(super) fn read(id: &str, bytes: &[u8]) -> Result<Cache, String> {
    let held = read_all(bytes)?;
    let printers = held.printers.into_iter().map(Held::printer).collect();
    Ok(Cache {
        bundle: Bundle::new(id.to_string(), held.vendor, printers),
        version: held.version,
    })
}

/// Everything a vendor's file holds.
pub(crate) struct Presets {
    /// The vendor's name.
    pub vendor: String,
    /// The version of its profile the file was made from.
    pub version: String,
    /// The vendor's printer models, each with its [`MODEL_ID`] alone.
    pub models: Vec<Held>,
    pub processes: Vec<Held>,
    pub filaments: Vec<Held>,
    pub printers: Vec<Held>,
}

/// Reads every preset of a vendor's file. The error says why it does not
/// read.
pub(crate) fn read_all(bytes: &[u8]) -> Result<Presets, String> {
    let mut header = Reader { rest: bytes };
    if header.u32()? != MARK {
        return Err("it is not an OrcaSlicer preset file".into());
    }
    let version = header.u32()?;
    if version != VERSION {
        return Err(format!(
            "it has layout version {version}, and the app reads version {VERSION}"
        ));
    }
    let length = header.u64()?;
    let sum = header.u32()?;
    let body = header.rest;
    if length != body.len() as u64 || crc32fast::hash(body) != sum {
        return Err("it is damaged: its length or its checksum is wrong".into());
    }

    let mut r = Reader { rest: body };
    r.u32()?;
    let vendor_id = r.text()?;
    let version = r.text()?;
    let names = r.texts()?;
    let types: Vec<u16> = r.list(2, Reader::u16)?;
    if names.len() != types.len() {
        return Err("its setting names and types do not match".into());
    }
    let keys: Vec<(Arc<str>, u16)> = names.into_iter().map(Into::into).zip(types).collect();
    let choices = r.texts()?;

    let mut vendor = vendor_id;
    let mut models = Vec::new();
    for _ in 0..r.count(8)? {
        // Its id again, then its name.
        r.text()?;
        vendor = r.text()?;
        r.skip_texts(4)?;
        for _ in 0..r.count(8)? {
            models.push(r.model()?);
        }
        // Its default filaments and resins.
        r.texts()?;
        r.texts()?;
    }

    let mut presets = || {
        let count = r.u32()?;
        let mut presets = Vec::new();
        for _ in 0..count {
            presets.push(r.preset(&keys, &choices)?);
        }
        Ok::<_, String>(presets)
    };
    Ok(Presets {
        vendor,
        version,
        models,
        processes: presets()?,
        filaments: presets()?,
        printers: presets()?,
    })
}

/// One preset as the file holds it.
pub(crate) struct Held {
    pub name: String,
    pub renamed_from: Vec<String>,
    /// The presets it builds on, in the order they apply.
    pub parents: Vec<String>,
    /// Whether the slicer offers it.
    pub selectable: bool,
    /// Its own settings, by name.
    pub settings: Vec<(Arc<str>, Stored)>,
}

impl Held {
    /// The preset as the import reads it.
    fn printer(self) -> Preset {
        let mut settings = Settings::default();
        let mut wrong = None;
        for (key, value) in self.settings {
            if let Some(value) = value.raw()
                && let Err(detail) = settings.set(&key, value)
            {
                wrong = Some(detail);
            }
        }
        Preset {
            name: self.name,
            renamed_from: self.renamed_from,
            parents: self.parents,
            selectable: self.selectable,
            settings,
            wrong,
        }
    }
}

/// A setting's value as the file holds it. A list has the same items as a
/// single value, which has one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stored {
    items: Items,
    list: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Items {
    Numbers(Vec<f64>),
    Whole(Vec<i32>),
    Texts(Vec<String>),
    Percents(Vec<f64>),
    /// Each with whether it is a percentage.
    NumbersOrPercents(Vec<(f64, bool)>),
    Points(Vec<Point>),
    Point3D([f64; 3]),
    Switches(Vec<u8>),
    /// A word, or the number of a value without one.
    Choices(Vec<Result<String, i32>>),
    Groups(Vec<Vec<Point>>),
    WholeGroups(Vec<Vec<i32>>),
}

/// The text the slicers write for "not set here".
const NIL: &str = "nil";

/// The settings that say what Bambu Lab's cloud and printers call a printer
/// model and a filament.
pub(crate) const MODEL_ID: &str = "model_id";
pub(crate) const FILAMENT_ID: &str = "filament_id";

impl Stored {
    fn text(text: String) -> Self {
        Self {
            items: Items::Texts(vec![text]),
            list: false,
        }
    }

    /// The value as the import reads it, or None for a type no printer
    /// setting it reads has.
    fn raw(self) -> Option<Raw> {
        Some(match self.items {
            Items::Numbers(list) | Items::Percents(list) => Raw::Numbers(list),
            Items::Whole(list) => Raw::Numbers(list.into_iter().map(f64::from).collect()),
            Items::Texts(list) => Raw::Text(list),
            Items::Points(list) => Raw::Points(list),
            Items::Groups(list) => Raw::Groups(list),
            Items::Choices(list) => {
                Raw::Text(list.into_iter().map(Result::unwrap_or_default).collect())
            }
            Items::NumbersOrPercents(_)
            | Items::Point3D(_)
            | Items::Switches(_)
            | Items::WholeGroups(_) => return None,
        })
    }

    /// The value as the slicer's JSON files write it: a text, or a list of
    /// texts.
    pub(crate) fn json(&self) -> Value {
        let number = |v: f64| {
            if v.is_nan() {
                NIL.to_string()
            } else {
                v.to_string()
            }
        };
        let percent = |v: f64| {
            if v.is_nan() {
                NIL.to_string()
            } else {
                format!("{v}%")
            }
        };
        let whole = |v: i32| {
            if v == i32::MAX {
                NIL.to_string()
            } else {
                v.to_string()
            }
        };
        let point = |[x, y]: Point| format!("{x}x{y}");
        let joined = |texts: Vec<String>| texts.join(",");
        let texts: Vec<String> = match &self.items {
            Items::Numbers(list) => list.iter().copied().map(number).collect(),
            Items::Whole(list) => list.iter().copied().map(whole).collect(),
            Items::Texts(list) => list.clone(),
            Items::Percents(list) => list.iter().copied().map(percent).collect(),
            Items::NumbersOrPercents(list) => list
                .iter()
                .map(|&(v, share)| if share { percent(v) } else { number(v) })
                .collect(),
            Items::Points(list) => list.iter().copied().map(point).collect(),
            Items::Point3D(xyz) => vec![joined(xyz.iter().copied().map(number).collect())],
            Items::Switches(list) => list
                .iter()
                .map(|v| match v {
                    0 => "0".to_string(),
                    1 => "1".to_string(),
                    _ => NIL.to_string(),
                })
                .collect(),
            Items::Choices(list) => list
                .iter()
                .map(|v| v.clone().unwrap_or_else(whole))
                .collect(),
            Items::Groups(list) => list
                .iter()
                .map(|group| joined(group.iter().copied().map(point).collect()))
                .collect(),
            Items::WholeGroups(list) => list
                .iter()
                .map(|group| joined(group.iter().copied().map(whole).collect()))
                .collect(),
        };
        if self.list {
            texts.into()
        } else {
            texts.into_iter().next().unwrap_or_default().into()
        }
    }
}

/// Reads values from the front of the bytes that are left.
struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, bytes: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self.rest.split_at_checked(bytes).ok_or_else(cut_short)?;
        self.rest = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let (taken, rest) = self.rest.split_first_chunk().ok_or_else(cut_short)?;
        self.rest = rest;
        Ok(*taken)
    }

    fn u8(&mut self) -> Result<u8, String> {
        self.array().map(u8::from_le_bytes)
    }

    fn u16(&mut self) -> Result<u16, String> {
        self.array().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Result<u32, String> {
        self.array().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Result<u64, String> {
        self.array().map(u64::from_le_bytes)
    }

    fn i32(&mut self) -> Result<i32, String> {
        self.array().map(i32::from_le_bytes)
    }

    fn f64(&mut self) -> Result<f64, String> {
        self.array().map(f64::from_le_bytes)
    }

    fn point(&mut self) -> Result<Point, String> {
        Ok([self.f64()?, self.f64()?])
    }

    /// A list's length, when its items take at least `bytes` each: more
    /// than fit in the file means it is damaged.
    fn count(&mut self, bytes: usize) -> Result<usize, String> {
        usize::try_from(self.u64()?)
            .ok()
            .filter(|count| *count <= self.rest.len() / bytes)
            .ok_or_else(cut_short)
    }

    /// A list whose items take at least `bytes` each.
    fn list<T>(
        &mut self,
        bytes: usize,
        read: impl Fn(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        (0..self.count(bytes)?).map(|_| read(self)).collect()
    }

    fn text(&mut self) -> Result<String, String> {
        let length = self.count(1)?;
        Ok(String::from_utf8_lossy(self.take(length)?).into_owned())
    }

    fn texts(&mut self) -> Result<Vec<String>, String> {
        self.list(8, Self::text)
    }

    fn skip_texts(&mut self, count: usize) -> Result<(), String> {
        for _ in 0..count {
            let length = self.count(1)?;
            self.take(length)?;
        }
        Ok(())
    }

    /// One of the vendor's printer models, of which only its name and its
    /// id are kept: the presets name theirs themselves.
    fn model(&mut self) -> Result<Held, String> {
        // Its number in the vendor's list.
        self.skip_texts(1)?;
        let name = self.text()?;
        let id = self.text()?;
        // The technology and the family.
        self.u8()?;
        self.skip_texts(1)?;
        // Its variants, default materials and the plates it does not take.
        for _ in 0..3 {
            let count = self.count(8)?;
            self.skip_texts(count)?;
        }
        // Pictures, models and addresses.
        self.skip_texts(9)?;
        Ok(Held {
            name,
            renamed_from: Vec::new(),
            parents: Vec::new(),
            selectable: true,
            settings: vec![(MODEL_ID.into(), Stored::text(id))],
        })
    }

    fn preset(&mut self, keys: &[(Arc<str>, u16)], choices: &[String]) -> Result<Held, String> {
        let name = self.text()?;
        // Its path in the JSON folder.
        self.skip_texts(1)?;
        let mut settings = Vec::new();
        for _ in 0..self.u32()? {
            let key = usize::from(self.u16()?);
            let (key, kind) = keys.get(key).ok_or("it has a setting without a name")?;
            settings.push((Arc::clone(key), self.value(*kind, choices)?));
        }
        let inherits = self.text()?;
        let includes = self.texts()?;
        // Its description.
        self.skip_texts(1)?;
        let instantiation = self.text()?;
        // Its setting id, then the filament's.
        self.skip_texts(1)?;
        let filament_id = self.text()?;
        if !filament_id.is_empty() {
            settings.push((FILAMENT_ID.into(), Stored::text(filament_id)));
        }
        let renamed_from = self.texts()?;
        Ok(Held {
            name,
            renamed_from,
            parents: std::iter::once(inherits)
                .filter(|parent| !parent.is_empty())
                .chain(includes)
                .collect(),
            selectable: instantiation == "true",
            settings,
        })
    }

    /// A setting's value. Every type is read to its end, since the next
    /// value starts there.
    fn value(&mut self, kind: u16, choices: &[String]) -> Result<Stored, String> {
        const NUMBER: u16 = 1;
        const WHOLE: u16 = 2;
        const TEXT: u16 = 3;
        const PERCENT: u16 = 4;
        const NUMBER_OR_PERCENT: u16 = 5;
        const POINT: u16 = 6;
        const POINT_3D: u16 = 7;
        const SWITCH: u16 = 8;
        const CHOICE: u16 = 9;
        const POINT_GROUPS: u16 = 10;
        const WHOLE_GROUPS: u16 = 11;
        const LIST_OF_GROUPS: u16 = LIST | POINT_GROUPS;
        const LIST_OF_WHOLE_GROUPS: u16 = LIST | WHOLE_GROUPS;

        // One value is read as a list of one.
        let list = kind & LIST != 0;
        let items = match kind {
            LIST_OF_GROUPS => Items::Groups(self.list(8, |r| r.list(16, Self::point))?),
            LIST_OF_WHOLE_GROUPS => Items::WholeGroups(self.list(8, |r| r.list(4, Self::i32))?),
            _ => match kind & !LIST {
                NUMBER => Items::Numbers(self.values(list, 8, Self::f64)?),
                PERCENT => Items::Percents(self.values(list, 8, Self::f64)?),
                WHOLE => Items::Whole(self.values(list, 4, Self::i32)?),
                TEXT => Items::Texts(self.values(list, 8, Self::text)?),
                NUMBER_OR_PERCENT => Items::NumbersOrPercents(
                    self.values(list, 9, |r| Ok((r.f64()?, r.u8()? != 0)))?,
                ),
                POINT => Items::Points(self.values(list, 16, Self::point)?),
                POINT_3D if !list => Items::Point3D([self.f64()?, self.f64()?, self.f64()?]),
                SWITCH => Items::Switches(self.values(list, 1, Self::u8)?),
                CHOICE => Items::Choices(self.choice(choices)?),
                other => return Err(format!("it has a value of the unknown type {other}")),
            },
        };
        Ok(Stored { items, list })
    }

    /// One value, or a list of them that take at least `bytes` each.
    fn values<T>(
        &mut self,
        list: bool,
        bytes: usize,
        read: impl Fn(&mut Self) -> Result<T, String>,
    ) -> Result<Vec<T>, String> {
        if list {
            self.list(bytes, read)
        } else {
            Ok(vec![read(self)?])
        }
    }

    /// Words of a setting with a fixed choice. The number 0 stands for a
    /// value without a word, whose own number follows.
    fn choice(&mut self, choices: &[String]) -> Result<Vec<Result<String, i32>>, String> {
        (0..self.u32()?)
            .map(|_| match self.u16()? {
                0 => self.i32().map(Err),
                word => choices
                    .get(usize::from(word))
                    .cloned()
                    .map(Ok)
                    .ok_or_else(|| "it has a choice without a word".to_string()),
            })
            .collect()
    }
}

fn cut_short() -> String {
    "it ends too early, or a length in it is wrong".into()
}

/// Writes such a file, for the tests here and in [`super::orca`].
#[cfg(test)]
pub(super) mod test_file {
    use super::*;

    /// A value as the file holds it, with its type.
    #[derive(Clone)]
    pub enum Value {
        Number(f64),
        Numbers(Vec<f64>),
        Points(Vec<Point>),
        Groups(Vec<Vec<Point>>),
        Texts(Vec<&'static str>),
        Text(&'static str),
        Choices(Vec<&'static str>),
        Whole(Vec<i32>),
        Switches(Vec<u8>),
        /// Any other type, with its bytes.
        Bytes(u16, Vec<u8>),
    }

    #[derive(Clone, Default)]
    pub struct Printer {
        pub name: &'static str,
        pub inherits: &'static str,
        pub includes: Vec<&'static str>,
        pub renamed_from: Vec<&'static str>,
        pub selectable: bool,
        pub values: Vec<(&'static str, Value)>,
        /// What a filament is called.
        pub filament_id: &'static str,
    }

    fn count(out: &mut Vec<u8>, n: usize) {
        out.extend((n as u64).to_le_bytes());
    }

    fn text(out: &mut Vec<u8>, t: &str) {
        count(out, t.len());
        out.extend(t.as_bytes());
    }

    fn texts(out: &mut Vec<u8>, list: &[&str]) {
        count(out, list.len());
        list.iter().for_each(|t| text(out, t));
    }

    fn points(out: &mut Vec<u8>, list: &[Point]) {
        count(out, list.len());
        list.iter()
            .flatten()
            .for_each(|v| out.extend(v.to_le_bytes()));
    }

    /// The type of the value, and its bytes.
    fn value(value: &Value, choices: &[&str]) -> (u16, Vec<u8>) {
        let mut out = Vec::new();
        let kind = match value {
            Value::Number(v) => {
                out.extend(v.to_le_bytes());
                1
            }
            Value::Numbers(list) => {
                count(&mut out, list.len());
                list.iter().for_each(|v| out.extend(v.to_le_bytes()));
                LIST | 1
            }
            Value::Points(list) => {
                points(&mut out, list);
                LIST | 6
            }
            Value::Groups(list) => {
                count(&mut out, list.len());
                list.iter().for_each(|g| points(&mut out, g));
                LIST | 10
            }
            Value::Text(t) => {
                text(&mut out, t);
                3
            }
            Value::Texts(list) => {
                texts(&mut out, list);
                LIST | 3
            }
            Value::Choices(list) => {
                out.extend((list.len() as u32).to_le_bytes());
                for word in list {
                    let i = choices.iter().position(|c| c == word).unwrap();
                    out.extend((i as u16).to_le_bytes());
                    if i == 0 {
                        out.extend(i32::MAX.to_le_bytes());
                    }
                }
                LIST | 9
            }
            Value::Whole(list) => {
                count(&mut out, list.len());
                list.iter().for_each(|v| out.extend(v.to_le_bytes()));
                LIST | 2
            }
            Value::Switches(list) => {
                count(&mut out, list.len());
                out.extend(list);
                LIST | 8
            }
            Value::Bytes(kind, bytes) => {
                out.extend(bytes);
                *kind
            }
        };
        (kind, out)
    }

    /// The bytes after the header, for a vendor with one model.
    pub fn body(vendor: &str, version: &str, printers: &[Printer]) -> Vec<u8> {
        // The first word stands for a value without one.
        let choices = ["", "FFF", "SLA", "stainless_steel", "hardened_steel"];
        let mut keys: Vec<(&str, u16)> = Vec::new();
        for (key, v) in printers.iter().flat_map(|p| &p.values) {
            let entry = (*key, value(v, &choices).0);
            if !keys.contains(&entry) {
                keys.push(entry);
            }
        }

        let mut out = VERSION.to_le_bytes().to_vec();
        text(&mut out, "id");
        text(&mut out, version);
        texts(&mut out, &keys.iter().map(|k| k.0).collect::<Vec<_>>());
        count(&mut out, keys.len());
        keys.iter().for_each(|k| out.extend(k.1.to_le_bytes()));
        texts(&mut out, &choices);
        count(&mut out, 1);
        for t in ["id", vendor, "id", version, "https://u", "https://c"] {
            text(&mut out, t);
        }
        count(&mut out, 1);
        ["m", "Model", "M1"].iter().for_each(|t| text(&mut out, t));
        out.push(0);
        text(&mut out, "family");
        texts(&mut out, &["0.4", "0.6"]);
        texts(&mut out, &["PLA"]);
        texts(&mut out, &[]);
        (0..9).for_each(|_| text(&mut out, "cover.png"));
        texts(&mut out, &["PLA"]);
        texts(&mut out, &[]);

        let preset = |out: &mut Vec<u8>, p: &Printer| {
            text(out, p.name);
            text(out, "machine/x.json");
            out.extend((p.values.len() as u32).to_le_bytes());
            for (key, v) in &p.values {
                let (kind, bytes) = value(v, &choices);
                let i = keys.iter().position(|k| *k == (*key, kind)).unwrap();
                out.extend((i as u16).to_le_bytes());
                out.extend(bytes);
            }
            text(out, p.inherits);
            texts(out, &p.includes);
            text(out, "description");
            text(out, if p.selectable { "true" } else { "false" });
            text(out, "GM001");
            text(out, p.filament_id);
            texts(out, &p.renamed_from);
        };
        // A process and a filament preset, which are read past.
        for (name, filament_id) in [("0.20mm", ""), ("PLA", "GF01")] {
            out.extend(1_u32.to_le_bytes());
            let other = Printer {
                name,
                filament_id,
                ..Printer::default()
            };
            preset(&mut out, &other);
        }
        out.extend((printers.len() as u32).to_le_bytes());
        printers.iter().for_each(|p| preset(&mut out, p));
        // How many errors the slicer met making the file.
        count(&mut out, 0);
        out
    }

    /// A whole file around `body`.
    pub fn file(body: &[u8]) -> Vec<u8> {
        let mut out = MARK.to_le_bytes().to_vec();
        out.extend(VERSION.to_le_bytes());
        count(&mut out, body.len());
        out.extend(crc32fast::hash(body).to_le_bytes());
        out.extend(body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::test_file::{Printer, Value, body, file};
    use super::*;

    fn printers() -> Vec<Printer> {
        let common = Printer {
            name: "common",
            values: vec![
                ("printer_technology", Value::Choices(vec!["FFF"])),
                ("printable_height", Value::Number(250.0)),
                ("min_layer_height", Value::Numbers(vec![0.08])),
                ("silent_mode", Value::Switches(vec![0, 1, 1])),
                ("machine_max_speed", Value::Bytes(5, vec![0; 9])),
                (
                    "speeds",
                    Value::Bytes(LIST | 5, {
                        let mut list = 2_u64.to_le_bytes().to_vec();
                        list.extend([0; 18]);
                        list
                    }),
                ),
                ("offset", Value::Bytes(7, vec![0; 24])),
                (
                    "dataset",
                    Value::Bytes(LIST | 11, {
                        let mut list = 1_u64.to_le_bytes().to_vec();
                        list.extend(1_u64.to_le_bytes());
                        list.extend([0; 4]);
                        list
                    }),
                ),
            ],
            ..Printer::default()
        };
        let model = Printer {
            name: "Model 0.4 nozzle",
            inherits: "common",
            includes: vec!["gcode"],
            renamed_from: vec!["Old 0.4 nozzle"],
            selectable: true,
            values: vec![
                ("printer_model", Value::Text("Model")),
                (
                    "printable_area",
                    Value::Points(vec![[0.0, 0.0], [220.0, 0.0], [220.0, 200.0], [0.0, 200.0]]),
                ),
                (
                    "extruder_printable_area",
                    Value::Groups(vec![vec![[0.0, 0.0], [9.0, 9.0]], vec![]]),
                ),
                ("nozzle_diameter", Value::Numbers(vec![0.4, f64::NAN])),
                ("nozzle_type", Value::Choices(vec!["hardened_steel", ""])),
                ("printer_extruder_id", Value::Whole(vec![1, 2])),
                ("notes", Value::Texts(vec!["a", "b"])),
            ],
            filament_id: "",
        };
        vec![common, model]
    }

    #[test]
    fn reads_the_printers_past_everything_else() {
        let cache = read("Acme", &file(&body("Acme Inc", "02.01", &printers()))).unwrap();
        assert_eq!(cache.version, "02.01");
        assert_eq!(cache.bundle.id, "Acme");
        assert_eq!(cache.bundle.vendor, "Acme Inc");
        let [common, model] = cache.bundle.presets() else {
            panic!("two printers");
        };
        let settings = &common.settings;
        assert!(!common.selectable);
        assert!(common.parents.is_empty());
        assert_eq!(settings.technology.as_deref(), Some("FFF"));
        assert_eq!(settings.height, Some(250.0));
        assert_eq!(settings.min_layers, Some(vec![0.08]));

        let settings = &model.settings;
        assert!(model.selectable);
        assert_eq!(model.parents, ["common", "gcode"]);
        assert_eq!(model.renamed_from, ["Old 0.4 nozzle"]);
        assert_eq!(settings.model.as_deref(), Some("Model"));
        assert_eq!(settings.bed.as_ref().unwrap()[2], [220.0, 200.0]);
        assert_eq!(settings.extruder_beds.as_ref().unwrap().len(), 2);
        assert_eq!(settings.nozzles, Some(vec![0.4, 0.0]), "nil is 0");
        assert_eq!(
            settings.nozzle_types,
            Some(vec!["hardened_steel".into(), String::new()])
        );
        assert_eq!(settings.variant_extruders, Some(vec![1.0, 2.0]));
    }

    /// What Bambu Connect goes by (F-807).
    #[test]
    fn reads_what_a_model_and_a_filament_are_called() {
        let all = read_all(&file(&body("Acme Inc", "1", &printers()))).unwrap();
        let [model] = &all.models[..] else {
            panic!("one model");
        };
        assert_eq!(model.name, "Model");
        let id = |held: &Held, key: &str| {
            let found = held.settings.iter().find(|(name, _)| &**name == key)?;
            Some(found.1.json())
        };
        assert_eq!(id(model, MODEL_ID), Some("M1".into()));
        assert_eq!(id(&all.filaments[0], FILAMENT_ID), Some("GF01".into()));
        assert_eq!(id(&all.processes[0], FILAMENT_ID), None);
    }

    #[test]
    fn a_value_that_makes_no_sense_stays_with_its_preset() {
        let mut list = printers();
        list[1].values = vec![("nozzle_diameter", Value::Text("wide"))];
        let cache = read("Acme", &file(&body("Acme", "1", &list))).unwrap();
        let presets = cache.bundle.presets();
        assert_eq!(presets[0].wrong, None);
        assert!(presets[1].wrong.as_ref().unwrap().contains("wide"));
    }

    fn error(bytes: &[u8]) -> String {
        read("Acme", bytes).err().unwrap()
    }

    #[test]
    fn another_file_or_version_is_refused_by_name() {
        let good = file(&body("Acme", "1", &printers()));
        assert!(error(b"").contains("ends too early"));
        assert!(error(b"{\"name\": \"Acme\"}").contains("not an OrcaSlicer preset file"));
        let mut newer = good.clone();
        newer[4] = 3;
        assert_eq!(
            error(&newer),
            "it has layout version 3, and the app reads version 2"
        );
        let mut changed = good.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(error(&changed).contains("damaged"));
        assert!(error(&good[..good.len() - 1]).contains("damaged"));
    }

    #[test]
    fn a_damaged_body_is_an_error_at_every_byte() {
        // With the right checksum around it, so the reader itself has to
        // hold: cut short at any place, or with any byte at its largest.
        let good = body("Acme", "1", &printers());
        // The count of errors at the end is not read.
        for end in 0..good.len() - 8 {
            assert!(read("Acme", &file(&good[..end])).is_err(), "cut at {end}");
        }
        for at in 0..good.len() {
            let mut bad = good.clone();
            bad[at] = 0xff;
            // Some bytes are free to be anything; none may crash.
            let _ = read("Acme", &file(&bad));
        }
    }

    #[test]
    fn a_type_the_layout_does_not_have_is_an_error() {
        let mut list = printers();
        list[0].values = vec![("future", Value::Bytes(12, vec![0; 8]))];
        assert!(error(&file(&body("Acme", "1", &list))).contains("unknown type 12"));
        list[0].values = vec![("future", Value::Bytes(LIST | 7, vec![0; 8]))];
        assert!(error(&file(&body("Acme", "1", &list))).contains("unknown type 7"));
    }
}
