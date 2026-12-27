//! How a number of the rules engine comes about (F-208): the terms that add
//! up to it, each with where its value was published.
//!
//! [`crate::hole`] and [`crate::joint`] answer with finished numbers, which
//! is what the worker takes (AD-04). A user who asks why a hole is 4.4 mm
//! wide wants the sum: the 4 mm the insert's maker asks for, and twice the
//! 0.2 mm a printed hole of that size shrinks by. This module takes a
//! finished size apart again, with the same tables. It works out no size of
//! its own: a test holds every sum against the number it explains.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{self, DefaultFits, FitClass, FitTable, StandIn};
use crate::gear::BoreSize;
use crate::hole::{
    FitValue, HoleKind, HoleSize, SEAT_INTERFERENCE_MM, SEAT_SOURCES, TAPPED_ENGAGEMENT_D,
    TAPPED_SOURCE,
};
use crate::joint::{PinEnd, PinSize};
use crate::snap::CatchSize;
use crate::source::titles;
use crate::standard::{NutStyle, StandardParts};

/// A number, and what it is made of.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Worked {
    /// Its name with its unit, such as `diameter_mm` or `max_deg`.
    pub name: &'static str,
    pub value: f64,
    /// What adds up to it. Empty for a number that is no sum, such as the
    /// width of a dovetail's slot at its floor.
    pub terms: Vec<Term>,
}

/// One term of a sum: `times` the value of `what`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Term {
    pub what: What,
    pub times: f64,
    /// In the unit of the number it belongs to, for one.
    pub value: f64,
    /// Where the value was published, by title. Empty for a value of the
    /// fit table, whose row says where it comes from, for one the design
    /// gives, and for one of the target's nozzle.
    pub sources: Vec<String>,
}

/// What a term is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The size the design gives, such as a pin's own diameter.
    Given,
    /// A screw's nominal diameter.
    Thread,
    /// The distance from one turn of its thread to the next.
    Pitch,
    /// The hole a heat insert's maker asks for.
    InsertHole,
    /// How deep that hole is, at least.
    InsertDepth,
    /// A nut's width across flats.
    NutFlats,
    NutHeight,
    BearingOuter,
    BearingWidth,
    /// The middle of the openings a bearing's shoulder may have.
    BearingShoulder,
    /// How much tighter than its bearing a seat is drawn.
    SeatPress,
    /// The fit table's rows.
    Press,
    Sliding,
    Loose,
    HoleShrink,
    /// What the user's print showed for this one feature (F-904).
    Correction,
    /// The target's nozzle.
    Nozzle,
    /// How wide the target's print settings draw a line.
    LineWidth,
    /// The thinnest layer of the target's nozzle.
    Layer,
    /// A value taken as it was published.
    Published,
}

impl From<FitValue> for What {
    fn from(value: FitValue) -> Self {
        match value {
            FitValue::Press => Self::Press,
            FitValue::Sliding => Self::Sliding,
            FitValue::Loose => Self::Loose,
            FitValue::HoleShrink => Self::HoleShrink,
        }
    }
}

impl Worked {
    /// A number that is the sum of `terms`.
    pub fn sum(name: &'static str, value: f64, terms: Vec<Term>) -> Self {
        Self { name, value, terms }
    }
}

impl Term {
    pub fn new(what: What, times: f64, value: f64) -> Self {
        Self {
            what,
            times,
            value: fine(value),
            sources: Vec::new(),
        }
    }

    #[must_use]
    pub fn from(mut self, sources: Vec<String>) -> Self {
        self.sources = sources;
        self
    }
}

/// A row of a fit table as one feature uses it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Row {
    pub value: FitValue,
    /// What the row holds, in mm per side.
    pub table_mm: f64,
    /// What the feature takes from it, in mm per side: the hole shrink is
    /// another one at another size.
    pub per_side_mm: f64,
    /// The size the hole shrink is taken at. `None` for a clearance, which
    /// is the same at every size.
    pub at_mm: Option<f64>,
    /// What stands in for the row in a calibrated table whose coupon has
    /// not measured it.
    pub stand_in: Option<StandIn>,
    /// Where a default was published, by title. Empty once the user's own
    /// print or coupon decides the row.
    pub sources: Vec<String>,
}

/// How each number of `size` comes about. `table` is the one it was sized
/// from, with a correction of its own already in it.
pub fn hole(
    size: &HoleSize,
    parts: &StandardParts,
    table: &FitTable,
) -> Result<Vec<Worked>, Error> {
    let name = size.part.as_str();
    let shrink = |d_mm: f64| Term::new(What::HoleShrink, 2.0, table.hole_shrink_at_mm(d_mm));
    let loose = || Term::new(What::Loose, 2.0, table.loose_mm);
    let mut rest = Vec::new();
    let (diameter, depth) = match size.kind {
        HoleKind::Clearance => {
            let (_, thread) = parts.thread(name)?;
            let sources = parts.thread_sources(thread);
            let screw = Term::new(What::Thread, 1.0, thread.d_mm).from(sources);
            (vec![screw, loose()], Vec::new())
        }
        HoleKind::HeatInsert => {
            let (_, insert) = parts.insert(name)?;
            let sources = parts.insert_sources(insert);
            let asked = Term::new(What::InsertHole, 1.0, insert.hole_d_mm).from(sources.clone());
            let depth = Term::new(What::InsertDepth, 1.0, insert.hole_depth_mm).from(sources);
            (vec![asked, shrink(insert.hole_d_mm)], vec![depth])
        }
        HoleKind::Tapped => {
            let (_, thread) = parts.thread(name)?;
            let sources = parts.thread_sources(thread);
            let depth = Term::new(What::Thread, TAPPED_ENGAGEMENT_D, thread.d_mm);
            let diameter = vec![
                Term::new(What::Thread, 1.0, thread.d_mm).from(sources.clone()),
                Term::new(What::Pitch, -1.0, thread.pitch_mm).from(sources),
                shrink(size.held_mm),
            ];
            (diameter, vec![depth.from(vec![TAPPED_SOURCE.to_string()])])
        }
        HoleKind::CaptiveNut => {
            let (_, thread) = parts.thread(name)?;
            let (_, nut) = parts.nut(NutStyle::Hex, name)?;
            if let Some(pocket) = size.nut {
                let sources = parts.nut_sources(nut);
                let flats = Term::new(What::NutFlats, 1.0, nut.flats_mm).from(sources.clone());
                let flats = vec![flats, shrink(nut.flats_mm)];
                rest.push(Worked::sum("nut_flats_mm", pocket.flats_mm, flats));
                let height = Term::new(What::NutHeight, 1.0, nut.height_mm).from(sources);
                rest.push(Worked::sum("nut_depth_mm", pocket.depth_mm, vec![height]));
            }
            let sources = parts.thread_sources(thread);
            let screw = Term::new(What::Thread, 1.0, thread.d_mm).from(sources);
            (vec![screw, loose()], Vec::new())
        }
        HoleKind::BearingSeat => {
            let (_, bearing) = parts.bearing(name)?;
            let sources = parts.bearing_sources(bearing);
            if let (Some(opening), Some(shoulder)) = (size.opening_d_mm, bearing.shoulder_mm) {
                let middle = (shoulder.min + shoulder.max) / 2.0;
                let open = Term::new(What::BearingShoulder, 1.0, middle).from(sources.clone());
                let terms = vec![open, shrink(middle)];
                rest.push(Worked::sum("opening_d_mm", opening, terms));
            }
            let depth = Term::new(What::BearingWidth, 1.0, bearing.width_mm).from(sources.clone());
            let diameter = vec![
                Term::new(What::BearingOuter, 1.0, bearing.outer_d_mm).from(sources),
                shrink(bearing.outer_d_mm),
                Term::new(What::SeatPress, -2.0, SEAT_INTERFERENCE_MM)
                    .from(SEAT_SOURCES.map(str::to_string).to_vec()),
            ];
            (diameter, vec![depth])
        }
    };
    let mut all = vec![Worked::sum("diameter_mm", size.diameter_mm, diameter)];
    if let Some(depth_mm) = size.depth_mm {
        all.push(Worked::sum("depth_mm", depth_mm, depth));
    }
    all.append(&mut rest);
    Ok(all)
}

/// How the numbers of a printed gear's bore come about (F-410): the shaft,
/// the hole shrink at its size and the room the fit leaves.
pub fn bore(size: &BoreSize, table: &FitTable) -> Vec<Worked> {
    let shrink = table.hole_shrink_at_mm(size.shaft_mm);
    let sum = |name, value, given| {
        let mut terms = vec![
            Term::new(What::Given, 1.0, given),
            Term::new(What::HoleShrink, 2.0, shrink),
        ];
        match size.fit {
            FitClass::Press => terms.push(
                Term::new(What::SeatPress, -2.0, SEAT_INTERFERENCE_MM)
                    .from(SEAT_SOURCES.map(str::to_string).to_vec()),
            ),
            FitClass::Sliding => {}
            FitClass::Loose => {
                terms.push(Term::new(What::Loose, 2.0, table.loose_mm));
                terms.push(Term::new(What::Sliding, -2.0, table.sliding_mm));
            }
        }
        Worked::sum(name, value, terms)
    };
    let mut all = vec![sum("bore.diameter_mm", size.diameter_mm, size.shaft_mm)];
    if let Some((across, value)) = size.across_mm.zip(size.across_flat_mm) {
        all.push(sum("bore.across_flat_mm", value, across));
    }
    all
}

/// How the numbers of a pin's hole come about. A pin itself is built as the
/// design gives it, so there is nothing to take apart.
pub fn pin(size: &PinSize, table: &FitTable) -> Vec<Worked> {
    if size.end == PinEnd::Pin {
        return Vec::new();
    }
    let sum = grown(size.uses.first(), table);
    let mut all = vec![
        sum("diameter_mm", size.diameter_mm, 2.0),
        sum("length_mm", size.length_mm, 1.0),
    ];
    if let Some(chamfer) = size.chamfer_mm {
        all.push(Worked::sum("chamfer_mm", chamfer, Vec::new()));
    }
    all
}

/// How the numbers of a snap fit's catch come about: the hook, and the
/// clearance around it.
pub fn catch(size: &CatchSize, table: &FitTable) -> Vec<Worked> {
    let sum = grown(size.uses.first(), table);
    vec![
        sum("width_mm", size.width_mm, 2.0),
        // How far the hook's lead runs is no size the design gives.
        Worked::sum("length_mm", size.length_mm, Vec::new()),
        sum("depth_mm", size.depth_mm, 1.0),
    ]
}

/// A size of the design, made larger by some times the clearance `fit`.
fn grown(fit: Option<&FitValue>, table: &FitTable) -> impl Fn(&'static str, f64, f64) -> Worked {
    let clearance = fit.map(|value| (What::from(*value), value.mm(table)));
    move |name, value, times| {
        let terms = clearance.map_or_else(Vec::new, |(what, mm)| {
            vec![
                Term::new(What::Given, 1.0, value - times * mm),
                Term::new(what, times, mm),
            ]
        });
        Worked::sum(name, value, terms)
    }
}

/// The row `value` of `table`, as a feature of the size `at_mm` uses it. The
/// size counts for the hole shrink alone.
pub fn row(value: FitValue, at_mm: f64, table: &FitTable) -> Result<Row, Error> {
    let shrinks = value == FitValue::HoleShrink;
    Ok(Row {
        value,
        table_mm: fine(value.mm(table)),
        per_side_mm: fine(if shrinks {
            table.hole_shrink_at_mm(at_mm)
        } else {
            value.mm(table)
        }),
        at_mm: shrinks.then(|| fine(at_mm)),
        stand_in: table.not_measured.get(&value).copied(),
        sources: published(value, table)?,
    })
}

/// Where the default in the row `value` of `table` was published, by title.
/// Empty for a row with the user's own value, and for a project that
/// pinned an earlier default than the app ships now (AD-13): its value is not
/// what the sources say today.
fn published(value: FitValue, table: &FitTable) -> Result<Vec<String>, Error> {
    let own = table.is_calibrated() && table.not_measured.get(&value) != Some(&StandIn::Default);
    if own {
        return Ok(Vec::new());
    }
    let Some(DefaultFits {
        materials, sources, ..
    }) = fit::builtin_fits(&table.printer)?
    else {
        return Ok(Vec::new());
    };
    let Some(defaults) = materials.get(&table.material) else {
        return Ok(Vec::new());
    };
    let cited = match value {
        FitValue::Press => &defaults.press,
        FitValue::Sliding => &defaults.sliding,
        FitValue::Loose => &defaults.loose,
        FitValue::HoleShrink => &defaults.hole_shrink,
    };
    if cited.mm != value.mm(table) {
        return Ok(Vec::new());
    }
    Ok(titles(&sources, &cited.cite))
}

/// `value` to a tenth of a micrometre: a term is added up twice at most, so
/// the sum that shows is right to the micrometre a size is kept to.
fn fine(value: f64) -> f64 {
    (value * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests;
