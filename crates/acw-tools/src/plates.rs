//! `arrange_plates@1` and `change_plates@1`: what lies on which build plate
//! (F-511; architecture, "Several parts on one plate").
//!
//! Both put pieces only where they lie clear of the plate's edge, of its
//! exclusion zones and of each other, at the distance a slicer keeps
//! ([`acw_print::packing`]). Each part lies as the user laid it down (F-506),
//! and a piece is turned about Z alone: in quarter turns, or as far as a part
//! needs that fits its plate only on the slant (F-802). Such a part gets a
//! plate to itself, in the middle, and so does one that is clear of a zone
//! only there.
//!
//! **A slicer moves a plate** to its middle, as one
//! ([`acw_print::Usable::slicer_move`]). So what the app places by itself
//! stays clear there too. Where the user puts a piece, it stays.
//!
//! **A locked plate** stays as it is: arranging leaves it alone, and no piece
//! goes on it or off it, until the user unlocks it or records its print.
//!
//! What is in `plates.json` for a part that is gone, made for another target
//! or printed in pieces since, lies on no plate ([`acw_core::Plates::standing`]). Every
//! change here drops it from the file.

use std::collections::BTreeMap;

use acw_core::carried::carried;
use acw_core::plates::{BuildPlate, MAX_PIECES, MAX_PLATES, Piece, PieceId};
use acw_core::{ChangeSet, Plates, ProjectState, Why, pieces};
use acw_print::Target;
use acw_print::packing::{Lying, Piece as Laid};

use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::geometry::{Footprint, Gate, Run, lying, too_tall};
use crate::references::is_reference;
use crate::split;
use crate::tools::arrange_plates::{ArrangePlatesInput, ArrangedPlates, PartCount, PlateCount};
use crate::tools::change_plates::{ChangePlatesInput, ChangedPlates, PieceRef, PlacePiece, Placed};

/// The warning on a part of which a piece fits no plate.
pub const DOES_NOT_FIT: &str = "DOES_NOT_FIT";

/// The parts that lie on the plate `number` of `model`.
pub(crate) fn parts_on(model: &ProjectState, number: u32) -> Vec<String> {
    let standing = model.plates().standing(model);
    let plate = standing.iter().find(|plate| plate.plate.number == number);
    let pieces = plate.into_iter().flat_map(|plate| &plate.pieces);
    let mut parts: Vec<String> = pieces.map(|piece| piece.part.clone()).collect();
    parts.sort();
    parts.dedup();
    parts
}

/// The plates of `model` with nothing on them that lies there no more.
fn current(model: &ProjectState) -> Plates {
    let standing = model.plates().standing(model);
    Plates(
        standing
            .into_iter()
            .map(|standing| BuildPlate {
                number: standing.plate.number,
                locked: standing.plate.locked,
                pieces: standing.pieces.into_iter().cloned().collect(),
            })
            .collect(),
    )
}

/// `plates` as the tools report them.
fn counted(model: &ProjectState, plates: &Plates) -> Vec<PlateCount> {
    plates
        .standing(model)
        .into_iter()
        .map(|standing| PlateCount {
            plate: standing.plate.number,
            target: standing.target.to_owned(),
            piece_count: standing.pieces.len(),
        })
        .collect()
}

/// The change to `plates`, or why the project cannot keep them.
fn change_to(plates: &Plates) -> Result<ChangeSet, ToolError> {
    if let Some(problem) = plates.problem() {
        return Err(ToolError::new(ErrorCode::LimitExceeded, problem));
    }
    Ok(ChangeSet::default().set_plates(plates.clone()))
}

/// A part as it is laid out: what it is made for and how it lies.
struct Laying {
    target_name: String,
    target: Target,
    footprint: Footprint,
}

fn laying(gate: &mut Gate, model: &ProjectState, part: &str) -> Result<Laying, ToolError> {
    if is_reference(model, part) {
        let message = format!(
            "{part:?} only holds a file to design around, and nothing of that is printed (F-704)"
        );
        return Err(ToolError::invalid("part", message).in_part(part));
    }
    if carried(model, part).is_some() {
        let message = format!("{part:?} is a bought component, and nobody prints it (F-404)");
        return Err(ToolError::invalid("part", message).in_part(part));
    }
    if pieces::is_split(model, part) {
        return Err(split::in_pieces(model, part));
    }
    // It refuses a part that the user marked as bought.
    let (target_name, target) = Gate::target_of(model, part)?;
    let footprint = gate
        .footprint(model, part, Run::All)?
        .ok_or_else(|| ToolError::new(ErrorCode::CheckFailed, "its size is not known"))?;
    Ok(Laying {
        target_name,
        target,
        footprint,
    })
}

/// The target the pieces on `plate` are made for, or `None` for an empty one.
fn made_for<'a>(model: &'a ProjectState, plate: &BuildPlate) -> Option<&'a str> {
    model.target_of(&plate.pieces.first()?.part)
}

/// What lies on `plate`, for a piece that is to lie beside it.
fn others_on(gate: &mut Gate, model: &ProjectState, plate: &BuildPlate) -> Vec<Lying> {
    let mut others = Vec::new();
    for piece in &plate.pieces {
        // One whose part does not rebuild takes no room.
        if let Ok(Some(footprint)) = gate.footprint(model, &piece.part, Run::All) {
            others.push(lying(piece, &footprint));
        }
    }
    others
}

impl Laying {
    /// The free place nearest `wish` beside `others`, with the first of
    /// `turns` that has one.
    fn free(&self, others: &[Lying], wish: [f64; 2], turns: &[u16]) -> Option<([f64; 2], u16)> {
        let usable = &self.target.printer.usable;
        turns.iter().find_map(|turn| {
            let laid = self.footprint.laid(*turn);
            Some((usable.nearest_free(&laid, others, wish)?, *turn))
        })
    }

    /// A free place beside `others` that leaves everything clear once a
    /// slicer moved it to the middle of the plate: the one nearest `wish`,
    /// else one nearest a corner of the plate.
    fn free_in_slicer(
        &self,
        others: &[Lying],
        wish: [f64; 2],
        turns: &[u16],
    ) -> Option<([f64; 2], u16)> {
        let usable = &self.target.printer.usable;
        let (right, back) = (usable.x_mm, usable.y_mm);
        let corners = [[0.0, 0.0], [right, 0.0], [0.0, back], [right, back]];
        let wishes = std::iter::once(wish).chain(corners);
        let mut tried = wishes.flat_map(|wish| turns.iter().map(move |turn| (wish, *turn)));
        tried.find_map(|(wish, turn)| {
            let (center_mm, turn) = self.free(others, wish, &[turn])?;
            let piece = self.footprint.laid(turn);
            let mut all = others.to_vec();
            all.push(Lying { piece, center_mm });
            let clear = usable.in_the_slicers_way(&all).is_empty();
            clear.then_some((center_mm, turn))
        })
    }

    /// The turn with which the part fits its plate in the middle and nowhere
    /// else ([`acw_print::VolumeFit::middle_only`]).
    fn middle_only(&self) -> Option<u16> {
        let fit = self.footprint.fit(&self.target);
        fit.middle_only.then_some(fit.turn_deg)
    }

    /// The middle of the plate.
    fn middle(&self) -> [f64; 2] {
        self.target.printer.usable.middle_mm()
    }
}

/// Puts pieces of `part` on the plates of `plates` that have room, up to
/// `count` of them, and says how many found none. They go as near to the
/// front-left corner as there is room, so that they leave room in one piece,
/// and only where the slicer leaves them clear.
fn beside(
    gate: &mut Gate,
    model: &ProjectState,
    plates: &mut Plates,
    (part, count): (&str, u32),
    laying: &Laying,
) -> u32 {
    let mut open = count;
    for at in 0..plates.0.len() {
        let plate = &plates.0[at];
        if plate.locked || made_for(model, plate) != Some(laying.target_name.as_str()) {
            continue;
        }
        while open > 0 {
            let others = others_on(gate, model, &plates.0[at]);
            let Some((spot, turn_deg)) = laying.free_in_slicer(&others, [0.0; 2], &[0, 90]) else {
                break;
            };
            let copy = plates.free_copy(part);
            plates.0[at].pieces.push(Piece {
                part: part.to_owned(),
                copy,
                x_mm: spot[0],
                y_mm: spot[1],
                turn_deg,
            });
            open -= 1;
        }
    }
    open
}

/// `arrange_plates@1` on `model`.
pub fn arrange(
    gate: &mut Gate,
    model: &ProjectState,
    input: &ArrangePlatesInput,
) -> Result<Outcome, ToolError> {
    let keep = input.keep_plates.unwrap_or(false);
    let mut plates = current(model);
    plates.0.retain(|plate| keep || plate.locked);
    let kept: usize = plates.0.iter().map(|plate| plate.pieces.len()).sum();
    let asked: usize = input.pieces.iter().map(|piece| piece.count as usize).sum();
    if kept + asked > MAX_PIECES {
        return Err(ToolError::new(
            ErrorCode::LimitExceeded,
            format!("at most {MAX_PIECES} pieces lie on plates"),
        ));
    }
    let mut left: Vec<PartCount> = Vec::new();
    // Each target gets plates of its own, in the order the call names them.
    let mut targets: Vec<(String, Target)> = Vec::new();
    let mut pieces: BTreeMap<String, Vec<(&str, Laid)>> = BTreeMap::new();
    // What gets a plate to itself: the part, where it goes and its turn.
    let mut alone: Vec<(&str, [f64; 2], u16)> = Vec::new();
    for PartCount { part, count } in input.pieces.iter() {
        let laying = laying(gate, model, part.as_str())?;
        if too_tall(&laying.target, &laying.footprint) {
            left.push(PartCount {
                part: part.clone(),
                count: *count,
            });
            continue;
        }
        if let Some(turn) = laying.middle_only() {
            let own = (part.as_str(), laying.middle(), turn);
            alone.extend((0..*count).map(|_| own));
            continue;
        }
        let piece = (part.as_str(), *count);
        let count = beside(gate, model, &mut plates, piece, &laying);
        let laid = laying.footprint.laid(0);
        let of_target = pieces.entry(laying.target_name.clone()).or_default();
        of_target.extend((0..count).map(|_| (part.as_str(), laid)));
        if !targets.iter().any(|(name, _)| *name == laying.target_name) {
            targets.push((laying.target_name, laying.target));
        }
    }
    for (name, target) in &targets {
        let of_target = &pieces[name];
        let laid: Vec<Laid> = of_target.iter().map(|(_, laid)| *laid).collect();
        let packed = target.printer.usable.pack(&laid);
        for spots in packed.plates {
            let mut plate = BuildPlate {
                number: plates.free_number(),
                locked: false,
                pieces: Vec::new(),
            };
            // On the plates already, so that each piece gets a free number.
            let at = plates.0.len();
            for spot in spots {
                let part = of_target[spot.piece].0;
                plate.pieces.push(Piece {
                    part: part.to_owned(),
                    copy: 0,
                    x_mm: spot.center_mm[0],
                    y_mm: spot.center_mm[1],
                    turn_deg: if spot.turned { 90 } else { 0 },
                });
            }
            plates.0.push(plate);
            for piece in 0..plates.0[at].pieces.len() {
                let copy = plates.free_copy(&plates.0[at].pieces[piece].part);
                plates.0[at].pieces[piece].copy = copy;
            }
        }
        for piece in packed.left {
            let part = of_target[piece].0;
            match left.iter_mut().find(|left| left.part.as_str() == part) {
                Some(left) => left.count += 1,
                None => left.extend(
                    input
                        .pieces
                        .iter()
                        .find(|asked| asked.part.as_str() == part)
                        .map(|asked| PartCount {
                            part: asked.part.clone(),
                            count: 1,
                        }),
                ),
            }
        }
    }
    for (part, [x_mm, y_mm], turn_deg) in alone {
        let piece = Piece {
            part: part.to_owned(),
            copy: plates.free_copy(part),
            x_mm,
            y_mm,
            turn_deg,
        };
        plates.0.push(BuildPlate {
            number: plates.free_number(),
            locked: false,
            pieces: vec![piece],
        });
    }
    let plates = plates.sorted();
    let change = change_to(&plates)?;
    let mut outcome = Outcome::measured(&ArrangedPlates {
        plates: counted(model, &plates),
        left: left.clone(),
    });
    for part in &left {
        outcome.warnings.push(
            Warning::new(DOES_NOT_FIT)
                .in_part(part.part.as_str())
                .saying("it fits no plate of its printer as it lies"),
        );
    }
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = input
        .pieces
        .iter()
        .map(|piece| piece.part.as_str().to_owned())
        .collect();
    Ok(outcome)
}

/// `change_plates@1` on `model`.
pub fn change(
    gate: &mut Gate,
    model: &ProjectState,
    input: &ChangePlatesInput,
) -> Result<Outcome, ToolError> {
    let plates = current(model);
    let (plates, placed, affected) = if let Some(place) = &input.place {
        let (plates, placed) = put(gate, model, plates, place)?;
        (plates, Some(placed), vec![place.part.as_str().to_owned()])
    } else if let Some(pieces) = &input.take_off {
        let gone: Vec<PieceId> = pieces.iter().map(PieceRef::id).collect();
        for (n, id) in gone.iter().enumerate() {
            let field = format!("take_off[{n}]");
            let (plate, _) = plates.find(id).ok_or_else(|| on_no_plate(&field, id))?;
            unlocked(&field, plate)?;
        }
        let mut parts: Vec<String> = gone.iter().map(|id| id.part.clone()).collect();
        parts.dedup();
        (
            plates.without(|piece| gone.iter().any(|id| piece.is(id))),
            None,
            parts,
        )
    } else if let Some(lock) = &input.lock {
        let mut plates = plates;
        let plate = plates
            .0
            .iter_mut()
            .find(|plate| plate.number == lock.plate)
            .ok_or_else(|| {
                ToolError::invalid("lock.plate", format!("there is no plate {}", lock.plate))
            })?;
        plate.locked = lock.locked;
        (plates, None, Vec::new())
    } else {
        // The input's own check asks for one of the three.
        return Err(ToolError::invalid("place", "nothing to change"));
    };
    let plates = plates.sorted();
    let change = change_to(&plates)?;
    let mut outcome = Outcome::measured(&ChangedPlates {
        plates: counted(model, &plates),
        placed,
    });
    outcome.change = serde_json::to_value(&change).ok();
    outcome.affected = affected;
    Ok(outcome)
}

fn on_no_plate(field: &str, id: &PieceId) -> ToolError {
    let message = format!("piece {} of {} lies on no plate", id.copy, id.part);
    ToolError::invalid(field, message).in_part(&id.part)
}

/// `error` with its reason as data, for the window to word (NF-19).
fn because(mut error: ToolError, why: Why) -> ToolError {
    error.why = Some(why);
    error
}

fn unlocked(field: &str, plate: &BuildPlate) -> Result<(), ToolError> {
    if plate.locked {
        let message = format!("plate {} is locked; unlock it first", plate.number);
        let why = Why::PlateLocked {
            plate: plate.number,
        };
        return Err(because(ToolError::invalid(field, message), why));
    }
    Ok(())
}

/// Puts the piece `place` names where it asks, or at the nearest free place.
fn put(
    gate: &mut Gate,
    model: &ProjectState,
    plates: Plates,
    place: &PlacePiece,
) -> Result<(Plates, Placed), ToolError> {
    let part = place.part.as_str();
    let laying = laying(gate, model, part)?;
    let nowhere = || {
        let message = format!("{part} fits no plate of its printer as it lies");
        because(ToolError::invalid("place.part", message), Why::FitsNoPlate).in_part(part)
    };
    if too_tall(&laying.target, &laying.footprint) {
        return Err(nowhere());
    }
    let id = PieceId {
        part: part.to_owned(),
        copy: place.copy.unwrap_or_else(|| plates.free_copy(part)),
    };
    let before = plates
        .find(&id)
        .map(|(plate, piece)| (plate.clone(), piece.clone()));
    match &before {
        Some((plate, _)) => unlocked("place.plate", plate)?,
        None if place.copy.is_some() => return Err(on_no_plate("place.copy", &id)),
        None => {}
    }
    let from = before.as_ref().map(|(plate, _)| plate.number);
    let plates = plates.without(|piece| piece.is(&id));
    // The place on a plate, turned as asked, or as it was. A piece that finds
    // no room as it is may be turned, unless the call says how.
    let mut on = |plate: &BuildPlate| -> Option<([f64; 2], u16)> {
        let was = before.as_ref().map(|(_, piece)| piece);
        let stays = was.filter(|_| from == Some(plate.number));
        let wish = place
            .at_mm
            .or_else(|| stays.map(|piece| [piece.x_mm, piece.y_mm]))
            .unwrap_or_else(|| laying.middle());
        let own = laying.middle_only();
        let turns = match (place.turn_deg, was.map(|piece| piece.turn_deg).or(own)) {
            (Some(turn), _) => vec![turn],
            (None, turn) => {
                let turn = turn.unwrap_or(0);
                // A part that changed since may fit only on the slant now.
                let turns = [turn, (turn + 90) % 360];
                turns.into_iter().chain(own).collect()
            }
        };
        let others = others_on(gate, model, plate);
        let free = || laying.free(&others, wish, &turns);
        if place.at_mm.is_some() || stays.is_some() {
            return free();
        }
        // The app picks the place.
        laying.free_in_slicer(&others, wish, &turns).or_else(free)
    };
    let suits = |plate: &BuildPlate| made_for(model, plate) == Some(laying.target_name.as_str());
    let new = |number: u32| BuildPlate {
        number,
        locked: false,
        pieces: Vec::new(),
    };
    // The piece alone may have been all its plate held.
    let goes_to = place.plate.or(from);
    let (number, (at, turn)) = match goes_to {
        Some(number) => {
            let plate = plates.plate(number).cloned().unwrap_or_else(|| new(number));
            unlocked("place.plate", &plate)?;
            if !plate.pieces.is_empty() && !suits(&plate) {
                return Err(ToolError::invalid(
                    "place.plate",
                    format!("plate {number} is made for another printer or material than {part}"),
                )
                .in_part(part));
            }
            let spot = on(&plate).ok_or_else(|| {
                if plate.pieces.is_empty() {
                    return nowhere();
                }
                let message = format!("plate {number} has no room for {part}");
                let full = Why::PlateFull { plate: number };
                because(ToolError::invalid("place.plate", message), full).in_part(part)
            })?;
            (number, spot)
        }
        None => {
            let mut open = plates.0.iter().filter(|p| !p.locked && suits(p));
            let found = open.find_map(|plate| Some((plate.number, on(plate)?)));
            match found {
                Some(found) => found,
                None => {
                    let number = plates.free_number();
                    (number, on(&new(number)).ok_or_else(nowhere)?)
                }
            }
        }
    };
    if number as usize > MAX_PLATES {
        let message = format!("a project has at most {MAX_PLATES} plates");
        return Err(ToolError::new(ErrorCode::LimitExceeded, message));
    }
    let piece = Piece {
        part: id.part,
        copy: id.copy,
        x_mm: at[0],
        y_mm: at[1],
        turn_deg: turn,
    };
    let mut plates = plates;
    match plates.0.iter_mut().find(|plate| plate.number == number) {
        Some(plate) => plate.pieces.push(piece),
        None => plates.0.push(BuildPlate {
            pieces: vec![piece],
            ..new(number)
        }),
    }
    let placed = Placed {
        plate: number,
        copy: id.copy,
        at_mm: at,
        turn_deg: turn,
    };
    Ok((plates, placed))
}
