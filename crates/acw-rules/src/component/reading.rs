//! What a maker's files say of a component, for the user to confirm (F-403;
//! architecture, "A component from its files").
//!
//! Two readings come in. The geometry worker measures the STEP file
//! ([`Measured`]). The assistant reads the datasheet and points at values in
//! it ([`Claim`]): each with the page it stands on and the words round it. A
//! model can misread or make up a number (AD-04), so [`Sheet::check`] takes a
//! claim only when its words stand on that page and hold its number, or when
//! the model saw a picture of the page, where nothing but the user can check
//! it. The unit is converted here, not by the model.
//!
//! [`fill`] puts the two side by side, field by field, under the names the
//! form gives its fields. Where they agree, the field is filled in with the
//! file's exact value. Where they differ, both values stand there and the
//! user picks. What was read from a picture alone waits for the user too.
//! Nothing here saves anything: [`cite`] says, once the user saves, which
//! groups still hold what the files said, and only those name them as their
//! source.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{Category, Component, MAX_GROUPS, MAX_NAME, ShaftSide};
use crate::source::Source;
use crate::standard::Thread;

/// The most values the assistant may point at.
pub const MAX_CLAIMS: usize = 80;

/// The longest quote, in characters.
pub const MAX_QUOTE: usize = 200;

/// The STEP file's and a page's value are the same when they differ by no
/// more than this, and by no more than half of the last printed digit.
const SAME_MM: f64 = 0.05;

/// How the sizes of a square body may be turned round in a datasheet and
/// still be the same body.
const TURNED_MM: f64 = 0.6;

/// The volts of one lithium polymer cell: what it is sold as, and full.
const CELL_V: f64 = 3.7;
const FULL_CELL_V: f64 = 4.2;

// ---- What the worker measured ------------------------------------------------

/// The worker's answer to `measure_component`: the sides the component could
/// be mounted by, the likeliest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    pub solids: u64,
    pub faces: u64,
    pub sides: Vec<MeasuredSide>,
}

/// The component measured from one mounting face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredSide {
    pub body: MeasuredBody,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ears: Option<MeasuredEars>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boss: Option<MeasuredBoss>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaft: Option<MeasuredShaft>,
    /// It has a shaft beside the line a spec can have one on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shaft_aside: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore: Option<MeasuredBore>,
    pub holes: Vec<MeasuredHoles>,
    /// Holes that lie in no pattern a spec can have.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub odd_holes: u32,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for one")]
fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum MeasuredBody {
    Cylinder {
        diameter_mm: f64,
        length_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sinks_mm: Option<f64>,
    },
    Box {
        length_mm: f64,
        width_mm: f64,
        height_mm: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sinks_mm: Option<f64>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredEars {
    pub length_mm: f64,
    pub width_mm: f64,
    pub thickness_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredBoss {
    pub diameter_mm: f64,
    pub height_mm: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredShaft {
    pub diameter_mm: f64,
    pub length_mm: f64,
    pub side: ShaftSide,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flat_length_mm: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredBore {
    pub diameter_mm: f64,
}

/// Holes of one size, on a circle or in a rectangle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasuredHoles {
    pub d_mm: f64,
    pub depth_mm: f64,
    pub through: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pitch_circle_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_x_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing_y_mm: Option<f64>,
}

// ---- What the assistant points at --------------------------------------------

/// The values of a component a datasheet can hold, as the assistant names
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    Maker,
    Model,
    Category,
    BodyDiameter,
    BodyLength,
    BodyWidth,
    BodyHeight,
    BodyBelowMount,
    EarsLength,
    EarsWidth,
    EarsThickness,
    BossDiameter,
    BossHeight,
    ShaftDiameter,
    ShaftLength,
    ShaftOffset,
    ShaftFlat,
    ShaftFlatLength,
    BoreDiameter,
    HolesThread,
    HolesCount,
    HolesCircle,
    HolesSpacingX,
    HolesSpacingY,
    HolesDepth,
    HolesDiameter,
    Weight,
    Kv,
    VoltageMin,
    VoltageMax,
    VoltageNominal,
    Current,
    Capacity,
}

/// What a [`Fact`] is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Name,
    Category,
    Thread,
    Count,
    Length,
    Weight,
    Kv,
    Volts,
    Amps,
    Capacity,
}

impl Fact {
    pub const ALL: [Self; 33] = [
        Self::Maker,
        Self::Model,
        Self::Category,
        Self::BodyDiameter,
        Self::BodyLength,
        Self::BodyWidth,
        Self::BodyHeight,
        Self::BodyBelowMount,
        Self::EarsLength,
        Self::EarsWidth,
        Self::EarsThickness,
        Self::BossDiameter,
        Self::BossHeight,
        Self::ShaftDiameter,
        Self::ShaftLength,
        Self::ShaftOffset,
        Self::ShaftFlat,
        Self::ShaftFlatLength,
        Self::BoreDiameter,
        Self::HolesThread,
        Self::HolesCount,
        Self::HolesCircle,
        Self::HolesSpacingX,
        Self::HolesSpacingY,
        Self::HolesDepth,
        Self::HolesDiameter,
        Self::Weight,
        Self::Kv,
        Self::VoltageMin,
        Self::VoltageMax,
        Self::VoltageNominal,
        Self::Current,
        Self::Capacity,
    ];

    fn kind(self) -> Kind {
        match self {
            Self::Maker | Self::Model => Kind::Name,
            Self::Category => Kind::Category,
            Self::HolesThread => Kind::Thread,
            Self::HolesCount => Kind::Count,
            Self::Weight => Kind::Weight,
            Self::Kv => Kind::Kv,
            Self::VoltageMin | Self::VoltageMax | Self::VoltageNominal => Kind::Volts,
            Self::Current => Kind::Amps,
            Self::Capacity => Kind::Capacity,
            _ => Kind::Length,
        }
    }

    /// Whether it says something of one group of mounting holes.
    pub fn of_holes(self) -> bool {
        matches!(
            self,
            Self::HolesThread
                | Self::HolesCount
                | Self::HolesCircle
                | Self::HolesSpacingX
                | Self::HolesSpacingY
                | Self::HolesDepth
                | Self::HolesDiameter
        )
    }

    /// The field of the form that holds it. One of the mounting holes has the
    /// name of its column alone.
    fn field(self) -> &'static str {
        match self {
            Self::Maker => "maker",
            Self::Model => "model",
            Self::Category => "category",
            Self::BodyDiameter => "envelope.diameter_mm",
            Self::BodyLength => "envelope.length_mm",
            Self::BodyWidth => "envelope.width_mm",
            Self::BodyHeight => "envelope.height_mm",
            Self::BodyBelowMount => "envelope.sinks_mm",
            Self::EarsLength => "flange.length_mm",
            Self::EarsWidth => "flange.width_mm",
            Self::EarsThickness => "flange.thickness_mm",
            Self::BossDiameter => "boss.diameter_mm",
            Self::BossHeight => "boss.height_mm",
            Self::ShaftDiameter => "shaft.diameter_mm",
            Self::ShaftLength => "shaft.length_mm",
            Self::ShaftOffset => "shaft.offset_mm",
            Self::ShaftFlat => "shaft.flat_mm",
            Self::ShaftFlatLength => "shaft.flat_length_mm",
            Self::BoreDiameter => "bore.diameter_mm",
            Self::HolesThread => "thread",
            Self::HolesCount => "count",
            Self::HolesCircle => "pitch_circle_mm",
            Self::HolesSpacingX => "spacing_x_mm",
            Self::HolesSpacingY => "spacing_y_mm",
            Self::HolesDepth => "depth_mm",
            Self::HolesDiameter => "diameter_mm",
            Self::Weight => "mass.g",
            Self::Kv => "electrical.kv",
            Self::VoltageMin => "electrical.min_voltage_v",
            Self::VoltageMax => "electrical.max_voltage_v",
            Self::VoltageNominal => "electrical.nominal_voltage_v",
            Self::Current => "electrical.current_a",
            Self::Capacity => "electrical.capacity_mah",
        }
    }
}

/// A unit as a datasheet prints it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Unit {
    #[serde(rename = "mm")]
    Mm,
    #[serde(rename = "cm")]
    Cm,
    #[serde(rename = "in")]
    Inch,
    #[serde(rename = "g")]
    G,
    #[serde(rename = "kg")]
    Kg,
    #[serde(rename = "oz")]
    Oz,
    #[serde(rename = "V")]
    V,
    /// Lithium polymer cells in a row, as in "2-3S".
    #[serde(rename = "cells")]
    Cells,
    #[serde(rename = "A")]
    A,
    #[serde(rename = "mA")]
    MilliA,
    #[serde(rename = "mAh")]
    MilliAh,
    #[serde(rename = "Ah")]
    Ah,
    #[serde(rename = "rpm/V")]
    RpmPerV,
    #[serde(rename = "none")]
    None,
}

impl Unit {
    pub const ALL: [Self; 14] = [
        Self::Mm,
        Self::Cm,
        Self::Inch,
        Self::G,
        Self::Kg,
        Self::Oz,
        Self::V,
        Self::Cells,
        Self::A,
        Self::MilliA,
        Self::MilliAh,
        Self::Ah,
        Self::RpmPerV,
        Self::None,
    ];

    /// What one of it is in the unit the spec has for `fact`.
    fn in_spec(self, fact: Fact) -> Option<f64> {
        match (fact.kind(), self) {
            (Kind::Length, Self::Mm)
            | (Kind::Weight, Self::G)
            | (Kind::Volts, Self::V)
            | (Kind::Amps, Self::A)
            | (Kind::Capacity, Self::MilliAh)
            | (Kind::Kv, Self::RpmPerV | Self::None)
            | (Kind::Name | Kind::Category | Kind::Thread | Kind::Count, Self::None) => Some(1.0),
            (Kind::Length, Self::Cm) => Some(10.0),
            (Kind::Length, Self::Inch) => Some(25.4),
            (Kind::Weight, Self::Kg) | (Kind::Capacity, Self::Ah) => Some(1000.0),
            (Kind::Weight, Self::Oz) => Some(28.349_523_125),
            (Kind::Amps, Self::MilliA) => Some(1e-3),
            (Kind::Volts, Self::Cells) if fact == Fact::VoltageMax => Some(FULL_CELL_V),
            (Kind::Volts, Self::Cells) => Some(CELL_V),
            _ => None,
        }
    }

    /// Whether the point of a number such as 2.200 or 2,200 parts its
    /// thousands: English and German write the two the other way round. A
    /// length of a component is below a metre and is often printed to the
    /// thousandth, as a shaft of 3.175 mm is. A battery has no 2.2 mAh.
    fn thousands(self, fact: Fact) -> Thousands {
        match self {
            Self::MilliA | Self::MilliAh | Self::RpmPerV => Thousands::Always,
            Self::None if fact == Fact::Kv => Thousands::Always,
            Self::G => Thousands::Perhaps,
            _ => Thousands::Never,
        }
    }
}

/// Whether a point before three digits parts thousands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Thousands {
    Never,
    /// Nobody can tell from the number: the user picks.
    Perhaps,
    Always,
}

/// A value the assistant points at in the datasheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub fact: Fact,
    /// Which group of mounting holes it is of, from 1. The first without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<u32>,
    /// As it is printed, without its unit.
    pub value: String,
    pub unit: Unit,
    /// The page it stands on, from 1.
    pub page: u32,
    /// The words of that page it stands in.
    pub quote: String,
}

/// A claim that holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub fact: Fact,
    /// Which group of mounting holes it is of, from 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holes: Option<u32>,
    pub value: Value,
    /// What the same digits are when their point parts thousands.
    #[serde(skip)]
    also: Option<Value>,
    pub place: Place,
    /// Half of the last printed digit, in the unit of the spec.
    #[serde(skip)]
    fine: f64,
}

/// Where in the datasheet a value stands.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    pub page: u32,
    pub quote: String,
    /// The words are not in the page's text: a model read them from its
    /// picture, and only the user can check them.
    pub from_picture: bool,
}

/// A value of the spec: a number in the unit its field names, or a word.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Number(f64),
    Word(String),
}

/// The datasheet as the assistant saw it.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    pages: Vec<Folded>,
    /// The pages the model has seen as pictures.
    pictures: BTreeSet<u32>,
}

impl Sheet {
    pub fn new(pages: &[String]) -> Self {
        Self {
            pages: pages.iter().map(|page| Folded::of(page)).collect(),
            pictures: BTreeSet::new(),
        }
    }

    /// The model was shown a picture of `page`.
    pub fn shown(&mut self, page: u32) {
        self.pictures.insert(page);
    }

    /// The claim with its value in the unit of the spec, or why it cannot be
    /// taken, for the assistant to mend.
    pub fn check(&self, claim: &Claim) -> Result<Found, String> {
        let quote = claim.quote.split_whitespace().collect::<Vec<_>>().join(" ");
        if quote.is_empty() || quote.chars().count() > MAX_QUOTE {
            return Err(format!("a quote has 1 to {MAX_QUOTE} characters"));
        }
        if quote.chars().any(char::is_control) {
            return Err("a quote is one line of the page".into());
        }
        let page = usize::try_from(claim.page)
            .ok()
            .and_then(|page| self.pages.get(page.checked_sub(1)?))
            .ok_or_else(|| format!("the datasheet has no page {}", claim.page))?;
        let thousands = claim.unit.thousands(claim.fact);
        let from_picture = match page.holds(&Folded::of(&quote), thousands != Thousands::Never) {
            Holds::Whole => false,
            Holds::Cut => {
                return Err(format!(
                    "on page {} the quote starts or ends within a number: quote the whole line",
                    claim.page
                ));
            }
            Holds::Not if self.pictures.contains(&claim.page) => true,
            Holds::Not => {
                return Err(format!(
                    "these words do not stand on page {}: quote the line as it is printed",
                    claim.page
                ));
            }
        };
        let holes = match claim.holes {
            _ if !claim.fact.of_holes() => None,
            Some(0) => return Err("groups of holes count from 1".into()),
            Some(group) if group as usize > MAX_GROUPS => {
                return Err(format!(
                    "a component has at most {MAX_GROUPS} groups of holes"
                ));
            }
            group => Some(group.unwrap_or(1) - 1),
        };
        let Some(factor) = claim.unit.in_spec(claim.fact) else {
            return Err("this value has no such unit".into());
        };
        let printed = claim.value.trim();
        let word = |word: String| (Value::Word(word), None, 0.0);
        let (value, also, fine) = match claim.fact.kind() {
            Kind::Name => word(name(printed, &quote)?),
            Kind::Category => word(category(printed)?.into()),
            Kind::Thread => word(thread(printed, &quote)?),
            kind => {
                let bare: String = printed
                    .trim_start_matches(['+', '±', '~', '≈'])
                    .split_whitespace()
                    .collect();
                let said = bare
                    .chars()
                    .all(|c| c.is_ascii_digit() || is_point(c))
                    .then(|| Readings(readings(&bare, thousands)))
                    .filter(|said| !said.0.is_empty())
                    .ok_or("the value is one number as it is printed, such as 12.5")?;
                let (number, also) = said
                    .within(&numbers(&quote, thousands))
                    .ok_or_else(|| format!("the quote does not hold the number {printed}"))?;
                if kind == Kind::Count && number.value.fract() != 0.0 {
                    return Err("a number of holes is whole".into());
                }
                if number.value <= 0.0 {
                    return Err("the value must be above zero".into());
                }
                let in_spec = |n: Number| Value::Number(tidy(n.value * factor));
                (
                    in_spec(number),
                    also.map(in_spec),
                    number.step * factor / 2.0,
                )
            }
        };
        Ok(Found {
            fact: claim.fact,
            holes,
            value,
            also,
            place: Place {
                page: claim.page,
                quote,
                from_picture,
            },
            fine,
        })
    }
}

/// Text for comparing: without its spaces, in small letters, and with one form
/// for signs that look alike.
#[derive(Debug, Clone, Default)]
struct Folded {
    signs: Vec<char>,
    /// What stands before each of them.
    gaps: Vec<Gap>,
}

/// What stands between two signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
    Nothing,
    Space,
    /// Several spaces or another line, as between the columns of a table.
    Wide,
}

/// Whether some words stand in a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    Whole,
    /// Only with a part of a number at their start or end: `8.5` in `128.5`.
    Cut,
    Not,
}

impl Folded {
    fn of(text: &str) -> Self {
        let mut folded = Self::default();
        let mut gap = Gap::Wide;
        for c in text.chars() {
            if c.is_whitespace() {
                gap = match gap {
                    Gap::Nothing if !matches!(c, '\n' | '\r') => Gap::Space,
                    _ => Gap::Wide,
                };
                continue;
            }
            for small in c.to_lowercase() {
                folded.signs.push(alike(small));
                folded.gaps.push(std::mem::replace(&mut gap, Gap::Nothing));
            }
        }
        folded
    }

    /// Whether `words` stand here. `grouped`: a space can part thousands.
    fn holds(&self, words: &Self, grouped: bool) -> Holds {
        let long = words.signs.len();
        if long == 0 {
            return Holds::Not;
        }
        let mut holds = Holds::Not;
        for (at, here) in self.signs.windows(long).enumerate() {
            if here != words.signs {
                continue;
            }
            if !self.in_number(at, grouped) && !self.in_number(at + long, grouped) {
                return Holds::Whole;
            }
            holds = Holds::Cut;
        }
        holds
    }

    /// Whether a number goes on from the sign before `at` to the one there.
    fn in_number(&self, at: usize, grouped: bool) -> bool {
        let (Some(before), Some(&here)) = (at.checked_sub(1), self.signs.get(at)) else {
            return false;
        };
        let digit = |i: usize| self.signs.get(i).is_some_and(char::is_ascii_digit);
        let glued = |i: usize| self.gaps.get(i) == Some(&Gap::Nothing);
        match self.gaps[at] {
            Gap::Nothing if digit(before) => {
                digit(at) || (is_point(here) && glued(at + 1) && digit(at + 1))
            }
            Gap::Nothing => {
                is_point(self.signs[before])
                    && digit(at)
                    && glued(before)
                    && before.checked_sub(1).is_some_and(digit)
            }
            // `1 250`: up to three digits, and three more.
            Gap::Space if grouped => {
                let first = (0..at).rev().take_while(|&i| digit(i));
                let mut first: Vec<usize> = first.collect();
                if let Some(start) = first.iter().position(|&i| !glued(i)) {
                    first.truncate(start + 1);
                }
                let alone = first.last().is_some_and(|&i| {
                    !glued(i)
                        || !(self.signs[i - 1].is_alphanumeric() || is_point(self.signs[i - 1]))
                });
                alone
                    && first.len() <= 3
                    && (at..at + 3).all(digit)
                    && (at + 1..at + 3).all(glued)
                    && !(glued(at + 3) && digit(at + 3))
            }
            _ => false,
        }
    }

    /// The size of the thread that is named at `at`, as in `M3`.
    fn thread_at(&self, at: usize) -> Option<f64> {
        let glued = |i: usize| self.gaps.get(i) == Some(&Gap::Nothing);
        // An `m` within a word or a unit names none, but `4xM3` does.
        let within = at > 0
            && glued(at)
            && self.signs[at - 1] != 'x'
            && self.signs[at - 1].is_ascii_alphabetic();
        if self.signs.get(at) != Some(&'m') || within {
            return None;
        }
        let digits: String = (at + 1..self.signs.len())
            .take_while(|&i| i == at + 1 || glued(i))
            .map(|i| self.signs[i])
            .take_while(|&c| c.is_ascii_digit() || is_point(c))
            .collect();
        digits
            .trim_end_matches(is_point)
            .replace(',', ".")
            .parse()
            .ok()
    }
}

const fn is_point(c: char) -> bool {
    matches!(c, '.' | ',')
}

/// One form for signs that look alike.
const fn alike(c: char) -> char {
    match c {
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{ff0d}' => '-',
        '×' | '✕' | '✖' | '*' => 'x',
        'ø' | '⌀' | 'φ' | 'ϕ' | 'ф' | '∅' => 'ø',
        '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{2033}' => '"',
        '，' => ',',
        '（' => '(',
        '）' => ')',
        '：' => ':',
        '～' | '∼' => '~',
        _ => c,
    }
}

/// A number, with the size of its last digit.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Number {
    value: f64,
    step: f64,
}

/// What a printed number can be: one number, or two when nobody can tell
/// whether its point parts thousands.
#[derive(Debug, Clone, PartialEq)]
struct Readings(Vec<Number>);

impl Readings {
    /// What the first of `printed` is that can be this number: the reading
    /// both have, and the other one if there is one.
    fn within(&self, printed: &[Self]) -> Option<(Number, Option<Number>)> {
        let same =
            |a: &Number, b: &Number| (a.value - b.value).abs() <= 1e-9 * a.value.abs().max(1.0);
        printed.iter().find_map(|Self(readings)| {
            let one = *readings
                .iter()
                .find(|one| self.0.iter().any(|own| same(own, one)))?;
            Some((
                one,
                readings.iter().copied().find(|other| !same(other, &one)),
            ))
        })
    }
}

/// The numbers in `text`, each with what it can be.
fn numbers(text: &str, thousands: Thousands) -> Vec<Readings> {
    // Each run of digits with the points in it, and where it ends.
    let mut runs: Vec<(usize, &str)> = Vec::new();
    for (at, _) in text.char_indices() {
        let run = &text[at..];
        let long = run
            .find(|c: char| !(c.is_ascii_digit() || is_point(c)))
            .unwrap_or(run.len());
        let goes_on = text[..at].ends_with(|c: char| c.is_ascii_digit() || is_point(c));
        if long > 0 && !goes_on {
            let start = run[..long].len() - run[..long].trim_start_matches(is_point).len();
            let token = run[..long].trim_matches(is_point);
            if !token.is_empty() {
                runs.push((at + start, token));
            }
        }
    }
    let digits = |token: &str| token.bytes().all(|b| b.is_ascii_digit());
    let mut found = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        let (at, token) = runs[i];
        // `1 250`, unless it is a length: that is two numbers.
        let mut end = at + token.len();
        let mut whole = token.to_string();
        let mut long = 1;
        let of_word = text[..at].ends_with(char::is_alphanumeric);
        if thousands != Thousands::Never && token.len() <= 3 && digits(token) && !of_word {
            while let Some(&(next, more)) = runs.get(i + long) {
                let gap = &text[end..next];
                if more.len() != 3 || !digits(more) || !matches!(gap, " " | "\u{a0}" | "\u{202f}") {
                    break;
                }
                whole.push_str(more);
                end = next + 3;
                long += 1;
            }
        }
        if long > 1 {
            let whole = readings(&whole, thousands);
            for &(_, part) in &runs[i..i + long] {
                let mut part = readings(part, thousands);
                part.extend(&whole);
                found.push(Readings(part));
            }
            // Whoever points at the whole number means no part of it.
            found.insert(found.len() - long, Readings(whole));
        } else {
            found.push(Readings(readings(token, thousands)));
        }
        i += long;
    }
    found.retain(|Readings(readings)| !readings.is_empty());
    found
}

/// What a run of digits and points can be. With two kinds of points the last
/// one is the decimal point, and one that stands there twice parts thousands.
fn readings(token: &str, thousands: Thousands) -> Vec<Number> {
    let as_number = |whole: &str, decimals: &str| -> Option<Number> {
        Some(Number {
            value: format!("{whole}.{decimals}0").parse().ok()?,
            step: 10f64.powi(-i32::try_from(decimals.len()).ok()?),
        })
    };
    // The digits of `text` without the points that part its thousands.
    let grouped = |text: &str| -> Option<String> {
        let mut groups = text.split(is_point);
        let first = groups.next()?;
        let fits = (1..=3).contains(&first.len()) && !first.starts_with('0');
        let rest: Vec<&str> = groups.collect();
        (fits && rest.iter().all(|group| group.len() == 3))
            .then(|| format!("{first}{}", rest.concat()))
    };
    let points: Vec<char> = token.chars().filter(|&c| is_point(c)).collect();
    let Some((&last, others)) = points.split_last() else {
        return as_number(token, "").into_iter().collect();
    };
    let Some((whole, decimals)) = token.rsplit_once(last) else {
        return Vec::new();
    };
    let found = if others.is_empty() {
        let decimal = as_number(whole, decimals);
        let parted = grouped(token).and_then(|digits| as_number(&digits, ""));
        match thousands {
            Thousands::Always => vec![parted.or(decimal)],
            Thousands::Perhaps => vec![decimal, parted],
            Thousands::Never => vec![decimal],
        }
    } else if others.contains(&last) {
        let one_kind = others.iter().all(|&c| c == last);
        let digits = grouped(token).filter(|_| one_kind);
        vec![digits.and_then(|digits| as_number(&digits, ""))]
    } else {
        vec![grouped(whole).and_then(|digits| as_number(&digits, decimals))]
    };
    found.into_iter().flatten().collect()
}

/// `value` without what a double loses in a change of units.
fn tidy(value: f64) -> f64 {
    (value * 1e6).round() / 1e6
}

/// A maker's or model's name that stands in the quote: a few words of one
/// line, and no sentence.
fn name(text: &str, quote: &str) -> Result<String, String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let name = words.join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME || words.len() > 6 {
        return Err(format!(
            "a name has 1 to 6 words and at most {MAX_NAME} characters"
        ));
    }
    if name.chars().any(char::is_control) || !name.chars().any(char::is_alphanumeric) {
        return Err("a name is letters and digits".into());
    }
    if Folded::of(quote).holds(&Folded::of(&name), false) != Holds::Whole {
        return Err("the quote does not hold this name".into());
    }
    Ok(name)
}

fn category(text: &str) -> Result<&'static str, String> {
    Category::ALL
        .into_iter()
        .map(category_name)
        .find(|name| *name == text)
        .ok_or_else(|| {
            let all: Vec<&str> = Category::ALL.into_iter().map(category_name).collect();
            format!("a category is one of {}", all.join(", "))
        })
}

/// A category as the spec writes it.
pub fn category_name(category: Category) -> &'static str {
    match category {
        Category::MotorBrushless => "motor_brushless",
        Category::MotorBrushed => "motor_brushed",
        Category::Esc => "esc",
        Category::Servo => "servo",
        Category::Receiver => "receiver",
        Category::Battery => "battery",
        Category::Wheel => "wheel",
        Category::Gear => "gear",
        Category::Spring => "spring",
        Category::Shock => "shock",
        Category::BallJoint => "ball_joint",
        Category::Differential => "differential",
        Category::DriveShaft => "drive_shaft",
        Category::Other => "other",
    }
}

/// The metric threads the app knows, the thinnest first.
fn threads() -> Vec<(String, Thread)> {
    crate::standard::builtin()
        .map(|parts| {
            parts
                .threads()
                .into_iter()
                .map(|(name, thread)| (name.to_string(), thread.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// The thread `text` names, as `M3` or `M3x0.5`, when the quote names it.
fn thread(text: &str, quote: &str) -> Result<String, String> {
    let known = threads();
    let wanted = Folded::of(text)
        .thread_at(0)
        .ok_or("a thread is named as M3 is")?;
    let quote = Folded::of(quote);
    let named = (0..quote.signs.len()).any(|at| quote.thread_at(at) == Some(wanted));
    if !named {
        return Err("the quote does not name this thread".into());
    }
    known
        .iter()
        .find(|(_, t)| t.d_mm == wanted)
        .map(|(name, _)| name.clone())
        .ok_or_else(|| {
            let all: Vec<&str> = known.iter().map(|(name, _)| name.as_str()).collect();
            format!("the app knows the threads {}", all.join(", "))
        })
}

// ---- Both side by side -------------------------------------------------------

/// The fields of the form the two files fill in.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Filled {
    /// By the name the form has for each: `envelope.diameter_mm`, or
    /// `mount.0.thread` for the first group of holes.
    pub fields: Vec<Field>,
    /// Where each row of holes is from.
    #[serde(skip)]
    pub rows: Vec<RowFrom>,
    /// What the datasheet says and no field took, such as the width of a
    /// round body.
    pub loose: Vec<Found>,
}

/// Where a row of mounting holes is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowFrom {
    /// This group of holes of the STEP file's side, from 0.
    File(usize),
    /// Only the datasheet has it: its group of this number, from 0.
    Datasheet(u32),
}

/// One field of the form.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Field {
    pub name: String,
    pub state: State,
    /// The values it could have. The first is the STEP file's, if it has one.
    pub offers: Vec<Offer>,
    /// The hole a screw is asked for, when its size alone does not say which.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hole_mm: Option<f64>,
}

/// Whether a field is filled in or waits for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// There is one value, and it goes in.
    Ready,
    /// There are several, and the user picks.
    Differs,
    /// There is one, which a model read from a picture: the user compares it
    /// with the page.
    Check,
    /// Neither file says it.
    Open,
}

/// One value a field could have, with where it comes from. One that comes
/// from neither file is what such a component usually has.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offer {
    pub value: Value,
    /// It was measured in the STEP file.
    pub measured: bool,
    /// Where the datasheet says it.
    pub places: Vec<Place>,
}

/// The fields as the values for them come in.
#[derive(Default)]
struct Slots<'f> {
    fields: BTreeMap<String, Slot<'f>>,
    rows: Vec<RowFrom>,
    loose: Vec<Found>,
}

#[derive(Default)]
struct Slot<'f> {
    /// What the STEP file says: one value, or each it could mean.
    measured: Vec<Value>,
    found: Vec<&'f Found>,
    hole_mm: Option<f64>,
    /// What such a component usually has, when neither file says it.
    usual: Option<Value>,
}

impl<'f> Slots<'f> {
    fn slot(&mut self, name: &str) -> &mut Slot<'f> {
        self.fields.entry(name.to_string()).or_default()
    }

    fn mm(&mut self, name: &str, value: impl Into<Option<f64>>) {
        if let Some(value) = value.into() {
            self.slot(name).measured.push(Value::Number(value));
        }
    }

    fn word(&mut self, name: &str, word: &str) {
        self.slot(name).measured.push(Value::Word(word.into()));
    }

    fn found(&mut self, name: &str, found: &'f Found) {
        self.slot(name).found.push(found);
    }
}

/// The fields of the form as `side` of the STEP file and the datasheet's
/// `found` fill them in. Either may be missing.
pub fn fill(side: Option<&MeasuredSide>, found: &[Found]) -> Filled {
    let mut slots = Slots::default();
    if let Some(side) = side {
        measured(&mut slots, side);
    }
    let turned = turned(side, found);
    for (i, one) in found.iter().enumerate() {
        if one.fact.of_holes() {
            continue;
        }
        if fits_body(side, found, one.fact) {
            slots.found(turned[i].unwrap_or(one.fact).field(), one);
        } else {
            slots.loose.push(one.clone());
        }
    }
    if side.is_none() {
        assumed(&mut slots, found);
    }
    holes(&mut slots, side, found);
    Filled {
        fields: slots
            .fields
            .into_iter()
            .map(|(name, slot)| slot.settled(name))
            .collect(),
        rows: slots.rows,
        loose: slots.loose,
    }
}

/// What the STEP file says of all but the mounting holes.
fn measured(slots: &mut Slots<'_>, side: &MeasuredSide) {
    match side.body {
        MeasuredBody::Cylinder {
            diameter_mm,
            length_mm,
            sinks_mm,
        } => {
            slots.word("envelope.shape", "cylinder");
            slots.mm("envelope.diameter_mm", diameter_mm);
            slots.mm("envelope.length_mm", length_mm);
            slots.mm("envelope.sinks_mm", sinks_mm);
        }
        MeasuredBody::Box {
            length_mm,
            width_mm,
            height_mm,
            sinks_mm,
        } => {
            slots.word("envelope.shape", "box");
            slots.mm("envelope.length_mm", length_mm);
            slots.mm("envelope.width_mm", width_mm);
            slots.mm("envelope.height_mm", height_mm);
            slots.mm("envelope.sinks_mm", sinks_mm);
        }
    }
    if let Some(ears) = &side.ears {
        slots.mm("flange.length_mm", ears.length_mm);
        slots.mm("flange.width_mm", ears.width_mm);
        slots.mm("flange.thickness_mm", ears.thickness_mm);
    }
    if let Some(boss) = &side.boss {
        slots.mm("boss.diameter_mm", boss.diameter_mm);
        slots.mm("boss.height_mm", boss.height_mm);
    }
    if let Some(shaft) = &side.shaft {
        slots.mm("shaft.diameter_mm", shaft.diameter_mm);
        slots.mm("shaft.length_mm", shaft.length_mm);
        slots.word("shaft.side", shaft_side(shaft.side));
        slots.mm("shaft.offset_mm", shaft.offset_mm);
        slots.mm("shaft.flat_mm", shaft.flat_mm);
        slots.mm("shaft.flat_length_mm", shaft.flat_length_mm);
    }
    if let Some(bore) = &side.bore {
        slots.mm("bore.diameter_mm", bore.diameter_mm);
    }
}

fn shaft_side(side: ShaftSide) -> &'static str {
    match side {
        ShaftSide::Mount => "mount",
        ShaftSide::Away => "away",
        ShaftSide::Both => "both",
    }
}

/// The body's shape and the shaft's side when there is a datasheet alone,
/// which names neither.
fn assumed(slots: &mut Slots<'_>, found: &[Found]) {
    let of = |wanted: fn(Fact) -> bool| found.iter().any(|f| wanted(f.fact));
    if of(|f| f.field().starts_with("envelope.")) {
        let shape = if is_box(found) { "box" } else { "cylinder" };
        slots.slot("envelope.shape").usual = Some(Value::Word(shape.into()));
    }
    if of(|f| f.field().starts_with("shaft.")) {
        let side = if is_servo(found) { "away" } else { "mount" };
        slots.slot("shaft.side").usual = Some(Value::Word(side.into()));
    }
}

/// Whether the datasheet speaks of a square body.
fn is_box(found: &[Found]) -> bool {
    found
        .iter()
        .any(|f| matches!(f.fact, Fact::BodyWidth | Fact::BodyHeight))
}

fn is_servo(found: &[Found]) -> bool {
    let servo = Value::Word(category_name(Category::Servo).into());
    found
        .iter()
        .any(|f| f.fact == Fact::Category && f.value == servo)
}

/// Whether a body of the shape there is has such a size.
fn fits_body(side: Option<&MeasuredSide>, found: &[Found], fact: Fact) -> bool {
    let square = side.map_or_else(
        || is_box(found),
        |side| matches!(side.body, MeasuredBody::Box { .. }),
    );
    match fact {
        Fact::BodyDiameter => !square,
        Fact::BodyWidth | Fact::BodyHeight => square,
        _ => true,
    }
}

/// Makers write the three sizes of a square body in any order. Where they
/// are the measured ones in another order, this says which each one is.
fn turned(side: Option<&MeasuredSide>, found: &[Found]) -> Vec<Option<Fact>> {
    const SIZES: [Fact; 3] = [Fact::BodyLength, Fact::BodyWidth, Fact::BodyHeight];
    const ORDERS: [[usize; 3]; 6] = [
        [0, 1, 2],
        [1, 0, 2],
        [0, 2, 1],
        [2, 1, 0],
        [1, 2, 0],
        [2, 0, 1],
    ];
    let same = vec![None; found.len()];
    let Some(MeasuredBody::Box {
        length_mm,
        width_mm,
        height_mm,
        ..
    }) = side.map(|side| &side.body)
    else {
        return same;
    };
    let real = [length_mm, width_mm, height_mm];
    let said: Vec<(usize, usize, f64)> = found
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let size = SIZES.iter().position(|s| *s == f.fact)?;
            match f.value {
                Value::Number(mm) => Some((i, size, mm)),
                Value::Word(_) => None,
            }
        })
        .collect();
    let order = ORDERS.into_iter().find(|order| {
        said.iter()
            .all(|&(_, size, mm)| (mm - real[order[size]]).abs() <= TURNED_MM)
    });
    let Some(order) = order else {
        return same;
    };
    let mut turned = same;
    for (i, size, _) in said {
        turned[i] = Some(SIZES[order[size]]);
    }
    turned
}

// ---- The mounting holes ------------------------------------------------------

/// What the datasheet says of one group of holes.
#[derive(Default)]
struct Group<'f> {
    found: Vec<&'f Found>,
}

impl<'f> Group<'f> {
    fn of(&self, fact: Fact) -> Vec<&'f Found> {
        self.found
            .iter()
            .filter(|f| f.fact == fact)
            .copied()
            .collect()
    }

    fn number(&self, fact: Fact) -> Option<f64> {
        self.of(fact).iter().find_map(|f| match f.value {
            Value::Number(n) => Some(n),
            Value::Word(_) => None,
        })
    }

    /// How far it is from the places of `holes`, or `None` when it does not
    /// say where its own are.
    fn off(&self, holes: &MeasuredHoles) -> Option<f64> {
        let circle = self.number(Fact::HolesCircle);
        let x = self.number(Fact::HolesSpacingX);
        let y = self.number(Fact::HolesSpacingY);
        let across = |x: Option<f64>, y: Option<f64>| x.unwrap_or(0.0).hypot(y.unwrap_or(0.0));
        let said = circle.or_else(|| (x.is_some() || y.is_some()).then(|| across(x, y)))?;
        let real = holes
            .pitch_circle_mm
            .unwrap_or_else(|| across(holes.spacing_x_mm, holes.spacing_y_mm));
        Some((said - real).abs())
    }
}

fn holes<'f>(slots: &mut Slots<'f>, side: Option<&MeasuredSide>, found: &'f [Found]) {
    let mut groups: BTreeMap<u32, Group<'f>> = BTreeMap::new();
    for one in found.iter().filter(|f| f.fact.of_holes()) {
        let group = groups.entry(one.holes.unwrap_or(0)).or_default();
        group.found.push(one);
    }
    let (numbers, mut groups): (Vec<u32>, Vec<Group<'f>>) = groups.into_iter().unzip();
    let rows = side.map_or(&[][..], |side| &side.holes);
    let rows = &rows[..rows.len().min(MAX_GROUPS)];

    // The nearest ones belong together first.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        for (r, row) in rows.iter().enumerate() {
            pairs.extend(group.off(row).map(|off| (off, g, r)));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut row_of: Vec<Option<usize>> = vec![None; groups.len()];
    let mut taken = vec![false; rows.len()];
    for (_, g, r) in pairs {
        if row_of[g].is_none() && !taken[r] {
            row_of[g] = Some(r);
            taken[r] = true;
        }
    }
    let ears = side.is_some_and(|side| side.ears.is_some());
    // "4 x M3" without a place is said of every hole there is.
    let of_all = groups.len() == 1 && row_of[0].is_none() && !rows.is_empty();
    for (r, row) in rows.iter().enumerate() {
        let group = if of_all {
            Some(0)
        } else {
            row_of.iter().position(|taken| *taken == Some(r))
        };
        let group = group.map(|g| &groups[g]);
        measured_row(slots, r, row, ears, group);
        slots.rows.push(RowFrom::File(r));
    }
    for (g, group) in groups.drain(..).enumerate() {
        if of_all || row_of[g].is_some() {
            continue;
        }
        if slots.rows.len() < MAX_GROUPS {
            read_row(slots, slots.rows.len(), &group, is_servo(found));
            slots.rows.push(RowFrom::Datasheet(numbers[g]));
        } else {
            slots.loose.extend(group.found.into_iter().cloned());
        }
    }
}

/// A group of holes the STEP file has, with what the datasheet says of it.
fn measured_row<'f>(
    slots: &mut Slots<'f>,
    r: usize,
    row: &MeasuredHoles,
    ears: bool,
    group: Option<&Group<'f>>,
) {
    let field = |key: &str| format!("mount.{r}.{key}");
    let threaded = threads_of(row.d_mm, true);
    let plain = (ears && row.through) || threaded.is_empty();
    let threads = if plain {
        threads_of(row.d_mm, false)
    } else {
        threaded
    };
    slots.word(&field("kind"), if plain { "plain" } else { "threaded" });
    let slot = slots.slot(&field("thread"));
    slot.hole_mm = Some(row.d_mm);
    slot.measured = threads.into_iter().map(Value::Word).collect();
    let (key, value) = if plain {
        ("diameter_mm", row.d_mm)
    } else {
        ("depth_mm", row.depth_mm)
    };
    slots.mm(&field(key), value);
    let circle = row.pitch_circle_mm;
    slots.word(
        &field("layout"),
        if circle.is_some() { "circle" } else { "grid" },
    );
    slots.mm(&field("pitch_circle_mm"), circle);
    slots.mm(
        &field("count"),
        row.count.filter(|_| circle.is_some()).map(f64::from),
    );
    slots.mm(&field("first_deg"), row.first_deg);
    slots.mm(&field("spacing_x_mm"), row.spacing_x_mm);
    slots.mm(&field("spacing_y_mm"), row.spacing_y_mm);

    let Some(group) = group else { return };
    let single = row.spacing_x_mm.is_none() || row.spacing_y_mm.is_none();
    let pair = circle.is_some() && row.count == Some(2);
    // A datasheet does not know which way the spec has X.
    let crossed = match (
        group.number(Fact::HolesSpacingX),
        group.number(Fact::HolesSpacingY),
    ) {
        (Some(x), Some(y)) => {
            let off = |a: f64, b: f64| {
                (a - row.spacing_x_mm.unwrap_or(0.0)).abs()
                    + (b - row.spacing_y_mm.unwrap_or(0.0)).abs()
            };
            off(y, x) < off(x, y)
        }
        (Some(_), None) => row.spacing_x_mm.is_none(),
        (None, Some(_)) => row.spacing_y_mm.is_none(),
        (None, None) => false,
    };
    let held = if circle.is_some() {
        row.count
    } else {
        Some(if single { 2 } else { 4 })
    };
    for &one in &group.found {
        let key = match one.fact {
            Fact::HolesThread => Some("thread"),
            Fact::HolesDepth if !plain => Some("depth_mm"),
            Fact::HolesDiameter if plain => Some("diameter_mm"),
            Fact::HolesCount if circle.is_some() => Some("count"),
            // The rectangle says how many there are.
            Fact::HolesCount if one.value == Value::Number(f64::from(held.unwrap_or(0))) => {
                continue;
            }
            Fact::HolesCircle if circle.is_some() => Some("pitch_circle_mm"),
            Fact::HolesCircle if single => Some(if row.spacing_x_mm.is_some() {
                "spacing_x_mm"
            } else {
                "spacing_y_mm"
            }),
            // Two holes across a round body: their distance is the circle.
            Fact::HolesSpacingX | Fact::HolesSpacingY if pair => Some("pitch_circle_mm"),
            Fact::HolesSpacingX if circle.is_none() && !crossed => Some("spacing_x_mm"),
            Fact::HolesSpacingY if circle.is_none() && !crossed => Some("spacing_y_mm"),
            Fact::HolesSpacingX if circle.is_none() => Some("spacing_y_mm"),
            Fact::HolesSpacingY if circle.is_none() => Some("spacing_x_mm"),
            _ => None,
        };
        match key {
            Some(key) => slots.found(&field(key), one),
            None => slots.loose.push(one.clone()),
        }
    }
}

/// A group of holes only the datasheet has.
fn read_row<'f>(slots: &mut Slots<'f>, r: usize, group: &Group<'f>, servo: bool) {
    let field = |key: &str| format!("mount.{r}.{key}");
    let has = |fact: Fact| !group.of(fact).is_empty();
    let grid = !has(Fact::HolesCircle) && (has(Fact::HolesSpacingX) || has(Fact::HolesSpacingY));
    let plain = !has(Fact::HolesDepth) && (has(Fact::HolesDiameter) || servo);
    let word = |yes: bool, a: &str, b: &str| Some(Value::Word(if yes { a } else { b }.into()));
    slots.slot(&field("layout")).usual = word(grid, "grid", "circle");
    slots.slot(&field("kind")).usual = word(plain, "plain", "threaded");
    slots.slot(&field("thread"));
    let four = has(Fact::HolesSpacingX) && has(Fact::HolesSpacingY);
    for &one in &group.found {
        let key = match one.fact {
            Fact::HolesThread => Some("thread"),
            Fact::HolesDepth if !plain => Some("depth_mm"),
            Fact::HolesDiameter if plain => Some("diameter_mm"),
            Fact::HolesCount if !grid => Some("count"),
            Fact::HolesCount if one.value == Value::Number(if four { 4.0 } else { 2.0 }) => {
                continue;
            }
            Fact::HolesCircle if !grid => Some("pitch_circle_mm"),
            Fact::HolesSpacingX if grid => Some("spacing_x_mm"),
            Fact::HolesSpacingY if grid => Some("spacing_y_mm"),
            _ => None,
        };
        match key {
            Some(key) => slots.found(&field(key), one),
            None => slots.loose.push(one.clone()),
        }
    }
}

/// The widest clearance hole of each thread, the coarse series of ISO 273,
/// and the narrowest, its fine one, in mm.
const CLEARANCE_MM: [(f64, f64, f64); 7] = [
    (2.0, 2.2, 2.6),
    (2.5, 2.7, 3.1),
    (3.0, 3.2, 3.6),
    (4.0, 4.3, 4.8),
    (5.0, 5.3, 5.8),
    (6.0, 6.4, 7.0),
    (8.0, 8.4, 10.0),
];

/// How far a drawn hole may be off a size of the standard, in mm.
const DRAWN_MM: f64 = 0.02;

/// The screws a hole of `d` could be for, the likeliest first. Makers draw a
/// threaded hole as wide as its core, which is what a tap drill leaves
/// (ISO 965-1), or as wide as the screw. 2.5 mm is both M3's core and M2.5
/// itself, so there may be two.
fn threads_of(d: f64, threaded: bool) -> Vec<String> {
    let mut likely: Vec<(u8, String)> = Vec::new();
    for (name, thread) in threads() {
        let nominal = (d - thread.d_mm).abs() <= DRAWN_MM;
        let rank = if threaded {
            // The basic minor diameter, and the tolerance above it (6H).
            let core = thread.d_mm - 1.082_53 * thread.pitch_mm;
            let is_core = d >= core - DRAWN_MM && d <= core + 0.28 * thread.pitch_mm;
            is_core.then_some(0).or(nominal.then_some(1))
        } else {
            CLEARANCE_MM
                .iter()
                .find(|(screw, _, _)| *screw == thread.d_mm)
                .and_then(|&(screw, fine, coarse)| {
                    let clear = d >= fine - DRAWN_MM && d <= coarse + DRAWN_MM;
                    clear
                        .then_some(0)
                        .or((d >= screw - DRAWN_MM && d < fine).then_some(1))
                })
        };
        likely.extend(rank.map(|rank| (rank, name)));
    }
    likely.sort_by_key(|(rank, _)| *rank);
    likely.into_iter().map(|(_, name)| name).collect()
}

// ---- One field ---------------------------------------------------------------

impl Slot<'_> {
    fn settled(self, name: String) -> Field {
        let mut offers: Vec<Offer> = self
            .measured
            .iter()
            .map(|value| Offer {
                value: value.clone(),
                measured: true,
                places: Vec::new(),
            })
            .collect();
        // What can be read in two ways comes last: another place may settle it.
        let (mut sure, unsure): (Vec<&Found>, Vec<&Found>) =
            self.found.iter().partition(|f| f.also.is_none());
        sure.extend(unsure);
        for one in sure {
            let known = [Some(&one.value), one.also.as_ref()]
                .into_iter()
                .flatten()
                .find_map(|value| offers.iter().position(|o| agrees(o, value, one.fine)));
            let at = match known {
                Some(at) => at..at + 1,
                None => {
                    let first = offers.len();
                    let read = std::iter::once(&one.value).chain(&one.also);
                    offers.extend(read.map(|value| Offer {
                        value: value.clone(),
                        measured: false,
                        places: Vec::new(),
                    }));
                    first..offers.len()
                }
            };
            for offer in &mut offers[at] {
                if !offer.places.contains(&one.place) {
                    offer.places.push(one.place.clone());
                }
            }
        }
        // Of the screws a hole could be for, the datasheet names one. One
        // that does not fit the hole settles nothing.
        if self.measured.len() > 1 && offers.iter().any(|o| o.measured && !o.places.is_empty()) {
            offers.retain(|o| !o.places.is_empty());
        }
        let state = match offers.as_slice() {
            [] => State::Open,
            [one] if !one.measured && one.places.iter().all(|p| p.from_picture) => State::Check,
            [_] => State::Ready,
            _ => State::Differs,
        };
        match self.usual {
            Some(usual) if offers.is_empty() => Field {
                name,
                state: State::Ready,
                offers: vec![Offer {
                    value: usual,
                    measured: false,
                    places: Vec::new(),
                }],
                hole_mm: None,
            },
            _ => Field {
                name,
                state,
                offers,
                hole_mm: self.hole_mm.filter(|_| state != State::Ready),
            },
        }
    }
}

/// Whether `value` is the one of `offer`. The datasheet's is off a measured one
/// by up to `fine`, half of its last printed digit.
fn agrees(offer: &Offer, value: &Value, fine: f64) -> bool {
    match (&offer.value, value) {
        (Value::Number(a), Value::Number(b)) => {
            let fine = if offer.measured {
                fine.min(SAME_MM)
            } else {
                0.0
            };
            (a - b).abs() <= fine + 1e-6
        }
        (a, b) => a == b,
    }
}

// ---- Once the user saves -----------------------------------------------------

/// The key of the STEP file among a component's sources.
pub const MODEL_FILE: &str = "model-file";
/// The key of a datasheet's page is this and its number.
pub const SHEET_PAGE: &str = "datasheet-p";

/// Has each group of `component` name the files as its source whose values
/// are all what `filled` offered. A value the user typed takes the group's
/// source away. `url` is where the files can be had, or empty, and `day` the
/// day of the reading. The files' own names are not kept.
pub fn cite(component: &mut Component, filled: &Filled, url: &str, day: &str) {
    if let Some(cite) = sources_of(filled, "envelope", &component.envelope) {
        component.envelope.cite = cite;
    }
    macro_rules! groups {
        ($($group:ident),+) => {
            $(if let Some(group) = &mut component.$group
                && let Some(cite) = sources_of(filled, stringify!($group), &*group)
            {
                group.cite = cite;
            })+
        };
    }
    groups!(flange, boss, shaft, bore, mass, electrical);
    if let Some(mount) = &mut component.mount {
        // The user may have taken a row out, so each looks for its own.
        let rows: Option<Vec<Vec<String>>> = mount
            .holes
            .iter()
            .map(|row| (0..MAX_GROUPS).find_map(|r| sources_of(filled, &format!("mount.{r}"), row)))
            .collect();
        if let Some(rows) = rows {
            let all: BTreeSet<String> = rows.into_iter().flatten().collect();
            mount.cite = all.into_iter().collect();
        }
    }
    let used: BTreeSet<String> = component
        .provenance()
        .into_iter()
        .flat_map(|(_, _, cite)| cite.iter().cloned())
        .collect();
    for key in used {
        let title = match key.strip_prefix(SHEET_PAGE) {
            Some(page) => format!("The maker's datasheet, page {page}"),
            None if key == MODEL_FILE => "The maker's 3D model (STEP)".to_string(),
            None => continue,
        };
        component.sources.insert(
            key,
            Source {
                title,
                url: url.to_string(),
                checked: day.to_string(),
            },
        );
    }
}

/// The keys of the sources that say every value of `group`, or `None` when
/// one of them is not what `filled` offers.
fn sources_of(filled: &Filled, name: &str, group: &impl Serialize) -> Option<Vec<String>> {
    let Ok(serde_json::Value::Object(values)) = serde_json::to_value(group) else {
        return None;
    };
    let mut keys = BTreeSet::new();
    for (key, value) in values {
        if matches!(key.as_str(), "measured" | "cite") {
            continue;
        }
        let field = format!("{name}.{key}");
        let field = filled.fields.iter().find(|f| f.name == field)?;
        let offer = field.offers.iter().find(|offer| match &offer.value {
            Value::Number(n) => value.as_f64() == Some(*n),
            Value::Word(word) => value.as_str() == Some(word),
        })?;
        if offer.measured {
            keys.insert(MODEL_FILE.to_string());
        }
        keys.extend(
            offer
                .places
                .iter()
                .map(|p| format!("{SHEET_PAGE}{}", p.page)),
        );
    }
    (!keys.is_empty()).then(|| keys.into_iter().collect())
}

#[cfg(test)]
mod tests;
