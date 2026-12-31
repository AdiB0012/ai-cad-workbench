//! The project's build plates, as the window's Print prep mode shows them
//! (F-511; architecture, "Several parts on one plate").
//!
//! The core works every number out: where each piece lies, what is in its
//! way, whether the plate can be printed as it is, and which parts, and how
//! many pieces of each, are to be laid out next. The window draws the pieces
//! where the file for the slicer has them.

use std::collections::BTreeMap;

use acw_checks::orientation::Lying;
use acw_core::lifecycle::Status;
use acw_core::params::Evaluation;
use acw_core::plates::PieceId;
use acw_core::{Pose, ProjectState, rebuild, shopping};
use acw_tools::geometry::{Blocked, PieceNow, PlateNow};
use acw_tools::references::is_made;
use serde::Serialize;

use crate::plate::Plate;
use crate::target::TargetView;
use crate::workbench::PartView;

/// The build plates slice.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BuildPlatesView {
    /// By number.
    pub plates: Vec<BuildPlateView>,
    /// How many pieces of each part there are to print, in the model's
    /// order. A part that is made for nothing has none.
    pub parts: Vec<PartPieces>,
    /// What `arrange_plates@1` is to lay out: the parts that are ready, with
    /// the pieces of each that are neither printed nor on a locked plate.
    pub to_arrange: Vec<ToArrange>,
}

/// One build plate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BuildPlateView {
    pub number: u32,
    pub locked: bool,
    /// What everything on it is made for.
    pub target: TargetView,
    /// The printable area.
    pub plate: Plate,
    /// By part and number.
    pub pieces: Vec<PieceView>,
    /// Whether a piece needs support, so that the plate prints with it.
    /// `None` while the print checks of a part on it wait.
    pub supports: Option<bool>,
    /// Whether it can be printed as it is: every piece on it has a body, and
    /// lies clear of the others and of what the printer cannot reach. `None`
    /// while a part on it waits for its rebuild.
    pub printable: Option<bool>,
    /// Whether its file for the slicer is in `exports/`, as it is now.
    pub prepared: bool,
    /// Where a slicer that opens its file moves everything on it. `None` when
    /// it leaves it as it is, and while a part on it waits for its rebuild.
    pub in_slicer: Option<InSlicer>,
}

/// What a slicer does with a plate it opens: it moves everything on it to the
/// middle, as one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InSlicer {
    /// To the right along X and to the back along Y.
    pub move_mm: [f64; 2],
    /// The pieces that then lie where the printer does not reach.
    pub in_the_way: Vec<PieceId>,
}

/// A piece of a part on a plate.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PieceView {
    pub part: String,
    /// Tells the pieces of one part apart, from 1.
    pub copy: u32,
    /// The middle of its box, from the plate's front-left corner.
    pub at_mm: [f64; 2],
    /// Its box along X and Y as it lies there. `None` for a part whose
    /// rebuild waits or failed, or that has no body.
    pub size_mm: Option<[f64; 2]>,
    /// 0, 90, 180 or 270, counter-clockwise from above.
    pub turn_deg: u16,
    /// Where the part's own mesh lies, in plate coordinates, as
    /// [`crate::plate::OnPlate::pose`].
    pub pose: Option<Pose>,
    /// Whether it prints with supports. `None` while its part's print checks
    /// wait, and for one that has no body.
    pub supports: Option<bool>,
    /// What keeps it from lying there.
    pub in_the_way: Vec<InTheWay>,
}

/// What keeps a piece from lying where it does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InTheWay {
    pub what: Obstacle,
    /// The other piece, where it is one.
    pub piece: Option<PieceId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Obstacle {
    /// The plate's edge, an exclusion zone or the printer's height.
    Plate,
    /// Another piece, which it runs into.
    Piece,
    /// Another piece, which is nearer than a slicer puts them. The plate
    /// prints all the same.
    TooNear,
}

impl From<&Blocked> for InTheWay {
    fn from(why: &Blocked) -> Self {
        let (what, piece) = match why {
            Blocked::Plate => (Obstacle::Plate, None),
            Blocked::Piece(other) => (Obstacle::Piece, Some(other.clone())),
            Blocked::TooNear(other) => (Obstacle::TooNear, Some(other.clone())),
        };
        Self { what, piece }
    }
}

/// How many pieces of a part there are to print.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PartPieces {
    pub part: String,
    /// How many the project needs: one for each place the part stands at.
    pub needed: u32,
    /// How many of them came out of the printer, as the part is now.
    pub printed: u32,
    /// How many lie on plates.
    pub on_plates: u32,
}

/// Pieces of one part, as `arrange_plates@1` takes them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ToArrange {
    pub part: String,
    pub count: u32,
}

/// Where `now` lies on its plate, for the part's own mesh. `lying` is the
/// part as it lies on a plate of its own.
fn pose(now: &PieceNow, lying: &Lying) -> Pose {
    let turned = Pose::upright(lying.up).turned_about_z(f64::from(now.piece.turn_deg));
    let middle = |axis: usize| (lying.min_mm[axis] + lying.max_mm[axis]) / 2.0;
    // The box is that of the part laid down, so only the turn moves its
    // middle.
    let [x, y, _] = Pose::AS_MODELED
        .turned_about_z(f64::from(now.piece.turn_deg))
        .apply([middle(0), middle(1), 0.0]);
    Pose {
        move_mm: [
            now.piece.x_mm - x,
            now.piece.y_mm - y,
            0.0 - lying.min_mm[2],
        ],
        ..turned
    }
}

fn piece(now: &PieceNow, lying: Option<&Lying>) -> PieceView {
    let size_mm = now.footprint.map(|footprint| {
        let [x, y, _] = footprint.size_mm;
        if now.piece.is_across() {
            [y, x]
        } else {
            [x, y]
        }
    });
    PieceView {
        part: now.piece.part.clone(),
        copy: now.piece.copy,
        at_mm: [now.piece.x_mm, now.piece.y_mm],
        size_mm,
        turn_deg: now.piece.turn_deg,
        pose: lying.filter(|_| size_mm.is_some()).map(|l| pose(now, l)),
        supports: now.footprint.and_then(|footprint| footprint.supports),
        in_the_way: now.in_the_way.iter().map(InTheWay::from).collect(),
    }
}

/// The parts of each plate among `plates` whose file is among `files`, the
/// names in `exports/`: such a part is prepared for its print (F-900).
pub fn prepared<'a>(plates: &'a [PlateNow], files: &[String]) -> Vec<&'a str> {
    plates
        .iter()
        .filter(|plate| is_prepared(plate, files))
        .flat_map(|plate| plate.pieces.iter().map(|now| now.piece.part.as_str()))
        .collect()
}

fn is_prepared(plate: &PlateNow, files: &[String]) -> bool {
    let written = crate::lifecycle::prepared("", files);
    plate
        .version
        .as_deref()
        .is_some_and(|version| written.iter().any(|digits| version.starts_with(digits)))
}

/// The slice of `state`. `plates` are its plates as the gate has them,
/// `parts` its parts, `lying` how a part lies on a plate of its own,
/// `building` whether its rebuild waits, and `files` the names in `exports/`.
pub fn view<'a>(
    state: &ProjectState,
    values: &Evaluation,
    plates: &[PlateNow],
    parts: &[PartView],
    lying: impl Fn(&str) -> Option<&'a Lying>,
    building: impl Fn(&str) -> bool,
    files: &[String],
) -> BuildPlatesView {
    let mut on_plates: BTreeMap<&str, u32> = BTreeMap::new();
    let mut locked: BTreeMap<&str, u32> = BTreeMap::new();
    for plate in plates {
        for now in &plate.pieces {
            let part = now.piece.part.as_str();
            *on_plates.entry(part).or_default() += 1;
            if plate.locked {
                *locked.entry(part).or_default() += 1;
            }
        }
    }
    let needed = shopping::pieces(state, values);
    let mut counts = Vec::new();
    let mut to_arrange = Vec::new();
    for part in parts {
        let id = part.id.as_str();
        // Nothing of a file to design around or of a bought component is
        // printed (F-704, F-404).
        if state.target_of(id).is_none() || !is_made(state, id) {
            continue;
        }
        // The pieces of a split part are on the plates, not itself (F-803).
        if acw_core::pieces::is_split(state, id) {
            continue;
        }
        let needed = needed.get(id).copied().unwrap_or(1);
        // One whose graph is refused has no version, and no print of it.
        let version = rebuild::part_version(state, id, values).ok().flatten();
        let printed = version.map_or(0, |version| {
            acw_core::plates::printed(state, id, &version, needed)
        });
        let of = |counted: &BTreeMap<&str, u32>| counted.get(id).copied().unwrap_or(0);
        counts.push(PartPieces {
            part: part.id.clone(),
            needed,
            printed,
            on_plates: of(&on_plates),
        });
        let count = needed.saturating_sub(printed).saturating_sub(of(&locked));
        if part.lifecycle.status >= Status::Checked && count > 0 {
            to_arrange.push(ToArrange {
                part: part.id.clone(),
                count,
            });
        }
    }
    BuildPlatesView {
        plates: plates
            .iter()
            .map(|plate| BuildPlateView {
                number: plate.number,
                locked: plate.locked,
                target: TargetView::of(&plate.target),
                plate: Plate::of(&plate.target.printer.usable),
                pieces: plate
                    .pieces
                    .iter()
                    .map(|now| piece(now, lying(&now.piece.part)))
                    .collect(),
                supports: plate.supports(),
                printable: (!plate.pieces.iter().any(|now| building(&now.piece.part)))
                    .then(|| plate.is_printable()),
                prepared: is_prepared(plate, files),
                in_slicer: plate.in_slicer.as_ref().map(|there| InSlicer {
                    move_mm: there.move_mm,
                    in_the_way: there.in_the_way.clone(),
                }),
            })
            .collect(),
        parts: counts,
        to_arrange,
    }
}

#[cfg(test)]
mod tests {
    use acw_core::plates::Piece;
    use acw_tools::geometry::Footprint;

    use super::*;

    /// A quarter turn turns the mesh round its own middle, also that of a
    /// part that was laid down and modeled away from its origin.
    #[test]
    fn a_turned_piece_stays_over_its_place() {
        // The box as modeled, and what the worker answers for +Y up.
        let modeled = ([20.0, 0.0, 5.0], [80.0, 120.0, 15.0]);
        let lying = Lying {
            up: [0.0, 1.0, 0.0],
            min_mm: [20.0, -15.0, 0.0],
            max_mm: [80.0, -5.0, 120.0],
        };
        for (turn_deg, size) in [
            (0, [60.0, 10.0]),
            (90, [10.0, 60.0]),
            (180, [60.0, 10.0]),
            (270, [10.0, 60.0]),
        ] {
            let now = PieceNow {
                piece: Piece {
                    part: "wing".into(),
                    copy: 1,
                    x_mm: 100.0,
                    y_mm: 40.0,
                    turn_deg,
                },
                footprint: Some(Footprint {
                    size_mm: lying.size_mm(),
                    supports: Some(false),
                }),
                in_the_way: Vec::new(),
            };
            let shown = piece(&now, Some(&lying));
            assert_eq!(shown.size_mm, Some(size));
            let (low, high) = shown.pose.unwrap().box_of(modeled.0, modeled.1);
            for axis in 0..2 {
                let middle = (low[axis] + high[axis]) / 2.0;
                assert!(
                    (middle - shown.at_mm[axis]).abs() < 1e-9,
                    "{turn_deg}: {low:?}"
                );
                let long = high[axis] - low[axis];
                assert!(
                    (long - size[axis]).abs() < 1e-9,
                    "{turn_deg}: {low:?} {high:?}"
                );
            }
            assert!(low[2].abs() < 1e-9, "{turn_deg}: {low:?}");
            // Without the part's mesh there is no place for one.
            assert_eq!(piece(&now, None).pose, None);
        }
        // Counter-clockwise from above: what was at +X is at +Y.
        let turned = Pose::AS_MODELED.turned_about_z(90.0);
        assert_eq!(turned.apply([1.0, 0.0, 2.0]), [0.0, 1.0, 2.0]);
    }
}
