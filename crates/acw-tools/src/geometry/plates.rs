//! Several parts on one build plate, on the gate (F-511; architecture,
//! "Several parts on one plate").
//!
//! `plates.json` says which piece lies where. Everything else follows from
//! the parts: how large a piece is as it lies (F-506), whether it hangs over
//! and so gets supports, and with that whether it still lies where it can.
//! The file of a plate holds each part once and every piece where the window
//! shows it, and is named after the plate's version.

use acw_checks::orientation::Lying as PartLying;
use acw_checks::{Check, Status};
use acw_core::plates::{self, PieceId, Standing};
use acw_core::{ProjectState, display};
use acw_print::packing::{InTheWay, Lying, Piece as Laid};
use acw_print::{Target, VolumeFit, VolumeVerdict};
use serde_json::{Map, Value, json};

use super::aside::Question;
use super::checks::Failed;
use super::{FileLabel, Gate, Run, ToSlice};
use crate::envelope::{Outcome, Warning};
use crate::error::{ErrorCode, ToolError};
use crate::references::license_warning;
use crate::resolution;
use crate::tools::export::VERSION_DIGITS;
use crate::tools::export_plate::{ExportedPlate, TOO_NEAR};
use crate::tools::export_slicer_3mf;

/// How a part lies on a plate.
#[derive(Debug, Clone, PartialEq)]
pub struct Footprint {
    /// Its box, and how far it reaches, as it lies.
    pub lying: PartLying,
    /// Whether a slicer gives it supports, since a check found a place that
    /// hangs over. `None` while those checks wait.
    pub supports: Option<bool>,
}

impl Footprint {
    /// The part as the packer knows it, turned about Z by `turn_deg`.
    pub(crate) fn laid(&self, turn_deg: u16) -> Laid {
        let turned = self.lying.outline().turned(turn_deg);
        Laid::of(&turned, self.supports == Some(true))
    }

    /// Its box along X and Y, turned about Z by `turn_deg`.
    pub fn size_mm(&self, turn_deg: u16) -> [f64; 2] {
        self.laid(turn_deg).size_mm
    }

    /// How it sits on a plate of its own of `target`'s printer.
    pub(crate) fn fit(&self, target: &Target) -> VolumeFit {
        self.lying.fit(&target.printer.usable)
    }
}

/// A plate as its parts are now.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateNow {
    pub number: u32,
    pub locked: bool,
    /// What it is made for, and that target's name.
    pub target_name: String,
    pub target: Target,
    /// Its version ([`plates::version`]). `None` while a part on it does not
    /// resolve.
    pub version: Option<String>,
    pub pieces: Vec<PieceNow>,
    /// Where a slicer moves all of it. `None` when it leaves it as it is,
    /// and while the size of a piece is not known.
    pub in_slicer: Option<InSlicer>,
}

/// What a slicer does with a plate it opens: it moves everything on it to the
/// middle, as one ([`acw_print::Usable::slicer_move`]).
#[derive(Debug, Clone, PartialEq)]
pub struct InSlicer {
    /// To the right along X and to the back along Y.
    pub move_mm: [f64; 2],
    /// The pieces that then reach past the usable area or into an exclusion
    /// zone. The slicer refuses the plate like that.
    pub in_the_way: Vec<PieceId>,
}

/// A piece on it.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceNow {
    pub piece: plates::Piece,
    /// `None` for a part whose rebuild waits or failed, or that has no body.
    pub footprint: Option<Footprint>,
    /// What keeps it from lying there.
    pub in_the_way: Vec<Blocked>,
}

/// What keeps a piece from lying where it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blocked {
    /// It reaches past the usable area, into an exclusion zone, or is taller
    /// than the printer prints.
    Plate,
    /// It runs into this piece.
    Piece(PieceId),
    /// It lies nearer to this piece than a slicer puts them. It may print.
    TooNear(PieceId),
}

impl PieceNow {
    /// Whether it gets supports, as far as that is known.
    pub fn supports(&self) -> bool {
        self.footprint.as_ref().and_then(|f| f.supports) == Some(true)
    }
}

impl PlateNow {
    /// The first piece that cannot print where it lies, and why: one that
    /// lies past the plate before one that runs into another.
    fn blocked(&self) -> Option<(&plates::Piece, &Blocked)> {
        self.pieces
            .iter()
            .flat_map(|now| now.in_the_way.iter().map(move |why| (&now.piece, why)))
            .filter(|(_, why)| !matches!(why, Blocked::TooNear(_)))
            .min_by_key(|(_, why)| **why != Blocked::Plate)
    }

    /// Whether everything on it has a body and lies where it can print.
    pub fn is_printable(&self) -> bool {
        self.pieces.iter().all(|now| now.footprint.is_some()) && self.blocked().is_none()
    }

    /// Whether a piece on it gets supports. `None` while that is not known
    /// of each piece.
    pub fn supports(&self) -> Option<bool> {
        let each = self
            .pieces
            .iter()
            .map(|now| now.footprint.as_ref()?.supports);
        let known: Option<Vec<bool>> = each.collect();
        known.map(|known| known.contains(&true))
    }
}

/// A plate as a slicer gets it.
#[derive(Debug, Clone, PartialEq)]
pub struct PlateToSlice {
    pub plate: ToSlice,
    /// Whether it prints with supports.
    pub supports: bool,
}

/// What `piece` is called in a sentence: its part's id, with its number
/// where there are several.
fn called(piece: &PieceId, plate: &PlateNow) -> String {
    let more = |now: &PieceNow| now.piece.part == piece.part && now.piece.copy != piece.copy;
    if piece.copy > 1 || plate.pieces.iter().any(more) {
        format!("{} {}", piece.part, piece.copy)
    } else {
        piece.part.clone()
    }
}

impl Gate {
    /// How `part` of `state` lies on a plate of `target`'s printer. With
    /// [`Run::Kept`], `None` while its rebuild waits.
    pub(crate) fn footprint(
        &mut self,
        state: &ProjectState,
        part: &str,
        run: Run,
    ) -> Result<Option<Footprint>, ToolError> {
        let request = self.wanted(state, part)?;
        let rebuilt = match run {
            Run::Kept => match self.kept(request.key()) {
                Some(rebuilt) => rebuilt,
                None => return Ok(None),
            },
            Run::Rebuild | Run::All => self.rebuild(&request),
        }
        .map_err(|err| super::checks::not_built(part, err))?;
        if let Some(lost) = acw_checks::orientation::lost(&rebuilt) {
            return Err(super::orientation::lost_error(part, &lost));
        }
        let lying = PartLying::of(&rebuilt).map_err(|err| super::checks::core_error(part, &err))?;
        let hangs: Vec<Check> = Check::ALL.into_iter().filter(|c| c.hangs()).collect();
        // What cannot be checked says nothing of supports: the Checks tab
        // says why.
        let supports = match self.part_checks(state, part, &hangs, run == Run::All) {
            Ok(checked) if checked.waiting.is_empty() => Some(
                checked
                    .checks
                    .results
                    .iter()
                    .any(|r| matches!(r.status, Status::Warn | Status::Fail)),
            ),
            Ok(_) => None,
            Err(_) => Some(false),
        };
        Ok(Some(Footprint { lying, supports }))
    }

    /// The plates of `state` as the window shows them, from what the gate
    /// kept.
    pub fn plates_now(&mut self, state: &ProjectState) -> Vec<PlateNow> {
        let standing = state.plates().standing(state);
        standing
            .iter()
            .filter_map(|plate| self.plate_now(state, plate, Run::Kept).ok())
            .collect()
    }

    /// `plate` as its parts are in `state`. The error is that its target
    /// cannot be used, or with [`Run::All`] that a part on it does not
    /// rebuild.
    fn plate_now(
        &mut self,
        state: &ProjectState,
        plate: &Standing<'_>,
        run: Run,
    ) -> Result<PlateNow, ToolError> {
        // Its pieces are all made for the same target, so any one tells it.
        let Some(first) = plate.pieces.first() else {
            return Err(ToolError::invalid("plate", "nothing lies on it"));
        };
        let (target_name, target) = Self::target_of(state, &first.part)?;
        let usable = &target.printer.usable;
        let mut footprints: Vec<(&str, Option<Footprint>)> = Vec::new();
        for piece in &plate.pieces {
            if footprints.iter().any(|(part, _)| *part == piece.part) {
                continue;
            }
            let footprint = match self.footprint(state, &piece.part, run) {
                Ok(footprint) => footprint,
                Err(err) if run == Run::All => return Err(err),
                Err(_) => None,
            };
            footprints.push((&piece.part, footprint));
        }
        let of = |part: &str| footprints.iter().find(|(id, _)| *id == part)?.1.as_ref();
        // The pieces whose box is known, as they lie.
        let known: Vec<(PieceId, Lying)> = plate
            .pieces
            .iter()
            .filter_map(|piece| Some((piece.id(), lying(piece, of(&piece.part)?))))
            .collect();
        let boxes: Vec<Lying> = known.iter().map(|(_, lying)| *lying).collect();
        let moved = usable
            .slicer_move(&boxes)
            .filter(|_| known.len() == plate.pieces.len());
        let in_slicer = moved.map(|move_mm| InSlicer {
            move_mm,
            in_the_way: usable
                .in_the_slicers_way(&boxes)
                .into_iter()
                .map(|i| known[i].0.clone())
                .collect(),
        });
        let pieces = plate
            .pieces
            .iter()
            .map(|piece| {
                let footprint = of(&piece.part);
                let in_the_way = footprint.map_or_else(Vec::new, |footprint| {
                    let others: Vec<&(PieceId, Lying)> =
                        known.iter().filter(|(id, _)| !piece.is(id)).collect();
                    let boxes: Vec<Lying> = others.iter().map(|(_, lying)| *lying).collect();
                    let found = usable.in_the_way(&lying(piece, footprint), &boxes);
                    let mut out: Vec<Blocked> = found
                        .into_iter()
                        .map(|why| match why {
                            InTheWay::Plate => Blocked::Plate,
                            InTheWay::Piece(i) => Blocked::Piece(others[i].0.clone()),
                            InTheWay::TooNear(i) => Blocked::TooNear(others[i].0.clone()),
                        })
                        .collect();
                    if too_tall(&target, footprint) && !out.contains(&Blocked::Plate) {
                        out.insert(0, Blocked::Plate);
                    }
                    out
                });
                PieceNow {
                    piece: (*piece).clone(),
                    footprint: footprint.cloned(),
                    in_the_way,
                }
            })
            .collect();
        Ok(PlateNow {
            number: plate.plate.number,
            locked: plate.plate.locked,
            target_name,
            target,
            version: plates::version(state, plate, &state.params().evaluate()),
            pieces,
            in_slicer,
        })
    }

    /// The worker's `export_plate` request for `plate`: each part once, with
    /// where its pieces lie, how fine the triangles are, and the words of the
    /// file's metadata.
    fn plate_request(
        &self,
        state: &ProjectState,
        plate: &PlateNow,
    ) -> Result<(Value, Map<String, Value>), ToolError> {
        let mut parts: Vec<Value> = Vec::new();
        let mut done: Vec<&str> = Vec::new();
        for now in &plate.pieces {
            let part = now.piece.part.as_str();
            if done.contains(&part) {
                continue;
            }
            done.push(part);
            let mut request = self.wanted(state, part)?.request.clone();
            let pieces: Vec<Value> = plate
                .pieces
                .iter()
                .filter(|now| now.piece.part == part)
                .map(|now| {
                    let piece = &now.piece;
                    let usable = &plate.target.printer.usable;
                    let center = usable.in_slicer([piece.x_mm, piece.y_mm]);
                    json!({ "center_mm": center, "turn_deg": piece.turn_deg })
                })
                .collect();
            if let Some(fields) = request.as_object_mut() {
                fields.insert("name".into(), json!(display::of_part(state, part)));
                fields.insert("pieces".into(), json!(pieces));
            }
            parts.push(request);
        }
        let mut metadata = export_slicer_3mf::made_for(&plate.target_name, &plate.target);
        metadata.insert("name".into(), json!(plate_name(plate.number)));
        metadata.insert("version".into(), json!(plate.version));
        let mut request = json!({ "parts": parts, "metadata": metadata });
        if let Some(resolution) = resolution::worker_field(state.export_resolution()) {
            request["resolution"] = resolution;
        }
        Ok((request, metadata))
    }

    /// `export_plate@1` on the worker: the plate `number` of `state` as one
    /// 3MF (F-511). A plate on which two pieces run into each other, or one
    /// lies past the usable area, is refused: it cannot print like that.
    pub fn export_plate(
        &mut self,
        state: &ProjectState,
        number: u32,
    ) -> Result<Outcome, ToolError> {
        let standing = state.plates().standing(state);
        let plate = standing
            .iter()
            .find(|plate| plate.plate.number == number)
            .ok_or_else(|| ToolError::invalid("plate", format!("there is no plate {number}")))?;
        let plate = self.plate_now(state, plate, Run::All)?;
        if let Some((piece, why)) = plate.blocked() {
            let name = called(&piece.id(), &plate);
            let message = match why {
                Blocked::Piece(other) => format!(
                    "{name} runs into {} on plate {number}; arrange the plates again",
                    called(other, &plate)
                ),
                _ => format!(
                    "{name} does not fit where it lies on plate {number}; arrange the plates again"
                ),
            };
            return Err(ToolError::invalid("plate", message).in_part(&piece.part));
        }
        let (request, _) = self.plate_request(state, &plate)?;
        let mut version = plate.version.clone().ok_or_else(|| {
            ToolError::invalid(
                "plate",
                "a part on it does not resolve, so it has no version",
            )
        })?;
        version.truncate(VERSION_DIGITS);
        let label = FileLabel {
            name: file_stem(number),
            version,
            resolution: state.export_resolution(),
        };
        let exported = self
            .geometry
            .export_plate(&request, &label)
            .map_err(export_error)?;
        let supports = plate.supports().filter(|supports| *supports);
        let mut outcome = Outcome::measured(&ExportedPlate {
            slicer: None,
            plate: number,
            piece_count: plate.pieces.len(),
            file: exported.file,
            version: exported.version,
            bytes: exported.bytes,
            triangles: exported.triangles,
            volume_mm3: exported.volume_mm3,
            target: plate.target_name.clone(),
            made_for: plate.target.made_for(),
            settings: export_slicer_3mf::settings(&plate.target),
            supports,
            support_angle_deg: export_slicer_3mf::support_angle_deg(supports),
            slicer_move_mm: plate.in_slicer.as_ref().map(|there| there.move_mm),
        });
        for id in plate.in_slicer.iter().flat_map(|there| &there.in_the_way) {
            outcome.warnings.push(export_slicer_3mf::moved_into_the_way(
                &id.part,
                &called(id, &plate),
            ));
        }
        let mut said: Vec<PieceId> = Vec::new();
        for now in &plate.pieces {
            for why in &now.in_the_way {
                let Blocked::TooNear(other) = why else {
                    continue;
                };
                // Each of the two has the other in its way.
                if said.contains(other) {
                    continue;
                }
                let (one, two) = (called(&now.piece.id(), &plate), called(other, &plate));
                outcome
                    .warnings
                    .push(
                        Warning::new(TOO_NEAR)
                            .in_part(&now.piece.part)
                            .saying(format!(
                                "{one} and {two} lie nearer to each other than a slicer puts them"
                            )),
                    );
            }
            said.push(now.piece.id());
        }
        let mut parts: Vec<String> = plate.pieces.iter().map(|p| p.piece.part.clone()).collect();
        parts.dedup();
        let licenses = parts.iter().filter_map(|part| license_warning(state, part));
        outcome.warnings.extend(licenses);
        outcome.affected = parts;
        // NF-12: the made_for line names the printer, whose name came from a
        // slicer's file when it is an imported one.
        outcome.quotes_outside_text = plate.target.printer.imported.is_some();
        Ok(outcome)
    }

    /// The plate `number` of `state` as a slicer gets it, from what the gate
    /// kept (F-510). `None` for one that cannot be printed as it is, and
    /// while a rebuild or a check of a part on it waits.
    pub fn plate_to_slice(&mut self, state: &ProjectState, number: u32) -> Option<PlateToSlice> {
        Some(self.plate_file(state, number, Run::Kept)?.0)
    }

    /// What the worker is to be asked for the file of the plate `number`, as
    /// [`Gate::slicer_file_question`] for a part.
    pub fn plate_file_question(&mut self, state: &ProjectState, number: u32) -> Option<Question> {
        self.plate_file(state, number, Run::Rebuild)?.1
    }

    /// The version of the plate `number` of `state`, from what the gate
    /// kept. `None` for one that cannot be printed as it is.
    pub(super) fn plate_version(&mut self, state: &ProjectState, number: u32) -> Option<String> {
        let standing = state.plates().standing(state);
        let plate = standing.iter().find(|p| p.plate.number == number)?;
        let plate = self.plate_now(state, plate, Run::Kept).ok()?;
        if plate.blocked().is_some() {
            return None;
        }
        plate.version
    }

    fn plate_file(
        &mut self,
        state: &ProjectState,
        number: u32,
        run: Run,
    ) -> Option<(PlateToSlice, Option<Question>)> {
        let standing = state.plates().standing(state);
        let plate = standing.iter().find(|p| p.plate.number == number)?;
        let plate = self.plate_now(state, plate, run).ok()?;
        if plate.blocked().is_some() {
            return None;
        }
        let supports = plate.supports()?;
        let version = plate.version.clone()?;
        let (mut request, metadata) = self.plate_request(state, &plate).ok()?;
        let fine = resolution::tag(state.export_resolution());
        let told = supports.then(|| {
            tell_supports(&mut request, |_, part| {
                let mut on_it = plate.pieces.iter().filter(|now| now.piece.part == part);
                on_it.any(PieceNow::supports)
            })
        });
        let key = format!(
            "{version}{fine} plate {}{}",
            Value::Object(metadata),
            told.unwrap_or_default()
        );
        let file = self.files.get(&key);
        let question = file
            .is_none()
            .then(|| Question::plate_file(number, request, &key));
        let slice = PlateToSlice {
            plate: ToSlice {
                key,
                fits: true,
                target: plate.target,
                file: file.map(|kept| kept.map_err(|failed: Failed| failed.err)),
            },
            supports,
        };
        Some((slice, question))
    }
}

/// Says in `request`, the worker's for the file of a plate, which of its parts
/// get supports: `gets` says it of a part by its place in the request and its
/// id. Bambu Studio and OrcaSlicer then give the others none, so these print
/// as they do alone, and need no more room than the packer left them.
///
/// It is for the file the app has sliced, which nobody sees. The one the user
/// opens carries no settings (F-509). Answers what tells this file from one
/// that says something else.
pub(super) fn tell_supports(request: &mut Value, gets: impl Fn(usize, &str) -> bool) -> String {
    let mut told = String::from(" supports ");
    let parts = request["parts"].as_array_mut();
    for (at, part) in parts.into_iter().flatten().enumerate() {
        let supports = gets(at, part["part"].as_str().unwrap_or_default());
        part["supports"] = json!(supports);
        told.push(if supports { '1' } else { '0' });
    }
    told
}

/// What a slicer, and the program that prints it, shows the plate `number`
/// as.
pub(super) fn plate_name(number: u32) -> String {
    format!("Plate {number}")
}

/// The name of the file of the plate `number`, before its version.
pub fn file_stem(number: u32) -> String {
    format!("plate-{number}")
}

/// The piece where it lies, with the box of its part.
pub(crate) fn lying(piece: &plates::Piece, footprint: &Footprint) -> Lying {
    Lying {
        piece: footprint.laid(piece.turn_deg),
        center_mm: [piece.x_mm, piece.y_mm],
    }
}

/// Whether a part is higher than the printer prints: no place on a plate
/// helps it.
pub(crate) fn too_tall(target: &Target, footprint: &Footprint) -> bool {
    let fit = footprint.fit(target);
    fit.verdict == VolumeVerdict::TooBig && fit.excess_mm[2] > 0.0
}

/// A failure as `export_plate@1` and `export_test_piece@1` report it, in the codes its error list
/// has. The worker's sentence names the part.
pub(super) fn export_error(err: ToolError) -> ToolError {
    let mut out = err;
    match out.code {
        ErrorCode::KernelFailed if out.feature.is_none() => out.code = ErrorCode::CheckFailed,
        ErrorCode::KernelFailed | ErrorCode::RefNotFound | ErrorCode::RefAmbiguous => {
            out.code = ErrorCode::InvalidInput;
        }
        _ => {}
    }
    out
}
