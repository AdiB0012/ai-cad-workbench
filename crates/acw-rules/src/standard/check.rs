//! Reading the tables of standard parts, and the rules they keep.

use std::collections::{BTreeMap, BTreeSet};

use serde::de::DeserializeOwned;

use super::{
    Bearing, Head, Insert, Key, Nut, NutStyle, SCHEMA_VERSION, ScrewHead, StandardParts, Texts,
    Thread,
};
use crate::error::Error;
use crate::source::{self, Source};

/// The largest value a table may hold, in mm: the longest screw the table
/// takes. A larger value is a typing error.
const MAX_MM: f64 = 100.0;

/// The longest soldering iron the table takes, in mm.
const MAX_IRON_MM: f64 = 300.0;

/// How far a countersunk head's height may lie from its 90 degree cone's,
/// in mm: ISO 10642 rounds both to 0.01 mm.
const CONE_MM: f64 = 0.011;

impl StandardParts {
    /// Read the seven tables and check them. Every table keeps these rules:
    ///
    /// - its layout version is the one this crate reads;
    /// - every value is a finite number above zero, and no larger than
    ///   [`MAX_MM`];
    /// - every head and every nut style is there, and no two names of a
    ///   table differ in case alone, since a lookup ignores case;
    /// - the values of a size fit together: a socket fits in its head, a
    ///   bore in its bearing, a thread in its nut, and every socket has a
    ///   key;
    /// - every size cites at least one source, every cited source is
    ///   listed, and every listed source is cited.
    pub(super) fn parse(texts: Texts<'_>) -> Result<Self, Error> {
        let parts = Self {
            screws: read("screws.toml", texts.screws)?,
            nuts: read("nuts.toml", texts.nuts)?,
            inserts: read("inserts.toml", texts.inserts)?,
            bearings: read("bearings.toml", texts.bearings)?,
            shafts: read("shafts.toml", texts.shafts)?,
            tools: read("tools.toml", texts.tools)?,
            weights: read("weights.toml", texts.weights)?,
        };
        for (table, result) in [
            ("screws.toml", parts.check_screws()),
            ("nuts.toml", parts.check_nuts()),
            ("inserts.toml", parts.check_inserts()),
            ("bearings.toml", parts.check_bearings()),
            ("shafts.toml", parts.check_shafts()),
            ("tools.toml", parts.check_tools()),
            ("weights.toml", parts.check_weights()),
        ] {
            result.map_err(|message| refuse(table, message))?;
        }
        Ok(parts)
    }

    fn check_screws(&self) -> Result<(), String> {
        let file = &self.screws;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        for (name, t) in &file.threads {
            check_thread(t).map_err(|m| format!("thread {name}: {m}"))?;
            if *name != format!("M{}", t.d_mm) {
                return Err(format!("thread {name} has a diameter of {} mm", t.d_mm));
            }
            cited.add(format!("thread {name}"), &t.cite);
        }
        for head in [Head::SocketHead, Head::ButtonHead, Head::Countersunk] {
            let sizes = &file
                .heads
                .get(&head)
                .ok_or_else(|| format!("there is no {} table", head.name()))?
                .sizes;
            for (name, s) in sizes {
                // Every size is a thread, so names that differ in case
                // alone fail here.
                let label = format!("{} {name}", head.name());
                let thread = self.known_thread(name, &label)?;
                check_head(head, thread, s).map_err(|m| format!("{label}: {m}"))?;
                cited.add(label, &s.cite);
            }
        }
        cited.check(&file.sources)
    }

    fn check_nuts(&self) -> Result<(), String> {
        let file = &self.nuts;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        for style in [NutStyle::Hex, NutStyle::Thin] {
            let sizes = &file
                .styles
                .get(&style)
                .ok_or_else(|| format!("there is no {} nut table", style.name()))?
                .sizes;
            for (name, nut) in sizes {
                let label = format!("{} nut {name}", style.name());
                let thread = self.known_thread(name, &label)?;
                check_nut(thread, nut).map_err(|m| format!("{label}: {m}"))?;
                cited.add(label, &nut.cite);
            }
        }
        cited.check(&file.sources)
    }

    fn check_inserts(&self) -> Result<(), String> {
        let file = &self.inserts;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        let mut threads = BTreeSet::new();
        let mut defaults = BTreeSet::new();
        for (name, insert) in &file.inserts {
            let label = format!("insert {name}");
            let thread = self.known_thread(&insert.thread, &label)?;
            check_insert(thread, insert).map_err(|m| format!("{label}: {m}"))?;
            if *name != format!("{}x{}", insert.thread, insert.length_mm) {
                return Err(format!(
                    "{label} has the thread {} and a length of {} mm",
                    insert.thread, insert.length_mm
                ));
            }
            threads.insert(&insert.thread);
            if insert.default && !defaults.insert(&insert.thread) {
                return Err(format!("{} has two default inserts", insert.thread));
            }
            cited.add(label, &insert.cite);
        }
        if let Some(without) = threads.difference(&defaults).next() {
            return Err(format!("{without} has no default insert"));
        }
        cited.check(&file.sources)
    }

    fn check_bearings(&self) -> Result<(), String> {
        let file = &self.bearings;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        let mut names = BTreeSet::new();
        for (name, bearing) in &file.bearings {
            let label = format!("bearing {name}");
            if !names.insert(name.to_ascii_uppercase()) {
                return Err(format!("{label} is listed twice, in another case"));
            }
            check_bearing(bearing).map_err(|m| format!("{label}: {m}"))?;
            cited.add(label, &bearing.cite);
        }
        cited.check(&file.sources)
    }

    fn check_shafts(&self) -> Result<(), String> {
        let file = &self.shafts;
        version(file.schema_version)?;
        let diameters = &file.shafts.diameters_mm;
        lengths("diameters", diameters)?;
        let mut cited = Cited::default();
        cited.add("shafts".into(), &file.shafts.cite);
        cited.check(&file.sources)
    }

    fn check_tools(&self) -> Result<(), String> {
        let file = &self.tools;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        for (name, key) in &file.keys {
            let label = format!("key {name}");
            check_key(key).map_err(|m| format!("{label}: {m}"))?;
            if *name != key.hex_mm.to_string() {
                return Err(format!("{label} is {} mm across flats", key.hex_mm));
            }
            cited.add(label, &key.cite);
        }
        for (head, standard) in &self.screws.heads {
            for (size, screw) in &standard.sizes {
                if self.key(screw.hex_mm).is_none() {
                    return Err(format!(
                        "there is no key for a {} screw {size}, {} mm across flats",
                        head.name(),
                        screw.hex_mm
                    ));
                }
            }
        }
        let iron = &file.iron;
        positive(&[("the iron's d", iron.d_mm)])?;
        if !(iron.length_mm > iron.d_mm && iron.length_mm <= MAX_IRON_MM) {
            return Err(format!(
                "the iron is {} mm long, not above its width and up to {MAX_IRON_MM} mm",
                iron.length_mm
            ));
        }
        cited.add("iron".into(), &iron.cite);
        cited.check(&file.sources)
    }

    /// A density is that of a metal, and a bearing weighs less than the solid
    /// ring it is drawn as.
    fn check_weights(&self) -> Result<(), String> {
        let file = &self.weights;
        version(file.schema_version)?;
        let mut cited = Cited::default();
        for (name, dense) in [("steel", &file.steel), ("brass", &file.brass)] {
            if !(5.0..=10.0).contains(&dense.density_g_cm3) {
                let g = dense.density_g_cm3;
                return Err(format!("{name} weighs no {g} g/cm³"));
            }
            cited.add(name.into(), &dense.cite);
        }
        let share = file.bearings.ring_share;
        if !(share > 0.0 && share < 1.0) {
            return Err(format!("ring_share is between 0 and 1, not {share}"));
        }
        for (name, mass_g) in &file.bearings.mass_g {
            let bearing = self.bearings.bearings.get(name);
            let bearing = bearing.ok_or_else(|| format!("there is no bearing {name}"))?;
            let ring = self.ring_g(bearing);
            if !(*mass_g > 0.0 && *mass_g < ring) {
                return Err(format!(
                    "bearing {name} weighs {mass_g} g, and a solid ring {ring:.1} g"
                ));
            }
        }
        cited.add("bearings".into(), &file.bearings.cite);
        cited.check(&file.sources)
    }

    fn known_thread(&self, name: &str, label: &str) -> Result<&Thread, String> {
        self.screws
            .threads
            .get(name)
            .ok_or_else(|| format!("{label}: there is no thread {name}"))
    }
}

fn check_thread(t: &Thread) -> Result<(), String> {
    positive(&[("d", t.d_mm), ("pitch", t.pitch_mm)])?;
    below("pitch", t.pitch_mm, "diameter", t.d_mm)
}

fn check_head(head: Head, thread: &Thread, s: &ScrewHead) -> Result<(), String> {
    positive(&[
        ("head_d", s.head_d_mm),
        ("head_h", s.head_h_mm),
        ("hex", s.hex_mm),
        ("hex_depth", s.hex_depth_mm),
    ])?;
    below("thread", thread.d_mm, "head", s.head_d_mm)?;
    below("socket", s.hex_mm, "thread", thread.d_mm)?;
    below("socket's depth", s.hex_depth_mm, "head", s.head_h_mm)?;
    lengths("lengths", &s.lengths_mm)?;
    if head == Head::Countersunk {
        let cone = (s.head_d_mm - thread.d_mm) / 2.0;
        if (cone - s.head_h_mm).abs() > CONE_MM {
            return Err(format!(
                "a 90 degree cone would be {cone} mm high, and the head is {} mm",
                s.head_h_mm
            ));
        }
        if let Some(shortest) = s.lengths_mm.first() {
            below("head", s.head_h_mm, "shortest screw", *shortest)?;
        }
    }
    Ok(())
}

fn check_nut(thread: &Thread, nut: &Nut) -> Result<(), String> {
    positive(&[("flats", nut.flats_mm), ("height", nut.height_mm)])?;
    below("thread", thread.d_mm, "nut", nut.flats_mm)
}

fn check_insert(thread: &Thread, i: &Insert) -> Result<(), String> {
    positive(&[
        ("length", i.length_mm),
        ("outer_d", i.outer_d_mm),
        ("pilot_d", i.pilot_d_mm),
        ("hole_d", i.hole_d_mm),
        ("hole_depth", i.hole_depth_mm),
        ("wall", i.wall_mm),
    ])?;
    // The smooth end drops into the hole, and the knurls melt into its wall.
    below("thread", thread.d_mm, "smooth end", i.pilot_d_mm)?;
    below("smooth end", i.pilot_d_mm, "hole", i.hole_d_mm)?;
    below("hole", i.hole_d_mm, "knurls", i.outer_d_mm)?;
    below("insert", i.length_mm, "hole's depth", i.hole_depth_mm)
}

fn check_key(key: &Key) -> Result<(), String> {
    positive(&[
        ("hex", key.hex_mm),
        ("across", key.across_mm),
        ("arm", key.arm_mm),
    ])?;
    below(
        "width across flats",
        key.hex_mm,
        "one across corners",
        key.across_mm,
    )?;
    below("key", key.across_mm, "arm", key.arm_mm)
}

fn check_bearing(b: &Bearing) -> Result<(), String> {
    positive(&[
        ("bore_d", b.bore_d_mm),
        ("outer_d", b.outer_d_mm),
        ("width", b.width_mm),
        ("chamfer", b.chamfer_mm),
    ])?;
    below("bore", b.bore_d_mm, "outside", b.outer_d_mm)?;
    let ring = (b.outer_d_mm - b.bore_d_mm) / 2.0;
    below("two chamfers", 2.0 * b.chamfer_mm, "ring", ring)?;
    below("two chamfers", 2.0 * b.chamfer_mm, "width", b.width_mm)?;
    if let Some(s) = b.shoulder_mm {
        positive(&[("shoulder", s.min), ("shoulder", s.max)])?;
        if s.min > s.max {
            return Err(format!("the shoulder opens from {} to {} mm", s.min, s.max));
        }
        below("bore", b.bore_d_mm, "shoulder", s.min)?;
        below("shoulder", s.max, "outside", b.outer_d_mm)?;
    }
    Ok(())
}

/// The groups of a table with the keys they cite.
#[derive(Default)]
struct Cited<'a>(Vec<(String, &'a [String])>);

impl<'a> Cited<'a> {
    fn add(&mut self, group: String, cite: &'a [String]) {
        self.0.push((group, cite));
    }

    fn check(&self, sources: &BTreeMap<String, Source>) -> Result<(), String> {
        source::check_citations(sources, &self.0)
    }
}

fn read<T: DeserializeOwned>(table: &str, text: &str) -> Result<T, Error> {
    toml::from_str(text).map_err(|e| refuse(table, e.message().to_string()))
}

fn refuse(table: &str, message: String) -> Error {
    Error::StandardPart {
        table: table.to_string(),
        message,
    }
}

fn version(found: u32) -> Result<(), String> {
    if found == SCHEMA_VERSION {
        return Ok(());
    }
    Err(format!(
        "schema_version is {found}, and this app reads version {SCHEMA_VERSION}"
    ))
}

fn positive(values: &[(&str, f64)]) -> Result<(), String> {
    match values
        .iter()
        .find(|(_, v)| !v.is_finite() || *v <= 0.0 || *v > MAX_MM)
    {
        None => Ok(()),
        Some((field, v)) => Err(format!(
            "{field} must be above 0 and at most {MAX_MM} mm, not {v}"
        )),
    }
}

/// `small` is smaller than `large`, so the one fits in the other.
fn below(small: &str, small_mm: f64, large: &str, large_mm: f64) -> Result<(), String> {
    if small_mm < large_mm {
        return Ok(());
    }
    Err(format!(
        "the {small} ({small_mm} mm) must be smaller than the {large} ({large_mm} mm)"
    ))
}

/// A list of lengths has one or more, each larger than the one before.
fn lengths(field: &str, list: &[f64]) -> Result<(), String> {
    if list.is_empty() {
        return Err(format!("{field} is empty"));
    }
    for v in list {
        positive(&[(field, *v)])?;
    }
    if list.windows(2).any(|pair| pair[0] >= pair[1]) {
        return Err(format!("{field} must grow"));
    }
    Ok(())
}
