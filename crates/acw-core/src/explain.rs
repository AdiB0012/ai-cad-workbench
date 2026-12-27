//! What the rules engine drew for a feature, and why each number is what it
//! is (F-208): the standard part, the rows of the fit table with their
//! calibration, and the terms that add up to each number.
//!
//! [`crate::rebuild::part_build`] sizes a part's holes and joints; this
//! module takes those same sizes apart again. So the answer is always about
//! the part as it is built now, and no number is worked out twice.

use acw_rules::feedback::FitBasis;
use acw_rules::fit::FitTable;
use acw_rules::snap::HookSize;
use acw_rules::source::titles;
use acw_rules::worked::{self, Row, Term, What, Worked};
use acw_rules::{hole, standard};

use crate::error::Error;
use crate::fits::{FitPoint, FitSize, FitUse, Fits, TailUse};
use crate::params::Evaluation;
use crate::rebuild::part_build;
use crate::state::ProjectState;

/// The numbers the rules engine gave one feature.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The feature's id.
    pub feature: String,
    pub rule: Rule,
    /// The standard part it is made for, by its name in the tables, such as
    /// `M3x5.7` for the insert `M3` stands for.
    pub standard: Option<String>,
    pub numbers: Vec<Worked>,
    /// The rows of the fit table it uses, as it uses them.
    pub rows: Vec<Row>,
    /// Which fit table they are from. `None` where none decides a number.
    pub fit: Option<Fit>,
    /// A snap fit's hook: how far its arm bends, and may.
    pub hook: Option<HookSize>,
}

/// The rule that turned the feature's inputs into numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// A hole by kind.
    Hole(hole::HoleKind),
    /// A plain hole that the user's own print corrected (F-904).
    CorrectedHole,
    Pin,
    AlignmentPin,
    Dovetail,
    SnapCatch,
    SnapHook,
    SplitJoint,
    /// The bore of a printed gear for its shaft (F-410).
    GearBore,
    /// The tail of a wing in a sketch (F-101).
    WingTail,
}

impl Rule {
    /// The rule's name in an answer.
    pub fn name(self) -> &'static str {
        match self {
            Self::Hole(kind) => kind.name(),
            Self::CorrectedHole => "corrected_hole",
            Self::Pin => "pin",
            Self::AlignmentPin => "alignment_pin",
            Self::Dovetail => "dovetail",
            Self::SnapCatch => "snap_catch",
            Self::SnapHook => "snap_hook",
            Self::SplitJoint => "split_joint",
            Self::GearBore => "gear_bore",
            Self::WingTail => "wing_tail",
        }
    }
}

/// The fit table a feature takes its fit from.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// The target whose table it is, by its name in `targets.lock`.
    pub target: String,
    /// Such as `default:bambu-lab-p1s/pla`, see [`FitUse::fit_source`].
    pub source: String,
    pub calibrated: bool,
    /// The user's own print corrected this one feature (F-904).
    pub own: bool,
}

/// What the rules engine drew for each feature of part `id`, in the order
/// the part is built. Empty for a part without such a feature, and an error
/// for one whose graph the core refuses: it has no numbers then.
pub fn drawn(state: &ProjectState, id: &str, values: &Evaluation) -> Result<Vec<Drawn>, Error> {
    let Some(built) = part_build(state, id, values)? else {
        return Ok(Vec::new());
    };
    let fits = Fits::of_part(state, id);
    let refused = |e: acw_rules::Error| Error::Feature {
        part: id.to_string(),
        feature: String::new(),
        field: String::new(),
        message: e.to_string(),
        slip: false,
        why: None,
    };
    let point = |feature: &str| built.points.iter().find(|p| p.feature == feature);
    let mut all = Vec::new();
    if let Fits::Table {
        target,
        printer,
        table,
        ..
    } = &fits
    {
        for used in &built.fits {
            all.push(sized(used, point(&used.feature), table).map_err(refused)?);
        }
        let corrected = built.points.iter().filter(|p| p.own && !p.basis.from_table);
        all.extend(corrected.map(|p| {
            let source = format!("fit_report:{printer}/{}", table.material);
            corrected_hole(p, target, source)
        }));
    }
    all.extend(built.arms.into_iter().map(|arm| Drawn {
        feature: arm.feature,
        rule: Rule::SnapHook,
        standard: None,
        numbers: vec![Worked::sum(
            "thickness_mm",
            arm.size.thickness_mm,
            Vec::new(),
        )],
        rows: Vec::new(),
        fit: None,
        hook: Some(arm.size),
    }));
    for tail in built.tails.iter().filter(|tail| !tail.given) {
        // One number for a sketch: the thickest tail in it, which has the
        // wall where any of them has.
        let of_sketch = |t: &&TailUse| !t.given && t.feature == tail.feature;
        let thicker = |t: &TailUse| t.thickness_mm > tail.thickness_mm;
        let first = all
            .iter()
            .all(|drawn: &Drawn| drawn.feature != tail.feature);
        if first && !built.tails.iter().filter(of_sketch).any(thicker) {
            all.push(wing_tail(tail, &fits));
        }
    }
    let order = |feature: &str| {
        let features = built.request["features"].as_array();
        features.and_then(|all| all.iter().position(|f| f["id"].as_str() == Some(feature)))
    };
    all.sort_by_key(|drawn| order(&drawn.feature));
    Ok(all)
}

/// A feature sized from `table`, or from it with the correction of its own
/// that `point` names.
fn sized(
    used: &FitUse,
    point: Option<&FitPoint>,
    table: &FitTable,
) -> Result<Drawn, acw_rules::Error> {
    let own = point.filter(|_| used.own).map(|p| &p.basis);
    let table = match own {
        Some(FitBasis {
            value,
            at_mm,
            per_side_mm,
            ..
        }) => &table.with_value(*value, *at_mm, *per_side_mm),
        None => table,
    };
    let parts = standard::builtin()?;
    let (rule, standard, numbers) = match &used.size {
        FitSize::Hole(size) => (
            Rule::Hole(size.kind),
            Some(size.part.clone()),
            worked::hole(size, parts, table)?,
        ),
        FitSize::Pin(size) => {
            let rule = match size.kind {
                acw_rules::joint::PinKind::Joint => Rule::Pin,
                acw_rules::joint::PinKind::Alignment => Rule::AlignmentPin,
            };
            (rule, None, worked::pin(size, table))
        }
        FitSize::SnapCatch(size) => (Rule::SnapCatch, None, worked::catch(size, table)),
        FitSize::Dovetail(_) => (Rule::Dovetail, None, plain(&used.size)),
        FitSize::Split(_) => (Rule::SplitJoint, None, plain(&used.size)),
        FitSize::Bore(size) => (Rule::GearBore, None, worked::bore(size, table)),
    };
    let held_mm = match &used.size {
        FitSize::Hole(size) => size.held_mm,
        FitSize::Bore(size) => size.shaft_mm,
        // A clearance is the same at every size.
        _ => 0.0,
    };
    let rows = used.size.uses().iter();
    Ok(Drawn {
        feature: used.feature.clone(),
        rule,
        standard,
        numbers,
        rows: rows
            .map(|value| worked::row(*value, held_mm, table))
            .collect::<Result<_, _>>()?,
        fit: Some(Fit {
            target: used.target.clone(),
            source: used.fit_source.clone(),
            calibrated: used.is_calibrated(),
            own: used.own,
        }),
        hook: None,
    })
}

/// A plain hole with a correction: the design gives it its size, and the
/// user's own print the rest (F-904).
fn corrected_hole(point: &FitPoint, target: &str, source: String) -> Drawn {
    let basis = &point.basis;
    let terms = vec![
        Term::new(What::Given, 1.0, basis.at_mm),
        Term::new(What::Correction, 2.0, basis.per_side_mm),
    ];
    Drawn {
        feature: point.feature.clone(),
        rule: Rule::CorrectedHole,
        standard: None,
        numbers: vec![Worked::sum("diameter_mm", basis.drawn_mm, terms)],
        rows: Vec::new(),
        fit: Some(Fit {
            target: target.to_string(),
            source,
            calibrated: true,
            own: true,
        }),
        hook: None,
    }
}

/// The tail of a wing that the design gives none: the thinnest wall that
/// prints. It has no sum where the published tail is thicker, or the profile
/// has no room for the wall.
fn wing_tail(tail: &TailUse, fits: &Fits) -> Drawn {
    let terms = match fits {
        Fits::Table {
            material, wall_mm, ..
        } if tail.thickness_mm == *wall_mm => {
            let wall = &material.min_wall;
            let lines = f64::from(wall.perimeters);
            let line = Term::new(What::LineWidth, lines, wall_mm / lines);
            vec![line.from(titles(&material.sources, &wall.cite))]
        }
        _ => Vec::new(),
    };
    Drawn {
        feature: tail.feature.clone(),
        rule: Rule::WingTail,
        standard: None,
        numbers: vec![Worked::sum("trailing_edge_mm", tail.thickness_mm, terms)],
        rows: Vec::new(),
        fit: None,
        hook: None,
    }
}

/// The numbers of a joint that are no plain sums.
fn plain(size: &FitSize) -> Vec<Worked> {
    let numbers = size.numbers().into_iter();
    numbers
        .map(|(name, mm)| Worked::sum(name, mm, Vec::new()))
        .collect()
}
