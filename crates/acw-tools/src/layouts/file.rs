//! The files of the layouts a project can start from (F-413): what each
//! holds, and what it may hold.
//!
//! A file is data, not code: the sizes, the skeleton, the slots for bought
//! components, the interfaces between parts, the rules and the project plan.
//! So a new layout is a new file. The app has some of its own
//! ([`File::parse`]), and the user can add theirs ([`File::read`]).
//!
//! Text in braces stands for something else, both in a parameter's value and
//! in a text ([`crate::layouts`] fills it in):
//!
//! - `{motor.length}` is a size of the component proposed for the slot
//!   `motor`, from the component library, and `{motor.name}` what it is
//!   called. Its sizes have the names of `component_size` in
//!   [`crate::ready::fill`]. A parameter whose value is one size and nothing
//!   else follows what comes into the slot ([`crate::slots`]). A sum with one
//!   in it keeps the proposal's, so give each size a parameter of its own.
//! - `{fit.loose}` is the clearance on each side of that fit, from the fit
//!   table of what the project is made for (AD-04).
//! - `{play}` is what the gears of the mesh rule stand further apart than
//!   their pitch circles, from the rules engine (F-410).
//!
//! **No size is invented** in the app's own files ([`File::uncited`]). A
//! length or a count that a parameter or a rule writes out cites where it was
//! published. Everything else follows from parameters by plain factors. In
//! the user's files the sizes are theirs, and a source is theirs to name.

use std::collections::{BTreeMap, BTreeSet};

use acw_core::assembly::{Anchor, On, Placement};
use acw_core::expr::{self, Expr};
use acw_core::graph::Quantity;
use acw_core::layout::Check;
use acw_core::names::is_identifier;
use acw_core::{Element, Interface};
use acw_rules::component::Category;
use acw_rules::source::{Source, check_listed};
use serde::Deserialize;

use crate::ready::recipe::Words;

/// The version of the layout files this build reads.
const SCHEMA_VERSION: u32 = 1;

/// The longest id of a layout. A file of the user's takes its name from it.
const MAX_ID_LEN: usize = 64;

/// One layout.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    schema_version: u32,
    /// A lower-case letter, then a-z, 0-9 or _.
    pub id: String,
    pub name: Words,
    /// What it is good for.
    pub about: Words,
    /// Whose design it is.
    pub design: String,
    /// How large the real thing is beside the model: 10 for 1:10 (F-103).
    pub one_to: f64,
    /// What it needs beside the components of its slots.
    #[serde(default)]
    pub needs: Vec<Words>,
    /// The sizes, each after those it uses.
    pub parameters: Vec<Size>,
    pub skeleton: BTreeMap<String, Element>,
    pub slots: Vec<FileSlot>,
    #[serde(default)]
    pub interfaces: BTreeMap<String, Interface>,
    #[serde(default)]
    pub rules: Vec<FileRule>,
    /// What the plan has to build, in the order to work in.
    #[serde(default)]
    pub parts: Vec<Entry>,
    /// Its tasks, each after the last entry it needs.
    #[serde(default)]
    pub tasks: Vec<Entry>,
    #[serde(default)]
    pub questions: Vec<Open>,
    pub picture: Vec<Shape>,
    #[serde(default)]
    pub sources: BTreeMap<String, Source>,
}

/// A size, which becomes a parameter of the project.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub id: String,
    pub value: String,
    #[serde(default)]
    pub cite: Vec<String>,
    pub why: Words,
}

/// Where a bought component goes. The fields after `length` are those of a
/// placement.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileSlot {
    pub id: String,
    pub name: Words,
    pub kinds: Vec<Category>,
    /// The component of the library that is proposed for it, if there is one.
    #[serde(default)]
    pub proposed: Option<String>,
    #[serde(default)]
    pub held_by: Option<String>,
    /// How long it is there, from end to end, when it can be pushed together.
    #[serde(default)]
    pub length: Option<Quantity>,
    on: On,
    #[serde(default)]
    anchor: Option<Anchor>,
    #[serde(default)]
    offset: Option<[Quantity; 3]>,
    #[serde(default)]
    turn: Option<[Quantity; 3]>,
    #[serde(default)]
    flip: bool,
}

impl FileSlot {
    pub fn place(&self) -> Placement {
        Placement {
            part: self.id.clone(),
            anchor: self.anchor.clone(),
            on: self.on.clone(),
            offset: self.offset.clone(),
            turn: self.turn.clone(),
            flip: self.flip,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRule {
    pub id: String,
    pub text: Words,
    #[serde(default)]
    pub cite: Vec<String>,
    pub checks: Vec<Check>,
}

/// An entry of the project plan (F-901).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: Words,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub note: Option<Words>,
}

/// An open question of the project plan.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Open {
    pub id: String,
    pub question: Words,
    pub proposal: Words,
    #[serde(default)]
    pub cite: Vec<String>,
    #[serde(default)]
    pub blocks: Vec<String>,
}

/// One shape of the picture, seen from above: X runs forward and Y to the
/// left.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub kind: ShapeKind,
    /// The slot it stands for.
    #[serde(default)]
    pub slot: Option<String>,
    /// Its middle.
    pub at: [Quantity; 2],
    pub size: [Quantity; 2],
    /// The same again on the other side of the car.
    #[serde(default)]
    pub twin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Plate,
    Axle,
    Tyre,
    Gear,
    Slot,
}

impl File {
    /// Reads `label`, a file of the app's own.
    pub fn parse(label: &str, text: &str) -> Result<Self, String> {
        let file = Self::read(text).map_err(|problem| format!("{label}: {problem}"))?;
        match file.uncited() {
            Some(problem) => Err(format!("{label}: {problem}")),
            None => Ok(file),
        }
    }

    /// Reads a file of the user's.
    pub fn read(text: &str) -> Result<Self, String> {
        let file: Self = toml::from_str(text).map_err(|err| {
            let before = err.span().and_then(|at| text.get(..at.start));
            let line = before.map(|before| before.matches('\n').count() + 1);
            let line = line
                .map(|line| format!("line {line}: "))
                .unwrap_or_default();
            format!("{line}{}", err.message())
        })?;
        match file.problem() {
            Some(problem) => Err(problem),
            None => Ok(file),
        }
    }

    /// Why no project can start from the file, in a sentence. What the
    /// project itself refuses, such as a plan that goes in circles, shows
    /// when a project starts from it.
    fn problem(&self) -> Option<String> {
        if self.schema_version != SCHEMA_VERSION {
            return Some(format!(
                "its version {} is not {SCHEMA_VERSION}",
                self.schema_version
            ));
        }
        if !is_identifier(&self.id) {
            return Some(format!(
                "{:?} is no id: one is a lower-case letter, then a-z, 0-9 or _",
                self.id
            ));
        }
        if self.id.len() > MAX_ID_LEN {
            return Some(format!("an id has {MAX_ID_LEN} characters at most"));
        }
        if !(self.one_to.is_finite() && self.one_to > 0.0) {
            return Some(format!("one_to = {} is no scale", self.one_to));
        }
        let mut cited: Vec<(String, &[String])> = Vec::new();
        let sizes = self.parameters.iter();
        cited.extend(sizes.map(|size| (format!("parameter {:?}", size.id), &size.cite[..])));
        let rules = self.rules.iter();
        cited.extend(rules.map(|rule| (format!("rule {:?}", rule.id), &rule.cite[..])));
        let questions = self.questions.iter();
        cited.extend(questions.map(|open| (format!("question {:?}", open.id), &open.cite[..])));
        cited.retain(|(_, cite)| !cite.is_empty());
        if let Err(problem) = check_listed(&self.sources, &cited) {
            return Some(problem);
        }
        let slots: BTreeSet<&str> = self.slots.iter().map(|slot| slot.id.as_str()).collect();
        let drawn = self
            .picture
            .iter()
            .filter_map(|shape| shape.slot.as_deref());
        let drawn: BTreeSet<&str> = drawn.collect();
        (drawn != slots).then(|| "its picture does not show every slot".to_string())
    }

    /// The first size of the file that nobody can look up, in a sentence.
    fn uncited(&self) -> Option<String> {
        let mut sources = self.sources.iter();
        if let Some((key, _)) = sources.find(|(_, source)| source.url.is_empty()) {
            return Some(format!("source {key:?} needs an https:// address"));
        }
        for size in &self.parameters {
            if size.cite.is_empty()
                && let Some(problem) = invented(&size.value, true)
            {
                return Some(format!("parameter {:?} {problem}", size.id));
            }
        }
        for (element, held) in &self.skeleton {
            for (field, source) in held.quantities() {
                if let Some(problem) = invented(source, false) {
                    return Some(format!("{field} of {element:?} {problem}"));
                }
            }
        }
        for (interface, held) in &self.interfaces {
            for (field, source) in held.quantities() {
                if let Some(problem) = invented(source, false) {
                    return Some(format!("{field} of the interface {interface:?} {problem}"));
                }
            }
        }
        for slot in &self.slots {
            let place = slot.place();
            // A quarter turn is a direction, and nobody's size.
            let places = place.quantities().into_iter();
            let sizes = places
                .filter(|(field, source)| !(field.starts_with("turn") && is_quarter_turn(source)));
            let length = slot.length.as_deref().map(|it| ("length".to_string(), it));
            for (field, source) in sizes.chain(length) {
                if let Some(problem) = invented(source, false) {
                    return Some(format!("{field} of the slot {:?} {problem}", slot.id));
                }
            }
        }
        for rule in self.rules.iter().filter(|rule| rule.cite.is_empty()) {
            let mut quantities = rule.checks.iter().flat_map(Check::quantities);
            if let Some(problem) = quantities.find_map(|source| invented(source, false)) {
                return Some(format!("rule {:?} {problem}", rule.id));
            }
        }
        None
    }
}

/// Why `source` holds a size that somebody made up: a length or an angle, or,
/// where a `count` would be one too, a plain number that stands by itself. A
/// text in braces is a size from elsewhere.
fn invented(source: &str, count: bool) -> Option<String> {
    let mut filled = String::new();
    let mut rest = source;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        filled.push_str("(1 * elsewhere)");
        rest = after.split_once('}').map_or("", |(_, after)| after);
    }
    filled.push_str(rest);
    let expr = match expr::parse(&filled) {
        Ok(expr) => expr,
        Err(err) => return Some(format!("does not read: {source}: {err}")),
    };
    if (count && matches!(expr, Expr::Number(_))) || has_size(&expr) {
        return Some(format!("holds a size that cites no source: {source}"));
    }
    None
}

/// Whether `source` is a number of quarter turns, such as `180 deg`.
fn is_quarter_turn(source: &str) -> bool {
    let value = expr::parse(source).ok().and_then(|expr| match expr {
        Expr::Number(number) => Some(number),
        Expr::Neg(inner) => match *inner {
            Expr::Number(number) => Some(number),
            _ => None,
        },
        _ => None,
    });
    value.is_some_and(|value| {
        value.dimension == acw_core::Dimension::ANGLE && value.value % 90.0 == 0.0
    })
}

/// Whether an expression writes out a number with a unit, other than zero.
fn has_size(expr: &Expr) -> bool {
    match expr {
        Expr::Number(number) => {
            number.dimension != acw_core::Dimension::NONE && number.value != 0.0
        }
        Expr::Name(_) => false,
        Expr::Neg(inner) | Expr::Pow(inner, _) => has_size(inner),
        Expr::Binary(_, left, right) => has_size(left) || has_size(right),
        Expr::Call(_, all) => all.iter().any(has_size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_that_somebody_made_up_is_found() {
        for (source, count) in [
            ("3 mm", true),
            ("wheelbase / 2 + 3 mm", false),
            ("18", true),
            ("max(wall, 2 deg)", false),
            ("{motor.length} + 1 mm", true),
            ("wall +", true),
        ] {
            assert!(invented(source, count).is_some(), "{source}");
        }
        for (source, count) in [
            ("wheelbase / 2", true),
            ("0 mm", false),
            ("-(track - tyre_w) / 3", false),
            ("{motor.length}", true),
            ("(a + b) * pitch / 2 + {play}", true),
        ] {
            assert_eq!(invented(source, count), None, "{source}");
        }
        for (source, quarter) in [
            ("180 deg", true),
            ("-90 deg", true),
            ("45 deg", false),
            ("90 mm", false),
            ("2 * 90 deg", false),
        ] {
            assert_eq!(is_quarter_turn(source), quarter, "{source}");
        }
    }
}
