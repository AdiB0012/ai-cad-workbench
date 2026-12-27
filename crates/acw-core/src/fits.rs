//! The fit table a part's holes by kind, pin holes, dovetail slots and
//! snap-fit catches take their numbers from (F-503, AD-13), and what each
//! one took. A snap fit's arm takes the strength of the target's material,
//! which the table comes with.
//!
//! A part builds with its manufacturing target: its own, or the project's
//! default (F-800). `targets.lock` pins the target's fit table, values
//! included, so the same files build the same holes on any machine. The
//! core reads it from there each time it makes a part's rebuild request,
//! and the rules engine turns a kind and a size into numbers
//! ([`acw_rules::hole`]). The worker receives only those numbers (AD-04).
//!
//! `targets.lock` is part of the project, and anyone may have edited it.
//! A table is used only when it keeps its rules and belongs to the
//! target's printer and material: the printer's id, or the built-in printer
//! an imported one names in `fit_printer`, and the material's fit key
//! (F-501), as `acw-print` checks a target. Otherwise a hole by kind is
//! refused, naming the reason. The printer profile's other rules are
//! checked where targets are set and summarised (`acw-print`): they decide
//! no hole size.

use acw_rules::Material;
use acw_rules::feedback::FitBasis;
use acw_rules::fit::FitTable;
use acw_rules::gear::BoreSize;
use acw_rules::hole::{self, FitValue, HoleSize};
use acw_rules::joint::{DovetailSize, PinSize};
use acw_rules::snap::{CatchSize, HookSize};
use acw_rules::split::SplitSize;
use serde::Deserialize as _;
use serde_json::Value;

use crate::state::ProjectState;

/// Where a part's holes by kind take their numbers from.
#[derive(Debug, Clone, PartialEq)]
pub enum Fits {
    /// The fit table of the part's target, by the target's name in
    /// `targets.lock`, with the target's material, whose strength a snap
    /// fit's arm takes, and the id of its printer, which a feature's own
    /// correction holds for (F-904). An imported printer's id is not the
    /// one its default table names.
    Table {
        target: String,
        printer: String,
        table: FitTable,
        material: Box<Material>,
        /// How thick a sacrificial bridge or a step of a seat's shoulder
        /// is (F-505): a layer of the target's print settings.
        layer_mm: f64,
        /// The diameter of the target's nozzle.
        nozzle_mm: f64,
        /// The thinnest wall that prints: the perimeters the material needs,
        /// as wide as the target's nozzle lays them (F-504).
        wall_mm: f64,
    },
    /// Why the part has no fit table to use, as the end of a sentence:
    /// such as "part \"plate\" has no manufacturing target".
    Missing(String),
}

impl Fits {
    /// The fit table of the target part `id` of `state` is made for.
    pub fn of_part(state: &ProjectState, id: &str) -> Self {
        let Some(name) = state.target_of(id) else {
            return Self::Missing(format!(
                "part {id:?} has no manufacturing target, and the project has no default; \
                 set_target gives it one"
            ));
        };
        let Some(value) = state.target(name) else {
            return Self::Missing(format!(
                "part {id:?} is made for target {name:?}, which targets.lock does not hold; \
                 set_target sets it again"
            ));
        };
        match read_table(value) {
            Ok((printer, table, material)) => {
                let nozzle_mm = nozzle(value);
                let line_mm = print_default(value, "line_width_mm").unwrap_or(nozzle_mm);
                Self::Table {
                    target: name.to_string(),
                    printer,
                    table,
                    layer_mm: hole::sacrificial_mm(
                        print_default(value, "layer_height_mm"),
                        nozzle_mm,
                    ),
                    nozzle_mm,
                    wall_mm: material.min_wall_mm(line_mm).unwrap_or(line_mm),
                    material: Box::new(material),
                }
            }
            Err(reason) => Self::Missing(format!(
                "target {name:?} in targets.lock breaks a rule ({reason}); set_target sets it again"
            )),
        }
    }
}

/// The diameter of the target's nozzle, in mm; the usual one where the
/// target names none, which `acw-print` refuses where targets are set.
fn nozzle(target: &Value) -> f64 {
    const USUAL_MM: f64 = 0.4;
    target
        .pointer("/nozzle/diameter_mm")
        .and_then(Value::as_f64)
        .filter(|d| *d > 0.0)
        .unwrap_or(USUAL_MM)
}

/// The print setting `name` that the target's printer profile holds for its
/// nozzle, in mm. An imported printer's holds none.
fn print_default(target: &Value, name: &str) -> Option<f64> {
    let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_f64);
    let nozzle = nozzle(target);
    target
        .pointer("/printer/print_defaults")?
        .as_array()?
        .iter()
        .find(|d| number(d, "nozzle_mm") == Some(nozzle))
        .and_then(|d| number(d, name))
        .filter(|mm| *mm > 0.0)
}

/// The fit table a target pins, when it keeps its rules and is the table
/// of the target's printer and material, with that printer's id and that
/// material.
fn read_table(target: &Value) -> Result<(String, FitTable, Material), String> {
    let table = target
        .get("fit_table")
        .ok_or_else(|| "it has no fit_table".to_string())
        .and_then(|t| FitTable::deserialize(t).map_err(|e| format!("its fit table: {e}")))?;
    table.validate().map_err(|e| e.to_string())?;
    let printer = target.get("printer");
    let text = |key: &str| printer.and_then(|p| p.get(key)).and_then(Value::as_str);
    let id = text("id").ok_or_else(|| "its printer has no id".to_string())?;
    // An imported printer builds with the tables of the built-in one it
    // names; a calibration belongs to its own id.
    if table.printer != id && Some(table.printer.as_str()) != text("fit_printer") {
        return Err(format!(
            "its fit table is for printer {}, and its printer is {id}",
            table.printer
        ));
    }
    let material = target
        .get("material")
        .ok_or_else(|| "it has no material".to_string())
        .and_then(|m| Material::deserialize(m).map_err(|e| format!("its material: {e}")))?;
    material.validate_edited().map_err(|e| e.to_string())?;
    if table.material != material.fit_key() {
        return Err(format!(
            "its fit table is for {}, and its material builds with the tables of {}",
            table.material,
            material.fit_key()
        ));
    }
    Ok((id.to_string(), table, material))
}

/// A hole by kind, or a pin's hole, a dovetail's slot, a snap fit's catch or
/// a split part's joint, whose numbers came from a fit table: what a flag on
/// default fits (F-501), a re-check after a target change (F-805) and a fit
/// correction (F-904) read.
#[derive(Debug, Clone, PartialEq)]
pub struct FitUse {
    /// The feature's id: a hole by kind, or a joint's hole or slot.
    pub feature: String,
    /// The target whose table it used, by its name in `targets.lock`.
    pub target: String,
    /// Where the numbers came from, such as `default:bambu-lab-p1s/pla`,
    /// `estimated:bambu-lab-p1s/pla` for a value the user's calibration has
    /// not measured yet, or `fit_report:bambu-lab-p1s/pla` for a feature
    /// with a correction of its own (F-904).
    pub fit_source: String,
    /// The values the numbers use that the user's printer has not shown:
    /// neither the coupon, nor a print that corrected this feature.
    pub open: Vec<FitValue>,
    /// The target's table is a calibration, so `open` is only what the
    /// coupon has not measured yet.
    pub on_calibration: bool,
    /// A correction of its own decides its fit, not the table (F-904).
    pub own: bool,
    /// The numbers, and the values of the table they used.
    pub size: FitSize,
}

impl FitUse {
    /// Whether the numbers rest on the user's own printer. A feature whose
    /// numbers do not is flagged (F-501).
    pub fn is_calibrated(&self) -> bool {
        self.open.is_empty()
    }

    /// Why they do not, as the end of a sentence about the feature's
    /// target, such as "whose fit table is a default, not measured on the
    /// user's printer".
    pub fn why_open(&self) -> String {
        if !self.on_calibration {
            return "whose fit table is a default, not measured on the user's printer".into();
        }
        let values: Vec<&str> = self.open.iter().map(|value| value.words()).collect();
        format!(
            "whose calibration has not measured the {} yet",
            values.join(" and the ")
        )
    }
}

/// A snap fit's hook, whose arm is as thick as the target's material lets it
/// bend (F-503). It takes nothing from the fit table, so it is no
/// [`FitUse`], but another material moves its size (F-805).
#[derive(Debug, Clone, PartialEq)]
pub struct ArmUse {
    /// The feature's id.
    pub feature: String,
    pub size: HookSize,
}

/// The tail of a wing in a sketch (F-101). One that the design gives no
/// thickness is as thick as the thinnest wall the target prints, so another
/// target moves it (F-805).
#[derive(Debug, Clone, PartialEq)]
pub struct TailUse {
    /// The sketch's id.
    pub feature: String,
    /// The wing's id in it.
    pub wing: String,
    pub thickness_mm: f64,
    /// Whether the design gives the thickness.
    pub given: bool,
    /// The thinnest wall that prints; none for a part without a target.
    pub wall_mm: Option<f64>,
}

impl TailUse {
    /// The tail that stands for each sketch of `tails` where the target sizes
    /// one: the thickest of them, which has the wall where any of them has.
    pub(crate) fn sized(tails: &[Self]) -> impl Iterator<Item = &Self> {
        let sized = |tail: &&Self| !tail.given;
        tails.iter().enumerate().filter_map(move |(at, tail)| {
            let beside = tails.iter().enumerate().filter(|(_, other)| sized(other));
            let mut beside = beside.filter(|(_, other)| other.feature == tail.feature);
            // Of two as thick, the first.
            let ahead = |(i, other): (usize, &Self)| {
                other.thickness_mm > tail.thickness_mm
                    || (i < at && other.thickness_mm >= tail.thickness_mm)
            };
            (sized(&tail) && !beside.any(ahead)).then_some(tail)
        })
    }

    /// The thinnest wall that prints, when the tail is thinner.
    pub fn too_thin_for(&self) -> Option<f64> {
        self.wall_mm.filter(|wall| self.thickness_mm < wall - 1e-9)
    }
}

/// A hole, a seat or a joint of a part the user can report on once the part
/// is printed (F-904): every feature of [`FitUse`], and the plain holes.
/// The copies a pattern or a mirror makes are reported with the feature
/// they copy, since they share its numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct FitPoint {
    /// The feature's id.
    pub feature: String,
    /// What it is: a hole's kind, such as `heat_insert` or `plain`, or a
    /// joint's feature type, such as `pin`.
    pub kind: &'static str,
    /// The standard size a hole by kind names, such as `M3`.
    pub size: Option<String>,
    /// What its fit rests on, as the part is drawn now.
    pub basis: FitBasis,
    /// The size the design gives it, before any fit, to the micrometre: what
    /// a hole by kind holds, a plain hole's or a pin's diameter, a tail's or
    /// a plug's width, or a hook's across its arm. A correction holds at
    /// this size alone (F-904). `None` for the catch of a split part's
    /// joint, whose size the rules engine decides.
    pub design_mm: Option<f64>,
    /// It is sized with a correction of its own from an earlier print.
    pub own: bool,
    /// It has a correction for this printer and material, made at this other
    /// size, in mm: it takes the fit table's value again until it is back at
    /// that size (F-904).
    pub waits_for_mm: Option<f64>,
}

/// The numbers a feature took from a fit table (F-503).
#[derive(Debug, Clone, PartialEq)]
pub enum FitSize {
    /// A hole by kind: its kind, its standard part and its numbers.
    Hole(HoleSize),
    /// A pin's or an alignment pin's hole.
    Pin(PinSize),
    /// A dovetail's slot.
    Dovetail(DovetailSize),
    /// A snap fit's catch.
    SnapCatch(CatchSize),
    /// A split part's joint: a socket, a glue tab's gap, or a catch (F-507).
    Split(SplitSize),
    /// The bore of a printed gear for its shaft (F-410).
    Bore(BoreSize),
}

impl FitSize {
    /// The values of the fit table the numbers used.
    pub fn uses(&self) -> &[FitValue] {
        match self {
            Self::Hole(size) => &size.uses,
            Self::Pin(size) => &size.uses,
            Self::Dovetail(size) => &size.uses,
            Self::SnapCatch(size) => &size.uses,
            Self::Split(size) => &size.uses,
            Self::Bore(size) => &size.uses,
        }
    }

    /// The numbers, in mm, each under the name the rebuild request gives
    /// it, such as `diameter_mm`. A number the feature does not have, such
    /// as a through hole's depth, is left out. A split part's joint goes out
    /// as an outline, so its numbers are the outline's own: how wide it is
    /// at the face, how deep, and a glue tab's gap.
    pub fn numbers(&self) -> Vec<(&'static str, f64)> {
        let mut numbers = Vec::new();
        let mut put = |name: &'static str, mm: Option<f64>| {
            if let Some(mm) = mm {
                numbers.push((name, mm));
            }
        };
        match self {
            Self::Hole(size) => {
                put("diameter_mm", Some(size.diameter_mm));
                put("depth_mm", size.depth_mm);
                put("nut_flats_mm", size.nut.map(|n| n.flats_mm));
                put("nut_depth_mm", size.nut.map(|n| n.depth_mm));
                put("opening_d_mm", size.opening_d_mm);
            }
            Self::Pin(size) => {
                put("diameter_mm", Some(size.diameter_mm));
                put("length_mm", Some(size.length_mm));
                put("chamfer_mm", size.chamfer_mm);
            }
            Self::Dovetail(size) => {
                put("neck_mm", Some(size.neck_mm));
                put("wide_mm", Some(size.wide_mm));
                put("depth_mm", Some(size.depth_mm));
                put("extend_mm", Some(size.extend_mm));
            }
            Self::SnapCatch(size) => {
                put("width_mm", Some(size.width_mm));
                put("length_mm", Some(size.length_mm));
                put("depth_mm", Some(size.depth_mm));
            }
            Self::Split(size) => {
                put("width_mm", Some(size.width_mm));
                put("depth_mm", Some(size.depth_mm));
                put("gap_mm", size.gap_mm);
            }
            Self::Bore(size) => {
                put("bore.diameter_mm", Some(size.diameter_mm));
                put("bore.across_flat_mm", size.across_flat_mm);
            }
        }
        numbers
    }
}

/// Each part's features whose numbers came from a fit table, in the
/// model's order and the order of each part's features. A part with none
/// is left out, and so is a part whose graph the core refuses: its rebuild
/// says why, and it has no numbers to flag.
pub fn uses(state: &ProjectState) -> Vec<(String, Vec<FitUse>)> {
    let values = state.params().evaluate();
    state
        .part_ids()
        .filter_map(|id| {
            let built = crate::rebuild::part_build(state, id, &values).ok()??;
            (!built.fits.is_empty()).then(|| (id.to_string(), built.fits.clone()))
        })
        .collect()
}

/// A feature whose fit-table numbers a change alters: what moving to a
/// calibrated table lists (F-501), and what a corrected table (F-904)
/// changes. A new target can move more: see [`moved_sizes`].
#[derive(Debug, Clone, PartialEq)]
pub struct FitChange {
    pub part: String,
    /// The feature as it took its numbers before the change, and after.
    pub was: FitUse,
    pub now: FitUse,
}

/// One number of a feature, before and after a change, in mm.
#[derive(Debug, Clone, PartialEq)]
pub struct SizeChange {
    /// The name the rebuild request gives it, such as `diameter_mm`.
    pub size: &'static str,
    pub was_mm: f64,
    pub now_mm: f64,
}

impl FitChange {
    /// The numbers that differ, in the order [`FitSize::numbers`] gives
    /// them. A number only one side has, as when a feature's kind changed
    /// too, counts as changed from or to nothing, which is left out here.
    pub fn sizes(&self) -> Vec<SizeChange> {
        differing(&self.was.size.numbers(), &self.now.size.numbers())
    }
}

/// The numbers both lists hold whose values differ, in the order of `now`.
fn differing(was: &[(&'static str, f64)], now: &[(&'static str, f64)]) -> Vec<SizeChange> {
    now.iter()
        .filter_map(|&(size, now_mm)| {
            let &(_, was_mm) = was.iter().find(|(name, _)| *name == size)?;
            (was_mm != now_mm).then_some(SizeChange {
                size,
                was_mm,
                now_mm,
            })
        })
        .collect()
}

/// The sizes of one feature that a change of its part's target moved.
#[derive(Debug, Clone, PartialEq)]
pub struct MovedSizes {
    pub part: String,
    pub feature: String,
    /// The numbers that differ, never empty.
    pub sizes: Vec<SizeChange>,
}

/// What the targets of `after` do to the sizes they decide, compared with
/// those of `before` (F-805): the numbers features take from fit tables, as
/// [`changes`] lists them, and the thickness of each snap-fit hook's arm,
/// which follows the target's material. The arm's root fillet is always
/// half of that thickness, so it is not listed on its own.
///
/// Both sides are sized on the geometry of `after`, so a size an edit moved,
/// such as an M3 insert that became an M4, is not taken for the target's
/// doing. Only features both states have are listed, in the order of
/// `after`'s parts and features. Only the core's rules run, no worker.
pub fn moved_sizes(before: &ProjectState, after: &ProjectState) -> Vec<MovedSizes> {
    let had = |part: &str, feature: &str| {
        let features = before.part(part).and_then(|p| p.get("features"));
        features
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().any(|f| f["id"].as_str() == Some(feature)))
    };
    let was = sized(&after.with_targets_of(before));
    sized(after)
        .into_iter()
        .flat_map(|(part, now)| {
            let old = was
                .iter()
                .find(|(id, _)| *id == part)
                .map(|(_, features)| features.as_slice())
                .unwrap_or_default();
            now.into_iter()
                .filter(|(feature, _)| had(&part, feature))
                .filter_map(|(feature, now)| {
                    let (_, was) = old.iter().find(|(id, _)| *id == feature)?;
                    let sizes = differing(was, &now);
                    (!sizes.is_empty()).then(|| MovedSizes {
                        part: part.clone(),
                        feature,
                        sizes,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A feature's id and the numbers its part's target decides.
type Sized = (String, Vec<(&'static str, f64)>);

/// Each part's features whose numbers its target decides, in the model's
/// order and the order of each part's features. A part whose graph the core
/// refuses is left out.
fn sized(state: &ProjectState) -> Vec<(String, Vec<Sized>)> {
    let values = state.params().evaluate();
    state
        .part_ids()
        .filter_map(|id| {
            let built = crate::rebuild::part_build(state, id, &values).ok()??;
            let mut features: Vec<Sized> = built
                .fits
                .iter()
                .map(|f| (f.feature.clone(), f.size.numbers()))
                .chain(built.arms.iter().map(|arm| {
                    let thickness = vec![("thickness_mm", arm.size.thickness_mm)];
                    (arm.feature.clone(), thickness)
                }))
                .chain(TailUse::sized(&built.tails).map(|tail| {
                    let thickness = vec![("trailing_edge_mm", tail.thickness_mm)];
                    (tail.feature.clone(), thickness)
                }))
                .collect();
            // All of them, back in the order of the features.
            let order: Vec<&str> = built
                .request
                .get("features")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|f| f.get("id").and_then(Value::as_str))
                .collect();
            features.sort_by_key(|(id, _)| order.iter().position(|o| o == id));
            (!features.is_empty()).then(|| (id.to_string(), features))
        })
        .collect()
}

/// What turning `before` into `after` does to the numbers features take
/// from fit tables: each feature both states build from a fit table whose
/// numbers differ, in the order of `after`'s parts and features. Only the
/// core's rules run, no worker, so it can list a change before the user
/// takes it. A feature with the same numbers from another table, such as a
/// clearance hole when only the press fit changed, is not listed.
pub fn changes(before: &ProjectState, after: &ProjectState) -> Vec<FitChange> {
    let was = uses(before);
    uses(after)
        .into_iter()
        .flat_map(|(part, now)| {
            let old = was
                .iter()
                .find(|(id, _)| *id == part)
                .map(|(_, uses)| uses.as_slice())
                .unwrap_or_default();
            now.into_iter()
                .filter_map(|now| {
                    let was = old.iter().find(|w| w.feature == now.feature)?;
                    (was.size.numbers() != now.size.numbers()).then(|| FitChange {
                        part: part.clone(),
                        was: was.clone(),
                        now,
                    })
                })
                .collect::<Vec<_>>()
        })
        .collect()
}
